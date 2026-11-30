//! Core lifecycle state machine and Windows startup/shutdown orchestration.

use crate::events::{DisplayState, Observation, PowerSource, UserPresence};
use crate::log::{FieldValue, Logger};

/// Action requested from the platform event loop after handling an observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventAction {
    Continue,
    AllowEndSession,
    Quit,
}

/// Platform-independent state tracking the last known value of each lifecycle input.
#[derive(Debug, Default)]
pub struct CoreState {
    locked: Option<bool>,
    console_connected: Option<bool>,
    remote_connected: Option<bool>,
    logged_on: Option<bool>,
    display_state: Option<DisplayState>,
    power_source: Option<PowerSource>,
    user_presence: Option<UserPresence>,
    suspended: Option<bool>,
    taskbar_created_count: u64,
    observation_count: u64,
    stop_reason: Option<&'static str>,
    stop_logged: bool,
}

impl CoreState {
    /// Creates a new state seeded with startup session properties.
    pub fn new(initial_locked: Option<bool>, remote_session: bool) -> Self {
        Self {
            locked: initial_locked,
            console_connected: Some(!remote_session),
            remote_connected: Some(remote_session),
            ..Self::default()
        }
    }

    /// Records `obs`, logs it with typed fields, and returns the required window-loop action.
    pub fn handle_observation(&mut self, logger: &Logger, obs: Observation) -> EventAction {
        self.observation_count = self.observation_count.saturating_add(1);

        match obs {
            Observation::SessionLock { session_id } => {
                let changed = self.locked != Some(true);
                self.locked = Some(true);
                log_session_observation(logger, "session_lock", session_id, changed);
                EventAction::Continue
            }
            Observation::SessionUnlock { session_id } => {
                let changed = self.locked != Some(false);
                self.locked = Some(false);
                log_session_observation(logger, "session_unlock", session_id, changed);
                EventAction::Continue
            }
            Observation::ConsoleConnect { session_id } => {
                let changed = self.console_connected != Some(true);
                self.console_connected = Some(true);
                log_session_observation(logger, "console_connect", session_id, changed);
                EventAction::Continue
            }
            Observation::ConsoleDisconnect { session_id } => {
                let changed = self.console_connected != Some(false);
                self.console_connected = Some(false);
                log_session_observation(logger, "console_disconnect", session_id, changed);
                EventAction::Continue
            }
            Observation::RemoteConnect { session_id } => {
                let changed = self.remote_connected != Some(true);
                self.remote_connected = Some(true);
                log_session_observation(logger, "remote_connect", session_id, changed);
                EventAction::Continue
            }
            Observation::RemoteDisconnect { session_id } => {
                let changed = self.remote_connected != Some(false);
                self.remote_connected = Some(false);
                log_session_observation(logger, "remote_disconnect", session_id, changed);
                EventAction::Continue
            }
            Observation::SessionLogon { session_id } => {
                let changed = self.logged_on != Some(true);
                self.logged_on = Some(true);
                log_session_observation(logger, "session_logon", session_id, changed);
                EventAction::Continue
            }
            Observation::SessionLogoff { session_id } => {
                let changed = self.logged_on != Some(false);
                self.logged_on = Some(false);
                self.locked = None;
                log_session_observation(logger, "session_logoff", session_id, changed);
                EventAction::Continue
            }
            Observation::DisplayState(state) => {
                let changed = self.display_state != Some(state);
                self.display_state = Some(state);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("console_display_state")),
                        ("state", FieldValue::Str(state.as_str())),
                        ("changed", FieldValue::Bool(changed)),
                    ],
                );
                EventAction::Continue
            }
            Observation::PowerSource(source) => {
                let changed = self.power_source != Some(source);
                self.power_source = Some(source);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("power_source")),
                        ("source", FieldValue::Str(source.as_str())),
                        ("changed", FieldValue::Bool(changed)),
                    ],
                );
                EventAction::Continue
            }
            Observation::UserPresence(presence) => {
                let changed = self.user_presence != Some(presence);
                self.user_presence = Some(presence);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("user_presence")),
                        ("presence", FieldValue::Str(presence.as_str())),
                        ("changed", FieldValue::Bool(changed)),
                    ],
                );
                EventAction::Continue
            }
            Observation::Suspend => {
                let changed = self.suspended != Some(true);
                self.suspended = Some(true);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("suspend")),
                        ("changed", FieldValue::Bool(changed)),
                    ],
                );
                EventAction::Continue
            }
            Observation::ResumeSystem => {
                let changed = self.suspended != Some(false);
                self.suspended = Some(false);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("resume_system")),
                        ("changed", FieldValue::Bool(changed)),
                    ],
                );
                EventAction::Continue
            }
            Observation::ResumeAutomatic => {
                let changed = self.suspended != Some(false);
                self.suspended = Some(false);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("resume_automatic")),
                        ("changed", FieldValue::Bool(changed)),
                    ],
                );
                EventAction::Continue
            }
            Observation::PowerStatusChange => {
                logger.info(
                    "observation",
                    &[("kind", FieldValue::Str("power_status_change"))],
                );
                EventAction::Continue
            }
            Observation::TaskbarCreated => {
                self.taskbar_created_count = self.taskbar_created_count.saturating_add(1);
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("taskbar_created")),
                        ("count", FieldValue::U64(self.taskbar_created_count)),
                    ],
                );
                EventAction::Continue
            }
            Observation::QueryEndSession { flags } => {
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("query_end_session")),
                        ("flags", FieldValue::U64(u64::from(flags.raw))),
                        ("close_app", FieldValue::Bool(flags.close_app)),
                        ("critical", FieldValue::Bool(flags.critical)),
                        ("logoff", FieldValue::Bool(flags.logoff)),
                    ],
                );
                EventAction::AllowEndSession
            }
            Observation::EndSession { ending, flags } => {
                logger.info(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("end_session")),
                        ("ending", FieldValue::Bool(ending)),
                        ("flags", FieldValue::U64(u64::from(flags.raw))),
                        ("close_app", FieldValue::Bool(flags.close_app)),
                        ("critical", FieldValue::Bool(flags.critical)),
                        ("logoff", FieldValue::Bool(flags.logoff)),
                    ],
                );
                if ending {
                    self.set_stop_reason("end_session");
                    logger.info(
                        "end_session",
                        &[
                            ("flags", FieldValue::U64(u64::from(flags.raw))),
                            ("logoff", FieldValue::Bool(flags.logoff)),
                        ],
                    );
                    // Windows may terminate the process as soon as WM_ENDSESSION returns,
                    // so emit and flush the terminal stop event before returning Quit.
                    self.log_stop(logger);
                    EventAction::Quit
                } else {
                    EventAction::Continue
                }
            }
            Observation::Close => {
                logger.info("observation", &[("kind", FieldValue::Str("close"))]);
                self.set_stop_reason("wm_close");
                EventAction::Quit
            }
            Observation::Destroy => {
                logger.info("observation", &[("kind", FieldValue::Str("destroy"))]);
                self.set_stop_reason("wm_destroy");
                EventAction::Quit
            }
            Observation::Unknown { source, raw } => {
                logger.warn(
                    "observation",
                    &[
                        ("kind", FieldValue::Str("unknown")),
                        ("source", FieldValue::Str(source.as_str())),
                        ("raw", FieldValue::U64(u64::from(raw))),
                    ],
                );
                EventAction::Continue
            }
        }
    }

    /// Sets the exit reason if one has not already been recorded.
    pub fn set_stop_reason(&mut self, reason: &'static str) {
        if self.stop_reason.is_none() {
            self.stop_reason = Some(reason);
        }
    }

    /// Returns the recorded exit reason, defaulting to `"wm_quit"`.
    pub fn stop_reason(&self) -> &'static str {
        self.stop_reason.unwrap_or("wm_quit")
    }

    /// Returns the total number of observations processed in this run.
    pub const fn observation_count(&self) -> u64 {
        self.observation_count
    }

    /// Logs the terminal `stop` event once for this run and flushes the log.
    pub fn log_stop(&mut self, logger: &Logger) {
        if self.stop_logged {
            return;
        }
        self.stop_logged = true;
        logger.info(
            "stop",
            &[
                ("reason", FieldValue::Str(self.stop_reason())),
                ("observations", FieldValue::U64(self.observation_count())),
            ],
        );
        logger.flush();
    }
}

/// Extracts a human-readable diagnostic string from a panic payload.
pub(crate) fn panic_payload_str(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "unknown"
    }
}

fn log_session_observation(logger: &Logger, kind: &str, session_id: u32, changed: bool) {
    logger.info(
        "observation",
        &[
            ("kind", FieldValue::Str(kind)),
            ("session_id", FieldValue::U64(u64::from(session_id))),
            ("changed", FieldValue::Bool(changed)),
        ],
    );
}

#[cfg(windows)]
pub fn run(log_dir_override: Option<std::path::PathBuf>) -> std::process::ExitCode {
    use crate::paths;
    use crate::platform;
    use crate::singleton::{self, AcquireResult};
    use std::process::ExitCode;
    use std::sync::Arc;

    // Acquire the singleton mutex before opening the rotating logger so a second
    // instance can never rotate or truncate the running instance's log files.
    let guard = match singleton::acquire() {
        Ok(AcquireResult::AlreadyRunning) => {
            if let Ok(log_location) = paths::resolve_log_dir(log_dir_override)
                && let Ok(logger) = Logger::open_without_rotation(log_location.path())
            {
                logger.info("already_running", &[]);
                logger.flush();
            }
            return ExitCode::SUCCESS;
        }
        Ok(AcquireResult::Acquired(guard)) => guard,
        Err(err_code) => {
            if let Ok(log_location) = paths::resolve_log_dir(log_dir_override)
                && let Ok(logger) = Logger::open_without_rotation(log_location.path())
            {
                logger.error(
                    "singleton_failed",
                    &[("error_code", FieldValue::U64(u64::from(err_code)))],
                );
                logger.flush();
            } else {
                eprintln!("powertamer: singleton_failed: {err_code}");
            }
            return ExitCode::from(1);
        }
    };

    let log_location = match paths::resolve_log_dir(log_dir_override) {
        Ok(loc) => loc,
        Err(err) => {
            eprintln!("powertamer: log_dir_error: {err}");
            return ExitCode::from(1);
        }
    };

    let logger = match Logger::open(log_location.path()) {
        Ok(logger) => Arc::new(logger),
        Err(err) => {
            eprintln!("powertamer: log_open_error: {err}");
            return ExitCode::from(1);
        }
    };

    install_panic_hook(Arc::clone(&logger));

    let session_id = query_session_id(&logger);
    let remote_session = is_remote_session();
    let initial_locked = query_initial_lock_state(&logger);
    let lock_state_str = match initial_locked {
        Some(true) => "locked",
        Some(false) => "unlocked",
        None => "unknown",
    };

    let mut start_fields = vec![
        ("version", FieldValue::Str(env!("CARGO_PKG_VERSION"))),
        ("remote_session", FieldValue::Bool(remote_session)),
        ("lock_state", FieldValue::Str(lock_state_str)),
        ("log_dir", FieldValue::Str(log_location.redacted_label())),
    ];
    if let Some(sid) = session_id {
        start_fields.push(("session_id", FieldValue::U64(u64::from(sid))));
    }
    logger.info("start", &start_fields);

    let mut state = CoreState::new(initial_locked, remote_session);
    let exit_code = match platform::window::run_event_loop(&logger, &mut state) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            logger.error("event_loop_failed", &[("stage", FieldValue::Str(err))]);
            state.set_stop_reason("event_loop_error");
            ExitCode::from(1)
        }
    };

    state.log_stop(&logger);
    guard.release(&logger);
    // Drop the hook's Arc<Logger> clone cleanly before exiting.
    let _ = std::panic::take_hook();

    exit_code
}

#[cfg(windows)]
fn install_panic_hook(logger: std::sync::Arc<Logger>) {
    // Release builds compile with panic = "abort", where catch_unwind in wnd_proc
    // cannot intercept panics. This hook records and flushes the panic before abort.
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = panic_payload_str(info.payload());
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
        let location_str = location.as_deref().unwrap_or("unknown");
        logger.error(
            "panic",
            &[
                ("message", FieldValue::Str(message)),
                ("location", FieldValue::Str(location_str)),
            ],
        );
        logger.flush();
        prev_hook(info);
    }));
}

#[cfg(windows)]
fn query_session_id(logger: &Logger) -> Option<u32> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

    let mut session_id: u32 = 0;
    // SAFETY: session_id is a valid writable u32 out-pointer.
    let ok = unsafe { ProcessIdToSessionId(std::process::id(), &mut session_id) };
    if ok == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.warn(
            "session_id_unavailable",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        return None;
    }
    Some(session_id)
}

#[cfg(windows)]
fn is_remote_session() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};

    // SAFETY: GetSystemMetrics(SM_REMOTESESSION) has no pointer arguments or side effects.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

#[cfg(windows)]
fn query_initial_lock_state(logger: &Logger) -> Option<bool> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
        WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
        WTSSessionInfoEx,
    };
    use windows_sys::core::PWSTR;

    struct WtsBuf(*mut core::ffi::c_void);
    impl Drop for WtsBuf {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 was allocated by WTSQuerySessionInformationW.
                unsafe { WTSFreeMemory(self.0) };
            }
        }
    }

    let mut buffer: PWSTR = std::ptr::null_mut();
    let mut bytes_returned: u32 = 0;
    // SAFETY: WTS_CURRENT_SERVER_HANDLE and WTS_CURRENT_SESSION are valid sentinel values,
    // and buffer/bytes_returned are valid out-pointers.
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes_returned,
        )
    };
    if ok == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.warn(
            "lock_state_unknown",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        return None;
    }

    let _guard = WtsBuf(buffer.cast());

    if buffer.is_null() || (bytes_returned as usize) < std::mem::size_of::<WTSINFOEXW>() {
        logger.warn(
            "lock_state_unknown",
            &[("reason", FieldValue::Str("short_buffer"))],
        );
        return None;
    }

    // SAFETY: buffer is non-null and holds at least size_of::<WTSINFOEXW>() bytes.
    let info = unsafe { std::ptr::read_unaligned(buffer.cast::<WTSINFOEXW>()) };
    if info.Level != 1 {
        logger.warn(
            "lock_state_unknown",
            &[("level", FieldValue::U64(u64::from(info.Level)))],
        );
        return None;
    }

    // SAFETY: info.Level == 1 selects WTSInfoExLevel1 in the WTSINFOEX_LEVEL union.
    let flags = unsafe { info.Data.WTSInfoExLevel1.SessionFlags };
    if i64::from(flags) == i64::from(WTS_SESSIONSTATE_LOCK) {
        Some(true)
    } else if i64::from(flags) == i64::from(WTS_SESSIONSTATE_UNLOCK) {
        Some(false)
    } else {
        logger.warn(
            "lock_state_unknown",
            &[("session_flags", FieldValue::I64(i64::from(flags)))],
        );
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::map_end_session_flags;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_test_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "powertamer-core-test-{name}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn tracks_last_known_values_and_shutdown_actions() {
        let dir = temp_test_dir("state");
        let logger = Logger::open(&dir).expect("open logger");
        let mut state = CoreState::new(Some(false), false);

        assert_eq!(
            state.handle_observation(&logger, Observation::SessionLock { session_id: 1 }),
            EventAction::Continue
        );
        assert_eq!(state.locked, Some(true));

        assert_eq!(
            state.handle_observation(&logger, Observation::DisplayState(DisplayState::Off)),
            EventAction::Continue
        );
        assert_eq!(state.display_state, Some(DisplayState::Off));

        assert_eq!(
            state.handle_observation(&logger, Observation::PowerSource(PowerSource::Dc)),
            EventAction::Continue
        );
        assert_eq!(state.power_source, Some(PowerSource::Dc));

        assert_eq!(
            state.handle_observation(&logger, Observation::UserPresence(UserPresence::Absent)),
            EventAction::Continue
        );
        assert_eq!(state.user_presence, Some(UserPresence::Absent));

        assert_eq!(
            state.handle_observation(&logger, Observation::TaskbarCreated),
            EventAction::Continue
        );
        assert_eq!(state.taskbar_created_count, 1);

        let flags = map_end_session_flags(0x8000_0000);
        assert_eq!(
            state.handle_observation(&logger, Observation::QueryEndSession { flags }),
            EventAction::AllowEndSession
        );
        assert_eq!(
            state.handle_observation(
                &logger,
                Observation::EndSession {
                    ending: false,
                    flags,
                }
            ),
            EventAction::Continue
        );
        assert_eq!(state.stop_reason(), "wm_quit");

        assert_eq!(
            state.handle_observation(
                &logger,
                Observation::EndSession {
                    ending: true,
                    flags,
                }
            ),
            EventAction::Quit
        );
        assert_eq!(state.stop_reason(), "end_session");

        // Subsequent log_stop is a no-op since EndSession(true) already logged stop.
        state.log_stop(&logger);

        assert_eq!(
            state.handle_observation(&logger, Observation::Close),
            EventAction::Quit
        );
        // Existing stop_reason ("end_session") is preserved.
        assert_eq!(state.stop_reason(), "end_session");
        assert_eq!(state.observation_count(), 9);

        drop(logger);
        let contents = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(contents.contains(r#""event":"observation""#));
        assert!(contents.contains(r#""event":"end_session""#));
        assert!(contents.contains(r#""event":"stop""#));
        assert!(contents.contains(r#""reason":"end_session""#));
        assert_eq!(contents.matches(r#""event":"stop""#).count(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_panic_payload_strings() {
        let str_payload: Box<dyn std::any::Any + Send> = Box::new("boom");
        assert_eq!(panic_payload_str(str_payload.as_ref()), "boom");

        let string_payload: Box<dyn std::any::Any + Send> = Box::new(String::from("owned boom"));
        assert_eq!(panic_payload_str(string_payload.as_ref()), "owned boom");

        let other_payload: Box<dyn std::any::Any + Send> = Box::new(42u32);
        assert_eq!(panic_payload_str(other_payload.as_ref()), "unknown");
    }

    #[test]
    fn close_sets_wm_close_stop_reason() {
        let dir = temp_test_dir("close");
        let logger = Logger::open(&dir).expect("open logger");
        let mut state = CoreState::new(None, false);

        assert_eq!(
            state.handle_observation(&logger, Observation::Close),
            EventAction::Quit
        );
        assert_eq!(state.stop_reason(), "wm_close");

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }
}
