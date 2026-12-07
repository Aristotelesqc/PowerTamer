//! A short-lived, owned menu window on the core's message thread.

mod draw;
pub(super) mod model;
mod uia;

use self::draw::{Appearance, Layout, PaintBuffer};
use self::model::{Direction, Item, access_key, navigate};
use self::uia::{Automation, WM_FOCUS_ITEM, WM_INVOKE_ITEM};
use super::{callback_point, is_immersive_color_set, last_failure, menu_cancelled};
use crate::tray::{Failure, MenuAction};
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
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
    CS_DROPSHADOW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MSG,
    PostQuitMessage, PostThreadMessageW, RegisterClassExW, SPI_SETHIGHCONTRAST,
    SPI_SETNONCLIENTMETRICS, SPI_SETWORKAREA, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, TranslateMessage, UnregisterClassW, WA_INACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP,
    WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ERASEBKGND, WM_FONTCHANGE, WM_GETOBJECT, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_NCDESTROY, WM_NULL, WM_PAINT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SYSCHAR, WM_SYSCOLORCHANGE, WM_SYSKEYDOWN,
    WM_THEMECHANGED, WM_XBUTTONDOWN, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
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

fn placement(anchor: POINT, work: RECT, width: i32, height: i32) -> POINT {
    let y = if anchor.y >= work.bottom {
        anchor.y - height
    } else {
        anchor.y
    };
    POINT {
        x: anchor.x.clamp(work.left, work.right - width),
        y: y.clamp(work.top, work.bottom - height),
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
    let x_y = placement(anchor, monitor.rcWork, layout.width, layout.height);
    // SAFETY: The size fits the selected monitor and the window is still hidden.
    if unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            x_y.x,
            x_y.y,
            layout.width,
            layout.height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    } == 0
    {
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
        result: Cell::new(None),
        destroyed: Cell::new(false),
        items: items.to_vec(),
        layout,
        appearance,
    });
    let state = popup.state.as_deref().expect("popup state attached");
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
            InvalidateRect(hwnd, null(), 0);
            UpdateWindow(hwnd);
            if state.result.get().is_none() && !state.painted.get() {
                return Err(last_failure("custom_menu_first_paint"));
            }
        }
    }
    if state.result.get().is_none() {
        state.automation.opened();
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
}

impl State {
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
                || point.y >= state.layout.height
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
    fn placement_uses_shell_alignment_and_clamps_to_signed_work_area() {
        let work = RECT {
            left: -1200,
            top: -800,
            right: 0,
            bottom: -40,
        };
        let place = |x, y| {
            let p = placement(POINT { x, y }, work, 300, 200);
            (p.x, p.y)
        };
        assert_eq!(place(-500, -40), (-500, -240));
        assert_eq!(place(-40, -10), (-300, -240));
        assert_eq!(place(-1300, -820), (-1200, -800));
        assert_eq!(place(-40, -450), (-300, -450));
        assert_eq!(place(-500, -100), (-500, -240));
        assert_eq!(place(-800, -500), (-800, -500));
    }
}
