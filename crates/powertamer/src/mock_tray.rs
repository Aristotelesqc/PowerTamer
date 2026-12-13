//! Opt-in simulated notification icon and isolated Win32 message loop (`--mock --tray`).

use crate::i18n::{LocalePreference, windows_ui_language};
use crate::log::{FieldValue, Logger};
use crate::mock::{MockTrayView, Scenario, Scenarios};
use crate::platform::messages::{WM_APP_MOCK_SYNC, WM_TRAY_CALLBACK};
use crate::platform::tray::{
    Adapter, MenuModel, MenuRequest, dismiss_menu, is_immersive_color_set, opens_mock_menu,
};
use crate::tray::{Badge, MenuAction, Presentation, Refresh, TrayState};
use crate::{pipe, pipe::MockPipeError};
use powertamer_contracts::{MockPipeTag, MockProfile, Tier};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetMessageW, GetWindowLongPtrW, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SPI_SETHIGHCONTRAST, SetWindowLongPtrW, TranslateMessage,
    UnregisterClassW, WM_CANCELMODE, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_NCCREATE, WM_NCDESTROY, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WS_OVERLAPPED,
};

const WINDOW_CLASS_NAME: &str = "PowerTamerMockWindow";
const TASKBAR_CREATED_MSG: &str = "TaskbarCreated";

pub(crate) fn run(
    scenarios: Scenarios,
    tag: MockPipeTag,
    profile: MockProfile,
) -> Result<(), MockPipeError> {
    let logger = Logger::open_or_degraded(None);
    let sync_hwnd = Arc::new(AtomicUsize::new(0));
    let cb_hwnd = Arc::clone(&sync_hwnd);
    let (pipe_handle, pipe_runner) =
        pipe::spawn_mock_for_tray(scenarios, tag.clone(), profile, move || {
            let raw = cb_hwnd.load(Ordering::Acquire);
            if raw != 0 {
                // SAFETY: `sync_hwnd` is cleared before `DestroyWindow` destroys the window.
                unsafe { PostMessageW(raw as HWND, WM_APP_MOCK_SYNC, 0, 0) };
            }
        })?;

    let _com = ComApartment::init();

    let class_name: Vec<u16> = OsStr::new(WINDOW_CLASS_NAME)
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: GetModuleHandleW(null) returns the current executable module handle.
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(null_mut()) };
    let wnd_class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: hinstance,
        lpszClassName: class_name.as_ptr(),
        ..Default::default()
    };
    // SAFETY: `wnd_class` points to a valid terminated class name and static proc.
    let atom = unsafe { RegisterClassExW(&wnd_class) };
    if atom == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        pipe_runner.stop();
        return Err(MockPipeError::Io(std::io::Error::from_raw_os_error(
            err as i32,
        )));
    }

    let taskbar_msg: Vec<u16> = OsStr::new(TASKBAR_CREATED_MSG)
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: `taskbar_msg` is a valid terminated UTF-16 string.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg.as_ptr()) };

    let initial_view = pipe_handle.view();
    let initial_locale = effective_locale(initial_view.locale.as_deref());
    let ctx_ptr = Box::into_raw(Box::new(MockWindowContext {
        logger: &logger,
        tag,
        profile,
        pipe: pipe_handle,
        taskbar_created_msg,
        presentation: Presentation::default(),
        locale: Cell::new(initial_locale),
        autostart_enabled: Cell::new(false),
        paused: Cell::new(initial_view.paused),
        manual_override: Cell::new(initial_view.manual_override),
        open_menu: RefCell::new(None),
        window_destroyed: Cell::new(false),
    }));

    let empty_title = [0u16; 1];
    // Hidden top-level window (null parent) receives TaskbarCreated and theme broadcasts.
    // SAFETY: `class_name` and `empty_title` are terminated UTF-16 strings; `ctx_ptr` outlives
    // the window until reclaimed after the message loop below.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            empty_title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            ctx_ptr.cast(),
        )
    };
    if hwnd.is_null() {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        // SAFETY: `class_name` is a registered class in `hinstance`.
        unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
        // SAFETY: Window creation failed, so no live window holds `ctx_ptr`.
        unsafe { drop(Box::from_raw(ctx_ptr)) };
        pipe_runner.stop();
        return Err(MockPipeError::Io(std::io::Error::from_raw_os_error(
            err as i32,
        )));
    }

    sync_hwnd.store(hwnd as usize, Ordering::Release);
    // SAFETY: `ctx_ptr` stays allocated on the heap until after `DestroyWindow` finishes.
    let ctx = unsafe { &*ctx_ptr };
    ctx.refresh_tray(hwnd, Refresh::StateChanged);

    // SAFETY: `MSG` is a plain C struct where zeroed initialization is valid.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `msg` is writable and null `hWnd` retrieves all thread messages.
        let ret = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        // SAFETY: `msg` was populated by `GetMessageW`.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    sync_hwnd.store(0, Ordering::Release);
    let adapter = ctx.adapter(hwnd, &ctx.pipe.view());
    ctx.presentation.remove(&adapter, ctx.logger);

    if !ctx.window_destroyed.get() {
        // SAFETY: `hwnd` is still live on this thread.
        unsafe { DestroyWindow(hwnd) };
    }
    // SAFETY: All window callbacks have completed; reclaim `ctx_ptr` once.
    unsafe { drop(Box::from_raw(ctx_ptr)) };
    // SAFETY: Window has been destroyed; unregister the mock class cleanly.
    unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
    pipe_runner.stop();
    Ok(())
}

struct ComApartment(bool);

impl ComApartment {
    fn init() -> Self {
        // SAFETY: Single-threaded apartment matches the Win32 tray and UIA window thread.
        let hr = unsafe {
            CoInitializeEx(
                null_mut(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        Self(hr >= 0)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches the successful `CoInitializeEx` call on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

struct OpenMenu {
    model: MenuModel,
    invalidated: bool,
}

struct MockWindowContext<'a> {
    logger: &'a Logger,
    tag: MockPipeTag,
    profile: MockProfile,
    pipe: pipe::MockPipeHandle,
    taskbar_created_msg: u32,
    presentation: Presentation,
    locale: Cell<&'static str>,
    autostart_enabled: Cell<bool>,
    paused: Cell<bool>,
    manual_override: Cell<Option<Tier>>,
    open_menu: RefCell<Option<OpenMenu>>,
    window_destroyed: Cell<bool>,
}

impl<'a> MockWindowContext<'a> {
    fn adapter(&self, hwnd: HWND, view: &MockTrayView) -> Adapter<'a> {
        Adapter::new_mock(
            hwnd,
            self.logger,
            self.locale.get(),
            self.tag.as_str().to_owned(),
            self.profile == MockProfile::Exploratory,
            mock_tier_key(view),
        )
    }

    fn refresh_tray(&self, hwnd: HWND, cause: Refresh) {
        let view = self.pipe.view();
        if let Some(locale) = view.locale.as_deref() {
            self.locale.set(effective_locale(Some(locale)));
        }
        self.paused.set(view.paused);
        self.manual_override.set(view.manual_override);
        let state = mock_tray_state_from_view(&view);
        let adapter = self.adapter(hwnd, &view);
        self.presentation
            .refresh(&adapter, self.logger, state, cause);

        let current_model = adapter.mock_menu_model(
            state,
            self.paused.get(),
            self.manual_override.get() == Some(Tier::Away),
            self.manual_override.get() == Some(Tier::Drowsy),
            self.autostart_enabled.get(),
        );
        if let Some(open) = self.open_menu.borrow_mut().as_mut()
            && open.model != current_model
        {
            open.invalidated = true;
        }
    }

    fn handle_tray_menu(&self, hwnd: HWND, request: MenuRequest) {
        let view = self.pipe.view();
        let state = mock_tray_state_from_view(&view);
        let adapter = self.adapter(hwnd, &view);
        let model = adapter.mock_menu_model(
            state,
            self.paused.get(),
            self.manual_override.get() == Some(Tier::Away),
            self.manual_override.get() == Some(Tier::Drowsy),
            self.autostart_enabled.get(),
        );
        self.open_menu.replace(Some(OpenMenu {
            model: model.clone(),
            invalidated: false,
        }));
        let selected = adapter.show_menu(&model, request);
        let invalidated = self
            .open_menu
            .borrow_mut()
            .take()
            .is_some_and(|open| open.invalidated);

        match selected {
            Ok(Some(action)) => {
                if invalidated && !matches!(action, MenuAction::Quit | MenuAction::MockOpenSettings)
                {
                    return;
                }
                self.execute_action(hwnd, action);
            }
            Ok(None) => {}
            Err(failure) => failure.log(self.logger),
        }
    }

    fn execute_action(&self, hwnd: HWND, action: MenuAction) {
        match action {
            MenuAction::SetKeepAwake(_) => {
                if let Err(err) = self.pipe.toggle_keep_awake() {
                    self.logger.warn(
                        "mock_keep_awake_toggle_failed",
                        &[("code", FieldValue::Str(error_code_str(&err)))],
                    );
                }
                self.refresh_tray(hwnd, Refresh::StateChanged);
            }
            MenuAction::MockTogglePause => {
                let next_paused = !self.paused.get();
                self.paused.set(next_paused);
                if next_paused {
                    self.manual_override.set(None);
                }
                self.pipe
                    .apply_simulation(next_paused, self.manual_override.get());
                self.refresh_tray(hwnd, Refresh::AppearanceChanged);
            }
            MenuAction::MockToggleAway => self.toggle_override(hwnd, Tier::Away),
            MenuAction::MockToggleDrowsy => self.toggle_override(hwnd, Tier::Drowsy),
            MenuAction::MockSwitchLocale => {
                let next = if self.locale.get() == "fr" {
                    "en"
                } else {
                    "fr"
                };
                self.locale.set(next);
                let _ = self.pipe.set_locale(next);
                self.refresh_tray(hwnd, Refresh::AppearanceChanged);
            }
            MenuAction::ToggleAutostart => {
                // In-memory simulated toggle only; never writes real HKCU\...\Run or tasks.
                self.autostart_enabled.set(!self.autostart_enabled.get());
            }
            MenuAction::MockOpenSettings => launch_mock_ui(&self.tag, self.profile, self.logger),
            MenuAction::Quit => {
                // SAFETY: Terminates only this isolated mock process message loop.
                unsafe { PostQuitMessage(0) };
            }
            MenuAction::OpenLogs | MenuAction::RestoreMonitors => {}
        }
    }

    fn toggle_override(&self, hwnd: HWND, tier: Tier) {
        let next = if self.manual_override.get() == Some(tier) {
            None
        } else {
            Some(tier)
        };
        self.paused.set(false);
        self.manual_override.set(next);
        self.pipe.apply_simulation(false, next);
        self.refresh_tray(hwnd, Refresh::AppearanceChanged);
    }
}

fn error_code_str(err: &powertamer_contracts::RpcError) -> &'static str {
    match err.error_code {
        powertamer_contracts::ErrorCode::ActionUnavailable => "action_unavailable",
        powertamer_contracts::ErrorCode::RevisionConflict => "revision_conflict",
        _ => "rpc_error",
    }
}

pub(crate) fn effective_locale(saved: Option<&str>) -> &'static str {
    LocalePreference::from_saved(saved).effective(windows_ui_language)
}

pub(crate) fn mock_tier_key(view: &MockTrayView) -> &'static str {
    match view.effective_tier {
        Tier::Away => "tray-mock-tier-away",
        Tier::Drowsy => "tray-mock-tier-drowsy",
        Tier::Active | Tier::Unavailable => "tray-mock-tier-active",
    }
}

pub(crate) fn mock_tray_state_from_view(view: &MockTrayView) -> TrayState {
    let error = matches!(
        (view.status_scenario, view.monitor_scenario),
        (Scenario::Degraded, _) | (_, Scenario::Degraded)
    );
    let warning = matches!(
        (view.status_scenario, view.monitor_scenario),
        (Scenario::Conflict, _) | (_, Scenario::Conflict)
    );
    let readonly = matches!(
        (view.status_scenario, view.monitor_scenario),
        (Scenario::Unsupported | Scenario::Unknown, _)
            | (_, Scenario::Unsupported | Scenario::Unknown)
    );
    let badge = Badge::choose(
        error,
        warning,
        readonly,
        view.paused,
        view.keep_awake_enabled,
    );
    TrayState::for_mock(view.tiers_enabled, badge, view.keep_awake_enabled)
}

pub(crate) fn sibling_ui_exe(current_exe: &Path) -> PathBuf {
    current_exe.with_file_name("powertamer-ui.exe")
}

pub(crate) fn sibling_ui_args(tag: &MockPipeTag, profile: MockProfile) -> [String; 2] {
    [
        format!("--mock-pipe={}", tag.as_str()),
        format!("--mock-profile={}", profile.as_str()),
    ]
}

fn launch_mock_ui(tag: &MockPipeTag, profile: MockProfile, logger: &Logger) {
    let Ok(current_exe) = std::env::current_exe() else {
        logger.warn(
            "mock_ui_launch_failed",
            &[("reason", FieldValue::Str("current_exe"))],
        );
        return;
    };
    let ui_exe = sibling_ui_exe(&current_exe);
    if !ui_exe.is_file() {
        logger.warn(
            "mock_ui_launch_failed",
            &[("reason", FieldValue::Str("missing_sibling_exe"))],
        );
        return;
    }
    let args = sibling_ui_args(tag, profile);
    if let Err(err) = Command::new(ui_exe).args(args).spawn() {
        logger.warn(
            "mock_ui_launch_failed",
            &[
                ("reason", FieldValue::Str("spawn")),
                (
                    "os_code",
                    FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(0))),
                ),
            ],
        );
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lparam as *const CREATESTRUCTW;
        // SAFETY: `cs` is valid during `WM_NCCREATE`.
        let ptr = unsafe { (*cs).lpCreateParams } as isize;
        // SAFETY: Stores the context pointer in the window's user-data slot.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr) };
        // SAFETY: Calls default window procedure for creation.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: Reads the pointer previously stored by `WM_NCCREATE`.
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        // SAFETY: No context yet; delegate to default procedure.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ctx_ptr` remains live until `run()` clears the loop and reclaims it.
    let ctx = unsafe { &*(raw as *const MockWindowContext<'_>) };

    if ctx.taskbar_created_msg != 0 && msg == ctx.taskbar_created_msg {
        ctx.refresh_tray(hwnd, Refresh::TaskbarCreated);
        return 0;
    }

    match msg {
        WM_APP_MOCK_SYNC => {
            ctx.refresh_tray(hwnd, Refresh::AppearanceChanged);
            0
        }
        WM_TRAY_CALLBACK => {
            if opens_mock_menu(lparam) {
                let request = MenuRequest::from_mock_callback(hwnd, wparam, lparam);
                ctx.handle_tray_menu(hwnd, request);
            }
            0
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SYSCOLORCHANGE => {
            ctx.refresh_tray(hwnd, Refresh::AppearanceChanged);
            0
        }
        WM_SETTINGCHANGE => {
            // SAFETY: `is_immersive_color_set` validates `lparam` as null or UTF-16.
            let theme_changed =
                wparam as u32 == SPI_SETHIGHCONTRAST || unsafe { is_immersive_color_set(lparam) };
            if theme_changed {
                ctx.refresh_tray(hwnd, Refresh::AppearanceChanged);
            }
            0
        }
        WM_CANCELMODE => {
            dismiss_menu(true);
            0
        }
        WM_CLOSE => {
            // SAFETY: Closes only the mock window cleanly.
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_DESTROY => {
            dismiss_menu(true);
            0
        }
        WM_NCDESTROY => {
            ctx.window_destroyed.set(true);
            // SAFETY: Clears user-data slot as the window tears down.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Delegates final non-client teardown.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        // SAFETY: Delegates unhandled messages.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_mock_view_to_badge_precedence_and_tier_keys() {
        let base = MockTrayView {
            keep_awake_enabled: false,
            tiers_enabled: false,
            paused: false,
            manual_override: None,
            effective_tier: Tier::Active,
            status_scenario: Scenario::Normal,
            monitor_scenario: Scenario::Normal,
            locale: None,
        };
        assert_eq!(mock_tier_key(&base), "tray-mock-tier-active");
        assert_eq!(mock_tray_state_from_view(&base).badge, Badge::None);

        let mut paused_and_keep = base.clone();
        paused_and_keep.paused = true;
        paused_and_keep.keep_awake_enabled = true;
        assert_eq!(
            mock_tray_state_from_view(&paused_and_keep).badge,
            Badge::Paused
        );

        let mut warning = base.clone();
        warning.status_scenario = Scenario::Conflict;
        assert_eq!(mock_tray_state_from_view(&warning).badge, Badge::Warning);

        let mut error = warning.clone();
        error.monitor_scenario = Scenario::Degraded;
        assert_eq!(mock_tray_state_from_view(&error).badge, Badge::Error);

        let mut away = base.clone();
        away.effective_tier = Tier::Away;
        assert_eq!(mock_tier_key(&away), "tray-mock-tier-away");

        let mut drowsy = base;
        drowsy.effective_tier = Tier::Drowsy;
        assert_eq!(mock_tier_key(&drowsy), "tray-mock-tier-drowsy");
    }

    #[test]
    fn builds_sibling_ui_executable_path_and_flags() {
        let exe = Path::new(r"C:\Program Files\PowerTamer\powertamer.exe");
        assert_eq!(
            sibling_ui_exe(exe),
            PathBuf::from(r"C:\Program Files\PowerTamer\powertamer-ui.exe")
        );
        let tag = MockPipeTag::parse("preview-a").unwrap();
        assert_eq!(
            sibling_ui_args(&tag, MockProfile::Exploratory),
            [
                "--mock-pipe=preview-a".to_string(),
                "--mock-profile=exploratory".to_string(),
            ]
        );
    }
}
