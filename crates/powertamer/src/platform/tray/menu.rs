//! A short-lived, owned menu window on the core's message thread.

mod draw;
pub(super) mod model;
mod uia;

use self::draw::{Appearance, Layout, PaintBuffer, scale};
use self::model::{Direction, Item, access_key, navigate};
use self::uia::{Automation, Geometry, WM_FOCUS_ITEM, WM_INVOKE_ITEM};
use super::{callback_point, is_immersive_color_set, last_failure, menu_cancelled};
use crate::log::Logger;
use crate::tray::{Failure, MenuAction};
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::ptr::{NonNull, null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_DATA, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError,
    WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, GetFocus, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F10, VK_HOME, VK_MENU, VK_RETURN, VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE,
    GWLP_USERDATA, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, HTTRANSPARENT, IDC_ARROW, IsWindow, LoadCursorW, MSG, PostQuitMessage,
    PostThreadMessageW, RegisterClassExW, SPI_SETHIGHCONTRAST, SPI_SETNONCLIENTMETRICS,
    SPI_SETWORKAREA, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    TranslateMessage, UnregisterClassW, WA_INACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ERASEBKGND, WM_FONTCHANGE, WM_GETOBJECT, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NULL, WM_PAINT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SYSCHAR, WM_SYSCOLORCHANGE,
    WM_SYSKEYDOWN, WM_THEMECHANGED, WM_WINDOWPOSCHANGED, WM_XBUTTONDOWN, WNDCLASSEXW,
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

/// Space between the menu and an icon in the taskbar overflow flyout, in effective
/// pixels. It keeps the menu's bottom edge in the empty space between icon rows, so the
/// row above is fully covered instead of showing its last pixels under the menu.
const FLYOUT_GAP: i32 = 4;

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

    fn position(&self, offset: i32) -> POINT {
        POINT {
            x: self.origin.x,
            y: self.origin.y + offset,
        }
    }

    fn apply(&self, hwnd: HWND, offset: i32) -> Result<(), Failure> {
        let flags = if self.behind.is_null() {
            SWP_NOACTIVATE | SWP_NOZORDER
        } else {
            SWP_NOACTIVATE
        };
        // SAFETY: hwnd is the live popup. A stale `behind` handle only fails the z-order step.
        let position = self.position(offset);
        checked("custom_menu_slide_move", unsafe {
            SetWindowPos(
                hwnd,
                self.behind,
                position.x,
                position.y,
                self.width,
                self.height,
                flags,
            )
        })
    }
}

/// Where the icon lives: the taskbar, the overflow flyout, or an unknown window.
#[derive(Clone, Copy)]
enum Host {
    /// The sliding menu rises from just below the taskbar in the z-order.
    Taskbar(HWND),
    /// A topmost window that is not the taskbar, such as the overflow flyout.
    Flyout,
    Unknown,
}

fn icon_host(anchor: POINT) -> Host {
    // The anchor is the icon's top edge, so probe one pixel inside the icon.
    let inside = POINT {
        x: anchor.x,
        y: anchor.y + 1,
    };
    // SAFETY: These calls only read window manager state for a screen point and the
    // top-level window found there.
    unsafe {
        let hit = WindowFromPoint(inside);
        let root = if hit.is_null() {
            null_mut()
        } else {
            GetAncestor(hit, GA_ROOT)
        };
        if root.is_null() {
            return Host::Unknown;
        }
        let mut class = [0u16; 32];
        let length = GetClassNameW(root, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        if is_taskbar_class(&class) {
            Host::Taskbar(root)
        } else if GetWindowLongPtrW(root, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
            Host::Flyout
        } else {
            Host::Unknown
        }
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

pub(super) struct Outcome {
    pub(super) result: Result<Option<MenuAction>, Failure>,
    pub(super) retired: bool,
}

pub(super) fn show(
    owner: HWND,
    anchor: POINT,
    keyboard: bool,
    items: &[Item],
    name: String,
    logger: &Logger,
) -> Outcome {
    let mut retired = true;
    let result = (|| {
        if menu_cancelled() {
            return Ok(None);
        }
        let monitor = work_area(anchor)?;
        let class = WindowClass::register(logger)?;
        let mut popup = Window::create(owner, &class, anchor, monitor.rcMonitor)?;
        let result = open(&mut popup, anchor, keyboard, items, name, monitor);
        let result = popup.state().map_or(result, |state| {
            state.resolve(popup.hwnd, result, |failure| failure.log(logger))
        });
        retired = popup.retire();
        result
    })();
    Outcome { result, retired }
}

fn open(
    popup: &mut Window<'_>,
    anchor: POINT,
    keyboard: bool,
    items: &[Item],
    name: String,
    monitor: MONITORINFO,
) -> Result<Option<MenuAction>, Failure> {
    let hwnd = popup.hwnd;
    // SAFETY: The hidden popup starts on the anchor monitor under per-monitor v2.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return Err(last_failure("custom_menu_dpi"));
    }
    let layout = Layout::measure(hwnd, dpi, monitor.rcWork, items)?;
    let appearance = Appearance::read(hwnd);
    let host = icon_host(anchor);
    let gap = match host {
        Host::Flyout => FLYOUT_GAP,
        Host::Taskbar(_) | Host::Unknown => TASKBAR_GAP,
    };
    let origin = placement(
        anchor,
        monitor.rcWork,
        layout.width,
        layout.height,
        scale(gap, dpi),
    );
    // Slide only when the menu opens above its anchor, as from a bottom taskbar.
    let behind = match host {
        Host::Taskbar(taskbar) => taskbar,
        Host::Flyout | Host::Unknown => null_mut(),
    };
    let slide = (anchor.y >= origin.y + layout.height)
        .then(|| Slide::new(origin, layout.width, layout.height, dpi, behind))
        .flatten();
    let mut taskbar = RECT::default();
    if let Some(slide) = slide
        && !slide.behind.is_null()
    {
        // SAFETY: The taskbar handle was found at the anchor. The rectangle is in screen pixels.
        checked("custom_menu_taskbar_rect", unsafe {
            GetWindowRect(slide.behind, &mut taskbar)
        })?;
    }
    let mut geometry = Geometry {
        origin,
        monitor: monitor.rcMonitor,
        taskbar,
    };
    if let Some(slide) = slide {
        geometry.origin = slide.position(slide.distance);
    }
    let _buffer = PaintBuffer::init()?;
    let focus = if keyboard {
        navigate(items, None, Direction::First)
    } else {
        None
    };
    let automation = Automation::new(hwnd, geometry, items, &layout, name, focus);
    let mut cursor = POINT::default();
    // SAFETY: cursor is writable. Save its location so capture alone cannot move focus.
    let pointer = (unsafe { GetCursorPos(&mut cursor) } != 0)
        .then_some((cursor.x - geometry.origin.x, cursor.y - geometry.origin.y));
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
        result: Cell::new(None),
        late_failures: RefCell::default(),
        destroyed: Cell::new(false),
        items: items.to_vec(),
        layout,
        appearance,
        slide: Cell::new(slide),
        timer: Cell::new(false),
    })?;
    let state = popup.state().expect("popup state attached");
    state.setup(|step| setup_step(hwnd, state, origin, step))?;
    if state.result.get().is_none() {
        if let Some(mut slide) = state.slide.get() {
            // Time the slide from the first frame on screen.
            slide.start = Instant::now();
            state.slide.set(Some(slide));
        }
        state.automation.opened();
    }
    run_modal(state)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setup {
    Position,
    Cloak,
    Show,
    Paint,
    Activate,
    Focus,
    Capture,
    RestoreZOrder,
    Repaint,
    Flush,
    Timer,
    Uncloak,
}

impl Setup {
    const STEPS: [Self; 12] = [
        Self::Position,
        Self::Cloak,
        Self::Show,
        Self::Paint,
        Self::Activate,
        Self::Focus,
        Self::Capture,
        Self::RestoreZOrder,
        Self::Repaint,
        Self::Flush,
        Self::Timer,
        Self::Uncloak,
    ];
}

fn checked(stage: &'static str, success: i32) -> Result<(), Failure> {
    if success == 0 {
        Err(last_failure(stage))
    } else {
        Ok(())
    }
}

const KEEP_POSITION: u32 = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE;

fn setup_step(hwnd: HWND, state: &State, origin: POINT, step: Setup) -> Result<(), Failure> {
    // SAFETY: Each step accesses the owned live popup. The caller checks for reentrant closure
    // before starting another step, and no core state is borrowed across these calls.
    unsafe {
        match step {
            Setup::Position => {
                if let Some(slide) = state.slide.get() {
                    slide.apply(hwnd, slide.distance)
                } else {
                    checked(
                        "custom_menu_position",
                        SetWindowPos(
                            hwnd,
                            null_mut(),
                            origin.x,
                            origin.y,
                            state.layout.width,
                            state.layout.height,
                            SWP_NOACTIVATE | SWP_NOZORDER,
                        ),
                    )
                }
            }
            // Keep a stale surface or bare acrylic backdrop out of composition until the first
            // GDI frame has been painted, activated, positioned and composed.
            Setup::Cloak => draw::cloak(hwnd, true),
            Setup::Show => checked(
                "custom_menu_show",
                SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_SHOWWINDOW | KEEP_POSITION),
            ),
            Setup::Paint | Setup::Repaint => {
                state.painted.set(false);
                checked("custom_menu_invalidate", InvalidateRect(hwnd, null(), 0))?;
                if state.result.get().is_none() {
                    checked("custom_menu_update", UpdateWindow(hwnd))?;
                }
                if state.result.get().is_none() && !state.painted.get() {
                    return Err(last_failure("custom_menu_first_paint"));
                }
                Ok(())
            }
            Setup::Activate => {
                SetForegroundWindow(hwnd);
                Ok(())
            }
            Setup::Focus => {
                SetFocus(hwnd);
                Ok(())
            }
            Setup::Capture => {
                if GetForegroundWindow() != hwnd || GetFocus() != hwnd {
                    return Err(last_failure("custom_menu_foreground"));
                }
                SetCapture(hwnd);
                if state.result.get().is_none() && GetCapture() != hwnd {
                    return Err(last_failure("custom_menu_capture"));
                }
                Ok(())
            }
            // Activation can raise the popup above the taskbar. Restore its z-order before
            // revealing the initial frame.
            Setup::RestoreZOrder => state
                .slide
                .get()
                .map_or(Ok(()), |slide| slide.apply(hwnd, slide.distance)),
            Setup::Flush => {
                let hr = DwmFlush();
                if hr < 0 {
                    return Err(Failure {
                        stage: "custom_menu_flush",
                        error_code: hr as u32,
                    });
                }
                Ok(())
            }
            Setup::Timer => {
                if state.slide.get().is_some() {
                    if SetTimer(hwnd, Slide::TIMER, USER_TIMER_MINIMUM, None) == 0 {
                        return Err(last_failure("custom_menu_timer"));
                    }
                    state.timer.set(true);
                }
                Ok(())
            }
            Setup::Uncloak => draw::cloak(hwnd, false),
        }
    }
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

struct WindowClass<'a>(HINSTANCE, &'a Logger);

impl<'a> WindowClass<'a> {
    fn register(logger: &'a Logger) -> Result<Self, Failure> {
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
        Ok(Self(instance, logger))
    }
}

impl Drop for WindowClass<'_> {
    fn drop(&mut self) {
        // SAFETY: The class belongs to this module. USER refuses if a window survives.
        if let Err(failure) = checked("custom_menu_unregister", unsafe {
            UnregisterClassW(CLASS_NAME, self.0)
        }) {
            failure.log(self.1);
        }
    }
}

struct Window<'a> {
    hwnd: HWND,
    state: Option<NonNull<State>>,
    logger: &'a Logger,
}

impl<'a> Window<'a> {
    fn create(
        owner: HWND,
        class: &WindowClass<'a>,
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
        Ok(Self {
            hwnd,
            state: None,
            logger: class.1,
        })
    }

    fn attach(&mut self, state: State) -> Result<(), Failure> {
        let state = NonNull::from(Box::leak(Box::new(state)));
        self.state = Some(state);
        set_userdata(self.hwnd, state.as_ptr() as isize, "custom_menu_attach")?;
        OPEN_WINDOW.with(|open| open.set(self.hwnd));
        Ok(())
    }

    fn state(&self) -> Option<&State> {
        // SAFETY: This guard owns the allocation through retirement, and shares it with USER.
        self.state.map(|state| unsafe { state.as_ref() })
    }

    fn retire(&mut self) -> bool {
        let logger = self.logger;
        self.retire_with(cleanup_step, |failure| failure.log(logger))
    }

    fn retire_with(
        &mut self,
        mut operation: impl FnMut(HWND, Cleanup) -> Result<(), Failure>,
        mut report: impl FnMut(Failure),
    ) -> bool {
        let hwnd = std::mem::replace(&mut self.hwnd, null_mut());
        if hwnd.is_null() {
            return true;
        }
        let state = self.state();
        if let Some(state) = state {
            state.close(hwnd, Ok(None));
        }
        clear_open_window(hwnd);
        let destroyed = || state.is_some_and(|state| state.destroyed.get());
        let mut run = |step| match operation(hwnd, step) {
            Ok(()) => true,
            Err(failure) => {
                report(failure);
                false
            }
        };
        let stopped = destroyed()
            || !state.is_some_and(|state| state.timer.replace(false))
            || run(Cleanup::StopTimer);
        let released = destroyed() || state.is_none() || run(Cleanup::ReleaseCapture);
        let hidden = destroyed() || state.is_none() || run(Cleanup::Hide);
        let detached = destroyed() || state.is_none() || run(Cleanup::Detach);
        let mut retired = destroyed() || run(Cleanup::Destroy) || destroyed();
        if !retired {
            // Even if DestroyWindow fails, the remaining window must be inert.
            run(Cleanup::Disable);
            if !released && !destroyed() {
                run(Cleanup::ReleaseCapture);
            }
            if !stopped && !destroyed() {
                run(Cleanup::StopTimer);
            }
            if !hidden && !destroyed() {
                run(Cleanup::Hide);
            }
            if !destroyed() {
                run(Cleanup::Cloak);
            }
            retired = destroyed();
        }
        let state = self.state.take();
        if (detached || retired)
            && let Some(state) = state
        {
            // SAFETY: All reentrant callbacks have returned and USER can no longer read this
            // allocation. If USER still has the pointer, leave the allocation alive instead.
            unsafe { drop(Box::from_raw(state.as_ptr())) };
        }
        retired
    }
}

impl Drop for Window<'_> {
    fn drop(&mut self) {
        self.retire();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cleanup {
    StopTimer,
    ReleaseCapture,
    Hide,
    Detach,
    Destroy,
    Disable,
    Cloak,
}

fn set_userdata(hwnd: HWND, value: isize, stage: &'static str) -> Result<(), Failure> {
    // SAFETY: The window belongs to this thread. Only its reserved application slot changes.
    unsafe {
        SetLastError(0);
        if SetWindowLongPtrW(hwnd, GWLP_USERDATA, value) == 0 && GetLastError() != 0 {
            return Err(last_failure(stage));
        }
        SetLastError(0);
        let stored = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        let error = GetLastError();
        if error != 0 || stored != value {
            return Err(Failure {
                stage,
                error_code: if error == 0 {
                    ERROR_INVALID_DATA
                } else {
                    error
                },
            });
        }
    }
    Ok(())
}

fn cleanup_step(hwnd: HWND, step: Cleanup) -> Result<(), Failure> {
    // SAFETY: The handle belongs to the popup on this thread. Its state outlives these calls.
    unsafe {
        match step {
            Cleanup::StopTimer => stop_timer(hwnd),
            Cleanup::ReleaseCapture => {
                if GetCapture() == hwnd {
                    checked("custom_menu_release_capture", ReleaseCapture())?;
                }
                Ok(())
            }
            Cleanup::Hide => checked(
                "custom_menu_hide",
                SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_HIDEWINDOW | KEEP_POSITION),
            ),
            Cleanup::Detach => set_userdata(hwnd, 0, "custom_menu_detach"),
            Cleanup::Destroy => {
                if IsWindow(hwnd) == 0 {
                    return Ok(());
                }
                checked("custom_menu_destroy", DestroyWindow(hwnd))
            }
            Cleanup::Disable => {
                EnableWindow(hwnd, 0);
                if IsWindowEnabled(hwnd) != 0 {
                    return Err(last_failure("custom_menu_disable"));
                }
                Ok(())
            }
            Cleanup::Cloak => draw::cloak(hwnd, true).map_err(|failure| Failure {
                stage: "custom_menu_cleanup_cloak",
                ..failure
            }),
        }
    }
}

fn stop_timer(hwnd: HWND) -> Result<(), Failure> {
    // SAFETY: The timer belongs to the popup on this thread.
    checked("custom_menu_kill_timer", unsafe {
        KillTimer(hwnd, Slide::TIMER)
    })
}

fn clear_open_window(hwnd: HWND) {
    OPEN_WINDOW.with(|open| {
        if open.get() == hwnd {
            open.set(null_mut());
        }
    });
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
    late_failures: RefCell<Vec<Failure>>,
    destroyed: Cell<bool>,
    items: Vec<Item>,
    layout: Layout,
    appearance: Appearance,
    slide: Cell<Option<Slide>>,
    timer: Cell<bool>,
}

impl State {
    fn setup(&self, mut run: impl FnMut(Setup) -> Result<(), Failure>) -> Result<(), Failure> {
        for step in Setup::STEPS {
            if self.result.get().is_some() {
                break;
            }
            run(step)?;
        }
        Ok(())
    }

    fn step_slide(
        &self,
        now: Instant,
        move_window: impl FnOnce(Slide, i32) -> Result<(), Failure>,
        stop: impl FnOnce() -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(slide) = self.slide.get() else {
            return Ok(());
        };
        let offset = slide.offset(now);
        move_window(slide, offset)?;
        if offset == 0 && self.result.get().is_none() {
            stop()?;
            self.timer.set(false);
            self.slide.set(None);
        }
        Ok(())
    }

    fn update_origin(&self, hwnd: HWND) -> Result<(), Failure> {
        let mut bounds = RECT::default();
        // SAFETY: This message reports a position change of the owned, borderless popup.
        checked("custom_menu_window_rect", unsafe {
            GetWindowRect(hwnd, &mut bounds)
        })?;
        self.automation.moved(POINT {
            x: bounds.left,
            y: bounds.top,
        });
        Ok(())
    }

    fn close(&self, hwnd: HWND, result: Result<Option<MenuAction>, Failure>) {
        if self.result.get().is_some() {
            if let Err(failure) = result {
                self.late_failures.borrow_mut().push(failure);
            }
            return;
        }
        self.result.set(Some(result));
        clear_open_window(hwnd);
        let invoked = result.ok().flatten().and_then(|action| {
            self.items
                .iter()
                .position(|item| item.action == Some(action))
        });
        self.automation.closed(invoked);
        wake_modal();
    }

    fn resolve(
        &self,
        hwnd: HWND,
        result: Result<Option<MenuAction>, Failure>,
        mut report: impl FnMut(Failure),
    ) -> Result<Option<MenuAction>, Failure> {
        let committed = self.result.get().unwrap_or(result);
        if self.result.get().is_none() {
            self.close(hwnd, committed);
        }
        for failure in self.late_failures.take() {
            report(failure);
        }
        if let Err(failure) = result
            && committed != result
        {
            report(failure);
        }
        committed
    }

    fn focus(&self, hwnd: HWND, index: Option<usize>) {
        if self.focus.replace(index) != index {
            // SAFETY: Invalidates only the live popup, which repaints from this state.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            self.automation.focus(index);
        }
    }

    fn enabled_at(&self, point: POINT) -> Option<usize> {
        self.automation.contains_client_point(point).then_some(())?;
        self.layout
            .hit(point)
            .filter(|&index| self.items[index].enabled)
    }

    fn invoke(&self, hwnd: HWND, index: usize) {
        if let Some(action) = self.items[index].selection() {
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
    let state = unsafe { window_state(hwnd) };
    if msg == WM_NCHITTEST && state.is_none_or(|state| state.result.get().is_some()) {
        return HTTRANSPARENT as LRESULT;
    }
    let Some(state) = state else {
        // SAFETY: Creation and other early messages use default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_NCDESTROY => {
            state.destroyed.set(true);
            state.close(hwnd, Ok(None));
        }
        WM_DESTROY => state.close(hwnd, Ok(None)),
        WM_ERASEBKGND => return 1,
        WM_CLOSE | WM_TIMER | WM_FOCUS_ITEM | WM_INVOKE_ITEM if state.result.get().is_some() => {
            return 0;
        }
        _ if state.result.get().is_some() => {}
        WM_WINDOWPOSCHANGED => {
            if let Err(failure) = state.update_origin(hwnd) {
                state.close(hwnd, Err(failure));
            }
        }
        WM_TIMER if wparam == Slide::TIMER => {
            if let Err(failure) = state.step_slide(
                Instant::now(),
                |slide, offset| slide.apply(hwnd, offset),
                || stop_timer(hwnd),
            ) {
                state.close(hwnd, Err(failure));
            }
            return 0;
        }
        WM_PAINT => {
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
            if !state.automation.contains_client_point(point) {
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
    use crate::tray::{AutostartItem, MonitorStatus, TrayState};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SendMessageW};

    fn state_fixture(hwnd: HWND) -> State {
        let monitor = RECT {
            right: 1600,
            bottom: 1200,
            ..RECT::default()
        };
        let items = model::items(
            &TrayState::from_core(MonitorStatus::default(), false, false, true),
            true,
            AutostartItem::default(),
            model::MenuNotices::default(),
            false,
            |key, _| key.to_owned(),
        );
        let layout = Layout::measure(hwnd, 96, monitor, &items).unwrap();
        let geometry = Geometry {
            monitor,
            ..Geometry::default()
        };
        State {
            automation: Automation::new(hwnd, geometry, &items, &layout, "Menu".into(), None),
            keyboard: false,
            focus: Cell::new(None),
            pressed: Cell::new(None),
            pointer: Cell::new(None),
            mouse_focus: Cell::new(false),
            painted: Cell::new(false),
            result: Cell::new(None),
            late_failures: RefCell::default(),
            destroyed: Cell::new(false),
            items,
            layout,
            appearance: Appearance::read(hwnd),
            slide: Cell::new(None),
            timer: Cell::new(false),
        }
    }

    fn injected(stage: &'static str) -> Failure {
        Failure {
            stage,
            error_code: 5,
        }
    }

    #[test]
    fn teardown_keeps_userdata_valid_during_reentry_and_when_both_operations_fail() {
        let logger = Logger::open_or_degraded(None);
        let class = WindowClass::register(&logger).unwrap();
        let old_token = state_fixture(null_mut()).automation.token();
        for fail_detach in [false, true] {
            for fail_destroy in [false, true] {
                let monitor = RECT {
                    right: 1600,
                    bottom: 1200,
                    ..RECT::default()
                };
                let mut popup =
                    Window::create(null_mut(), &class, POINT::default(), monitor).unwrap();
                let hwnd = popup.hwnd;
                popup.attach(state_fixture(hwnd)).unwrap();
                let state = popup.state().unwrap();
                let token = state.automation.token();
                let command = state
                    .items
                    .iter()
                    .position(|item| item.action == Some(MenuAction::Quit))
                    .unwrap() as isize
                    + 1;
                // SAFETY: These integer messages target the test's live hidden popup.
                unsafe { SendMessageW(hwnd, WM_INVOKE_ITEM, token, command) };
                assert!(state.result.get().is_none());
                state.automation.opened();
                // SAFETY: The stale token is dispatched against the new window deliberately.
                unsafe { SendMessageW(hwnd, WM_INVOKE_ITEM, old_token, command) };
                assert!(state.result.get().is_none());
                let decision = fail_detach.then_some(MenuAction::Quit);
                if decision.is_some() {
                    // SAFETY: This token and command belong to the current popup.
                    unsafe { SendMessageW(hwnd, WM_INVOKE_ITEM, token, command) };
                    assert_eq!(state.result.get(), Some(Ok(decision)));
                }
                let address = popup.state.unwrap().as_ptr();

                let mut failures = Vec::new();
                let retired = popup.retire_with(
                    |hwnd, step| {
                        if step == Cleanup::Detach {
                            // SAFETY: Detachment hasn't happened. The retirement guard still owns State.
                            unsafe {
                                assert_eq!(
                                    window_state(hwnd).unwrap() as *const State,
                                    address.cast_const()
                                );
                                SendMessageW(hwnd, WM_INVOKE_ITEM, token, command);
                                assert_eq!(
                                    window_state(hwnd).unwrap().result.get(),
                                    Some(Ok(decision))
                                );
                            }
                            assert!(OPEN_WINDOW.with(|open| open.get().is_null()));
                            if fail_detach {
                                return Err(injected("detach"));
                            }
                        }
                        if step == Cleanup::Destroy && fail_destroy {
                            return Err(injected("destroy"));
                        }
                        cleanup_step(hwnd, step)
                    },
                    |failure| failures.push(failure.stage),
                );
                assert_eq!(retired, !fail_destroy);
                assert_eq!(failures.contains(&"detach"), fail_detach);
                assert_eq!(failures.contains(&"destroy"), fail_destroy);
                popup.retire_with(|_, _| panic!("retired twice"), |_| unreachable!());
                drop(popup);

                // SAFETY: A surviving HWND is the hidden window owned by this test thread.
                unsafe {
                    assert_eq!(IsWindow(hwnd) != 0, fail_destroy);
                    if fail_destroy {
                        assert_eq!(IsWindowVisible(hwnd), 0);
                        assert_eq!(IsWindowEnabled(hwnd), 0);
                        assert_eq!(
                            SendMessageW(hwnd, WM_NCHITTEST, 0, 0),
                            HTTRANSPARENT as LRESULT
                        );
                        if fail_detach {
                            let state = window_state(hwnd).expect("leaked to USER");
                            assert_eq!(state as *const State, address.cast_const());
                            SendMessageW(hwnd, WM_INVOKE_ITEM, token, command);
                            assert_eq!(state.result.get(), Some(Ok(decision)));
                        } else {
                            assert!(window_state(hwnd).is_none());
                        }
                        cleanup_step(hwnd, Cleanup::Detach).unwrap();
                        cleanup_step(hwnd, Cleanup::Destroy).unwrap();
                        if fail_detach {
                            // Reclaim the test's intentionally leaked box after clearing USER.
                            drop(Box::from_raw(address));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn setup_faults_retire_before_fallback_and_preserve_reentrant_decisions() {
        use super::super::on_custom_failure;

        let logger = Logger::open_or_degraded(None);
        for step in [
            Setup::Position,
            Setup::RestoreZOrder,
            Setup::Cloak,
            Setup::Paint,
            Setup::Repaint,
            Setup::Flush,
            Setup::Timer,
            Setup::Uncloak,
        ] {
            let failure = injected("setup");
            for decision in [None, Some(None), Some(Some(MenuAction::SetKeepAwake(true)))] {
                for cleanup_fails in [false, true] {
                    let mut popup = Window {
                        hwnd: 1_usize as HWND,
                        state: Some(NonNull::from(Box::leak(Box::new(
                            state_fixture(null_mut()),
                        )))),
                        logger: &logger,
                    };
                    let state = popup.state().unwrap();
                    let mut setup_steps = Vec::new();
                    let result = state.setup(|current| {
                        setup_steps.push(current);
                        if current != step {
                            return Ok(());
                        }
                        if let Some(decision) = decision {
                            state.close(popup.hwnd, Ok(decision));
                            state.close(popup.hwnd, Ok(Some(MenuAction::Quit)));
                        }
                        Err(failure)
                    });
                    assert_eq!(setup_steps.last(), Some(&step));
                    let result = state.resolve(popup.hwnd, result.map(|()| None), |reported| {
                        assert_eq!(reported, failure);
                        assert!(decision.is_some());
                    });
                    let interactive = Cell::new(true);
                    let retired = popup.retire_with(
                        |_, current| match current {
                            Cleanup::Hide if cleanup_fails => Err(injected("hide")),
                            Cleanup::Destroy if cleanup_fails => Err(injected("destroy")),
                            Cleanup::Destroy | Cleanup::Disable => {
                                interactive.set(false);
                                Ok(())
                            }
                            _ => Ok(()),
                        },
                        |reported| {
                            assert!(cleanup_fails && matches!(reported.stage, "hide" | "destroy"))
                        },
                    );
                    let native_calls = Cell::new(0);
                    let result = on_custom_failure(
                        Outcome { result, retired },
                        decision == Some(None),
                        |reported| assert_eq!(reported, failure),
                        || {
                            assert!(!interactive.get());
                            native_calls.set(native_calls.get() + 1);
                            Ok(Some(MenuAction::OpenLogs))
                        },
                    )
                    .unwrap();
                    let fallback = decision.is_none() && !cleanup_fails;
                    assert_eq!(native_calls.get(), u32::from(fallback));
                    assert_eq!(
                        result,
                        decision.unwrap_or(fallback.then_some(MenuAction::OpenLogs))
                    );
                    assert!(!interactive.get());
                }
            }
        }
    }

    #[test]
    fn failed_slide_move_or_timer_cleanup_closes_without_advancing() {
        for move_fails in [false, true] {
            let state = state_fixture(null_mut());
            let start = Instant::now();
            state.slide.set(Some(Slide {
                start,
                distance: 48,
                origin: POINT::default(),
                width: 300,
                height: 200,
                behind: null_mut(),
            }));
            state.timer.set(true);
            let failure = injected(if move_fails { "move" } else { "stop" });
            let result = state.step_slide(
                start + Slide::DURATION,
                |_, offset| {
                    assert_eq!(offset, 0);
                    if move_fails { Err(failure) } else { Ok(()) }
                },
                || {
                    assert!(!move_fails);
                    Err(failure)
                },
            );
            assert_eq!(result, Err(failure));
            assert!(state.timer.get(), "retirement still owns the timer");
            assert_eq!(
                state.resolve(null_mut(), result.map(|()| None), |_| unreachable!()),
                Err(failure)
            );
        }
    }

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
