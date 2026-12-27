//! Core lifecycle state machine and Windows startup/shutdown orchestration.

use crate::events::{DisplayState, Observation, PowerSource, UserPresence};
use crate::log::{FieldValue, Logger};
#[cfg(windows)]
use crate::{
    keep_awake::PowerFailure,
    pipe::real::{Config, TraySave},
};
#[cfg(windows)]
use std::sync::Arc;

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
    #[cfg(windows)]
    pub(crate) quit: Arc<crate::quit::Coordinator>,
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
    end_session_ending: bool,
    #[cfg(windows)]
    keep_awake: Option<crate::platform::keep_awake::Runtime>,
    #[cfg(windows)]
    keep_awake_config: Option<Arc<Config>>,
    #[cfg(windows)]
    keep_awake_enabled: bool,
    #[cfg(windows)]
    keep_awake_toggle_failed: bool,
    #[cfg(windows)]
    keep_awake_write_generation: u64,
    #[cfg(windows)]
    section_observations: Option<tokio::sync::watch::Sender<crate::pipe::real::Observations>>,
    #[cfg(windows)]
    section_tray_saved: Option<tokio::sync::mpsc::UnboundedSender<TraySave>>,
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
        if matches!(obs, Observation::Destroy) && self.stop_logged {
            return EventAction::Quit;
        }

        self.observation_count = self.observation_count.saturating_add(1);

        #[cfg(windows)]
        if let Some(keep_awake) = &mut self.keep_awake {
            match obs {
                Observation::Destroy => keep_awake.stop(false),
                _ => keep_awake.on_observation(obs),
            }
        }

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
            Observation::DisplayChange => {
                logger.info(
                    "observation",
                    &[("kind", FieldValue::Str("display_change"))],
                );
                EventAction::Continue
            }
            Observation::LockDeadline => {
                logger.info("observation", &[("kind", FieldValue::Str("lock_deadline"))]);
                EventAction::Continue
            }
            Observation::RestoreFollowupTimeout => EventAction::Continue,
            Observation::StartupReconcileTimeout => {
                logger.info(
                    "observation",
                    &[("kind", FieldValue::Str("startup_reconcile_timeout"))],
                );
                EventAction::Continue
            }
            Observation::LeaseStabilizeTimeout => {
                logger.info(
                    "observation",
                    &[("kind", FieldValue::Str("lease_stabilize_timeout"))],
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
                if ending {
                    // Windows may terminate the process as soon as WM_ENDSESSION(TRUE) returns;
                    // perform zero synchronous diagnostic log writes or flushes on this critical path.
                    self.set_stop_reason("end_session");
                    self.end_session_ending = true;
                    self.stop_logged = true;
                    EventAction::Quit
                } else {
                    logger.info(
                        "observation",
                        &[
                            ("kind", FieldValue::Str("end_session")),
                            ("ending", FieldValue::Bool(false)),
                            ("flags", FieldValue::U64(u64::from(flags.raw))),
                            ("close_app", FieldValue::Bool(flags.close_app)),
                            ("critical", FieldValue::Bool(flags.critical)),
                            ("logoff", FieldValue::Bool(flags.logoff)),
                        ],
                    );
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

    /// Returns whether `WM_ENDSESSION(TRUE)` has initiated critical OS session shutdown.
    pub const fn is_end_session_ending(&self) -> bool {
        self.end_session_ending
    }

    /// Reports whether Windows accepted the current keep-awake request.
    #[cfg(windows)]
    pub fn keep_awake_active(&self) -> bool {
        self.keep_awake
            .as_ref()
            .is_some_and(crate::platform::keep_awake::Runtime::active)
    }

    #[cfg(windows)]
    pub fn tray_state(&self, monitors: crate::tray::MonitorStatus) -> crate::tray::TrayState {
        let mut state = crate::tray::TrayState::from_core(
            monitors,
            self.keep_awake_active(),
            self.keep_awake_enabled,
            self.keep_awake_config.is_some(),
        );
        state.keep_awake_toggle_failed = self.keep_awake_toggle_failed;
        state.keep_awake_apply_failed = self.keep_awake_observation().failure.is_some();
        state
    }

    #[cfg(windows)]
    pub fn keep_awake_config(&self) -> Option<Arc<Config>> {
        self.keep_awake_config.clone()
    }

    #[cfg(windows)]
    pub(crate) fn apply_keep_awake(&mut self, enabled: bool) -> Result<(), PowerFailure> {
        self.keep_awake_enabled = enabled;
        let result = self.keep_awake.as_mut().map_or_else(
            || Err(Self::keep_awake_unavailable()),
            |runtime| runtime.set_live_enabled(enabled),
        );
        self.keep_awake_toggle_failed = false;
        self.keep_awake_write_generation += 1;
        self.publish_section_observations(None);
        result
    }

    /// Re-arms keep-awake after a refused clean quit without bumping
    /// `keep_awake_write_generation` or clearing `keep_awake_toggle_failed`, so
    /// `RealStore::observe` continues accepting live observations.
    #[cfg(windows)]
    pub(crate) fn rearm_keep_awake_after_quit_refusal(&mut self) {
        if let Some(runtime) = self.keep_awake.as_mut() {
            let _ = runtime.set_live_enabled(self.keep_awake_enabled);
        }
        self.publish_section_observations(None);
    }

    #[cfg(windows)]
    pub fn complete_keep_awake_toggle(
        &mut self,
        result: std::io::Result<bool>,
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
        logger: &Logger,
    ) {
        self.keep_awake_toggle_failed = result.is_err();
        match result {
            Ok(enabled) => {
                let _ = self.apply_keep_awake(enabled);
                if let Some(changed) = &self.section_tray_saved
                    && let Some(permit) = permit
                {
                    let _ = changed.send(TraySave { enabled, permit });
                }
            }
            Err(error) => {
                let reason = match error.kind() {
                    std::io::ErrorKind::WouldBlock => "config_locked",
                    std::io::ErrorKind::InvalidData => "config_corrupt",
                    std::io::ErrorKind::BrokenPipe => "coordinator_unavailable",
                    _ => "config_io_failed",
                };
                logger.try_warn(
                    "tray_keep_awake_failed",
                    &[
                        ("reason", FieldValue::Str(reason)),
                        (
                            "error_code",
                            FieldValue::I64(i64::from(error.raw_os_error().unwrap_or(0))),
                        ),
                    ],
                );
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn refresh_keep_awake_language(&mut self, locale: &'static str) {
        if let Some(runtime) = &mut self.keep_awake {
            runtime.refresh_language(locale);
        }
        self.publish_section_observations(None);
    }

    #[cfg(windows)]
    fn keep_awake_unavailable() -> PowerFailure {
        PowerFailure {
            code: "keep_awake_apply_unavailable",
            error_code: 0,
        }
    }

    #[cfg(windows)]
    pub(crate) fn keep_awake_observation(&self) -> crate::pipe::real::KeepAwakeObservation {
        let mut observation = crate::pipe::real::KeepAwakeObservation {
            write_generation: self.keep_awake_write_generation,
            session_enabled: Some(self.keep_awake_enabled),
            ..Default::default()
        };
        if let Some(runtime) = &self.keep_awake {
            observation.active = Some(runtime.active());
            observation.failure = runtime.apply_failure();
            observation.reason_failure = runtime.reason_failure();
        } else if self.keep_awake_write_generation != 0 {
            observation.failure = Some(Self::keep_awake_unavailable());
        }
        observation
    }

    #[cfg(windows)]
    fn publish_section_observations(&self, observation: Option<Observation>) {
        if let Some(sender) = &self.section_observations {
            sender.send_if_modified(|last| {
                let mut next = last.clone();
                if let Some(observation) = observation {
                    next.record(observation);
                }
                next.keep_awake = self.keep_awake_observation();
                if *last == next {
                    return false;
                }
                *last = next;
                true
            });
        }
    }

    /// Returns the last observed lock state, if known.
    #[cfg(windows)]
    pub const fn locked(&self) -> Option<bool> {
        self.locked
    }

    /// Returns the last observed power source, if known.
    #[cfg(windows)]
    pub const fn power_source(&self) -> Option<PowerSource> {
        self.power_source
    }

    /// Returns whether the session is currently remote or console-disconnected.
    #[cfg(windows)]
    pub const fn is_remote_or_disconnected(&self) -> bool {
        matches!(self.remote_connected, Some(true)) || matches!(self.console_connected, Some(false))
    }

    #[cfg(windows)]
    pub(crate) fn stop_keep_awake_for_quit(
        &mut self,
        keep_awake_handoff: &mut dyn KeepAwakeQuitHook,
    ) {
        let active = self.keep_awake_enabled && self.keep_awake_active();
        keep_awake_handoff.on_stop(active);
        if let Some(keep_awake) = &mut self.keep_awake {
            keep_awake.stop(false);
        }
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

/// Optional handoff seam for the in-process updater's bounded temporary
/// keep-awake continuity during swap (ADR 0009 §3 step 3).
#[cfg(windows)]
pub(crate) trait KeepAwakeQuitHook {
    fn on_stop(&mut self, _currently_active: bool) {}
    fn on_refused(&mut self) {}
}

#[cfg(windows)]
pub(crate) struct NoKeepAwakeHandoff;

#[cfg(windows)]
impl KeepAwakeQuitHook for NoKeepAwakeHandoff {}

/// Runs only on the window thread after admission. No pipe server lock is
/// held across monitor recovery or the potentially slow UI shutdown.
#[cfg(windows)]
pub(crate) fn run_quit(
    core: &mut CoreState,
    observer: &mut dyn crate::platform::window::WindowObserver,
    logger: &Logger,
    keep_awake_handoff: &mut dyn KeepAwakeQuitHook,
    close_ui: impl FnOnce() -> bool,
) -> EventAction {
    core.stop_keep_awake_for_quit(keep_awake_handoff);
    let ui_exited = close_ui();
    let outcome = observer.on_explicit_quit(logger).with_ui(ui_exited);
    let decision = core.quit.decide(outcome);
    if decision.exit {
        commit_quit_exit(core, observer, logger, decision)
    } else {
        observer.on_quit_refused();
        core.rearm_keep_awake_after_quit_refusal();
        keep_awake_handoff.on_refused();
        let _ = core
            .quit
            .finish_and_flush(decision, std::time::Duration::ZERO);
        EventAction::Continue
    }
}

/// Commits an exit decision: a user quit restores the lighting (ADR 0032 §6), the monitor cleanup
/// is committed, and the joined requests are answered. Shared by the ordinary quit and the
/// updater's handoff (ADR 0038 §3).
#[cfg(windows)]
pub(crate) fn commit_quit_exit(
    core: &mut CoreState,
    observer: &mut dyn crate::platform::window::WindowObserver,
    logger: &Logger,
    decision: crate::quit::Decision,
) -> EventAction {
    if decision.restore_lighting {
        observer.on_user_quit();
    }
    observer.on_quit_commit();
    let action = core.handle_observation(logger, Observation::Close);
    let _ = core
        .quit
        .finish_and_flush(decision, crate::quit::QUIT_FLUSH_WAIT);
    action
}

/// Dispatches a window observation through the exact `WndProc` sequence:
/// bounded shutdown/quit hook (if applicable), `CoreState` update, and observer follow-up.
#[cfg(windows)]
pub(crate) fn dispatch_observation(
    core: &mut CoreState,
    observer: &mut dyn crate::platform::window::WindowObserver,
    logger: &Logger,
    obs: Observation,
) -> (EventAction, Vec<crate::platform::window::WindowCommand>) {
    if matches!(obs, Observation::EndSession { ending: true, .. }) {
        if let Some(keep_awake) = &mut core.keep_awake {
            keep_awake.stop(true);
        }
        // Run the bounded <= 1500 ms loop-independent cleanup BEFORE returning Quit.
        observer.on_end_session_true(logger);
    } else if matches!(obs, Observation::Close) {
        // The tray records user intent before calling run_quit; an unmarked WM_CLOSE
        // follows the maintenance rule even when posted by the installer.
        match core
            .quit
            .admit_local(crate::quit::QuitRequest::unclassified_wm_close())
        {
            crate::quit::LocalAdmission::RunNow => {}
            crate::quit::LocalAdmission::AlreadyRunning => {
                return (EventAction::Continue, Vec::new());
            }
            crate::quit::LocalAdmission::AlreadyFinishing => {
                return (EventAction::Quit, Vec::new());
            }
        }
        let mut handoff = NoKeepAwakeHandoff;
        // Until UI shutdown is connected in milestone 3B, never claim that the UI exited.
        return (
            run_quit(core, observer, logger, &mut handoff, || false),
            Vec::new(),
        );
    }

    let action = core.handle_observation(logger, obs);
    if action == EventAction::Continue {
        core.publish_section_observations(Some(obs));
    }
    let cmds = if matches!(action, EventAction::Continue) {
        observer.on_observation(logger, core, obs)
    } else {
        Vec::new()
    };
    (action, cmds)
}

/// Maximum byte length logged for a panic payload message.
pub(crate) const MAX_PANIC_MESSAGE_BYTES: usize = 256;

/// Extracts a bounded diagnostic string from a panic payload.
fn panic_payload_str(payload: &(dyn std::any::Any + Send)) -> &str {
    let raw = if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "unknown"
    };
    truncate_utf8(raw, MAX_PANIC_MESSAGE_BYTES)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Formats a panic source location as `<file_name>:<line>` without exposing full paths.
#[cfg(any(windows, test))]
pub(crate) fn format_panic_location(file: &str, line: u32) -> String {
    let file_name = file
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");
    format!("{file_name}:{line}")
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
type LockTimeoutReader =
    Box<dyn Fn(Option<PowerSource>, &Logger) -> crate::monitors::policy::EffectiveLockTimeout>;

#[cfg(windows)]
enum CoordinatorJob {
    StartupReconcile {
        locked: Option<bool>,
        display_state: DisplayState,
        notifier: crate::platform::window::WindowNotifier,
    },
    ResumeReconcile {
        is_system_resume: bool,
        display_state: Option<DisplayState>,
    },
    DisplayChangeReconcile {
        locked: Option<bool>,
        display_state: DisplayState,
    },
    RefreshAuth {
        remote_or_disconnected: bool,
    },
    RecheckLostConsole {
        remote_or_disconnected: bool,
    },
    RequestOff {
        trigger: crate::monitors::policy::OffTrigger,
    },
    RequestRestore {
        at_lock_screen: bool,
    },
    TrayToggleKeepAwake {
        config: Arc<Config>,
        enabled: bool,
        permit: tokio::sync::OwnedSemaphorePermit,
        completion: std::sync::mpsc::Sender<crate::platform::window::TrayKeepAwakeResult>,
    },
    CancelRestoreFollowups,
    RunRestoreFollowups,
    Shutdown,
}

#[cfg(windows)]
const COORDINATOR_SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(windows)]
struct MonitorRuntime {
    pool: std::sync::Arc<crate::workers::MonitorWorkerPool>,
    tx: std::sync::mpsc::Sender<CoordinatorJob>,
    handle: Option<std::thread::JoinHandle<()>>,
    finished: std::sync::mpsc::Receiver<()>,
    shutdown_result: Option<bool>,
    notifier: Option<crate::platform::window::WindowNotifier>,
    logger: std::sync::Arc<Logger>,
    clock: std::sync::Arc<dyn crate::clock::Clock>,
    initial_locked: Option<bool>,
    startup_reconciled: bool,
    cached_display_state: Option<DisplayState>,
    lock_timer_armed: bool,
    restore_timer_armed: bool,
    lock_started_at_ms: Option<u64>,
    lock_timeout_reader: LockTimeoutReader,
    /// Optional OpenRGB lighting rules (ADR 0032). Never blocks monitor handling.
    lighting: Option<crate::lighting::runtime::LightingHandle>,
    /// Suppresses monitor/hardware mutations while `--update-verify` awaits commit.
    mutations_allowed: Arc<std::sync::atomic::AtomicBool>,
    /// Fences new monitor jobs while an install drains (ADR 0038 §3). Kept apart from
    /// `mutations_allowed`, whose value also decides the journal's clean close at exit.
    update_draining: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(windows)]
impl MonitorRuntime {
    fn new(
        pool: std::sync::Arc<crate::workers::MonitorWorkerPool>,
        own_session_id: Option<u32>,
        initial_locked: Option<bool>,
        clock: std::sync::Arc<dyn crate::clock::Clock>,
        logger: std::sync::Arc<Logger>,
    ) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<CoordinatorJob>();
        let (finished_tx, finished) = std::sync::mpsc::channel::<()>();
        let worker_pool = std::sync::Arc::clone(&pool);
        let coord_logger = std::sync::Arc::clone(&logger);
        let handle = std::thread::Builder::new()
            .name("powertamer-coord".to_string())
            .spawn(move || {
                struct FinishedGuard(std::sync::mpsc::Sender<()>);
                impl Drop for FinishedGuard {
                    fn drop(&mut self) {
                        let _ = self.0.send(());
                    }
                }
                let _finished = FinishedGuard(finished_tx);
                coordinator_loop(worker_pool, own_session_id, &coord_logger, rx);
            })
            .ok();
        Self {
            pool,
            tx,
            handle,
            finished,
            shutdown_result: None,
            notifier: None,
            logger,
            clock,
            initial_locked,
            startup_reconciled: false,
            cached_display_state: None,
            lock_timer_armed: false,
            restore_timer_armed: false,
            lock_started_at_ms: None,
            lock_timeout_reader: Box::new(crate::platform::power_plan::read_lock_display_timeout),
            lighting: None,
            mutations_allowed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            update_draining: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    #[cfg(test)]
    fn with_test_channel(
        pool: std::sync::Arc<crate::workers::MonitorWorkerPool>,
        tx: std::sync::mpsc::Sender<CoordinatorJob>,
        clock: std::sync::Arc<dyn crate::clock::Clock>,
        initial_locked: Option<bool>,
        logger: std::sync::Arc<Logger>,
        lock_timeout_reader: LockTimeoutReader,
    ) -> Self {
        let (_finished_tx, finished) = std::sync::mpsc::channel::<()>();
        Self {
            pool,
            tx,
            handle: None,
            finished,
            shutdown_result: None,
            notifier: None,
            logger,
            clock,
            initial_locked,
            startup_reconciled: true,
            cached_display_state: Some(DisplayState::On),
            lock_timer_armed: false,
            restore_timer_armed: false,
            lock_started_at_ms: None,
            lock_timeout_reader,
            lighting: None,
            mutations_allowed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            update_draining: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Stops the coordinator thread with bounded waiting.
    ///
    /// Returns `true` when the coordinator exited and was joined cleanly, or `false` when it was
    /// abandoned and detached so exit does not block behind a stalled monitor driver. Idempotent.
    pub(crate) fn shutdown(&mut self, ending_session: bool) -> bool {
        let Some(handle) = self.handle.take() else {
            return self.shutdown_result.unwrap_or(true);
        };
        if ending_session {
            self.pool.abandon_coordinator();
        }
        let _ = self.tx.send(CoordinatorJob::Shutdown);
        let exited = if ending_session {
            self.finished.try_recv().is_ok()
        } else {
            self.finished
                .recv_timeout(COORDINATOR_SHUTDOWN_TIMEOUT)
                .is_ok()
        };
        if exited {
            let _ = handle.join();
            self.shutdown_result = Some(true);
            true
        } else {
            self.pool.abandon_coordinator();
            drop(handle);
            if !ending_session {
                // Never wait for a held log here: this path exists to bound the exit.
                self.logger.try_warn("coordinator_abandoned_at_exit", &[]);
            }
            self.shutdown_result = Some(false);
            false
        }
    }

    fn send(&self, job: CoordinatorJob) {
        let _ = self.tx.send(job);
    }

    fn set_mutations_allowed(&mut self, allowed: Arc<std::sync::atomic::AtomicBool>) {
        self.mutations_allowed = allowed;
    }

    fn set_update_draining(&mut self, draining: Arc<std::sync::atomic::AtomicBool>) {
        self.update_draining = draining;
    }

    /// Windows is ending the session: the lighting worker keeps any owed restore for the next
    /// start instead of loading the base profile at exit (ADR 0032 §6).
    fn keep_lighting_debt_for_next_start(&mut self) {
        if let Some(lighting) = &mut self.lighting {
            lighting.keep_debt_for_next_start();
        }
    }

    fn cancel_lock_timer(
        &mut self,
        logger: &Logger,
        reason: &'static str,
        always_log: bool,
    ) -> Option<crate::platform::window::WindowCommand> {
        use crate::platform::window::{TIMER_ID_LOCK_DEADLINE, WindowCommand};

        let was_armed = self.lock_timer_armed;
        self.lock_timer_armed = false;
        self.lock_started_at_ms = None;
        if was_armed || always_log {
            logger.info(
                "lock_timer_cancelled",
                &[
                    ("reason", FieldValue::Str(reason)),
                    ("was_armed", FieldValue::Bool(was_armed)),
                ],
            );
        }
        if was_armed || always_log {
            Some(WindowCommand::CancelTimer {
                id: TIMER_ID_LOCK_DEADLINE,
            })
        } else {
            None
        }
    }

    fn maybe_arm_lock_timer(
        &mut self,
        logger: &Logger,
        power_source: Option<PowerSource>,
    ) -> Option<crate::platform::window::WindowCommand> {
        if !self.pool.has_managed_monitor_to_turn_off() {
            let reason = if self.pool.has_any_owned_off_record() {
                "already_owned_off"
            } else {
                "no_managed_monitors"
            };
            logger.info("lock_timer_skipped", &[("reason", FieldValue::Str(reason))]);
            return self.cancel_lock_timer(logger, reason, false);
        }
        Some(self.build_lock_timer_command(logger, power_source))
    }

    fn build_lock_timer_command(
        &mut self,
        logger: &Logger,
        power_source: Option<PowerSource>,
    ) -> crate::platform::window::WindowCommand {
        use crate::monitors::policy::EffectiveLockTimeout;
        use crate::monitors::quirks::compute_protective_delay_sec;
        use crate::platform::window::{TIMER_ID_LOCK_DEADLINE, WindowCommand};

        let now_ms = self.clock.now_monotonic_ms();
        let started_at_ms = *self.lock_started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = now_ms.saturating_sub(started_at_ms);

        let lead_time_sec = self.pool.min_protective_lead_time_sec();
        match (self.lock_timeout_reader)(power_source, logger) {
            EffectiveLockTimeout::Seconds { seconds, source } => {
                let delay_sec = compute_protective_delay_sec(u64::from(seconds), lead_time_sec);
                let full_delay_ms = delay_sec.saturating_mul(1_000);
                let remaining_ms = full_delay_ms.saturating_sub(elapsed_ms);
                let delay_ms = u32::try_from(remaining_ms).unwrap_or(u32::MAX);
                self.lock_timer_armed = true;
                logger.info(
                    "lock_timer_armed",
                    &[
                        ("source", FieldValue::Str(source.as_str())),
                        ("timeout_sec", FieldValue::U64(u64::from(seconds))),
                        ("delay_sec", FieldValue::U64(delay_sec)),
                        ("remaining_ms", FieldValue::U64(remaining_ms)),
                    ],
                );
                WindowCommand::ArmTimer {
                    id: TIMER_ID_LOCK_DEADLINE,
                    delay_ms,
                }
            }
            EffectiveLockTimeout::Never => {
                self.lock_timer_armed = false;
                logger.info("lock_timeout_never", &[]);
                WindowCommand::CancelTimer {
                    id: TIMER_ID_LOCK_DEADLINE,
                }
            }
            EffectiveLockTimeout::Unreadable { error_code, source } => {
                self.lock_timer_armed = false;
                logger.warn(
                    "lock_timeout_unreadable",
                    &[
                        ("source", FieldValue::Str(source.as_str())),
                        ("error_code", FieldValue::U64(u64::from(error_code))),
                    ],
                );
                WindowCommand::CancelTimer {
                    id: TIMER_ID_LOCK_DEADLINE,
                }
            }
        }
    }
}

#[cfg(windows)]
impl Drop for MonitorRuntime {
    fn drop(&mut self) {
        if self.handle.is_some() {
            let _ = self.shutdown(false);
        }
    }
}

#[cfg(windows)]
fn coordinator_loop(
    pool: std::sync::Arc<crate::workers::MonitorWorkerPool>,
    own_session_id: Option<u32>,
    logger: &Logger,
    rx: std::sync::mpsc::Receiver<CoordinatorJob>,
) {
    use crate::monitors::policy::OffTrigger;
    use crate::platform::wts;

    while let Ok(job) = rx.recv() {
        if pool.is_coordinator_abandoned() {
            break;
        }
        match job {
            CoordinatorJob::StartupReconcile {
                locked,
                display_state,
                notifier,
            } => {
                let live = wts::enumerate_live_sessions(logger);
                pool.refresh_discovery_and_reconcile(
                    locked,
                    Some(display_state),
                    true,
                    live.as_ref(),
                );
                if display_state == DisplayState::Off {
                    pool.request_off_managed(OffTrigger::DisplayOff);
                } else if locked == Some(true) {
                    notifier.notify_sync_lock_timer(logger);
                }
            }
            CoordinatorJob::ResumeReconcile {
                is_system_resume,
                display_state,
            } => {
                let remote = wts::is_remote_session();
                let auth = wts::query_session_auth(own_session_id, remote);
                pool.update_auth(auth);
                let locked = wts::query_lock_state(logger);
                pool.refresh_discovery_and_reconcile(locked, display_state, false, None);
                if is_system_resume
                    && locked != Some(true)
                    && !remote
                    && display_state != Some(DisplayState::Off)
                {
                    pool.request_restore_with_followups(false);
                }
            }
            CoordinatorJob::DisplayChangeReconcile {
                locked,
                display_state,
            } => {
                pool.on_display_change(locked, display_state);
            }
            CoordinatorJob::RefreshAuth {
                remote_or_disconnected,
            } => {
                let auth = wts::query_session_auth(own_session_id, remote_or_disconnected);
                pool.update_auth(auth);
            }
            CoordinatorJob::RecheckLostConsole {
                remote_or_disconnected,
            } => pool.recheck_lost_console(|| {
                wts::query_session_auth(own_session_id, remote_or_disconnected)
            }),
            CoordinatorJob::RequestOff { trigger } => {
                pool.request_off_managed(trigger);
            }
            CoordinatorJob::RequestRestore { at_lock_screen } => {
                pool.request_restore_with_followups(at_lock_screen);
            }
            CoordinatorJob::TrayToggleKeepAwake {
                config,
                enabled,
                permit,
                completion,
            } => {
                let result = config.set_keep_awake(enabled).map(|saved| {
                    if let Some(error) = saved.recovered_error {
                        logger.warn(
                            "tray_keep_awake_save_verified_after_replace_error",
                            &[(
                                "os_error",
                                FieldValue::I64(i64::from(error.raw_os_error().unwrap_or(-1))),
                            )],
                        );
                    }
                    saved.enabled
                });
                let _ = completion.send((result, permit));
            }
            CoordinatorJob::CancelRestoreFollowups => pool.cancel_restore_followups(),
            CoordinatorJob::RunRestoreFollowups => pool.run_due_restore_followups(),
            CoordinatorJob::Shutdown => break,
        }
        pool.notify_tray_status_changed();
    }
}

#[cfg(windows)]
impl crate::platform::window::WindowObserver for MonitorRuntime {
    fn set_lighting(&mut self, lighting: Option<crate::lighting::runtime::LightingHandle>) {
        self.lighting = lighting;
    }

    fn on_window_ready(
        &mut self,
        logger: &Logger,
        display_state_registered: bool,
        notifier: crate::platform::window::WindowNotifier,
    ) -> Vec<crate::platform::window::WindowCommand> {
        use crate::platform::window::{TIMER_ID_STARTUP_RECONCILE, WindowCommand};

        self.notifier = Some(notifier.clone());
        let cb_notifier = notifier.clone();
        let cb_logger = std::sync::Arc::clone(&self.logger);
        self.pool
            .set_on_restore_succeeded(std::sync::Arc::new(move || {
                cb_notifier.notify_sync_lock_timer(&cb_logger);
                cb_notifier.notify_sync_restore_timer(&cb_logger);
            }));
        let cb_notifier = notifier.clone();
        let cb_logger = std::sync::Arc::clone(&self.logger);
        self.pool
            .set_on_followups_changed(std::sync::Arc::new(move || {
                cb_notifier.notify_sync_restore_timer(&cb_logger);
            }));
        let cb_notifier = notifier.clone();
        let cb_logger = std::sync::Arc::clone(&self.logger);
        self.pool
            .set_on_tray_status_changed(std::sync::Arc::new(move || {
                cb_notifier.notify_tray_status_changed(&cb_logger);
            }));

        if display_state_registered {
            // Wait for initial GUID_CONSOLE_DISPLAY_STATE callback, bounded by a 1 s fallback.
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_STARTUP_RECONCILE,
                delay_ms: 1_000,
            }]
        } else if self
            .mutations_allowed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.startup_reconciled = true;
            self.send(CoordinatorJob::StartupReconcile {
                locked: self.initial_locked,
                display_state: DisplayState::On,
                notifier,
            });
            if self.initial_locked == Some(true) {
                self.maybe_arm_lock_timer(logger, None)
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    }

    fn on_observation(
        &mut self,
        logger: &Logger,
        state: &CoreState,
        obs: Observation,
    ) -> Vec<crate::platform::window::WindowCommand> {
        use crate::monitors::policy::OffTrigger;
        use crate::platform::window::{TIMER_ID_STARTUP_RECONCILE, WindowCommand};

        if !self
            .mutations_allowed
            .load(std::sync::atomic::Ordering::Acquire)
            || self
                .update_draining
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return Vec::new();
        }

        let display = match obs {
            Observation::DisplayState(display) => Some(display),
            Observation::Suspend => None,
            _ => self.cached_display_state,
        };
        if obs == Observation::DisplayChange {
            self.pool.observe_topology_change();
        }
        if matches!(
            obs,
            Observation::DisplayState(_)
                | Observation::StartupReconcileTimeout
                | Observation::UserPresence(UserPresence::Present)
                | Observation::SessionLock { .. }
                | Observation::SessionUnlock { .. }
                | Observation::SessionLogoff { .. }
                | Observation::LockDeadline
                | Observation::Suspend
                | Observation::ConsoleConnect { .. }
                | Observation::ConsoleDisconnect { .. }
                | Observation::RemoteConnect { .. }
                | Observation::RemoteDisconnect { .. }
        ) {
            self.pool.observe_restore_context(
                state.locked(),
                display,
                state.is_remote_or_disconnected(),
                matches!(
                    obs,
                    Observation::SessionLock { .. }
                        | Observation::SessionLogoff { .. }
                        | Observation::LockDeadline
                        | Observation::Suspend
                ),
            );
        }
        // Runs before the Off or the restore that this event leads to.
        if matches!(
            obs,
            Observation::SessionLock { .. } | Observation::SessionUnlock { .. }
        ) && self.pool.console_lost()
        {
            self.send(CoordinatorJob::RecheckLostConsole {
                remote_or_disconnected: state.is_remote_or_disconnected(),
            });
        }
        let mut cmds = Vec::new();
        match obs {
            Observation::DisplayState(ds) => {
                self.cached_display_state = Some(ds);
                if let Some(lighting) = &self.lighting {
                    lighting.display_state(ds);
                }
                if !self.startup_reconciled {
                    self.startup_reconciled = true;
                    cmds.push(WindowCommand::CancelTimer {
                        id: TIMER_ID_STARTUP_RECONCILE,
                    });
                    if let Some(notifier) = self.notifier.clone() {
                        self.send(CoordinatorJob::StartupReconcile {
                            locked: state.locked(),
                            display_state: ds,
                            notifier,
                        });
                    }
                    return cmds;
                }

                match ds {
                    DisplayState::Off => {
                        if let Some(cmd) = self.cancel_lock_timer(logger, "display_off", false) {
                            cmds.push(cmd);
                        }
                        self.send(CoordinatorJob::RequestOff {
                            trigger: OffTrigger::DisplayOff,
                        });
                    }
                    DisplayState::On => {
                        let at_lock = state.locked() == Some(true);
                        self.send(CoordinatorJob::RequestRestore {
                            at_lock_screen: at_lock,
                        });
                        if at_lock {
                            // Arm now only if a managed monitor is active; if owned off, wait
                            // for restore success before arming the lock timer.
                            if let Some(cmd) =
                                self.maybe_arm_lock_timer(logger, state.power_source())
                            {
                                cmds.push(cmd);
                            }
                        }
                    }
                    DisplayState::Dimmed => {}
                }
            }
            Observation::StartupReconcileTimeout => {
                if !self.startup_reconciled {
                    self.startup_reconciled = true;
                    let ds = self.cached_display_state.unwrap_or(DisplayState::On);
                    if let Some(notifier) = self.notifier.clone() {
                        self.send(CoordinatorJob::StartupReconcile {
                            locked: state.locked(),
                            display_state: ds,
                            notifier,
                        });
                    }
                }
            }
            Observation::SessionLock { .. } => {
                self.send(CoordinatorJob::CancelRestoreFollowups);
                if self.startup_reconciled
                    && self.cached_display_state != Some(DisplayState::Off)
                    && let Some(cmd) = self.maybe_arm_lock_timer(logger, state.power_source())
                {
                    cmds.push(cmd);
                }
            }
            Observation::LockDeadline => {
                self.lock_timer_armed = false;
                self.lock_started_at_ms = None;
                if state.locked() == Some(true) {
                    self.send(CoordinatorJob::RequestOff {
                        trigger: OffTrigger::LockDeadline,
                    });
                }
            }
            Observation::RestoreFollowupTimeout => {
                self.restore_timer_armed = false;
                self.send(CoordinatorJob::RunRestoreFollowups);
            }
            Observation::SessionUnlock { .. } => {
                if let Some(cmd) = self.cancel_lock_timer(logger, "session_unlock", true) {
                    cmds.push(cmd);
                }
                if self.cached_display_state != Some(DisplayState::Off) {
                    self.send(CoordinatorJob::RequestRestore {
                        at_lock_screen: false,
                    });
                }
            }
            Observation::UserPresence(UserPresence::Present)
                if self.startup_reconciled
                    && (state.locked() != Some(true)
                        || self.cached_display_state == Some(DisplayState::On))
                    && self.cached_display_state != Some(DisplayState::Off) =>
            {
                self.send(CoordinatorJob::RequestRestore {
                    at_lock_screen: state.locked() == Some(true),
                });
            }
            Observation::PowerSource(_) | Observation::PowerStatusChange => {
                if self.startup_reconciled
                    && state.locked() == Some(true)
                    && self.cached_display_state != Some(DisplayState::Off)
                    && let Some(cmd) = self.maybe_arm_lock_timer(logger, state.power_source())
                {
                    cmds.push(cmd);
                }
            }
            Observation::DisplayChange => {
                if self.startup_reconciled {
                    let ds = self.cached_display_state.unwrap_or(DisplayState::On);
                    self.send(CoordinatorJob::DisplayChangeReconcile {
                        locked: state.locked(),
                        display_state: ds,
                    });
                }
            }
            Observation::ConsoleConnect { .. }
            | Observation::ConsoleDisconnect { .. }
            | Observation::RemoteConnect { .. }
            | Observation::RemoteDisconnect { .. } => {
                if let Some(lighting) = &self.lighting {
                    lighting.console(!state.is_remote_or_disconnected());
                }
                self.send(CoordinatorJob::RefreshAuth {
                    remote_or_disconnected: state.is_remote_or_disconnected(),
                });
            }
            Observation::Suspend => {
                self.cached_display_state = None;
                if let Some(lighting) = &self.lighting {
                    lighting.suspend();
                }
                if let Some(cmd) = self.cancel_lock_timer(logger, "suspend", false) {
                    cmds.push(cmd);
                }
                self.pool.cancel_queued_writes();
                self.pool.set_display_yield(false);
            }
            Observation::ResumeAutomatic => {
                // Keep display_state conservative/unknown (None) until GUID_CONSOLE_DISPLAY_STATE
                // arrives so an unattended wake never wakes physical monitors.
                self.send(CoordinatorJob::ResumeReconcile {
                    is_system_resume: false,
                    display_state: self.cached_display_state,
                });
            }
            Observation::ResumeSystem => {
                let ds = self.cached_display_state.unwrap_or(DisplayState::On);
                self.send(CoordinatorJob::ResumeReconcile {
                    is_system_resume: true,
                    display_state: Some(ds),
                });
            }
            Observation::EndSession { ending: false, .. } => {
                self.pool.cancel_shutdown();
                let ds = self.cached_display_state.unwrap_or(DisplayState::On);
                self.send(CoordinatorJob::ResumeReconcile {
                    is_system_resume: false,
                    display_state: Some(ds),
                });
            }
            _ => {}
        }
        cmds
    }

    fn on_sync_restore_timer(&mut self) -> Vec<crate::platform::window::WindowCommand> {
        use crate::platform::window::{TIMER_ID_RESTORE_FOLLOWUP, WindowCommand};

        let cmd = if let Some(delay_ms) = self.pool.next_restore_followup_delay() {
            self.restore_timer_armed = true;
            Some(WindowCommand::ArmTimer {
                id: TIMER_ID_RESTORE_FOLLOWUP,
                delay_ms,
            })
        } else if std::mem::take(&mut self.restore_timer_armed) {
            Some(WindowCommand::CancelTimer {
                id: TIMER_ID_RESTORE_FOLLOWUP,
            })
        } else {
            None
        };
        cmd.into_iter().collect()
    }

    fn on_sync_lock_timer(
        &mut self,
        logger: &Logger,
        state: &CoreState,
    ) -> Vec<crate::platform::window::WindowCommand> {
        if self.startup_reconciled
            && state.locked() == Some(true)
            && self.cached_display_state != Some(DisplayState::Off)
            && !self.lock_timer_armed
            && self.pool.has_managed_monitor_to_turn_off()
        {
            return self
                .maybe_arm_lock_timer(logger, state.power_source())
                .into_iter()
                .collect();
        }
        Vec::new()
    }

    fn on_end_session_true(&mut self, _logger: &Logger) {
        self.pool
            .shutdown_restore_bounded(crate::workers::END_SESSION_BUDGET_MS);
    }

    fn on_explicit_quit(&mut self, _logger: &Logger) -> crate::quit::MonitorOutcome {
        self.pool.quit_restore()
    }

    fn on_quit_refused(&mut self) {
        self.pool.resume_after_quit_refusal();
    }

    fn on_quit_commit(&mut self) {
        self.pool.commit_quit_cleanup();
    }

    fn on_user_quit(&mut self) {
        // Only a user quit loads the base profile at exit (ADR 0032 §6): the installer's
        // WM_CLOSE, an update or a crash at night keep the lights as they are.
        if let Some(lighting) = &mut self.lighting {
            lighting.restore_on_user_quit();
        }
    }

    fn tray_monitor_status(&self) -> crate::tray::MonitorStatus {
        self.pool.tray_status()
    }

    fn on_tray_toggle_keep_awake(
        &mut self,
        config: Arc<Config>,
        enabled: bool,
        permit: tokio::sync::OwnedSemaphorePermit,
        completion: std::sync::mpsc::Sender<crate::platform::window::TrayKeepAwakeResult>,
    ) {
        self.send(CoordinatorJob::TrayToggleKeepAwake {
            config,
            enabled,
            permit,
            completion,
        });
    }
}

/// Acquires a shared `ConfigLock` with bounded backoff (`10 ms` steps up to `max_wait_ms`) and
/// loads `monitors.json` fail-closed.
///
/// If the exclusive lock remains held past `max_wait_ms` or an I/O error occurs, logs
/// `monitor_config_lock_unavailable` at `error` and fails closed to an empty `MonitorsConfig`
/// (`opted_in: false` for all instances) without reading potentially concurrent uncommitted state.
#[cfg(any(windows, test))]
pub(crate) fn load_monitors_config_shared_locked(
    config_lock: &dyn crate::gate::ConfigLock,
    config_path: &std::path::Path,
    max_wait_ms: u64,
    logger: &Logger,
) -> (
    Option<Box<dyn crate::gate::ConfigLockLease>>,
    crate::monitors::config::MonitorsConfig,
) {
    let start = std::time::Instant::now();
    let budget = std::time::Duration::from_millis(max_wait_ms);
    loop {
        match config_lock.try_acquire_shared() {
            Ok(lease) => {
                let cfg = crate::monitors::config::MonitorsConfig::load_fail_closed(
                    config_path,
                    Some(logger),
                );
                return (Some(lease), cfg);
            }
            Err(crate::gate::GateError::AlreadyHeld) => {
                let elapsed = start.elapsed();
                if elapsed >= budget {
                    logger.error(
                        "monitor_config_lock_unavailable",
                        &[("reason", FieldValue::Str("config_locked"))],
                    );
                    return (None, crate::monitors::config::MonitorsConfig::default());
                }
                std::thread::sleep(std::time::Duration::from_millis(10).min(budget - elapsed));
            }
            Err(crate::gate::GateError::IoError { code }) => {
                logger.error(
                    "monitor_config_lock_unavailable",
                    &[
                        ("reason", FieldValue::Str("config_lock_io_error")),
                        ("error_code", FieldValue::U64(u64::from(code))),
                    ],
                );
                return (None, crate::monitors::config::MonitorsConfig::default());
            }
        }
    }
}

#[cfg(windows)]
pub fn run(
    log_dir_override: Option<std::path::PathBuf>,
    journal_dir_override: Option<std::path::PathBuf>,
    config_dir_override: Option<std::path::PathBuf>,
    update_startup: crate::UpdateStartup,
) -> std::process::ExitCode {
    use crate::clock::SystemClock;
    use crate::gate::{GateError, MutationGate, build_journal_gate};
    use crate::journal::store::{JournalWriter, RealJournalFs};
    use crate::monitors::config::MonitorsConfig;
    use crate::monitors::ddc::win32::Win32DdcBackend;
    use crate::monitors::discovery::win32::Win32Discovery;
    use crate::paths::{self, DEFAULT_CONFIG_DIR_LABEL, DEFAULT_JOURNAL_DIR_LABEL};
    use crate::platform;
    use crate::platform::wts;
    use crate::singleton::{self, AcquireResult};
    use crate::updater::lock::{LockError, UpdateLock};
    use std::io::Write as _;
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let uses_default_dirs = log_dir_override.is_none()
        && journal_dir_override.is_none()
        && config_dir_override.is_none();
    let initial_update_lease =
        match crate::updater::startup::enter(&update_startup, uses_default_dirs) {
            Ok(lease) => lease,
            Err(code) => return code,
        };
    let update_lease_slot = Arc::new(std::sync::Mutex::new(initial_update_lease));
    let is_update_verify = update_startup.verify_tx_id.is_some();
    let verify_ready = if let Some(tx_id) = update_startup.verify_tx_id {
        let Ok(data_dir) = paths::default_data_dir() else {
            return ExitCode::FAILURE;
        };
        let supervisor = crate::updater::tx::supervisor_exe_path(&data_dir);
        let Some(ready_out) = update_startup
            .ready_handle
            .and_then(|raw| crate::updater::lock::inherited_ready(raw, &supervisor))
        else {
            return ExitCode::FAILURE;
        };
        let Some(commit_in) = update_startup
            .commit_handle
            .and_then(|raw| crate::updater::lock::inherited_commit(raw, &supervisor))
        else {
            return ExitCode::FAILURE;
        };
        Some((tx_id, data_dir, ready_out, commit_in))
    } else {
        None
    };
    let mutations_allowed = Arc::new(std::sync::atomic::AtomicBool::new(!is_update_verify));

    let session_result = wts::query_session_id();
    let session_id = session_result.ok();
    if is_update_verify && session_id.is_none() {
        return ExitCode::FAILURE;
    }

    // Acquire the singleton mutex before opening the rotating logger so a second
    // instance can never rotate or truncate the running instance's log files.
    let guard = match singleton::acquire() {
        Ok(AcquireResult::AlreadyRunning) => {
            if let Ok(log_location) = paths::resolve_log_dir(log_dir_override, session_id)
                && let Ok(logger) = Logger::open_duplicate(log_location.path())
            {
                logger.info("already_running", &[]);
                logger.flush();
            }
            return ExitCode::SUCCESS;
        }
        Ok(AcquireResult::Acquired(guard)) => guard,
        Err(err_code) => {
            if let Ok(log_location) = paths::resolve_log_dir(log_dir_override, session_id)
                && let Ok(logger) = Logger::open_duplicate(log_location.path())
            {
                logger.error(
                    "singleton_failed",
                    &[("error_code", FieldValue::U64(u64::from(err_code)))],
                );
                logger.flush();
            } else {
                crate::cli::write_stderr_line(&format!("powertamer: singleton_failed: {err_code}"));
            }
            return ExitCode::from(1);
        }
    };

    let log_location = paths::resolve_log_dir(log_dir_override, session_id).ok();
    let log_dir_label = log_location
        .as_ref()
        .map_or("unavailable", paths::LogLocation::redacted_label);
    let log_path = log_location.as_ref().map(paths::LogLocation::path);
    let logger = Arc::new(Logger::open_or_degraded(log_path));

    install_panic_hook(Arc::clone(&logger));

    if let Err(err) = session_result {
        logger.warn(
            "session_id_unavailable",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
    }
    let remote_session = wts::is_remote_session();
    let initial_locked = wts::query_lock_state(&logger);
    let lock_state_str = match initial_locked {
        Some(true) => "locked",
        Some(false) => "unlocked",
        None => "unknown",
    };

    let clock: Arc<dyn crate::clock::Clock> = Arc::new(SystemClock::new());
    let fs = Arc::new(RealJournalFs);
    let lighting_journal_dir = paths::resolve_journal_dir(journal_dir_override.clone());
    let journal_custom = journal_dir_override.is_some();
    let (journal_label, journal) = match paths::resolve_journal_dir(journal_dir_override) {
        Ok(journal_dir) => {
            let label = if journal_custom {
                "custom"
            } else {
                DEFAULT_JOURNAL_DIR_LABEL
            };
            let writer = match build_journal_gate(&journal_dir) {
                Ok(gate) => match gate.try_acquire() {
                    Ok(lease) if is_update_verify => {
                        let Some(verified) = JournalWriter::open_verifying(
                            lease,
                            journal_dir,
                            session_id,
                            fs,
                            clock.clone(),
                        ) else {
                            return ExitCode::FAILURE;
                        };
                        Arc::new(verified)
                    }
                    Ok(lease) => Arc::new(JournalWriter::open(
                        lease,
                        journal_dir,
                        session_id,
                        fs,
                        clock.clone(),
                        &logger,
                    )),
                    Err(GateError::AlreadyHeld) => {
                        logger.error(
                            "monitor_gate_unavailable",
                            &[("reason", FieldValue::Str("gate_held"))],
                        );
                        Arc::new(JournalWriter::open_unavailable(
                            session_id,
                            fs,
                            clock.clone(),
                        ))
                    }
                    Err(GateError::IoError { code }) => {
                        logger.error(
                            "monitor_gate_unavailable",
                            &[
                                ("reason", FieldValue::Str("gate_io_error")),
                                ("error_code", FieldValue::U64(u64::from(code))),
                            ],
                        );
                        Arc::new(JournalWriter::open_unavailable(
                            session_id,
                            fs,
                            clock.clone(),
                        ))
                    }
                },
                Err(()) => {
                    logger.error(
                        "monitor_gate_unavailable",
                        &[("reason", FieldValue::Str("canonical_gate_dir_unavailable"))],
                    );
                    Arc::new(JournalWriter::open_unavailable(
                        session_id,
                        fs,
                        clock.clone(),
                    ))
                }
            };
            (label, writer)
        }
        Err(_) => {
            logger.error("journal_dir_unavailable", &[]);
            (
                "unavailable",
                Arc::new(JournalWriter::open_unavailable(
                    session_id,
                    fs,
                    clock.clone(),
                )),
            )
        }
    };
    if journal.is_degraded() {
        logger.error("monitor_journal_degraded", &[]);
        if is_update_verify {
            // ADR 0009 §3 step 5: fail readiness so the supervisor rolls back.
            return ExitCode::from(1);
        }
    }

    let config_custom = config_dir_override.is_some();
    let (config_label, config_lock_lease, monitors_config, keep_awake_enabled, section_config) =
        match paths::resolve_config_dir(config_dir_override) {
            Ok(config_dir) => {
                let label = if config_custom {
                    "custom"
                } else {
                    DEFAULT_CONFIG_DIR_LABEL
                };
                let path = paths::monitors_config_path(&config_dir);
                let lock_path = paths::monitors_config_lock_path(&config_dir);
                let config_lock = crate::gate::win32::Win32ConfigLock::new(lock_path);
                let (lease, cfg) =
                    load_monitors_config_shared_locked(&config_lock, &path, 200, &logger);
                let lease = lease.map(Arc::<dyn crate::gate::ConfigLockLease>::from);
                let section_config = lease
                    .as_ref()
                    .map(|lease| Arc::new(Config::new(config_dir, lease.clone())));
                let keep_awake_enabled =
                    load_keep_awake_enabled(section_config.as_deref(), &logger);
                (label, lease, cfg, keep_awake_enabled, section_config)
            }
            Err(_) => {
                logger.error("monitor_config_dir_unavailable", &[]);
                ("unavailable", None, MonitorsConfig::default(), false, None)
            }
        };

    if is_update_verify
        && (!monitors_config.instance_identities_known()
            || !section_config
                .as_ref()
                .is_some_and(|config| config.startup_compatible()))
    {
        return ExitCode::FAILURE;
    }
    let auth = wts::query_session_auth(session_id, remote_session);
    let pool = Arc::new(crate::workers::MonitorWorkerPool::new(
        auth,
        Arc::clone(&journal),
        Arc::new(Win32DdcBackend),
        Arc::new(Win32Discovery),
        Arc::clone(&clock),
        Arc::clone(&logger),
    ));
    pool.set_fallback_config_known(
        config_lock_lease.is_some() && monitors_config.instance_identities_known(),
    );
    for (resource_id, settings) in monitors_config.iter() {
        pool.set_instance_settings(resource_id, settings);
    }

    let mut start_fields = vec![
        ("version", FieldValue::Str(env!("CARGO_PKG_VERSION"))),
        ("remote_session", FieldValue::Bool(remote_session)),
        ("lock_state", FieldValue::Str(lock_state_str)),
        ("log_dir", FieldValue::Str(log_dir_label)),
        ("journal_dir", FieldValue::Str(journal_label)),
        ("config_dir", FieldValue::Str(config_label)),
        ("journal_degraded", FieldValue::Bool(journal.is_degraded())),
    ];
    if let Some(sid) = session_id {
        start_fields.push(("session_id", FieldValue::U64(u64::from(sid))));
    }
    logger.info("start", &start_fields);

    let mut state = CoreState::new(initial_locked, remote_session);
    state.keep_awake_config = section_config.clone();
    state.keep_awake_enabled = keep_awake_enabled;
    let language = platform::window::WindowLanguage::startup(
        section_config.as_deref(),
        crate::i18n::windows_ui_language,
    );
    let (competitor_tx, competitors) = tokio::sync::watch::channel(None);
    let keep_awake = platform::keep_awake::Runtime::start(
        keep_awake_enabled,
        language.effective(),
        Arc::clone(&logger),
        competitor_tx,
    );
    let refresh = keep_awake.section_refresh();
    state.keep_awake = Some(keep_awake);
    if is_update_verify && keep_awake_enabled && !state.keep_awake_active() {
        return ExitCode::FAILURE;
    }
    let initial_observations = crate::pipe::real::Observations {
        locked: initial_locked,
        console_connected: auth
            .own_session_id
            .zip(auth.active_console_session_id)
            .map(|(own, console)| own == console),
        remote_connected: Some(remote_session),
        keep_awake: state.keep_awake_observation(),
        ..Default::default()
    };
    let (observation_tx, observations) = tokio::sync::watch::channel(initial_observations);
    let discovery_tx = observation_tx.clone();
    pool.set_on_discovery(Arc::new(move |result| {
        let mut next = crate::pipe::real::MonitorsObservation::from_result(result);
        discovery_tx.send_if_modified(|last| {
            // A basic observation of an unchanged topology keeps the details already read.
            next.keep_details_of(last.monitors.as_ref());
            if last.monitors.as_ref() == Some(&next) {
                return false;
            }
            last.monitors = Some(next);
            true
        });
    }));
    // Optional OpenRGB lighting rules (ADR 0032). The worker stays idle until enabled.
    // ADR 0032 §6: only the session attached to the physical console drives the lights.
    // Unknown counts as not on the console; a later ConsoleConnect turns it on.
    let on_console = !state.is_remote_or_disconnected()
        && auth
            .own_session_id
            .zip(auth.active_console_session_id)
            .is_some_and(|(own, console)| own == console);
    let start_lighting = || {
        lighting_journal_dir.as_ref().ok().and_then(|journal_dir| {
            // Unreadable settings start the integration off; the page shows them as unreadable.
            let config = match section_config
                .as_deref()
                .map(crate::pipe::real::Config::startup_lighting)
            {
                Some(Ok(config)) => config,
                Some(Err(err)) => {
                    logger.warn(
                        "lighting_config_rejected",
                        &[("reason", FieldValue::Str(&format!("{:?}", err.kind())))],
                    );
                    crate::lighting::config::LightingConfig::default()
                }
                None => crate::lighting::config::LightingConfig::default(),
            };
            crate::lighting::runtime::LightingHandle::start(
                config,
                journal_dir,
                on_console,
                Arc::clone(&logger),
            )
        })
    };
    let (activate, activation) = tokio::sync::oneshot::channel();
    let (updater_activate, updater_activation) = tokio::sync::oneshot::channel();
    let keep_awake_apply = Arc::new(platform::window::KeepAwakeApply::new(
        Arc::clone(&state.quit),
        logger.clone(),
    ));
    let window = keep_awake_apply.clone();
    let keep_awake_ready = keep_awake_apply.clone();
    state.section_observations = Some(observation_tx);
    let installed_default = uses_default_dirs
        && (update_lease_slot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
            || is_update_verify);
    // Best effort: the entry only informs Windows' list of installed apps (ADR 0034 §4). A build on
    // trial leaves it to its supervisor.
    if installed_default
        && !is_update_verify
        && let Err(err) = crate::updater::install_env::refresh_display_version(
            crate::build_info::channel(),
            crate::build_info::semver(),
            &crate::updater::install_env::HkcuUninstallRegistry,
        )
    {
        logger.warn(
            "display_version_write_failed",
            &[(
                "os_code",
                FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(0))),
            )],
        );
    }
    let update_draining = Arc::new(std::sync::atomic::AtomicBool::new(false));
    keep_awake_apply
        .set_handoff_state(Arc::clone(&update_lease_slot), Arc::clone(&update_draining));
    let handoff_context = installed_default.then(|| crate::updater::handoff::HandoffContext {
        lease_slot: Arc::clone(&update_lease_slot),
        update_draining: Arc::clone(&update_draining),
        trigger: keep_awake_apply.clone(),
        #[cfg(powertamer_mock)]
        close_mock_launches: Arc::new(crate::mock_launcher::close_launches),
    });
    let resident = Arc::new(crate::updater::handoff::Resident::new(
        &pool,
        &journal,
        installed_default,
        update_startup.rolled_back,
        handoff_context,
    ));
    let start_pipe = |state: &mut CoreState,
                      observer: &mut dyn platform::window::WindowObserver| {
        let pipe = crate::pipe::real::Pipe::start(
            session_id,
            section_config.clone(),
            observations,
            competitors,
            refresh,
            window,
            Some(activation),
            Some(updater_activation),
            logger.clone(),
            resident,
        );
        let started = match pipe {
            Ok(started) => Some(started),
            Err(error) => {
                logger.error(
                    "section_pipe_start_failed",
                    &[(
                        "os_error",
                        FieldValue::I64(i64::from(error.raw_os_error().unwrap_or(-1))),
                    )],
                );
                if is_update_verify {
                    return Err("verify_pipe");
                }
                None
            }
        };
        if let Some((tx_id, data_dir, mut ready_out, commit_in)) = verify_ready {
            let signalled = writeln!(ready_out, "{tx_id}")
                .and_then(|()| ready_out.flush())
                .is_ok();
            drop(ready_out);
            let committed = if signalled {
                let (send, recv) = std::sync::mpsc::channel();
                let expected = tx_id.clone();
                std::thread::spawn(move || {
                    use std::io::BufRead as _;
                    let mut reader = std::io::BufReader::new(commit_in);
                    let mut line = String::new();
                    let ok = reader
                        .read_line(&mut line)
                        .is_ok_and(|n| n > 0 && line.trim_end() == expected);
                    let _ = send.send(ok);
                });
                matches!(recv.recv_timeout(Duration::from_secs(10)), Ok(true))
            } else {
                false
            };
            let acquired = if committed {
                let deadline = Instant::now() + Duration::from_secs(10);
                let lock = UpdateLock::open(&data_dir);
                loop {
                    match lock.acquire_shared() {
                        Ok(lease) => break Some(lease),
                        Err(LockError::Held) if Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break None,
                    }
                }
            } else {
                None
            };
            let Some(lease) = acquired else {
                if let Some(pipe) = started {
                    pipe.stop(false);
                }
                return Err("verify_commit");
            };
            *update_lease_slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(lease);
            mutations_allowed.store(true, std::sync::atomic::Ordering::Release);
        }
        let lighting = start_lighting();
        let link = lighting.as_ref().map(|handle| handle.link());
        observer.set_lighting(lighting);
        if let Some(pipe) = &started {
            state.section_tray_saved = Some(pipe.tray_saved.clone());
            keep_awake_ready.mark_ready();
            let _ = activate.send(link);
            let _ = updater_activate.send(());
        }
        Ok(started)
    };
    logger.info(
        "keep_awake_start",
        &[
            ("enabled", FieldValue::Bool(keep_awake_enabled)),
            (
                "keep_awake_active",
                FieldValue::Bool(state.keep_awake_active()),
            ),
        ],
    );
    let mut runtime = MonitorRuntime::new(
        Arc::clone(&pool),
        session_id,
        initial_locked,
        clock,
        Arc::clone(&logger),
    );
    runtime.set_mutations_allowed(Arc::clone(&mutations_allowed));
    runtime.set_update_draining(Arc::clone(&update_draining));
    let exit_code = match platform::window::run_event_loop(
        &logger,
        &mut state,
        &mut runtime,
        log_path,
        language,
        keep_awake_apply,
        start_pipe,
    ) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            logger.error("event_loop_failed", &[("stage", FieldValue::Str(err))]);
            state.set_stop_reason("event_loop_error");
            ExitCode::from(1)
        }
    };

    let ending_session = state.is_end_session_ending();
    state.keep_awake_config = None;
    if !ending_session && let Some(keep_awake) = &mut state.keep_awake {
        // Also cover a bare WM_QUIT or message-loop failure.
        keep_awake.stop(false);
    }
    if ending_session {
        // A night-time restart must not turn the lights on: the debt is paid at the next start.
        runtime.keep_lighting_debt_for_next_start();
    }
    let coordinator_clean = runtime.shutdown(ending_session);
    drop(runtime);
    drop(pool);
    if ending_session {
        // Post-WM_ENDSESSION(TRUE) teardown performs zero blocking diagnostic or cleanup I/O.
        drop(config_lock_lease);
        drop(journal);
        guard.release_quiet();
    } else {
        if coordinator_clean && mutations_allowed.load(std::sync::atomic::Ordering::Acquire) {
            journal.close_clean(&logger);
        }
        drop(config_lock_lease);
        drop(journal);
        state.log_stop(&logger);
        guard.release(&logger);
    }
    drop(
        update_lease_slot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take(),
    );
    // Drop the hook's Arc<Logger> clone cleanly before exiting.
    let _ = std::panic::take_hook();

    exit_code
}

#[cfg(windows)]
fn load_keep_awake_enabled(config: Option<&Config>, logger: &Logger) -> bool {
    let Some(config) = config else {
        logger.warn("keep_awake_config_lock_unavailable", &[]);
        return false;
    };
    match config.startup_keep_awake() {
        Ok(enabled) => enabled.unwrap_or_default(),
        Err(error) => {
            if error.kind() == std::io::ErrorKind::InvalidData {
                logger.error("keep_awake_config_corrupt", &[]);
            } else {
                logger.error(
                    "keep_awake_config_load_failed",
                    &[(
                        "os_error",
                        FieldValue::I64(i64::from(error.raw_os_error().unwrap_or(-1))),
                    )],
                );
            }
            false
        }
    }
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
            .map(|loc| format_panic_location(loc.file(), loc.line()));
        let location_str = location.as_deref().unwrap_or("unknown");
        logger.try_error_and_flush(
            "panic",
            &[
                ("message", FieldValue::Str(message)),
                ("location", FieldValue::Str(location_str)),
            ],
        );
        prev_hook(info);
    }));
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

    #[cfg(windows)]
    #[test]
    fn keep_awake_startup_logs_a_missing_config_lock_and_stays_off() {
        let dir = temp_test_dir("keep-awake-config-lock");
        let path = crate::paths::keep_awake_config_path(&dir);
        crate::keep_awake::config::save(&path, true).unwrap();
        let logger = Logger::open(&dir).unwrap();

        assert!(!load_keep_awake_enabled(None, &logger));
        let lock =
            crate::gate::win32::Win32ConfigLock::new(crate::paths::monitors_config_lock_path(&dir));
        let lease = crate::gate::ConfigLock::try_acquire_shared(&lock).unwrap();
        let config = Config::new(dir.clone(), lease.into());
        assert!(load_keep_awake_enabled(Some(&config), &logger));
        drop(config);
        drop(logger);
        let contents = fs::read_to_string(dir.join("core.log")).unwrap();
        assert!(contents.contains("keep_awake_config_lock_unavailable"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn keep_awake_apply_reports_an_unavailable_runtime_for_both_entry_points() {
        use crate::gate::{ConfigLock, win32::Win32ConfigLock};
        use crate::pipe::real::Observations;

        let dir = temp_test_dir("keep-awake-apply");
        let logger = Logger::open(&dir).unwrap();
        let lock = Win32ConfigLock::new(crate::paths::monitors_config_lock_path(&dir));
        let config = Config::new(dir.clone(), lock.try_acquire_shared().unwrap().into());
        let (publish, observations) = tokio::sync::watch::channel(Observations::default());
        let (tray_saved, mut tray_changes) = tokio::sync::mpsc::unbounded_channel();
        let mut core = CoreState::new(None, false);
        core.section_observations = Some(publish);
        core.section_tray_saved = Some(tray_saved);
        let failure = core.apply_keep_awake(true).unwrap_err();
        assert_eq!(failure.code, "keep_awake_apply_unavailable");
        assert!(core.keep_awake_enabled);
        assert!(core.tray_state(Default::default()).keep_awake_apply_failed);
        assert!(!core.keep_awake_toggle_failed);
        assert!(!core.keep_awake_active());
        assert_eq!(observations.borrow().keep_awake.failure, Some(failure));
        assert_eq!(observations.borrow().keep_awake.write_generation, 1);

        core.complete_keep_awake_toggle(
            Err(std::io::ErrorKind::PermissionDenied.into()),
            config.try_write(),
            &logger,
        );
        assert!(core.keep_awake_enabled);
        assert!(core.keep_awake_toggle_failed);
        assert_eq!(observations.borrow().keep_awake.write_generation, 1);
        assert!(matches!(
            tray_changes.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        ));
        core.complete_keep_awake_toggle(Ok(false), Some(config.try_write().unwrap()), &logger);
        assert!(!core.keep_awake_enabled);
        assert!(core.tray_state(Default::default()).keep_awake_apply_failed);
        assert!(!core.keep_awake_toggle_failed);
        assert_eq!(observations.borrow().keep_awake.failure, Some(failure));
        assert_eq!(observations.borrow().keep_awake.write_generation, 2);
        assert!(!tray_changes.try_recv().unwrap().enabled);
        drop(config);
        drop(logger);
        fs::remove_dir_all(dir).unwrap();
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
        assert!(!state.is_end_session_ending());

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
        assert!(state.is_end_session_ending());

        // Subsequent log_stop is a no-op since EndSession(true) suppresses stop logging.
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
        assert!(contents.contains(r#""ending":false"#));
        assert!(!contents.contains(r#""ending":true"#));
        assert!(!contents.contains(r#""event":"end_session""#));
        assert!(!contents.contains(r#""event":"stop""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_and_caps_panic_payload_strings() {
        let str_payload: Box<dyn std::any::Any + Send> = Box::new("boom");
        assert_eq!(panic_payload_str(str_payload.as_ref()), "boom");

        let string_payload: Box<dyn std::any::Any + Send> = Box::new(String::from("owned boom"));
        assert_eq!(panic_payload_str(string_payload.as_ref()), "owned boom");

        let other_payload: Box<dyn std::any::Any + Send> = Box::new(42u32);
        assert_eq!(panic_payload_str(other_payload.as_ref()), "unknown");

        let long_ascii = "a".repeat(MAX_PANIC_MESSAGE_BYTES + 64);
        let long_payload: Box<dyn std::any::Any + Send> = Box::new(long_ascii);
        assert_eq!(
            panic_payload_str(long_payload.as_ref()).len(),
            MAX_PANIC_MESSAGE_BYTES
        );

        // Ensure multi-byte UTF-8 truncation steps back to a valid char boundary.
        let mut utf8_msg = "a".repeat(MAX_PANIC_MESSAGE_BYTES - 1);
        utf8_msg.push('é'); // 2-byte UTF-8 char straddling MAX_PANIC_MESSAGE_BYTES.
        let utf8_payload: Box<dyn std::any::Any + Send> = Box::new(utf8_msg);
        let capped = panic_payload_str(utf8_payload.as_ref());
        assert_eq!(capped.len(), MAX_PANIC_MESSAGE_BYTES - 1);
        assert!(capped.chars().all(|c| c == 'a'));
    }

    #[test]
    fn formats_panic_location_as_basename_and_line() {
        assert_eq!(
            format_panic_location(r"C:\Users\example\repo\crates\powertamer\src\core.rs", 42),
            "core.rs:42"
        );
        assert_eq!(
            format_panic_location("crates/powertamer/src/window.rs", 17),
            "window.rs:17"
        );
        assert_eq!(format_panic_location("main.rs", 9), "main.rs:9");
        assert_eq!(format_panic_location("", 3), "unknown:3");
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
        assert!(!state.is_end_session_ending());

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn destroy_after_end_session_does_not_log_post_stop_observation() {
        let dir = temp_test_dir("destroy_after_stop");
        let logger = Logger::open(&dir).expect("open logger");
        let mut state = CoreState::new(Some(false), false);

        let flags = map_end_session_flags(0);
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
        assert_eq!(state.observation_count(), 1);
        assert!(state.is_end_session_ending());
        assert_eq!(
            state.handle_observation(&logger, Observation::Destroy),
            EventAction::Quit
        );
        assert_eq!(state.observation_count(), 1);
        assert_eq!(state.stop_reason(), "end_session");
        state.log_stop(&logger);

        drop(logger);
        let contents = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(contents.is_empty(), "unexpected log output: {contents}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    type TestPool = (
        std::sync::Arc<crate::workers::MonitorWorkerPool>,
        std::sync::Arc<crate::journal::store::JournalWriter>,
        std::sync::Arc<crate::monitors::ddc::test_support::FakeDdcBackend>,
        std::sync::Arc<crate::monitors::discovery::test_support::FakeDiscovery>,
        crate::gate::test_support::FakeGate,
    );

    #[cfg(windows)]
    fn make_test_pool(
        dir: &std::path::Path,
        clock: std::sync::Arc<crate::clock::test_support::FakeClock>,
        logger: std::sync::Arc<Logger>,
    ) -> TestPool {
        use crate::gate::MutationGate;
        use crate::gate::test_support::FakeGate;
        use crate::journal::store::JournalWriter;
        use crate::journal::store::test_support::FakeJournalFs;
        use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
        use crate::monitors::discovery::test_support::FakeDiscovery;
        use crate::monitors::identity::DiscoverySnapshot;
        use crate::monitors::policy::{MonitorInstanceSettings, SessionAuth};
        use crate::monitors::quirks::QUIRKS_TABLE;
        use crate::workers::{DEFAULT_MAX_CONCURRENT_DDC, MonitorWorkerPool};
        use std::sync::Arc;

        const MON_A: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let fs = Arc::new(FakeJournalFs::new());
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire fake gate");
        let journal = Arc::new(JournalWriter::open(
            lease,
            dir.join("journal"),
            Some(1),
            fs,
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let auth = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };
        let pool = Arc::new(MonitorWorkerPool::with_options(
            auth,
            Arc::clone(&journal),
            Arc::clone(&ddc) as Arc<dyn crate::monitors::ddc::DdcBackend>,
            discovery.clone(),
            clock,
            logger,
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        ));
        pool.set_instance_settings(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        let _ = pool.refresh_discovery_only();
        (pool, journal, ddc, discovery, gate)
    }

    #[cfg(windows)]
    #[test]
    fn clean_quit_refusal_keeps_the_core_running_and_allows_retry() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::policy::EffectiveLockTimeout;
        use crate::quit::{QuitParams, Restoration};
        let dir = temp_test_dir("clean_quit_retry");
        let logger = Arc::new(Logger::open(&dir).unwrap());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (pool, _journal, _ddc, _, _gate) = make_test_pool(&dir, clock.clone(), logger.clone());
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut runtime = MonitorRuntime::with_test_channel(
            pool,
            tx,
            clock,
            Some(false),
            logger.clone(),
            Box::new(|_, _| EffectiveLockTimeout::Never),
        );
        let mut state = CoreState::new(Some(false), false);
        for ui_exited in [false, true] {
            let mut attempt = 0usize;
            let reply = state
                .quit
                .request_pipe(
                    QuitParams {
                        require_clean: true,
                        installer_stop: true,
                    },
                    |id| {
                        attempt = id;
                        true
                    },
                )
                .unwrap();
            assert!(state.quit.begin_run(attempt));
            drop(reply.flush_guard);
            let mut handoff = NoKeepAwakeHandoff;
            let action = run_quit(&mut state, &mut runtime, &logger, &mut handoff, || {
                ui_exited
            });
            let done = reply.receiver.borrow().unwrap();
            let outcome = done.outcome;
            assert_eq!(done.exiting, ui_exited);
            assert_eq!(outcome.ui_exited, ui_exited);
            assert_eq!(outcome.restoration, Restoration::NoneOwned);
            if ui_exited {
                assert_eq!(action, EventAction::Quit);
                assert_eq!(state.stop_reason(), "wm_close");
            } else {
                assert_eq!(action, EventAction::Continue);
                assert!(state.stop_reason.is_none());
                assert!(!state.quit.quitting());
            }
        }
        drop(runtime);
        drop(logger);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn tray_quit_uses_the_close_dispatch_and_restores_an_owned_monitor() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::VCP_POWER_ON;
        use crate::monitors::policy::{EffectiveLockTimeout, OffTrigger};
        use crate::tray::{Badge, MenuAction};
        use std::sync::{Arc, mpsc};

        let dir = temp_test_dir("tray_quit");
        let logger = Arc::new(Logger::open(&dir).unwrap());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (pool, journal, ddc, _, _gate) = make_test_pool(&dir, clock.clone(), logger.clone());
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert!(!journal.entries().is_empty());

        let (tx, _rx) = mpsc::channel();
        let mut runtime = MonitorRuntime::with_test_channel(
            pool.clone(),
            tx,
            clock,
            Some(false),
            logger.clone(),
            Box::new(|_, _| EffectiveLockTimeout::Never),
        );
        let mut state = CoreState::new(Some(false), false);
        let tray = state.tray_state(pool.tray_status());
        assert_eq!(tray.badge, Badge::None);
        let (action, commands) = dispatch_observation(
            &mut state,
            &mut runtime,
            &logger,
            MenuAction::Quit.observation().unwrap(),
        );
        assert_eq!(action, EventAction::Quit);
        assert!(commands.is_empty());
        assert_eq!(state.stop_reason(), "wm_close");
        assert!(
            ddc.calls()
                .iter()
                .any(|call| call.kind == "set" && call.value == Some(VCP_POWER_ON))
        );
        assert!(journal.entries().is_empty());
        drop(runtime);
        drop(pool);
        drop(journal);
        drop(logger);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_install_drain_fence_starts_no_new_monitor_job() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::policy::{EffectiveLockTimeout, OffTrigger};
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc;
        let dir = temp_test_dir("install_drain_fence");
        let logger = Arc::new(Logger::open(&dir).unwrap());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (pool, _journal, _ddc, _, _gate) = make_test_pool(&dir, clock.clone(), logger.clone());
        let (tx, rx) = mpsc::channel();
        let mut runtime = MonitorRuntime::with_test_channel(
            pool,
            tx,
            clock,
            Some(false),
            logger.clone(),
            Box::new(|_, _| EffectiveLockTimeout::Never),
        );
        let mut state = CoreState::new(Some(false), false);
        let off = Observation::DisplayState(DisplayState::Off);

        // ADR 0038 §3 Phase 1 step 5: while an install drains, no DDC/CI job starts.
        runtime.set_update_draining(Arc::new(AtomicBool::new(true)));
        let (_, commands) = dispatch_observation(&mut state, &mut runtime, &logger, off);
        assert!(commands.is_empty());
        assert!(rx.try_recv().is_err());

        // The same observation outside the drain asks for the off job.
        runtime.set_update_draining(Arc::new(AtomicBool::new(false)));
        let _ = dispatch_observation(&mut state, &mut runtime, &logger, off);
        assert!(matches!(
            rx.try_recv(),
            Ok(CoordinatorJob::RequestOff {
                trigger: OffTrigger::DisplayOff
            })
        ));
        drop(runtime);
        drop(logger);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn suspend_then_resume_automatic_without_display_state_does_not_wake_monitors() {
        use crate::clock::test_support::FakeClock;
        use crate::journal::model::{
            Confidence, EntryPhase, JournalEntry, MutationKind, Operation, PolicyLayer,
        };
        use crate::monitors::policy::{EffectiveLockTimeout, TimeoutSource};
        use crate::platform::window::WindowObserver;
        use std::sync::Arc;

        const MON_A: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let dir = temp_test_dir("resume_auto_unknown_ds");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (pool, journal, ddc, _, _gate) =
            make_test_pool(&dir, Arc::clone(&clock), Arc::clone(&logger));

        journal
            .persist_intent(
                JournalEntry {
                    record_id: "rec-suspend-1".to_string(),
                    resource_id: MON_A.to_string(),
                    kind: MutationKind::MonitorDdcPower,
                    policy_layer: PolicyLayer::TierPolicy,
                    operation: Operation::Off,
                    command_sent: 5,
                    value_before: Some(1),
                    observed_state: Some(4),
                    phase: EntryPhase::Applied,
                    confidence: Confidence::Presumed,
                    generation: 2,
                    updated_at_utc: "2024-02-29T12:00:00.000Z".to_string(),
                    missing_since_utc: None,
                    unseen_startups: 0,
                    connection: None,
                },
                &logger,
            )
            .expect("seed journal");

        let (tx, rx) = std::sync::mpsc::channel();
        let mut core = CoreState::new(Some(false), false);
        let mut runtime = MonitorRuntime::with_test_channel(
            Arc::clone(&pool),
            tx,
            clock,
            Some(false),
            Arc::clone(&logger),
            Box::new(|_, _| EffectiveLockTimeout::Seconds {
                seconds: 60,
                source: TimeoutSource::ConsoleLock,
            }),
        );

        core.handle_observation(&logger, Observation::Suspend);
        runtime.on_observation(&logger, &core, Observation::Suspend);
        assert_eq!(runtime.cached_display_state, None);

        core.handle_observation(&logger, Observation::ResumeAutomatic);
        runtime.on_observation(&logger, &core, Observation::ResumeAutomatic);

        match rx.try_recv().expect("ResumeReconcile job") {
            CoordinatorJob::ResumeReconcile {
                is_system_resume,
                display_state,
            } => {
                assert!(!is_system_resume);
                assert_eq!(display_state, None);
                pool.refresh_discovery_and_reconcile(Some(false), display_state, false, None);
                pool.wait_idle_for_test();
                assert_eq!(ddc.write_count(), 0);
            }
            _ => panic!("expected ResumeReconcile"),
        }

        // ResumeSystem without DisplayState callback still restores unlocked monitors.
        core.handle_observation(&logger, Observation::ResumeSystem);
        runtime.on_observation(&logger, &core, Observation::ResumeSystem);
        match rx.try_recv().expect("ResumeSystem job") {
            CoordinatorJob::ResumeReconcile {
                is_system_resume,
                display_state,
            } => {
                assert!(is_system_resume);
                assert_eq!(display_state, Some(DisplayState::On));
            }
            _ => panic!("expected ResumeReconcile"),
        }

        drop(runtime);
        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn unlock_and_lock_arm_and_cancel_the_restore_timer() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::policy::{EffectiveLockTimeout, OffTrigger};
        use crate::platform::window::{TIMER_ID_RESTORE_FOLLOWUP, WindowCommand, WindowObserver};
        use std::sync::Arc;

        let dir = temp_test_dir("restore_timer");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (pool, journal, ddc, _, _gate) = make_test_pool(&dir, clock.clone(), logger.clone());
        pool.request_off_managed(OffTrigger::LockDeadline);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 1);
        journal
            .mutate_batch(
                |entries| {
                    entries[0].resource_id = "DISPLAY#ABC1234#missing_test_interface".to_string();
                    true
                },
                &logger,
            )
            .unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        let mut core = CoreState::new(Some(true), false);
        let mut runtime = MonitorRuntime::with_test_channel(
            pool.clone(),
            tx,
            clock.clone(),
            Some(true),
            logger.clone(),
            Box::new(|_, _| EffectiveLockTimeout::Never),
        );
        dispatch_observation(
            &mut core,
            &mut runtime,
            &logger,
            Observation::SessionUnlock { session_id: 1 },
        );
        let CoordinatorJob::RequestRestore {
            at_lock_screen: false,
        } = rx.try_recv().unwrap()
        else {
            panic!("unlock must request restore");
        };
        pool.request_restore_with_followups(false);
        pool.wait_idle_for_test();
        assert_eq!(
            runtime.on_sync_restore_timer(),
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_RESTORE_FOLLOWUP,
                delay_ms: 2_000,
            }]
        );

        clock.advance_ms(2_000);
        dispatch_observation(
            &mut core,
            &mut runtime,
            &logger,
            Observation::RestoreFollowupTimeout,
        );
        assert!(matches!(
            rx.try_recv().unwrap(),
            CoordinatorJob::RunRestoreFollowups
        ));
        pool.run_due_restore_followups();
        pool.wait_idle_for_test();
        assert_eq!(
            runtime.on_sync_restore_timer(),
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_RESTORE_FOLLOWUP,
                delay_ms: 3_000,
            }]
        );

        dispatch_observation(
            &mut core,
            &mut runtime,
            &logger,
            Observation::SessionLock { session_id: 1 },
        );
        assert!(matches!(
            rx.try_recv().unwrap(),
            CoordinatorJob::CancelRestoreFollowups
        ));
        pool.cancel_restore_followups();
        assert_eq!(
            runtime.on_sync_restore_timer(),
            vec![WindowCommand::CancelTimer {
                id: TIMER_ID_RESTORE_FOLLOWUP,
            }]
        );
        assert_eq!(ddc.write_count(), 1);

        drop(runtime);
        drop(pool);
        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn lock_and_unlock_recheck_the_console_first_and_only_while_it_is_lost() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::policy::{EffectiveLockTimeout, SessionAuth};
        use std::sync::Arc;

        let dir = temp_test_dir("recheck_lost_console");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let (pool, _journal, _ddc, _, _gate) = make_test_pool(&dir, clock.clone(), logger.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let mut core = CoreState::new(Some(true), false);
        let mut runtime = MonitorRuntime::with_test_channel(
            pool.clone(),
            tx,
            clock,
            Some(true),
            logger.clone(),
            Box::new(|_, _| EffectiveLockTimeout::Never),
        );
        for lost in [false, true] {
            pool.update_auth(SessionAuth {
                own_session_id: Some(1),
                active_console_session_id: Some(if lost { 2 } else { 1 }),
                remote_or_disconnected: lost,
                foreign_console_unreadable: false,
            });
            for observation in [
                Observation::SessionUnlock { session_id: 1 },
                Observation::SessionLock { session_id: 1 },
            ] {
                dispatch_observation(&mut core, &mut runtime, &logger, observation);
                let jobs: Vec<_> = rx.try_iter().collect();
                let rechecks = jobs
                    .iter()
                    .filter(|job| matches!(job, CoordinatorJob::RecheckLostConsole { .. }))
                    .count();
                assert_eq!(rechecks, usize::from(lost));
                assert_eq!(jobs.len(), 1 + usize::from(lost));
                assert_eq!(
                    matches!(jobs[0], CoordinatorJob::RecheckLostConsole { .. }),
                    lost
                );
            }
        }

        drop(runtime);
        drop(pool);
        drop(logger);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn return_burst_permutations_preserve_in_flight_restore_and_retained_terminal_check() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::ddc::{DdcError, test_support::FakeMonitorBehavior};
        use crate::monitors::discovery::test_support::FakeDiscovery;
        use crate::monitors::identity::DiscoverySnapshot;
        use crate::monitors::policy::{EffectiveLockTimeout, OffTrigger};
        use crate::tray::MonitorAlertKind;
        use std::sync::{Arc, mpsc};

        let events = [
            Observation::UserPresence(UserPresence::Present),
            Observation::SessionUnlock { session_id: 1 },
            Observation::DisplayState(DisplayState::On),
        ];
        for (case, order) in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ]
        .into_iter()
        .enumerate()
        {
            let dir = temp_test_dir(&format!("restore_burst_{case}"));
            let logger = Arc::new(Logger::open(&dir).unwrap());
            let clock = Arc::new(FakeClock::new(1_709_210_096_789));
            let (pool, journal, ddc, discovery, _gate) =
                make_test_pool(&dir, clock.clone(), logger.clone());
            pool.request_off_managed(OffTrigger::DisplayOff);
            pool.wait_idle_for_test();
            let monitor = journal.entries()[0].resource_id.clone();
            discovery.set_snapshot(DiscoverySnapshot::default());

            let (tx, rx) = mpsc::channel();
            let mut core = CoreState::new(Some(false), false);
            let mut runtime = MonitorRuntime::with_test_channel(
                pool.clone(),
                tx,
                clock.clone(),
                Some(false),
                logger.clone(),
                Box::new(|_, _| EffectiveLockTimeout::Never),
            );
            let mut dispatch_return = |event| {
                dispatch_observation(&mut core, &mut runtime, &logger, event);
                let CoordinatorJob::RequestRestore { at_lock_screen } = rx.try_recv().unwrap()
                else {
                    panic!("expected a return request");
                };
                pool.request_restore_with_followups(at_lock_screen);
            };
            dispatch_return(events[order[0]]);
            pool.wait_idle_for_test();
            discovery.set_snapshot(DiscoverySnapshot {
                monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", &monitor)],
                ..DiscoverySnapshot::default()
            });
            ddc.set_monitor(
                &monitor,
                FakeMonitorBehavior {
                    vcp_0xd6: 5,
                    read_result_override: Some(Err(DdcError::DeviceNotFound)),
                    ..FakeMonitorBehavior::default()
                },
            );
            ddc.block_writes_for(&monitor);
            clock.advance_ms(2_000);
            pool.run_due_restore_followups();
            ddc.wait_until_write_entered(&monitor);
            discovery.set_snapshot(DiscoverySnapshot::default());
            for index in order {
                dispatch_return(events[index]);
            }
            assert_eq!(pool.next_restore_followup_delay(), Some(3_000));
            clock.advance_ms(3_000);
            pool.run_due_restore_followups();
            clock.advance_ms(10_000);
            pool.run_due_restore_followups();
            let retained = pool
                .next_restore_followup_delay()
                .expect("terminal grace deadline");
            for index in order {
                dispatch_return(events[index]);
            }
            assert_eq!(pool.next_restore_followup_delay(), Some(retained));
            ddc.release_writes_for(&monitor);
            pool.wait_idle_for_test();
            assert_eq!(pool.next_restore_followup_delay(), None);
            assert_eq!(pool.tray_status().alerts[0].kind, MonitorAlertKind::Lost);
            assert_eq!(ddc.write_count(), 2);
            drop(runtime);
            drop(pool);
            drop(journal);
            drop(logger);
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[cfg(windows)]
    #[test]
    fn ac_dc_change_while_locked_rearms_lock_timer_with_remaining_delay() {
        use crate::clock::test_support::FakeClock;
        use crate::monitors::policy::{EffectiveLockTimeout, TimeoutSource};
        use crate::platform::window::{TIMER_ID_LOCK_DEADLINE, WindowCommand, WindowObserver};
        use std::sync::Arc;

        let dir = temp_test_dir("acdc_lock_timer");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        clock.advance_ms(1_000);
        let (pool, _journal, _ddc, _, _gate) =
            make_test_pool(&dir, Arc::clone(&clock), Arc::clone(&logger));

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut core = CoreState::new(Some(false), false);
        core.handle_observation(&logger, Observation::PowerSource(PowerSource::Ac));

        let mut runtime = MonitorRuntime::with_test_channel(
            pool,
            tx,
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            Some(false),
            Arc::clone(&logger),
            Box::new(|ps, _| match ps {
                Some(PowerSource::Dc | PowerSource::ShortTerm) => EffectiveLockTimeout::Seconds {
                    seconds: 45,
                    source: TimeoutSource::ConsoleLock,
                },
                _ => EffectiveLockTimeout::Seconds {
                    seconds: 60,
                    source: TimeoutSource::ConsoleLock,
                },
            }),
        );

        // Lock on AC: timeout=60s, lead=10s -> full delay=50_000 ms.
        core.handle_observation(&logger, Observation::SessionLock { session_id: 1 });
        let cmds =
            runtime.on_observation(&logger, &core, Observation::SessionLock { session_id: 1 });
        assert_eq!(
            cmds,
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_LOCK_DEADLINE,
                delay_ms: 50_000,
            }]
        );

        // 20 seconds elapse while locked, then power switches to DC (timeout=45s, delay=35_000 ms).
        // Remaining delay must be 35_000 - 20_000 = 15_000 ms (not restarted at 35_000 ms).
        clock.advance_ms(20_000);
        core.handle_observation(&logger, Observation::PowerSource(PowerSource::Dc));
        let dc_cmds =
            runtime.on_observation(&logger, &core, Observation::PowerSource(PowerSource::Dc));
        assert_eq!(
            dc_cmds,
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_LOCK_DEADLINE,
                delay_ms: 15_000,
            }]
        );

        // 20 more seconds elapse (total elapsed=40_000 ms) and power switches back to AC (delay=50_000 ms).
        // Remaining delay must be 50_000 - 40_000 = 10_000 ms.
        clock.advance_ms(20_000);
        core.handle_observation(&logger, Observation::PowerSource(PowerSource::Ac));
        let ac_cmds =
            runtime.on_observation(&logger, &core, Observation::PowerSource(PowerSource::Ac));
        assert_eq!(
            ac_cmds,
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_LOCK_DEADLINE,
                delay_ms: 10_000,
            }]
        );

        // Unlock clears lock timestamp, so a subsequent lock arms the full 50_000 ms again.
        core.handle_observation(&logger, Observation::SessionUnlock { session_id: 1 });
        runtime.on_observation(&logger, &core, Observation::SessionUnlock { session_id: 1 });
        clock.advance_ms(5_000);
        core.handle_observation(&logger, Observation::SessionLock { session_id: 1 });
        let relock_cmds =
            runtime.on_observation(&logger, &core, Observation::SessionLock { session_id: 1 });
        assert_eq!(
            relock_cmds,
            vec![WindowCommand::ArmTimer {
                id: TIMER_ID_LOCK_DEADLINE,
                delay_ms: 50_000,
            }]
        );

        drop(runtime);
        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue17_core_startup_waits_for_cli_config_lock_or_fails_closed() {
        use crate::gate::ConfigLock as _;
        use crate::gate::test_support::FakeConfigLock;
        use crate::monitors::config::MonitorsConfig;
        use crate::monitors::policy::MonitorInstanceSettings;

        const MON_A: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let dir = temp_test_dir("config_lock_startup");
        let config_path = dir.join("monitors.json");
        let logger = Logger::open(&dir).expect("open logger");
        let lock = FakeConfigLock::new();

        // 1. CLI holds exclusive lock briefly while updating config, then releases it within budget.
        let exclusive = lock.try_acquire_exclusive().expect("cli exclusive lock");
        let path_bg = config_path.clone();
        let writer_thread = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(35));
            let mut cfg = MonitorsConfig::default();
            cfg.set(
                MON_A,
                MonitorInstanceSettings {
                    opted_in: true,
                    wake_at_lock_screen: true,
                },
            );
            cfg.save(&path_bg).expect("save post-edit config");
            drop(exclusive);
        });

        let (lease, cfg) = load_monitors_config_shared_locked(&lock, &config_path, 500, &logger);
        writer_thread.join().expect("join cli writer");
        assert!(lease.is_some());
        assert!(cfg.settings_or_default(MON_A).opted_in);
        assert_eq!(lock.shared_count(), 1);
        assert!(lock.try_acquire_exclusive().is_err());
        drop(lease);
        assert_eq!(lock.shared_count(), 0);

        // 2. If exclusive lock remains held past budget, core fails closed to opted_in: false and
        //    logs monitor_config_lock_unavailable at error without reading monitors.json.
        let held_forever = lock.try_acquire_exclusive().expect("hold exclusive lock");
        let (lease_fail, cfg_fail) =
            load_monitors_config_shared_locked(&lock, &config_path, 30, &logger);
        assert!(lease_fail.is_none());
        assert!(!cfg_fail.settings_or_default(MON_A).opted_in);
        drop(held_forever);

        logger.flush();
        drop(logger);
        let log_txt = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(log_txt.contains(r#""event":"monitor_config_lock_unavailable""#));
        assert!(log_txt.contains(r#""level":"error""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn issue17_opt_out_and_restart_with_owned_off_retains_recovery_only_and_restores_without_new_off()
     {
        use crate::cli::update_opt_state_locked;
        use crate::clock::test_support::FakeClock;
        use crate::events::DisplayState;
        use crate::gate::MutationGate as _;
        use crate::gate::test_support::{FakeConfigLock, FakeGate};
        use crate::journal::model::EntryPhase;
        use crate::journal::store::JournalWriter;
        use crate::journal::store::test_support::FakeJournalFs;
        use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
        use crate::monitors::discovery::test_support::FakeDiscovery;
        use crate::monitors::identity::DiscoverySnapshot;
        use crate::monitors::policy::{OffTrigger, SessionAuth};
        use crate::monitors::quirks::QUIRKS_TABLE;
        use crate::workers::{DEFAULT_MAX_CONCURRENT_DDC, MonitorWorkerPool};
        use std::sync::Arc;

        const MON_A: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let dir = temp_test_dir("opt_out_restart_recovery");
        let config_path = dir.join("config").join("monitors.json");
        let config_lock = FakeConfigLock::new();
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jfs = Arc::new(FakeJournalFs::new());
        let gate = FakeGate::new();
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let auth = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };
        let jdir = dir.join("journal");

        // Offline --opt-in before Run 1.
        let (code_in, _) = update_opt_state_locked(
            Ok(false),
            &config_lock,
            &config_path,
            MON_A,
            true,
            Some(true),
            100,
        );
        assert_eq!(code_in, 0);

        // Run 1: loads config under shared lock and turns MON_A off.
        {
            let gate_lease = gate.try_acquire().expect("gate 1");
            let journal1 = Arc::new(JournalWriter::open(
                gate_lease,
                jdir.clone(),
                Some(1),
                jfs.clone(),
                clock.clone(),
                &logger,
            ));
            let (cfg_lease, cfg) =
                load_monitors_config_shared_locked(&config_lock, &config_path, 100, &logger);
            assert!(cfg_lease.is_some());
            let pool1 = MonitorWorkerPool::with_options(
                auth,
                journal1.clone(),
                ddc.clone(),
                discovery.clone(),
                clock.clone(),
                logger.clone(),
                DEFAULT_MAX_CONCURRENT_DDC,
                QUIRKS_TABLE,
                0,
            );
            for (rid, settings) in cfg.iter() {
                pool1.set_instance_settings(rid, settings);
            }
            let _ = pool1.refresh_discovery_only();
            pool1.request_off_managed(OffTrigger::DisplayOff);
            pool1.wait_idle_for_test();
            assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(5));
            assert_eq!(journal1.entries().len(), 1);
            drop(cfg_lease);
        }

        // Offline --opt-out before Run 2.
        let (code_out, _) = update_opt_state_locked(
            Ok(false),
            &config_lock,
            &config_path,
            MON_A,
            false,
            None,
            100,
        );
        assert_eq!(code_out, 0);

        // Run 2: loads opted_in=false under shared lock; preexisting Off becomes recovery_only
        // while locked, restores to On on unlock, and never issues a new Off.
        {
            let gate_lease = gate.try_acquire().expect("gate 2");
            let journal2 = Arc::new(JournalWriter::open(
                gate_lease,
                jdir,
                Some(1),
                jfs,
                clock.clone(),
                &logger,
            ));
            let (cfg_lease, cfg) =
                load_monitors_config_shared_locked(&config_lock, &config_path, 100, &logger);
            assert!(cfg_lease.is_some());
            assert!(!cfg.settings_or_default(MON_A).opted_in);
            let pool2 = MonitorWorkerPool::with_options(
                auth,
                journal2.clone(),
                ddc.clone(),
                discovery,
                clock,
                logger.clone(),
                DEFAULT_MAX_CONCURRENT_DDC,
                QUIRKS_TABLE,
                0,
            );
            for (rid, settings) in cfg.iter() {
                pool2.set_instance_settings(rid, settings);
            }
            let writes_before = ddc.write_count();
            pool2.refresh_discovery_and_reconcile(Some(true), Some(DisplayState::Off), true, None);
            assert_eq!(ddc.write_count(), writes_before);
            assert_eq!(journal2.entries()[0].phase, EntryPhase::RecoveryOnly);

            pool2.refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
            pool2.wait_idle_for_test();
            assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(1));
            assert!(journal2.entries().is_empty());

            // Subsequent DisplayOff with opted_in=false performs zero new Off writes.
            let writes_after_restore = ddc.write_count();
            pool2.request_off_managed(OffTrigger::DisplayOff);
            pool2.wait_idle_for_test();
            assert_eq!(ddc.write_count(), writes_after_restore);
            drop(cfg_lease);
        }

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn pr92_dispatch_end_session_true_with_contended_logger_and_blocked_ddc_returns_promptly_and_preserves_journal()
     {
        use crate::clock::test_support::FakeClock;
        use crate::gate::MutationGate as _;
        use crate::gate::test_support::FakeGate;
        use crate::journal::codec::parse_journal;
        use crate::journal::store::{JournalWriter, RealJournalFs};
        use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
        use crate::monitors::discovery::test_support::FakeDiscovery;
        use crate::monitors::identity::DiscoverySnapshot;
        use crate::monitors::policy::{MonitorInstanceSettings, OffTrigger, SessionAuth};
        use crate::monitors::quirks::QUIRKS_TABLE;
        use crate::workers::{DEFAULT_MAX_CONCURRENT_DDC, MonitorWorkerPool};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        const MON_A: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let dir = temp_test_dir("pr92_dispatch_end_session");
        let jdir = dir.join("journal");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire fake gate");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            Arc::new(RealJournalFs),
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let auth = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };
        let pool = Arc::new(MonitorWorkerPool::with_options(
            auth,
            Arc::clone(&journal),
            Arc::clone(&ddc) as Arc<dyn crate::monitors::ddc::DdcBackend>,
            discovery,
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            Arc::clone(&logger),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        ));
        pool.set_instance_settings(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        let _ = pool.refresh_discovery_only();
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 1);

        // Start a restore worker that blocks inside DDC while holding an unresolved journal entry.
        ddc.block_writes_for(MON_A);
        pool.request_restore_owned(false);
        ddc.wait_until_write_entered(MON_A);
        assert!(pool.is_worker_running(MON_A));

        let mut core = CoreState::new(Some(false), false);
        let mut runtime = MonitorRuntime::new(
            Arc::clone(&pool),
            Some(1),
            Some(false),
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            Arc::clone(&logger),
        );
        let flags = map_end_session_flags(0x8000_0000);

        let (action, cmds, elapsed) = {
            let _held_log = logger.lock_for_test();
            let t0 = Instant::now();
            let (action, cmds) = dispatch_observation(
                &mut core,
                &mut runtime,
                &logger,
                Observation::EndSession {
                    ending: true,
                    flags,
                },
            );
            (action, cmds, t0.elapsed())
        };

        assert!(
            elapsed < Duration::from_millis(3_000),
            "dispatch_observation exceeded bounded shutdown margin: {elapsed:?}"
        );
        assert_eq!(action, EventAction::Quit);
        assert!(cmds.is_empty());
        assert_eq!(core.stop_reason(), "end_session");
        assert!(core.is_end_session_ending());
        assert_eq!(logger.dropped_lines(), 0);

        // Subsequent log_stop is a no-op; no EndSession(true) or stop lines were written.
        core.log_stop(&logger);
        logger.flush();
        let log_txt = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(!log_txt.contains(r#""event":"end_session""#));
        assert!(!log_txt.contains(r#""event":"stop""#));
        assert!(!log_txt.contains(r#""ending":true"#));

        // Unresolved durable journal evidence remains preserved on disk.
        let journal_txt = fs::read_to_string(jdir.join("session-1.json")).expect("read journal");
        let parsed = parse_journal(&journal_txt).expect("valid journal json");
        assert!(parsed.entries.iter().any(|e| {
            e.resource_id.eq_ignore_ascii_case(MON_A) && e.phase.authorizes_automatic_restore()
        }));

        ddc.release_writes_for(MON_A);
        pool.wait_idle_for_test();
        drop(runtime);
        drop(pool);
        drop(journal);
        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn refused_clean_quit_preserves_keep_awake_generation_and_calls_handoff_hooks() {
        use crate::platform::window::{WindowNotifier, WindowObserver};
        use crate::quit::{MonitorOutcome, QuitParams, Restoration};

        struct FakeObs {
            outcome: Restoration,
            committed: bool,
            refused: bool,
            user_quit: bool,
        }
        impl WindowObserver for FakeObs {
            fn on_window_ready(
                &mut self,
                _: &Logger,
                _: bool,
                _: WindowNotifier,
            ) -> Vec<crate::platform::window::WindowCommand> {
                Vec::new()
            }
            fn on_observation(
                &mut self,
                _: &Logger,
                _: &CoreState,
                _: Observation,
            ) -> Vec<crate::platform::window::WindowCommand> {
                Vec::new()
            }
            fn on_sync_lock_timer(
                &mut self,
                _: &Logger,
                _: &CoreState,
            ) -> Vec<crate::platform::window::WindowCommand> {
                Vec::new()
            }
            fn on_sync_restore_timer(&mut self) -> Vec<crate::platform::window::WindowCommand> {
                Vec::new()
            }
            fn on_end_session_true(&mut self, _: &Logger) {}
            fn on_explicit_quit(&mut self, _: &Logger) -> MonitorOutcome {
                MonitorOutcome {
                    restoration: self.outcome,
                    unresolved_records: 0,
                    workers_in_flight: 0,
                }
            }
            fn on_quit_refused(&mut self) {
                self.refused = true;
            }
            fn on_quit_commit(&mut self) {
                self.committed = true;
            }
            fn on_user_quit(&mut self) {
                self.user_quit = true;
            }
        }
        struct RecordingHook(Vec<&'static str>);
        impl KeepAwakeQuitHook for RecordingHook {
            fn on_stop(&mut self, _active: bool) {
                self.0.push("stop");
            }
            fn on_refused(&mut self) {
                self.0.push("refused");
            }
        }

        let dir = temp_test_dir("quit_refusal_gen");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));

        // 1. Refused clean quit preserves keep_awake_write_generation and toggle failure flag.
        let mut core = CoreState::new(Some(false), false);
        core.keep_awake_write_generation = 7;
        core.keep_awake_toggle_failed = true;
        let _ticket = core
            .quit
            .request_pipe(
                QuitParams {
                    require_clean: true,
                    installer_stop: false,
                },
                |_| true,
            )
            .unwrap();
        assert!(core.quit.begin_run(1));
        let mut obs = FakeObs {
            outcome: Restoration::Complete,
            committed: false,
            refused: false,
            user_quit: false,
        };
        let mut hook = RecordingHook(Vec::new());
        assert_eq!(
            run_quit(&mut core, &mut obs, &logger, &mut hook, || false),
            EventAction::Continue
        );
        assert_eq!(core.keep_awake_write_generation, 7);
        assert!(core.keep_awake_toggle_failed);
        assert_eq!(hook.0, ["stop", "refused"]);
        assert!(obs.refused);
        assert!(!obs.committed);
        assert!(!obs.user_quit);

        // 2. Committed user quit calls on_user_quit + on_quit_commit; installer_stop skips on_user_quit.
        for (installer_stop, expect_user_quit) in [(false, true), (true, false)] {
            let mut core = CoreState::new(Some(false), false);
            let _ticket = core
                .quit
                .request_pipe(
                    QuitParams {
                        require_clean: true,
                        installer_stop,
                    },
                    |_| true,
                )
                .unwrap();
            assert!(core.quit.begin_run(1));
            let mut obs = FakeObs {
                outcome: Restoration::NoneOwned,
                committed: false,
                refused: false,
                user_quit: false,
            };
            let mut hook = RecordingHook(Vec::new());
            assert_eq!(
                run_quit(&mut core, &mut obs, &logger, &mut hook, || true),
                EventAction::Quit
            );
            assert_eq!(hook.0, ["stop"]);
            assert!(!obs.refused);
            assert!(obs.committed);
            assert_eq!(obs.user_quit, expect_user_quit);
        }

        // 3. ADR 0038 §3: a tray Quit that wins over the updater restores the lighting through
        // the commit the updater's handoff uses; an unclassified WM_CLOSE does not.
        for (req, expect_user_quit) in [
            (crate::quit::QuitRequest::tray_quit(), true),
            (crate::quit::QuitRequest::unclassified_wm_close(), false),
        ] {
            let mut core = CoreState::new(Some(false), false);
            let _wait = core.quit.request_updater(false, |_| true).unwrap();
            let _ = core.quit.admit_local(req);
            assert!(core.quit.begin_run(1));
            let decision = core.quit.decide(
                MonitorOutcome {
                    restoration: Restoration::Incomplete,
                    unresolved_records: 1,
                    workers_in_flight: 0,
                }
                .with_ui(true),
            );
            assert!(decision.exit && decision.user_quit_joined);
            let mut obs = FakeObs {
                outcome: Restoration::NoneOwned,
                committed: false,
                refused: false,
                user_quit: false,
            };
            assert_eq!(
                commit_quit_exit(&mut core, &mut obs, &logger, decision),
                EventAction::Quit
            );
            assert!(obs.committed);
            assert_eq!(obs.user_quit, expect_user_quit);
        }

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    struct HungCoordinatorFixture {
        dir: PathBuf,
        jdir: PathBuf,
        logger: Arc<Logger>,
        journal: Arc<crate::journal::store::JournalWriter>,
        pool: Arc<crate::workers::MonitorWorkerPool>,
        _ddc: Arc<crate::monitors::ddc::test_support::FakeDdcBackend>,
        runtime: MonitorRuntime,
        gate: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
        released_rx: std::sync::mpsc::Receiver<()>,
    }

    #[cfg(windows)]
    fn setup_hung_coordinator_fixture(name: &str) -> HungCoordinatorFixture {
        use crate::clock::test_support::FakeClock;
        use crate::gate::MutationGate as _;
        use crate::gate::test_support::FakeGate;
        use crate::journal::store::{JournalWriter, RealJournalFs};
        use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
        use crate::monitors::discovery::test_support::FakeDiscovery;
        use crate::monitors::identity::DiscoverySnapshot;
        use crate::monitors::policy::{MonitorInstanceSettings, OffTrigger, SessionAuth};
        use crate::monitors::quirks::QUIRKS_TABLE;
        use crate::workers::{DEFAULT_MAX_CONCURRENT_DDC, MonitorWorkerPool};
        use std::sync::{Condvar, Mutex, mpsc};

        const MON_A: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let dir = temp_test_dir(name);
        let jdir = dir.join("journal");
        let logger = Arc::new(Logger::open(&dir).expect("open logger"));
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire fake gate");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            Arc::new(RealJournalFs),
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let auth = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };
        let pool = Arc::new(MonitorWorkerPool::with_options(
            auth,
            Arc::clone(&journal),
            Arc::clone(&ddc) as Arc<dyn crate::monitors::ddc::DdcBackend>,
            discovery,
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            Arc::clone(&logger),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        ));
        pool.set_instance_settings(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        let _ = pool.refresh_discovery_only();
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 1);

        // Return VCP_POWER_ON once the hung read is released so we verify abandonment fences
        // reconcile_with_snapshot from removing the journal entry.
        ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                read_result_override: Some(Ok(crate::monitors::VCP_POWER_ON)),
                ..FakeMonitorBehavior::default()
            },
        );
        let (entered_tx, entered_rx) = mpsc::channel();
        let (released_tx, released_rx) = mpsc::channel();
        let gate_pair = Arc::new((Mutex::new(false), Condvar::new()));
        let hook_gate = Arc::clone(&gate_pair);
        ddc.before_next_read(Box::new(move || {
            let _ = entered_tx.send(());
            let (mu, cv) = &*hook_gate;
            let mut released = mu.lock().unwrap_or_else(|p| p.into_inner());
            while !*released {
                released = cv.wait(released).unwrap_or_else(|p| p.into_inner());
            }
            let _ = released_tx.send(());
        }));

        let runtime = MonitorRuntime::new(
            Arc::clone(&pool),
            Some(1),
            Some(false),
            Arc::clone(&clock) as Arc<dyn crate::clock::Clock>,
            Arc::clone(&logger),
        );
        runtime.send(CoordinatorJob::DisplayChangeReconcile {
            locked: Some(false),
            display_state: DisplayState::On,
        });
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("coordinator entered hung DDC read");

        HungCoordinatorFixture {
            dir,
            jdir,
            logger,
            journal,
            pool,
            _ddc: ddc,
            runtime,
            gate: gate_pair,
            released_rx,
        }
    }

    #[cfg(windows)]
    #[test]
    fn shutdown_false_bounds_stalled_coordinator_and_preserves_journal() {
        use crate::journal::codec::parse_journal;
        use std::time::{Duration, Instant};

        let HungCoordinatorFixture {
            dir,
            jdir,
            logger,
            journal,
            pool,
            _ddc,
            mut runtime,
            gate,
            released_rx,
        } = setup_hung_coordinator_fixture("shutdown_false_hung_coord");

        let t0 = Instant::now();
        let clean = runtime.shutdown(false);
        let elapsed = t0.elapsed();

        assert!(
            elapsed < Duration::from_secs(5),
            "shutdown(false) blocked behind hung DDC read: {elapsed:?}"
        );
        assert!(!clean);
        assert!(pool.is_coordinator_abandoned());

        // Calling shutdown again is idempotent and does not log a duplicate warning.
        assert!(!runtime.shutdown(false));

        logger.flush();
        let log_txt = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert_eq!(
            log_txt.matches("coordinator_abandoned_at_exit").count(),
            1,
            "expected exactly one coordinator_abandoned_at_exit warning: {log_txt}"
        );

        let journal_txt = fs::read_to_string(jdir.join("session-1.json")).expect("read journal");
        let parsed = parse_journal(&journal_txt).expect("valid journal json");
        assert_eq!(parsed.entries.len(), 1);

        // Unblock the hung DDC read returning On and confirm the fenced coordinator leaves the
        // journal record intact.
        {
            let (mu, cv) = &*gate;
            *mu.lock().unwrap_or_else(|p| p.into_inner()) = true;
            cv.notify_all();
        }
        released_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("read released");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(journal.entries().len(), 1);
        let journal_txt = fs::read_to_string(jdir.join("session-1.json")).expect("read journal");
        let parsed = parse_journal(&journal_txt).expect("valid journal json");
        assert_eq!(parsed.entries.len(), 1);

        drop(runtime);
        drop(pool);
        drop(journal);
        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn shutdown_true_returns_promptly_without_blocking_on_hung_coordinator() {
        use crate::journal::codec::parse_journal;
        use std::time::{Duration, Instant};

        let HungCoordinatorFixture {
            dir,
            jdir,
            logger,
            journal,
            pool,
            _ddc,
            mut runtime,
            gate,
            released_rx,
        } = setup_hung_coordinator_fixture("shutdown_true_hung_coord");

        let (clean, elapsed) = {
            let _held_log = logger.lock_for_test();
            let t0 = Instant::now();
            let clean = runtime.shutdown(true);
            (clean, t0.elapsed())
        };

        assert!(
            elapsed < Duration::from_millis(500),
            "shutdown(true) blocked behind hung DDC read: {elapsed:?}"
        );
        assert!(!clean);
        assert!(pool.is_coordinator_abandoned());

        logger.flush();
        let log_txt = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(!log_txt.contains("coordinator_abandoned_at_exit"));

        let journal_txt = fs::read_to_string(jdir.join("session-1.json")).expect("read journal");
        let parsed = parse_journal(&journal_txt).expect("valid journal json");
        assert_eq!(parsed.entries.len(), 1);

        {
            let (mu, cv) = &*gate;
            *mu.lock().unwrap_or_else(|p| p.into_inner()) = true;
            cv.notify_all();
        }
        released_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("read released");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(journal.entries().len(), 1);

        drop(runtime);
        drop(pool);
        drop(journal);
        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn shutdown_false_does_not_wait_for_a_held_log() {
        use std::time::{Duration, Instant};

        let mut fixture = setup_hung_coordinator_fixture("shutdown_false_held_log");
        let logger = Arc::clone(&fixture.logger);
        let (held, wait_held) = std::sync::mpsc::channel();
        let (release, wait_release) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let _log = logger.lock_for_test();
            held.send(()).expect("report the held log");
            let _ = wait_release.recv_timeout(Duration::from_secs(8));
        });
        wait_held.recv().expect("log held");

        let t0 = Instant::now();
        let clean = fixture.runtime.shutdown(false);
        let elapsed = t0.elapsed();
        let _ = release.send(());
        holder.join().expect("join the log holder");
        assert!(!clean);
        assert!(
            elapsed < COORDINATOR_SHUTDOWN_TIMEOUT + Duration::from_secs(2),
            "shutdown(false) waited for the log: {elapsed:?}"
        );

        let (mu, cv) = &*fixture.gate;
        *mu.lock().unwrap_or_else(|p| p.into_inner()) = true;
        cv.notify_all();
        fixture
            .released_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("read released");
    }
}
