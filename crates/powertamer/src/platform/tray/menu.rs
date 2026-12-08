//! A short-lived, owned menu window on the core's message thread.

mod draw;
pub(super) mod model;
mod uia;

use self::draw::{Appearance, Layout, PaintBuffer, scale};
use self::model::{Direction, Item, access_key, navigate};
use self::uia::{Automation, WM_FOCUS_ITEM, WM_INVOKE_ITEM};
use super::{callback_point, is_immersive_color_set, last_failure, menu_cancelled};
use crate::tray::{Failure, MenuAction};
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_DOWN, VK_END, VK_ESCAPE, VK_F10,
    VK_HOME, VK_MENU, VK_RETURN, VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE,
    GWLP_USERDATA, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage, PostThreadMessageW,
    RegisterClassExW, SPI_SETHIGHCONTRAST, SPI_SETNONCLIENTMETRICS, SPI_SETWORKAREA,
    SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, TranslateMessage,
    UnregisterClassW, WA_INACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_FONTCHANGE, WM_GETOBJECT,
    WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_NCDESTROY, WM_NULL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE,
    WM_SYSCHAR, WM_SYSCOLORCHANGE, WM_SYSKEYDOWN, WM_THEMECHANGED, WM_XBUTTONDOWN, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetClassNameW, KillTimer, SPI_GETCLIENTAREAANIMATION,
    SPI_GETMENUANIMATION, SetTimer, SystemParametersInfoW, USER_TIMER_MINIMUM, WM_TIMER,
    WindowFromPoint,
};
use windows_sys::w;

const CLASS_NAME: windows_sys::core::PCWSTR = w!("PowerTamer.TrayMenu");

thread_local! {
    static OPEN_WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub(super) fn dismiss() {
    if let Some((hwnd, state)) = OPEN_WINDOW.with(|open| {
        let hwnd = open.get();
        // SAFETY: The slot holds the window and its state only while this thread owns both.
        let state = unsafe { window_state(hwnd) }?;
        Some((hwnd, state))
    }) {
        state.close(hwnd, Ok(None));
    }
}

pub(super) fn work_area(anchor: POINT) -> Result<MONITORINFO, Failure> {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The monitor is selected for the screen point and the struct has the required size.
    if unsafe {
        GetMonitorInfoW(
            MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
    } == 0
    {
        return Err(last_failure("custom_menu_monitor"));
    }
    Ok(monitor)
}

/// Space between the menu and a taskbar outside the work area, in effective pixels.
const TASKBAR_GAP: i32 = 12;

/// Windows 11 menus slide out of the taskbar side. The window keeps its final size and
/// moves up. From a taskbar icon it rises from just below the taskbar in the z-order, so
/// it comes out from behind it. From the overflow flyout it stays on top, since the
/// final menu can overlap the flyout's other rows.
///
/// Resizing the window instead shows a band of bare backdrop at the bottom of each frame:
/// DWM resizes the acrylic backdrop at once but composes GDI content a frame later.
#[derive(Clone, Copy)]
struct Slide {
    start: Instant,
    distance: i32,
    origin: POINT,
    width: i32,
    height: i32,
    /// The taskbar holding the icon, if any. The menu stays just below it in the z-order.
    behind: HWND,
}

impl Slide {
    const DURATION: Duration = Duration::from_millis(200);
    const DISTANCE: i32 = 48;
    const TIMER: usize = 1;

    fn new(origin: POINT, width: i32, height: i32, dpi: u32, behind: HWND) -> Option<Self> {
        animations_enabled().then(|| Self {
            start: Instant::now(),
            distance: scale(Self::DISTANCE, dpi).min(height / 2),
            origin,
            width,
            height,
            behind,
        })
    }

    /// Remaining offset on a decelerating curve, close to WinUI's fast-out, slow-in spline.
    fn offset(&self, now: Instant) -> i32 {
        let t = (now.saturating_duration_since(self.start).as_secs_f32()
            / Self::DURATION.as_secs_f32())
        .clamp(0.0, 1.0);
        (self.distance as f32 * (1.0 - t).powi(3)).round() as i32
    }

    fn apply(&self, hwnd: HWND, offset: i32) -> bool {
        let flags = if self.behind.is_null() {
            SWP_NOACTIVATE | SWP_NOZORDER
        } else {
            SWP_NOACTIVATE
        };
        // SAFETY: hwnd is the live popup. A stale `behind` handle only fails the z-order step.
        unsafe {
            SetWindowPos(
                hwnd,
                self.behind,
                self.origin.x,
                self.origin.y + offset,
                self.width,
                self.height,
                flags,
            ) != 0
        }
    }
}

/// The top-level window that holds the icon, and whether it is a taskbar.
fn icon_host(anchor: POINT) -> (HWND, bool) {
    // The anchor is the icon's top edge, so probe one pixel inside the icon.
    let inside = POINT {
        x: anchor.x,
        y: anchor.y + 1,
    };
    // SAFETY: These calls only read window manager state for a screen point and the
    // window found there.
    unsafe {
        let hit = WindowFromPoint(inside);
        if hit.is_null() {
            return (null_mut(), false);
        }
        let root = GetAncestor(hit, GA_ROOT);
        let mut class = [0u16; 32];
        let length = if root.is_null() {
            0
        } else {
            GetClassNameW(root, class.as_mut_ptr(), class.len() as i32)
        };
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        (root, is_taskbar_class(&class))
    }
}

/// The top of the topmost flyout that holds the icon, such as the taskbar overflow, so
/// the menu opens above the whole flyout like it does above the taskbar. Without this
/// the menu sits a gap above the icon, over the flyout's top edge, and its acrylic blur
/// picks up the icons beneath.
fn flyout_top(host: HWND) -> Option<i32> {
    if host.is_null() {
        return None;
    }
    let mut rect = RECT::default();
    // SAFETY: These calls only read the style and bounds of a live top-level window.
    unsafe {
        let topmost = GetWindowLongPtrW(host, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        (topmost && GetWindowRect(host, &mut rect) != 0).then_some(rect.top)
    }
}

fn is_taskbar_class(class: &str) -> bool {
    matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

fn animations_enabled() -> bool {
    let enabled = |action| {
        let mut value = 1;
        // SAFETY: Both actions write a BOOL to the provided pointer.
        let read =
            unsafe { SystemParametersInfoW(action, 0, (&mut value as *mut i32).cast(), 0) != 0 };
        read && value != 0
    };
    enabled(SPI_GETCLIENTAREAANIMATION) && enabled(SPI_GETMENUANIMATION)
}

/// Places the menu centered on the anchor and above it, `gap` away from the anchor
/// (the icon's top edge) and from a bottom taskbar. This holds for icons on the
/// taskbar and in its overflow flyout alike. A top taskbar opens the menu below it;
/// a menu with no room above opens below the anchor. Screen edges push it aside.
fn placement(anchor: POINT, work: RECT, width: i32, height: i32, gap: i32) -> POINT {
    let x = (anchor.x - width / 2).clamp(work.left, work.right - width);
    let lowest = work.bottom - height;
    let y = if anchor.y < work.top {
        (work.top + gap).min(lowest)
    } else {
        let above = (anchor.y - gap).min(work.bottom - gap) - height;
        if above >= work.top {
            above
        } else {
            (anchor.y + gap).min(lowest)
        }
    };
    POINT {
        x,
        y: y.max(work.top),
    }
}

pub(super) fn show(
    owner: HWND,
    anchor: POINT,
    keyboard: bool,
    items: &[Item],
    name: String,
) -> Result<Option<MenuAction>, Failure> {
    if menu_cancelled() {
        return Ok(None);
    }
    let monitor = work_area(anchor)?;
    let class = WindowClass::register()?;
    let mut popup = Window::create(owner, &class, anchor, monitor.rcMonitor)?;
    let hwnd = popup.hwnd;
    // SAFETY: The hidden popup starts on the anchor monitor under per-monitor v2.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return Err(last_failure("custom_menu_dpi"));
    }
    let layout = Layout::measure(hwnd, dpi, monitor.rcWork, items)?;
    let appearance = Appearance::read(hwnd);
    let (host, on_taskbar) = icon_host(anchor);
    let above = match flyout_top(host) {
        Some(top) if !on_taskbar && top < anchor.y && top >= monitor.rcWork.top => POINT {
            x: anchor.x,
            y: top,
        },
        _ => anchor,
    };
    let x_y = placement(
        above,
        monitor.rcWork,
        layout.width,
        layout.height,
        scale(TASKBAR_GAP, dpi),
    );
    // Slide only when the menu opens above its anchor, as from a bottom taskbar.
    let behind = if on_taskbar { host } else { null_mut() };
    let slide = (above.y >= x_y.y + layout.height)
        .then(|| Slide::new(x_y, layout.width, layout.height, dpi, behind))
        .flatten();
    let positioned = match slide {
        Some(slide) => slide.apply(hwnd, slide.distance),
        // SAFETY: The size fits the selected monitor and the window is still hidden.
        None => unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                x_y.x,
                x_y.y,
                layout.width,
                layout.height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) != 0
        },
    };
    if !positioned {
        return Err(last_failure("custom_menu_position"));
    }
    let _buffer = PaintBuffer::init()?;
    let focus = if keyboard {
        navigate(items, None, Direction::First)
    } else {
        None
    };
    let automation = Automation::new(hwnd, x_y, items, &layout, name, focus);
    let mut cursor = POINT::default();
    // SAFETY: cursor is writable. Save its location so capture alone cannot move focus.
    let pointer =
        (unsafe { GetCursorPos(&mut cursor) } != 0).then_some((cursor.x - x_y.x, cursor.y - x_y.y));
    if menu_cancelled() {
        return Ok(None);
    }
    popup.attach(State {
        keyboard,
        focus: Cell::new(focus),
        automation,
        pressed: Cell::new(None),
        pointer: Cell::new(pointer),
        mouse_focus: Cell::new(false),
        painted: Cell::new(false),
        visible_height: Cell::new(
            slide.map_or(layout.height, |slide| slide.height - slide.distance),
        ),
        result: Cell::new(None),
        destroyed: Cell::new(false),
        items: items.to_vec(),
        layout,
        appearance,
        slide: Cell::new(slide),
    });
    let state = popup.state.as_deref().expect("popup state attached");
    // DWM can compose a new window from a stale surface, such as the last frame of the
    // previous menu, or from its bare acrylic backdrop before the first GDI frame lands.
    // Keep the popup cloaked until it is painted, active and in its z-order slot, and
    // until DWM has composed that frame.
    let cloaked = draw::cloak(hwnd, true);
    // SAFETY: All calls access this thread's live popup. No core state is borrowed.
    unsafe {
        if SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE,
        ) == 0
        {
            return Err(last_failure("custom_menu_show"));
        }
        UpdateWindow(hwnd);
        if state.result.get().is_none() && !state.painted.get() {
            return Err(last_failure("custom_menu_first_paint"));
        }
        if state.result.get().is_none() {
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
        if state.result.get().is_none() {
            if GetForegroundWindow() != hwnd || GetFocus() != hwnd {
                return Err(last_failure("custom_menu_foreground"));
            }
            SetCapture(hwnd);
        }
        if state.result.get().is_none() {
            if GetCapture() != hwnd {
                return Err(last_failure("custom_menu_capture"));
            }
            // Activation raises a topmost popup above the taskbar. Put it back below the
            // window that holds the icon before the first frame is shown.
            if let Some(slide) = state.slide.get()
                && !slide.apply(hwnd, slide.distance)
            {
                return Err(last_failure("custom_menu_position"));
            }
            InvalidateRect(hwnd, null(), 0);
            UpdateWindow(hwnd);
            if state.result.get().is_none() && !state.painted.get() {
                return Err(last_failure("custom_menu_first_paint"));
            }
        }
        if cloaked {
            // Wait for DWM to compose the painted frame, so it is the first one on screen.
            DwmFlush();
            if !draw::cloak(hwnd, false) {
                return Err(last_failure("custom_menu_uncloak"));
            }
        }
    }
    if state.result.get().is_none() {
        state.automation.opened();
        if let Some(mut slide) = state.slide.get() {
            // Time the slide from the first frame on screen.
            slide.start = Instant::now();
            state.slide.set(Some(slide));
            // SAFETY: The timer belongs to the live popup and dies with it.
            if unsafe { SetTimer(hwnd, Slide::TIMER, USER_TIMER_MINIMUM, None) } == 0 {
                state.finish_slide(hwnd);
            }
        }
    }
    run_modal(state)
}

fn run_modal(state: &State) -> Result<Option<MenuAction>, Failure> {
    loop {
        if let Some(result) = state.result.get() {
            return result;
        }
        let mut msg = MSG::default();
        // SAFETY: The null filter keeps timers, session/power notifications and pipe wake-ups
        // dispatching on the core window while the menu owns input.
        unsafe {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(last_failure("custom_menu_message")),
                0 => {
                    PostQuitMessage(msg.wParam as i32);
                    return Ok(None);
                }
                _ => {
                    // A sent message can dismiss the popup while GetMessageW is waiting.
                    // Process the retrieved message too, so a core event is never dropped.
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

struct WindowClass(HINSTANCE);

impl WindowClass {
    fn register() -> Result<Self, Failure> {
        // SAFETY: Null selects the current executable, and the class uses a static name.
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            // SAFETY: IDC_ARROW selects a shared system cursor.
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            ..Default::default()
        };
        // SAFETY: The class struct is complete and only read for this call.
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err(last_failure("custom_menu_class"));
        }
        Ok(Self(instance))
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        // SAFETY: The popup has been destroyed by the time its class is dropped.
        unsafe { UnregisterClassW(CLASS_NAME, self.0) };
    }
}

struct Window {
    hwnd: HWND,
    state: Option<Box<State>>,
}

impl Window {
    fn create(
        owner: HWND,
        class: &WindowClass,
        anchor: POINT,
        monitor: RECT,
    ) -> Result<Self, Failure> {
        // SAFETY: The owner is the core's window and the class was registered on this thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS_NAME,
                null(),
                WS_POPUP,
                anchor.x.clamp(monitor.left, monitor.right - 1),
                anchor.y.clamp(monitor.top, monitor.bottom - 1),
                1,
                1,
                owner,
                null_mut(),
                class.0,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(last_failure("custom_menu_window"));
        }
        Ok(Self { hwnd, state: None })
    }

    fn attach(&mut self, state: State) {
        let state = self.state.insert(Box::new(state));
        // SAFETY: The boxed state has a stable address and lives through DestroyWindow.
        unsafe {
            SetWindowLongPtrW(
                self.hwnd,
                GWLP_USERDATA,
                (&**state as *const State) as isize,
            )
        };
        OPEN_WINDOW.with(|open| open.set(self.hwnd));
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if self
            .state
            .as_ref()
            .is_some_and(|state| state.destroyed.get())
        {
            return;
        }
        // SAFETY: This thread owns the popup. Its state remains alive throughout destruction.
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
            DestroyWindow(self.hwnd);
        }
    }
}

struct State {
    automation: Automation,
    keyboard: bool,
    focus: Cell<Option<usize>>,
    pressed: Cell<Option<(u32, usize)>>,
    pointer: Cell<Option<(i32, i32)>>,
    mouse_focus: Cell<bool>,
    painted: Cell<bool>,
    result: Cell<Option<Result<Option<MenuAction>, Failure>>>,
    destroyed: Cell<bool>,
    items: Vec<Item>,
    layout: Layout,
    appearance: Appearance,
    slide: Cell<Option<Slide>>,
    /// Client height above the menu's final bottom edge. While the menu slides, rows
    /// below it are still behind the taskbar, so they must not take the pointer.
    visible_height: Cell<i32>,
}

impl State {
    fn step_slide(&self, hwnd: HWND) {
        let Some(slide) = self.slide.get() else {
            return;
        };
        let offset = slide.offset(Instant::now());
        if offset == 0 || !slide.apply(hwnd, offset) {
            self.finish_slide(hwnd);
        } else {
            self.visible_height.set(slide.height - offset);
        }
    }

    /// Ends the slide at the final bounds, whatever stopped it.
    fn finish_slide(&self, hwnd: HWND) {
        if let Some(slide) = self.slide.take() {
            // SAFETY: Killing a timer that is not set is harmless.
            unsafe { KillTimer(hwnd, Slide::TIMER) };
            slide.apply(hwnd, 0);
            self.visible_height.set(slide.height);
        }
    }

    fn close(&self, hwnd: HWND, result: Result<Option<MenuAction>, Failure>) {
        if self.result.get().is_some() {
            return;
        }
        self.result.set(Some(result));
        if let Ok(Some(action)) = result
            && let Some(index) = self
                .items
                .iter()
                .position(|item| item.action == Some(action))
        {
            self.automation.invoked(index);
        }
        self.automation.closed();
        // SAFETY: This is the owned popup. Hiding/releasing capture may reenter window_proc.
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE,
            );
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        wake_modal();
    }

    fn focus(&self, hwnd: HWND, index: Option<usize>) {
        if self.focus.replace(index) != index {
            // SAFETY: Invalidates only the live popup, which repaints from this state.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            self.automation.focus(index);
        }
    }

    fn enabled_at(&self, point: POINT) -> Option<usize> {
        (point.y < self.visible_height.get()).then_some(())?;
        self.layout
            .hit(point)
            .filter(|&index| self.items[index].enabled)
    }

    fn invoke(&self, hwnd: HWND, index: usize) {
        let item = &self.items[index];
        if item.enabled
            && let Some(action) = item.action
        {
            self.close(hwnd, Ok(Some(action)));
        }
    }

    fn key(&self, hwnd: HWND, key: u16) -> bool {
        let direction = match key {
            VK_UP => Direction::Previous,
            VK_DOWN => Direction::Next,
            VK_HOME => Direction::First,
            VK_END => Direction::Last,
            VK_ESCAPE | VK_MENU | VK_F10 => {
                self.close(hwnd, Ok(None));
                return true;
            }
            VK_RETURN | VK_SPACE => {
                if let Some(index) = self.focus.get() {
                    self.invoke(hwnd, index);
                }
                return true;
            }
            _ => return false,
        };
        self.mouse_focus.set(false);
        self.focus(hwnd, navigate(&self.items, self.focus.get(), direction));
        true
    }
}

fn wake_modal() {
    // SAFETY: This producer and the active GetMessageW loop use the same thread queue.
    unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_NULL, 0, 0) };
}

unsafe fn window_state<'a>(hwnd: HWND) -> Option<&'a State> {
    if hwnd.is_null() {
        return None;
    }
    // SAFETY: The caller is on the window thread during the popup's lifetime.
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State).as_ref() }
}

/// # Safety
/// The lParam must be null or point to the terminated UTF-16 string from WM_SETTINGCHANGE.
unsafe fn menu_settings_changed(wparam: WPARAM, lparam: LPARAM) -> bool {
    let affects_metrics_or_contrast = matches!(
        wparam as u32,
        SPI_SETHIGHCONTRAST | SPI_SETNONCLIENTMETRICS | SPI_SETWORKAREA
    );
    // SAFETY: The caller supplies the WM_SETTINGCHANGE string or a null pointer.
    affects_metrics_or_contrast || unsafe { is_immersive_color_set(lparam) }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: This callback runs on the thread that owns the window and its attached state.
    let Some(state) = (unsafe { window_state(hwnd) }) else {
        // SAFETY: Creation and other early messages use default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_NCDESTROY => {
            state.destroyed.set(true);
            if state.result.get().is_none() {
                state.result.set(Some(Ok(None)));
                wake_modal();
            }
            OPEN_WINDOW.with(|open| open.set(null_mut()));
            // SAFETY: Detach the pointer before the window and state go away.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            state.automation.closed();
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER if wparam == Slide::TIMER => {
            state.step_slide(hwnd);
            return 0;
        }
        WM_PAINT if state.result.get().is_none() => {
            if let Err(failure) = draw::paint(
                hwnd,
                &state.layout,
                &state.appearance,
                &state.items,
                state.focus.get(),
                state.keyboard,
            ) {
                state.close(hwnd, Err(failure));
            } else {
                state.painted.set(true);
            }
            return 0;
        }
        _ if state.result.get().is_some() => {}
        WM_GETOBJECT => {
            if let Some(result) = state.automation.get_object(wparam, lparam) {
                return result;
            }
        }
        WM_FOCUS_ITEM | WM_INVOKE_ITEM => {
            if state.automation.accepts(wparam) {
                let index = usize::try_from(lparam)
                    .ok()
                    .and_then(|encoded| encoded.checked_sub(1));
                if msg == WM_FOCUS_ITEM && lparam == 0 {
                    state.focus(hwnd, None);
                } else if let Some(index) =
                    index.filter(|&i| state.items.get(i).is_some_and(|item| item.enabled))
                {
                    if msg == WM_INVOKE_ITEM {
                        state.invoke(hwnd, index);
                    } else {
                        state.focus(hwnd, Some(index));
                    }
                }
            }
            return 0;
        }
        WM_ACTIVATE if wparam as u16 == WA_INACTIVE as u16 => state.close(hwnd, Ok(None)),
        WM_ACTIVATEAPP if wparam == 0 => state.close(hwnd, Ok(None)),
        WM_CANCELMODE | WM_CAPTURECHANGED | WM_KILLFOCUS | WM_CLOSE | WM_DISPLAYCHANGE
        | WM_DPICHANGED | WM_FONTCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            state.close(hwnd, Ok(None));
            return 0;
        }
        // SAFETY: The guard passes the parameters of this WM_SETTINGCHANGE dispatch.
        WM_SETTINGCHANGE if unsafe { menu_settings_changed(wparam, lparam) } => {
            state.close(hwnd, Ok(None));
            return 0;
        }
        WM_SETCURSOR => {
            arrow_cursor();
            return 1;
        }
        WM_MOUSEMOVE => {
            // Capture suppresses WM_SETCURSOR, so the cursor left by the shell or by
            // startup feedback would otherwise stay over the menu.
            arrow_cursor();
            let point = callback_point(lparam as WPARAM);
            let position = Some((point.x, point.y));
            if state.pointer.replace(position) != position {
                let index = state.enabled_at(point);
                if index.is_some() || state.mouse_focus.replace(false) {
                    state.mouse_focus.set(index.is_some());
                    state.focus(hwnd, index);
                }
            }
            return 0;
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            let point = callback_point(lparam as WPARAM);
            if point.x < 0
                || point.x >= state.layout.width
                || point.y < 0
                || point.y >= state.visible_height.get()
            {
                state.close(hwnd, Ok(None));
            } else if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
                state
                    .pressed
                    .set(state.enabled_at(point).map(|index| (msg, index)));
            }
            return 0;
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            if let Some((down, index)) = state.pressed.take()
                && matches!(
                    (down, msg),
                    (WM_LBUTTONDOWN, WM_LBUTTONUP) | (WM_RBUTTONDOWN, WM_RBUTTONUP)
                )
                && state.enabled_at(callback_point(lparam as WPARAM)) == Some(index)
            {
                state.invoke(hwnd, index);
            }
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if state.key(hwnd, wparam as u16) => return 0,
        WM_CHAR | WM_SYSCHAR => {
            if let Some(ch) = char::from_u32(wparam as u32)
                && !ch.is_control()
                && let Some((index, invoke)) = access_key(&state.items, state.focus.get(), ch)
            {
                state.mouse_focus.set(false);
                state.focus(hwnd, Some(index));
                if invoke {
                    state.invoke(hwnd, index);
                }
            }
            return 0;
        }
        _ => {}
    }
    // SAFETY: Unhandled messages use default processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn arrow_cursor() {
    // SAFETY: IDC_ARROW selects a shared system cursor; this thread owns the capture.
    unsafe { SetCursor(LoadCursorW(null_mut(), IDC_ARROW)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_menu_related_setting_changes_dismiss_the_popup() {
        use windows_sys::Win32::UI::WindowsAndMessaging::SPI_SETMOUSE;

        // SAFETY: Each lParam is null or a terminated UTF-16 string.
        unsafe {
            for action in [
                SPI_SETHIGHCONTRAST,
                SPI_SETNONCLIENTMETRICS,
                SPI_SETWORKAREA,
            ] {
                assert!(menu_settings_changed(action as WPARAM, 0));
            }
            assert!(menu_settings_changed(0, w!("ImmersiveColorSet") as LPARAM));
            assert!(!menu_settings_changed(0, 0));
            assert!(!menu_settings_changed(SPI_SETMOUSE as WPARAM, 0));
            for name in [
                w!("Environment"),
                w!("Policy"),
                w!("ImmersiveColorSetOther"),
            ] {
                assert!(!menu_settings_changed(0, name as LPARAM));
            }
        }
    }

    #[test]
    fn placement_centers_on_the_anchor_and_clamps_to_signed_work_area() {
        let work = RECT {
            left: -1200,
            top: -800,
            right: 0,
            bottom: -40,
        };
        let place = |x, y| {
            let p = placement(POINT { x, y }, work, 300, 200, 0);
            (p.x, p.y)
        };
        assert_eq!(place(-500, -40), (-650, -240));
        assert_eq!(place(-40, -10), (-300, -240));
        assert_eq!(place(-1300, -820), (-1200, -800));
        assert_eq!(place(-40, -450), (-300, -650));
        assert_eq!(place(-500, -100), (-650, -300));
        assert_eq!(place(-800, -500), (-950, -700));
    }

    #[test]
    fn placement_opens_above_taskbar_and_overflow_icons_with_a_gap() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 700,
        };
        let place = |x, y| {
            let p = placement(POINT { x, y }, work, 300, 200, 12);
            (p.x, p.y)
        };
        // Bottom taskbar: centered above the taskbar edge, minus the gap.
        assert_eq!(place(400, 720), (250, 488));
        // Right-edge tray anchor on a bottom taskbar: clamped inside the work area.
        assert_eq!(place(990, 720), (700, 488));
        // Overflow flyout icon, inside the work area: above the icon's top edge.
        assert_eq!(place(400, 600), (250, 388));
        // No room above: below the anchor.
        assert_eq!(place(400, 150), (250, 162));
        // Top taskbar: below it, minus the gap.
        assert_eq!(place(400, -20), (250, 12));
    }

    #[test]
    fn only_taskbars_hide_the_sliding_menu() {
        assert!(super::is_taskbar_class("Shell_TrayWnd"));
        assert!(super::is_taskbar_class("Shell_SecondaryTrayWnd"));
        assert!(!super::is_taskbar_class(
            "TopLevelWindowForOverflowXamlIsland"
        ));
        assert!(!super::is_taskbar_class(""));
    }

    #[test]
    fn slide_decelerates_to_its_final_bounds() {
        let start = Instant::now();
        let slide = Slide {
            start,
            distance: 48,
            origin: POINT::default(),
            width: 300,
            height: 200,
            behind: null_mut(),
        };
        assert_eq!(slide.offset(start), 48);
        let half = slide.offset(start + Slide::DURATION / 2);
        assert!(half > 0 && half < 12, "{half}");
        assert_eq!(slide.offset(start + Slide::DURATION), 0);
    }
}
