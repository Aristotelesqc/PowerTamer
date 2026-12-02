//! Hidden top-level Win32 message window and notification loop.

use crate::core::{CoreState, EventAction};
use crate::events::{
    Observation, map_console_display_state, map_end_session_flags, map_power_broadcast,
    map_power_source, map_user_presence, map_wts_session_change,
};
use crate::log::{FieldValue, Logger};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use windows_sys::Win32::Foundation::{
    GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, SetLastError, TRUE, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    RegisterSuspendResumeNotification, UnregisterPowerSettingNotification,
    UnregisterSuspendResumeNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE, GUID_SESSION_USER_PRESENCE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, MSG, PBT_POWERSETTINGCHANGE,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetWindowLongPtrW, TranslateMessage,
    UnregisterClassW, WM_CLOSE, WM_DESTROY, WM_ENDSESSION, WM_NCCREATE, WM_NCDESTROY,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WS_OVERLAPPED,
};
use windows_sys::core::GUID;

const WINDOW_CLASS_NAME: &str = "PowerTamerCoreWindow";
const TASKBAR_CREATED_MSG: &str = "TaskbarCreated";

#[derive(Default)]
struct Registrations {
    wts_session: Cell<bool>,
    display_state: Cell<HPOWERNOTIFY>,
    power_source: Cell<HPOWERNOTIFY>,
    user_presence: Cell<HPOWERNOTIFY>,
    suspend_resume: Cell<HPOWERNOTIFY>,
    unregistered: Cell<bool>,
}

impl Registrations {
    fn register(&self, hwnd: HWND, logger: &Logger) {
        // SAFETY: hwnd is a valid window handle owned by this thread.
        if unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } == 0 {
            // SAFETY: GetLastError has no preconditions.
            let err = unsafe { GetLastError() };
            logger.warn(
                "wts_register_failed",
                &[("error_code", FieldValue::U64(u64::from(err)))],
            );
        } else {
            self.wts_session.set(true);
        }

        self.display_state.set(register_power_setting(
            hwnd,
            &GUID_CONSOLE_DISPLAY_STATE,
            "console_display_state",
            false,
            logger,
        ));
        self.power_source.set(register_power_setting(
            hwnd,
            &GUID_ACDC_POWER_SOURCE,
            "acdc_power_source",
            false,
            logger,
        ));
        self.user_presence.set(register_power_setting(
            hwnd,
            &GUID_SESSION_USER_PRESENCE,
            "user_presence",
            true,
            logger,
        ));

        // SAFETY: hwnd is a valid window handle; DEVICE_NOTIFY_WINDOW_HANDLE selects HWND delivery.
        let suspend =
            unsafe { RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE) };
        if suspend == 0 {
            // SAFETY: GetLastError has no preconditions.
            let err = unsafe { GetLastError() };
            logger.warn(
                "suspend_resume_register_failed",
                &[("error_code", FieldValue::U64(u64::from(err)))],
            );
        } else {
            self.suspend_resume.set(suspend);
        }
    }

    fn unregister_all(&self, hwnd: HWND, logger: &Logger) {
        if self.unregistered.replace(true) {
            return;
        }

        unregister_power_notify(&self.suspend_resume, "suspend_resume", true, logger);
        unregister_power_notify(&self.user_presence, "user_presence", false, logger);
        unregister_power_notify(&self.power_source, "acdc_power_source", false, logger);
        unregister_power_notify(&self.display_state, "console_display_state", false, logger);

        if self.wts_session.replace(false) {
            // SAFETY: hwnd was registered with WTSRegisterSessionNotification and is still valid.
            if unsafe { WTSUnRegisterSessionNotification(hwnd) } == 0 {
                // SAFETY: GetLastError has no preconditions.
                let err = unsafe { GetLastError() };
                logger.warn(
                    "wts_unregister_failed",
                    &[("error_code", FieldValue::U64(u64::from(err)))],
                );
            }
        }
    }
}

struct WindowContext<'a> {
    logger: &'a Logger,
    core: RefCell<&'a mut CoreState>,
    taskbar_created_msg: u32,
    registrations: Registrations,
    window_destroyed: Cell<bool>,
    quit_posted: Cell<bool>,
    panicked: Cell<bool>,
}

/// Creates the hidden top-level notification window and runs the Win32 message loop until exit.
pub fn run_event_loop(logger: &Logger, core: &mut CoreState) -> Result<u8, &'static str> {
    // SAFETY: GetModuleHandleW(null) returns the current executable's HMODULE/HINSTANCE.
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(std::ptr::null()) };
    if hinstance.is_null() {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.error(
            "module_handle_failed",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        return Err("get_module_handle");
    }

    let taskbar_msg_name = to_wide(TASKBAR_CREATED_MSG);
    // SAFETY: taskbar_msg_name is a valid nul-terminated UTF-16 string.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };
    if taskbar_created_msg == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.warn(
            "register_window_message_failed",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
    }

    let class_name = to_wide(WINDOW_CLASS_NAME);
    // SAFETY: WNDCLASSEXW is a plain C struct where zeroed is valid for unused fields.
    let mut wc: WNDCLASSEXW = unsafe { std::mem::zeroed() };
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.lpfnWndProc = Some(wnd_proc);
    wc.hInstance = hinstance;
    wc.lpszClassName = class_name.as_ptr();

    // SAFETY: wc is fully initialized and class_name stays valid across RegisterClassExW.
    if unsafe { RegisterClassExW(&wc) } == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.error(
            "register_class_failed",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        return Err("register_class");
    }

    // Convert to a raw pointer before CreateWindowExW and only access it via shared
    // references (&WindowContext) so re-entrant wnd_proc callbacks never alias &mut.
    let ctx_ptr = Box::into_raw(Box::new(WindowContext {
        logger,
        core: RefCell::new(core),
        taskbar_created_msg,
        registrations: Registrations::default(),
        window_destroyed: Cell::new(false),
        quit_posted: Cell::new(false),
        panicked: Cell::new(false),
    }));

    let empty_title = [0u16; 1];
    // Hidden top-level window (null parent, NOT HWND_MESSAGE) so broadcast messages arrive.
    // SAFETY: class_name and empty_title are nul-terminated UTF-16 strings, and ctx_ptr outlives
    // the window until reclaimed by Box::from_raw below.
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
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            ctx_ptr.cast(),
        )
    };
    if hwnd.is_null() {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.error(
            "create_window_failed",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        unregister_class(&class_name, hinstance, logger);
        // SAFETY: CreateWindowExW failed, so no live window holds ctx_ptr; reclaim it once.
        unsafe { drop(Box::from_raw(ctx_ptr)) };
        return Err("create_window");
    }

    // SAFETY: ctx_ptr remains valid until reclaimed below and is only accessed via shared &.
    unsafe { &*ctx_ptr }.registrations.register(hwnd, logger);

    // SAFETY: MSG is a plain C struct where zeroed initialization is valid.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut loop_result = Ok(());
    loop {
        // SAFETY: msg is a valid writable MSG; null hwnd retrieves all thread messages including WM_QUIT.
        let ret = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if ret == 0 {
            break;
        }
        if ret == -1 {
            // SAFETY: GetLastError has no preconditions.
            let err = unsafe { GetLastError() };
            logger.error(
                "get_message_failed",
                &[("error_code", FieldValue::U64(u64::from(err)))],
            );
            loop_result = Err("get_message");
            break;
        }

        // SAFETY: msg was populated by GetMessageW.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // SAFETY: ctx_ptr remains valid until reclaimed below and is only accessed via shared &.
    unsafe { &*ctx_ptr }
        .registrations
        .unregister_all(hwnd, logger);

    // SAFETY: Same as above; read the flag before calling DestroyWindow so no ref spans the call.
    let window_destroyed = unsafe { &*ctx_ptr }.window_destroyed.get();
    let mut destroy_ok = true;
    if !window_destroyed {
        // SAFETY: hwnd is still a valid window handle owned by this thread.
        if unsafe { DestroyWindow(hwnd) } == 0 {
            // SAFETY: GetLastError has no preconditions.
            let err = unsafe { GetLastError() };
            logger.error(
                "destroy_window_failed",
                &[("error_code", FieldValue::U64(u64::from(err)))],
            );
            destroy_ok = false;
        }
    }

    // SAFETY: Same as above; WM_NCDESTROY cleared GWLP_USERDATA when DestroyWindow succeeded.
    let panicked = unsafe { &*ctx_ptr }.panicked.get();
    if destroy_ok {
        // SAFETY: DestroyWindow succeeded (or WM_DESTROY already completed) and GWLP_USERDATA
        // has been cleared, so no callback can reach ctx_ptr again; reclaim the allocation once.
        unsafe { drop(Box::from_raw(ctx_ptr)) };
        unregister_class(&class_name, hinstance, logger);
    }
    // If DestroyWindow failed, the HWND may still be live with GWLP_USERDATA pointing to
    // ctx_ptr, so leak the WindowContext box on purpose rather than risking use-after-free.
    loop_result.map(|()| {
        if panicked {
            1
        } else if msg.wParam == 0 {
            0
        } else {
            u8::try_from(msg.wParam).unwrap_or(1).max(1)
        }
    })
}

fn unregister_class(class_name: &[u16], hinstance: HINSTANCE, logger: &Logger) {
    // SAFETY: class_name is nul-terminated UTF-16 and no windows of this class remain.
    if unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) } == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.warn(
            "unregister_class_failed",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
    }
}

fn register_power_setting(
    hwnd: HWND,
    guid: &GUID,
    name: &'static str,
    optional_presence: bool,
    logger: &Logger,
) -> HPOWERNOTIFY {
    // SAFETY: hwnd is a valid window handle and guid points to a static GUID.
    let handle =
        unsafe { RegisterPowerSettingNotification(hwnd, guid, DEVICE_NOTIFY_WINDOW_HANDLE) };
    if handle == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        if optional_presence {
            logger.warn(
                "user_presence_unavailable",
                &[("error_code", FieldValue::U64(u64::from(err)))],
            );
        } else {
            logger.warn(
                "power_setting_register_failed",
                &[
                    ("setting", FieldValue::Str(name)),
                    ("error_code", FieldValue::U64(u64::from(err))),
                ],
            );
        }
    }
    handle
}

fn unregister_power_notify(
    slot: &Cell<HPOWERNOTIFY>,
    name: &'static str,
    suspend_resume: bool,
    logger: &Logger,
) {
    let current = slot.replace(0);
    if current == 0 {
        return;
    }

    let ok = if suspend_resume {
        // SAFETY: current was returned by RegisterSuspendResumeNotification.
        unsafe { UnregisterSuspendResumeNotification(current) }
    } else {
        // SAFETY: current was returned by RegisterPowerSettingNotification.
        unsafe { UnregisterPowerSettingNotification(current) }
    };

    if ok == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        let event = if suspend_resume {
            "suspend_resume_unregister_failed"
        } else {
            "power_setting_unregister_failed"
        };
        logger.warn(
            event,
            &[
                ("setting", FieldValue::Str(name)),
                ("error_code", FieldValue::U64(u64::from(err))),
            ],
        );
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // catch_unwind intercepts unwinding panics in non-abort builds (debug/test). Release builds
    // use panic = "abort" and rely on the startup panic hook in core::run to log and flush.
    let result = catch_unwind(AssertUnwindSafe(|| {
        handle_message(hwnd, msg, wparam, lparam)
    }));
    match result {
        Ok(lresult) => lresult,
        Err(_payload) => {
            // install_panic_hook already logs and flushes the panic payload and source location
            // before unwinding reaches catch_unwind, so do not emit a duplicate panic record here.
            // SAFETY: hwnd is a valid window handle passed by Windows.
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowContext<'_>;
            if !ptr.is_null() {
                // SAFETY: ptr was installed in WM_NCCREATE and outlives the message loop;
                // only shared references (&WindowContext) are derived from it.
                let ctx = unsafe { &*ptr };
                if let Ok(mut core) = ctx.core.try_borrow_mut() {
                    core.set_stop_reason("panic");
                }
                ctx.panicked.set(true);
                if !ctx.quit_posted.replace(true) {
                    // SAFETY: PostQuitMessage(1) posts WM_QUIT with a non-zero exit code.
                    unsafe { PostQuitMessage(1) };
                }
            } else {
                // SAFETY: PostQuitMessage(1) ensures a non-zero exit even without a context.
                unsafe { PostQuitMessage(1) };
            }
            // SAFETY: Forward to default window procedure after catching the panic.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        if lparam == 0 {
            return 0;
        }
        // SAFETY: During WM_NCCREATE, lparam points to a valid CREATESTRUCTW.
        let cs = unsafe { &*(lparam as *const CREATESTRUCTW) };
        if cs.lpCreateParams.is_null() {
            return 0;
        }
        // SAFETY: SetLastError / SetWindowLongPtrW / GetLastError are valid on hwnd.
        unsafe {
            SetLastError(0);
            let prev = SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            if prev == 0 {
                let err = GetLastError();
                if err != 0 {
                    // SAFETY: lpCreateParams points to the live WindowContext passed to CreateWindowExW.
                    let ctx = &*(cs.lpCreateParams as *const WindowContext<'_>);
                    ctx.logger.error(
                        "set_window_data_failed",
                        &[("error_code", FieldValue::U64(u64::from(err)))],
                    );
                    return 0;
                }
            }
        }
        // SAFETY: DefWindowProcW completes standard non-client creation.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: hwnd is valid and GWLP_USERDATA was set to a WindowContext pointer or zero.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowContext<'_>;
    if ptr.is_null() {
        // SAFETY: No context attached yet (or already cleared in WM_NCDESTROY).
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: ptr is valid until reclaimed by Box::from_raw after DestroyWindow returns,
    // and only shared references (&WindowContext) are ever derived from it.
    let ctx = unsafe { &*ptr };

    if msg == WM_NCDESTROY {
        // SAFETY: Clear GWLP_USERDATA before Box::from_raw reclaims WindowContext so no
        // subsequent message can reach freed memory.
        unsafe {
            SetLastError(0);
            let prev = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if prev == 0 {
                let err = GetLastError();
                if err != 0 {
                    ctx.logger.warn(
                        "clear_window_data_failed",
                        &[("error_code", FieldValue::U64(u64::from(err)))],
                    );
                }
            }
        }
        // SAFETY: Forward WM_NCDESTROY to default processing.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_DESTROY {
        ctx.window_destroyed.set(true);
        ctx.registrations.unregister_all(hwnd, ctx.logger);
        // Drop the RefCell borrow before PostQuitMessage so no borrow spans a Win32 call.
        let action = ctx
            .core
            .borrow_mut()
            .handle_observation(ctx.logger, Observation::Destroy);
        if matches!(action, EventAction::Quit) && !ctx.quit_posted.replace(true) {
            // SAFETY: PostQuitMessage(0) posts WM_QUIT to the current thread queue.
            unsafe { PostQuitMessage(0) };
        }
        return 0;
    }

    let observation = match msg {
        WM_WTSSESSION_CHANGE => Some(map_wts_session_change(wparam as u32, lparam as u32)),
        WM_POWERBROADCAST => decode_power_broadcast(wparam as u32, lparam),
        WM_QUERYENDSESSION => Some(Observation::QueryEndSession {
            flags: map_end_session_flags(lparam as u32),
        }),
        WM_ENDSESSION => Some(Observation::EndSession {
            ending: wparam != 0,
            flags: map_end_session_flags(lparam as u32),
        }),
        WM_CLOSE => Some(Observation::Close),
        _ if ctx.taskbar_created_msg != 0 && msg == ctx.taskbar_created_msg => {
            Some(Observation::TaskbarCreated)
        }
        _ => None,
    };

    let Some(obs) = observation else {
        // SAFETY: Unhandled message forwarded to DefWindowProcW.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };

    // Bind `action` first so the RefMut borrow is dropped before any Win32 call.
    let action = ctx.core.borrow_mut().handle_observation(ctx.logger, obs);
    match action {
        EventAction::Continue => {
            if msg == WM_POWERBROADCAST {
                TRUE as LRESULT
            } else {
                0
            }
        }
        EventAction::AllowEndSession => TRUE as LRESULT,
        EventAction::Quit => {
            // Unregistration is intentionally skipped here (including on WM_ENDSESSION with
            // wParam TRUE) because Windows may terminate the process as soon as WM_ENDSESSION
            // returns; if the message loop drains WM_QUIT normally, run_event_loop unregisters.
            if !ctx.quit_posted.replace(true) {
                // SAFETY: PostQuitMessage(0) exits the thread's GetMessageW loop with code 0.
                unsafe { PostQuitMessage(0) };
            }
            0
        }
    }
}

fn decode_power_broadcast(event: u32, lparam: LPARAM) -> Option<Observation> {
    if event != PBT_POWERSETTINGCHANGE {
        return Some(map_power_broadcast(event));
    }
    if lparam == 0 {
        return None;
    }

    // SAFETY: For PBT_POWERSETTINGCHANGE, Windows passes a valid POWERBROADCAST_SETTING header
    // and Data buffer of DataLength bytes. Read fields via raw pointers so no reference claims
    // size_of::<POWERBROADCAST_SETTING>() when DataLength < 4 or reads past the [u8; 1] field.
    let setting_ptr = lparam as *const POWERBROADCAST_SETTING;
    let data_length = unsafe { std::ptr::addr_of!((*setting_ptr).DataLength).read_unaligned() };
    if data_length < 4 {
        return None;
    }

    let power_setting = unsafe { std::ptr::addr_of!((*setting_ptr).PowerSetting).read_unaligned() };
    let mut raw_bytes = [0u8; 4];
    let data_ptr = unsafe { std::ptr::addr_of!((*setting_ptr).Data) }.cast::<u8>();
    // SAFETY: data_length >= 4 guarantees 4 readable bytes starting at (*setting_ptr).Data.
    unsafe {
        std::ptr::copy_nonoverlapping(data_ptr, raw_bytes.as_mut_ptr(), 4);
    }
    let value = u32::from_ne_bytes(raw_bytes);

    if guid_eq(&power_setting, &GUID_CONSOLE_DISPLAY_STATE) {
        Some(map_console_display_state(value))
    } else if guid_eq(&power_setting, &GUID_ACDC_POWER_SOURCE) {
        Some(map_power_source(value))
    } else if guid_eq(&power_setting, &GUID_SESSION_USER_PRESENCE) {
        Some(map_user_presence(value))
    } else {
        None
    }
}

const fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && bytes_eq_8(a.data4, b.data4)
}

const fn bytes_eq_8(a: [u8; 8], b: [u8; 8]) -> bool {
    a[0] == b[0]
        && a[1] == b[1]
        && a[2] == b[2]
        && a[3] == b[3]
        && a[4] == b[4]
        && a[5] == b[5]
        && a[6] == b[6]
        && a[7] == b[7]
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
