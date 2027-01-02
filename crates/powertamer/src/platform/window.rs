//! Hidden top-level Win32 message window and notification loop.

use crate::autostart::{Action, Failure};
use crate::core::{CoreState, EventAction};
use crate::events::{
    Observation, map_console_display_state, map_end_session_flags, map_power_broadcast,
    map_power_source, map_user_presence, map_wts_session_change,
};
use crate::i18n::{LocalePreference, windows_ui_language};
use crate::keep_awake::PowerFailure;
use crate::log::{FieldValue, Logger};
use crate::pipe::real::{ApplyOutcome, Config, Pipe, SectionWindow};
pub use crate::platform::messages::{
    TIMER_ID_LEASE_STABILIZE, TIMER_ID_LOCK_DEADLINE, TIMER_ID_RESTORE_FOLLOWUP,
    TIMER_ID_STARTUP_RECONCILE,
};
use crate::platform::messages::{
    TIMER_ID_TRAY_MENU, WM_APP_APPLY_KEEP_AWAKE, WM_APP_AUTOSTART_CHANGED,
    WM_APP_KEEP_AWAKE_LANGUAGE, WM_APP_QUIT, WM_APP_SYNC_LOCK_TIMER, WM_APP_SYNC_RESTORE_TIMER,
    WM_APP_TRAY_APPEARANCE, WM_APP_TRAY_MENU_READY, WM_APP_TRAY_STATUS, WM_TRAY_CALLBACK,
};
use crate::platform::tray::{
    Adapter, MenuModel, MenuRequest, activates_icon, dismiss_menu, is_immersive_color_set,
    opens_menu,
};
use crate::tray::{
    AutostartItem, MenuAction, MonitorStatus, Presentation, Refresh, TrayState,
    autostart_failure_key,
};
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::OwnedSemaphorePermit;
use windows_sys::Win32::Foundation::{
    GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, SetLastError, TRUE, WPARAM,
};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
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
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, KillTimer, MSG,
    PBT_POWERSETTINGCHANGE, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SPI_SETHIGHCONTRAST, SetTimer, SetWindowLongPtrW, TranslateMessage,
    UnregisterClassW, WM_CANCELMODE, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ENDSESSION, WM_NCCREATE, WM_NCDESTROY, WM_POWERBROADCAST, WM_QUERYENDSESSION,
    WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
use windows_sys::core::GUID;

pub(crate) const WINDOW_CLASS_NAME: &str = "PowerTamerCoreWindow";
const TASKBAR_CREATED_MSG: &str = "TaskbarCreated";

// Give a responsive scheduler a chance to supply fresh state before showing the menu.
const TRAY_MENU_WAIT_MS: u32 = 500;

/// Thread-safe handle for posting wakeups back to the hidden window thread.
#[derive(Clone, Default)]
pub struct WindowNotifier {
    hwnd: Arc<AtomicUsize>,
    tray_status_pending: Arc<AtomicBool>,
    pending_locale: Arc<Mutex<Option<LocalePreference>>>,
    #[cfg(powertamer_mock)]
    mock_launch_notice: Arc<Mutex<Option<&'static str>>>,
}

impl WindowNotifier {
    fn set_hwnd(&self, hwnd: HWND) {
        self.hwnd.store(hwnd as usize, Ordering::Release);
    }

    fn clear(&self) {
        self.hwnd.store(0, Ordering::Release);
    }

    pub fn notify_sync_lock_timer(&self, logger: &Logger) {
        self.post(WM_APP_SYNC_LOCK_TIMER, logger);
    }

    pub fn notify_sync_restore_timer(&self, logger: &Logger) {
        self.post(WM_APP_SYNC_RESTORE_TIMER, logger);
    }

    pub fn notify_tray_status_changed(&self, logger: &Logger) {
        if !self.tray_status_pending.swap(true, Ordering::AcqRel)
            && !self.post(WM_APP_TRAY_STATUS, logger)
        {
            self.tray_status_pending.store(false, Ordering::Release);
        }
    }

    fn notify_locale_changed(&self, preference: LocalePreference, logger: &Logger) {
        *self.pending_locale.lock().unwrap() = Some(preference);
        self.post(WM_APP_KEEP_AWAKE_LANGUAGE, logger);
    }

    pub(crate) fn notify_quit(&self, attempt_id: usize, logger: &Logger) -> bool {
        self.post_with_wparam(WM_APP_QUIT, attempt_id, logger)
    }

    #[cfg(powertamer_mock)]
    fn notify_mock_launch_completed(&self, notice: Option<&'static str>, logger: &Logger) {
        *self.mock_launch_notice.lock().unwrap() = notice;
        self.notify_tray_status_changed(logger);
    }

    fn post(&self, message: u32, logger: &Logger) -> bool {
        self.post_with_wparam(message, 0, logger)
    }

    fn post_with_wparam(&self, message: u32, wparam: WPARAM, logger: &Logger) -> bool {
        let raw = self.hwnd.load(Ordering::Acquire);
        if raw == 0 {
            return false;
        }
        let hwnd = raw as HWND;
        // SAFETY: `hwnd` is a live top-level window handle until cleared before DestroyWindow.
        if unsafe { PostMessageW(hwnd, message, wparam, 0) } == 0 {
            // SAFETY: GetLastError has no preconditions.
            let err = unsafe { GetLastError() };
            let log = if matches!(message, WM_APP_SYNC_LOCK_TIMER | WM_APP_SYNC_RESTORE_TIMER) {
                Logger::warn
            } else {
                Logger::try_warn
            };
            log(
                logger,
                "post_message_failed",
                &[("error_code", FieldValue::U64(u64::from(err)))],
            );
            return false;
        }
        true
    }
}

type ApplyResult = Result<(), PowerFailure>;

#[derive(Default)]
enum ApplyPhase {
    #[default]
    Idle,
    Queued {
        enabled: bool,
    },
    Started {
        abandoned: bool,
    },
    Completed(ApplyResult),
}

#[derive(Default)]
struct ApplyState {
    ready: bool,
    generation: usize,
    phase: ApplyPhase,
}

#[derive(Default)]
struct ApplyQueue {
    state: Mutex<ApplyState>,
    changed: Condvar,
}

impl ApplyQueue {
    fn set_ready(&self, ready: bool) {
        self.state.lock().unwrap().ready = ready;
        self.changed.notify_all();
    }

    fn available(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.ready && matches!(state.phase, ApplyPhase::Idle)
    }

    fn request(
        &self,
        enabled: bool,
        budget: Duration,
        post: impl FnOnce(usize) -> bool,
    ) -> ApplyOutcome {
        let generation = {
            let mut state = self.state.lock().unwrap();
            if !state.ready || !matches!(state.phase, ApplyPhase::Idle) {
                return ApplyOutcome::NotApplied("keep_awake_apply_unavailable");
            }
            state.generation += 1;
            state.phase = ApplyPhase::Queued { enabled };
            state.generation
        };
        let posted = post(generation);
        let budget = if posted { budget } else { Duration::ZERO };
        let (mut state, _) = self
            .changed
            .wait_timeout_while(self.state.lock().unwrap(), budget, |state| {
                state.ready && !matches!(state.phase, ApplyPhase::Completed(_))
            })
            .unwrap();
        match state.phase {
            ApplyPhase::Completed(result) => {
                state.phase = ApplyPhase::Idle;
                ApplyOutcome::Completed(result)
            }
            ApplyPhase::Queued { .. } => {
                state.phase = ApplyPhase::Idle;
                ApplyOutcome::NotApplied(if posted && state.ready {
                    "keep_awake_apply_cancelled"
                } else {
                    "keep_awake_apply_unavailable"
                })
            }
            ApplyPhase::Started { .. } => {
                // Keep the native lane fenced until this generation publishes its observation.
                state.phase = ApplyPhase::Started { abandoned: true };
                ApplyOutcome::Uncertain(if state.ready {
                    "keep_awake_apply_timeout"
                } else {
                    "keep_awake_completion_lost"
                })
            }
            ApplyPhase::Idle => unreachable!("only the waiter can take its completion"),
        }
    }

    fn begin(&self, generation: usize) -> Option<bool> {
        let mut state = self.state.lock().unwrap();
        if state.ready
            && state.generation == generation
            && let ApplyPhase::Queued { enabled } = state.phase
        {
            state.phase = ApplyPhase::Started { abandoned: false };
            return Some(enabled);
        }
        None
    }

    fn finish(&self, generation: usize, result: ApplyResult) {
        let mut state = self.state.lock().unwrap();
        if state.generation == generation
            && let ApplyPhase::Started { abandoned } = state.phase
        {
            state.phase = if abandoned {
                ApplyPhase::Idle
            } else {
                ApplyPhase::Completed(result)
            };
            self.changed.notify_all();
        }
    }
}

type HandoffState = (
    Arc<Mutex<Option<crate::updater::lock::UpdateLease>>>,
    Arc<AtomicBool>,
);

/// Handoff to the window thread, which owns the resident power-request handle and tray.
pub(crate) struct KeepAwakeApply {
    quit: Arc<crate::quit::Coordinator>,
    notifier: WindowNotifier,
    queue: ApplyQueue,
    logger: Arc<Logger>,
    /// The updater's handoff, bound to the quit attempt that admitted it. Only the
    /// `WM_APP_QUIT` of that attempt runs it; a local stop never does (ADR 0038 §3).
    pending_updater: Mutex<Option<(usize, crate::updater::handoff::PendingUpdaterHandoff)>>,
    handoff_state: Mutex<Option<HandoffState>>,
}

impl KeepAwakeApply {
    pub(crate) fn new(quit: Arc<crate::quit::Coordinator>, logger: Arc<Logger>) -> Self {
        Self {
            quit,
            notifier: WindowNotifier::default(),
            queue: ApplyQueue::default(),
            logger,
            pending_updater: Mutex::new(None),
            handoff_state: Mutex::new(None),
        }
    }

    pub(crate) fn set_handoff_state(
        &self,
        lease_slot: Arc<Mutex<Option<crate::updater::lock::UpdateLease>>>,
        update_draining: Arc<AtomicBool>,
    ) {
        *self.handoff_state.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((lease_slot, update_draining));
    }

    fn handoff_state(&self) -> Option<HandoffState> {
        self.handoff_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn take_pending_updater(
        &self,
        attempt: usize,
    ) -> Option<crate::updater::handoff::PendingUpdaterHandoff> {
        let mut slot = self
            .pending_updater
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        // A payload of another attempt is stale: drop it, which closes its reply channel (the
        // updater reports `update_in_progress`) and releases its `staging.lock`.
        match slot.take() {
            Some((id, handoff)) if id == attempt => Some(handoff),
            _ => None,
        }
    }

    pub(crate) fn mark_ready(&self) {
        self.queue.set_ready(true);
    }

    fn close(&self) {
        self.queue.set_ready(false);
        self.notifier.clear();
    }
}

impl crate::updater::handoff::UpdaterQuitTrigger for KeepAwakeApply {
    fn request_updater_quit(
        &self,
        handoff: crate::updater::handoff::PendingUpdaterHandoff,
    ) -> Result<(), crate::updater::install::InstallRefusal> {
        let blocked_by = crate::updater::machine::blocked_by(handoff.target.gates());
        let swap_safe_only = handoff.swap_safe_only;
        let refusal = || crate::updater::install::InstallRefusal {
            error: crate::updater::manifest::UpdateError::InProgress,
            blocked_by: blocked_by.clone(),
            quit_outcome: None,
        };
        let mut pending = self
            .pending_updater
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if pending.is_some() {
            return Err(refusal());
        }
        // Store the payload with its attempt id before the message is posted, inside the
        // coordinator's admission, so the window thread can never see the message first.
        let mut handoff = Some(handoff);
        let posted = self.quit.request_updater(swap_safe_only, |attempt| {
            *pending = handoff.take().map(|handoff| (attempt, handoff));
            if self.notifier.notify_quit(attempt, &self.logger) {
                true
            } else {
                *pending = None;
                false
            }
        });
        if posted.is_err() {
            *pending = None;
            return Err(refusal());
        }
        Ok(())
    }
}

impl SectionWindow for KeepAwakeApply {
    fn available(&self) -> bool {
        !self.quit.quitting() && self.queue.available()
    }

    fn apply(&self, enabled: bool) -> ApplyOutcome {
        // Leave time inside the connection's control deadline to publish the outcome.
        self.queue.request(
            enabled,
            powertamer_contracts::CONTROL_TIMEOUT / 2,
            |generation| {
                self.notifier
                    .post_with_wparam(WM_APP_APPLY_KEEP_AWAKE, generation, &self.logger)
            },
        )
    }

    fn locale_changed(&self, preference: LocalePreference) {
        self.notifier
            .notify_locale_changed(preference, &self.logger);
    }

    fn quitting(&self) -> bool {
        self.quit.quitting()
    }

    fn updating_draining(&self) -> bool {
        self.quit.updating_draining()
    }

    fn quit_allowed(&self) -> Result<(), &'static str> {
        self.quit.pipe_quit_availability()
    }

    fn request_quit(
        &self,
        params: crate::quit::QuitParams,
    ) -> Result<crate::quit::PipeQuitTicket, crate::quit::QuitRefusal> {
        self.quit.request_pipe(params, |attempt| {
            self.notifier.notify_quit(attempt, &self.logger)
        })
    }
}

pub(crate) type TrayKeepAwakeResult = (std::io::Result<bool>, OwnedSemaphorePermit);

/// Window-thread timer action requested by [`WindowObserver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    ArmTimer { id: usize, delay_ms: u32 },
    CancelTimer { id: usize },
}

/// Callback interface allowing core modules to react to window events without blocking `WndProc`.
pub trait WindowObserver {
    fn set_lighting(&mut self, _lighting: Option<crate::lighting::runtime::LightingHandle>) {}

    /// Called after registration and any pending update commit.
    fn on_window_ready(
        &mut self,
        logger: &Logger,
        display_state_registered: bool,
        notifier: WindowNotifier,
    ) -> Vec<WindowCommand>;

    /// Called after `CoreState` processes an observation.
    fn on_observation(
        &mut self,
        logger: &Logger,
        state: &CoreState,
        obs: Observation,
    ) -> Vec<WindowCommand>;

    /// Called when background work may change lock timer state.
    fn on_sync_lock_timer(&mut self, logger: &Logger, state: &CoreState) -> Vec<WindowCommand>;

    /// Called when a restore retry is scheduled, dispatched or cancelled.
    fn on_sync_restore_timer(&mut self) -> Vec<WindowCommand>;

    /// Called on `WM_ENDSESSION(TRUE)` for bounded synchronous cleanup (`<= 1500 ms`).
    fn on_end_session_true(&mut self, logger: &Logger);

    /// Called on explicit quit (`WM_CLOSE`), whoever posted it (the tray Quit item or the
    /// installer).
    fn on_explicit_quit(&mut self, logger: &Logger) -> crate::quit::MonitorOutcome;

    fn on_quit_refused(&mut self);

    /// Called once a quit decision commits to exit, before closing the loop.
    fn on_quit_commit(&mut self) {}

    /// Called only after committing to exit on an initiating user request.
    fn on_user_quit(&mut self) {}

    fn tray_monitor_status(&self) -> MonitorStatus {
        MonitorStatus::default()
    }

    fn on_tray_toggle_keep_awake(
        &mut self,
        _config: Arc<Config>,
        _enabled: bool,
        _permit: OwnedSemaphorePermit,
        _completion: mpsc::Sender<TrayKeepAwakeResult>,
    ) {
    }
}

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

#[derive(Clone, Copy)]
struct PendingTrayMenu {
    request: MenuRequest,
    deadline: Instant,
}

#[derive(Default)]
struct TrayMenuQuery {
    pending_tray_menu: Option<PendingTrayMenu>,
    // Retain the receiver past the menu deadline until the worker actually finishes.
    in_flight: Option<Receiver<AutostartItem>>,
}

struct OpenTrayMenu {
    model: MenuModel,
    autostart: AutostartItem,
    invalidated: bool,
}

impl OpenTrayMenu {
    fn invalidate(&mut self) -> bool {
        !std::mem::replace(&mut self.invalidated, true)
    }

    fn invalidate_if_changed(&mut self, current: &MenuModel) -> bool {
        self.model != *current && self.invalidate()
    }

    fn accepts_selection(&self, current: &MenuModel) -> bool {
        !self.invalidated && self.model == *current
    }
}

impl TrayMenuQuery {
    /// Clears a finished query whose menu request already timed out or was answered.
    fn drain_late(&mut self) {
        if self.pending_tray_menu.is_none() {
            self.collect_result();
        }
    }

    fn collect_result(&mut self) -> Option<AutostartItem> {
        let item = match self.in_flight.as_ref()?.try_recv() {
            Ok(item) => item,
            Err(TryRecvError::Disconnected) => AutostartItem::default(),
            Err(TryRecvError::Empty) => return None,
        };
        self.in_flight = None;
        Some(item)
    }

    fn finish(&mut self, now: Instant) -> Option<(MenuRequest, AutostartItem)> {
        let menu = self.pending_tray_menu?;
        let item = if now >= menu.deadline {
            AutostartItem::default()
        } else {
            self.collect_result()?
        };
        self.pending_tray_menu = None;
        Some((menu.request, item))
    }
}

#[derive(Default)]
enum AutostartChange {
    #[default]
    Idle,
    Pending {
        result: Receiver<Result<(), Failure>>,
        worker: JoinHandle<()>,
    },
    Failed(&'static str),
}

impl AutostartChange {
    fn notice_key(&self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Pending { .. } => Some("tray-status-autostart-pending"),
            Self::Failed(key) => Some(key),
        }
    }

    fn collect(&mut self) -> bool {
        let Self::Pending { result, .. } = self else {
            return false;
        };
        *self = match result.try_recv() {
            Ok(Ok(())) => Self::Idle,
            Ok(Err(failure)) => Self::Failed(
                autostart_failure_key(failure).unwrap_or("tray-status-autostart-failed"),
            ),
            Err(TryRecvError::Disconnected) => Self::Failed("tray-status-autostart-failed"),
            Err(TryRecvError::Empty) => return false,
        };
        true
    }
}

#[derive(Clone, Copy)]
pub(crate) struct WindowLanguage {
    preference: LocalePreference,
    effective: &'static str,
}

impl WindowLanguage {
    pub(crate) fn startup(
        config: Option<&Config>,
        system_language: impl FnOnce() -> Option<String>,
    ) -> Self {
        let preference = config.map(Config::startup_locale).unwrap_or_default();
        Self {
            preference,
            effective: preference.effective(system_language),
        }
    }

    pub(crate) fn effective(self) -> &'static str {
        self.effective
    }

    fn refresh(
        &mut self,
        notifier: &WindowNotifier,
        system_language: impl FnOnce() -> Option<String>,
    ) -> Refresh {
        if let Some(preference) = notifier.pending_locale.lock().unwrap().take() {
            self.preference = preference;
        }
        let locale = self.preference.effective(system_language);
        if std::mem::replace(&mut self.effective, locale) == locale {
            Refresh::StateChanged
        } else {
            Refresh::AppearanceChanged
        }
    }
}

struct WindowContext<'a> {
    logger: &'a Arc<Logger>,
    core: RefCell<&'a mut CoreState>,
    observer: RefCell<&'a mut dyn WindowObserver>,
    notifier: WindowNotifier,
    taskbar_created_msg: u32,
    registrations: Registrations,
    window_destroyed: Cell<bool>,
    quit_posted: Cell<bool>,
    panicked: Cell<bool>,
    keep_awake_language_pending: Cell<bool>,
    language: Cell<WindowLanguage>,
    tray: Presentation,
    tray_appearance_pending: Cell<bool>,
    open_tray_menu: RefCell<Option<OpenTrayMenu>>,
    tray_menu_query: RefCell<TrayMenuQuery>,
    autostart_change: RefCell<AutostartChange>,
    ui_launch_notice: Cell<Option<&'static str>>,
    keep_awake_toggle: RefCell<Option<Receiver<TrayKeepAwakeResult>>>,
    keep_awake_apply: Arc<KeepAwakeApply>,
    section_pipe: RefCell<Option<Pipe>>,
    log_path: Option<&'a Path>,
}

impl WindowContext<'_> {
    fn begin_section_shutdown(&self, ending_session: bool) {
        self.keep_awake_apply.close();
        if let Some(pipe) = self.section_pipe.borrow_mut().as_mut() {
            pipe.begin_shutdown(ending_session);
        }
    }

    fn admit_and_run_local_quit(&self, hwnd: HWND, req: crate::quit::QuitRequest) -> LRESULT {
        self.admit_and_run_local_quit_with(hwnd, req, Self::execute_quit)
    }

    /// Admits a local stop, then runs `run_quit` for a fresh admission. The admission is bound
    /// before the `match` so the `core` borrow ends before the quit routine borrows `core`
    /// mutably; matching on `self.core.borrow().quit.admit_local(req)` keeps it alive through the
    /// arms and aborts the release core (#448). `run_quit` is a parameter only so a test can stand
    /// in for `execute_quit`, which closes the session's real settings window.
    fn admit_and_run_local_quit_with(
        &self,
        hwnd: HWND,
        req: crate::quit::QuitRequest,
        run_quit: impl FnOnce(&Self, HWND) -> LRESULT,
    ) -> LRESULT {
        let admission = self.core.borrow().quit.admit_local(req);
        match admission {
            crate::quit::LocalAdmission::RunNow => run_quit(self, hwnd),
            crate::quit::LocalAdmission::AlreadyRunning => 0,
            crate::quit::LocalAdmission::AlreadyFinishing => {
                if !self.quit_posted.replace(true) {
                    self.cancel_tray_menu(hwnd, true);
                    // SAFETY: PostQuitMessage(0) exits the thread's GetMessageW loop with code 0.
                    unsafe { PostQuitMessage(0) };
                }
                0
            }
        }
    }

    fn execute_quit(&self, hwnd: HWND) -> LRESULT {
        self.cancel_tray_menu(hwnd, true);
        let ui_pids = self
            .section_pipe
            .borrow()
            .as_ref()
            .map(Pipe::ui_client_pids)
            .unwrap_or_default();
        let action = {
            let mut core = self.core.borrow_mut();
            let mut observer = self.observer.borrow_mut();
            let mut handoff = crate::core::NoKeepAwakeHandoff;
            crate::core::run_quit(
                &mut core,
                &mut **observer,
                self.logger,
                &mut handoff,
                || {
                    crate::ui_launcher::close_real_ui(
                        crate::quit::UI_CLOSE_TIMEOUT,
                        &ui_pids,
                        self.logger,
                    )
                },
            )
        };
        match action {
            EventAction::Quit => {
                self.begin_section_shutdown(false);
                if !self.quit_posted.replace(true) {
                    // SAFETY: PostQuitMessage(0) exits the thread's GetMessageW loop with code 0.
                    unsafe { PostQuitMessage(0) };
                }
            }
            EventAction::Continue => {
                self.refresh_tray(hwnd, Refresh::StateChanged);
            }
            EventAction::AllowEndSession => {}
        }
        0
    }

    fn execute_updater_quit(
        &self,
        hwnd: HWND,
        handoff: crate::updater::handoff::PendingUpdaterHandoff,
    ) -> LRESULT {
        use crate::core::KeepAwakeQuitHook as _;
        use crate::updater::handoff::{
            HandoffResult, LockLost, PendingUpdaterHandoff, Phase2Outcome, RefusalCause,
            phase2_handoff,
        };
        use crate::updater::install::{InstallRefusal, SupervisorKeepAwakeHook, spawn_supervisor};
        use crate::updater::install_env::other_session_active;
        use crate::updater::lock::{LockError, UpdateLock, update_lock_path};
        use crate::updater::machine::blocked_by;
        use crate::updater::manifest::UpdateError;
        use crate::updater::stage::verify_staged;

        self.cancel_tray_menu(hwnd, true);
        let refused_before_routine =
            |handoff: PendingUpdaterHandoff, refusal: InstallRefusal, cause: RefusalCause| {
                // Resolve the attempt before answering the updater, so no new request races it.
                // A plain user quit that joined becomes that quit and exits (ADR 0038 §3, D2).
                let joined = self.core.borrow().quit.abandon_updater_before_routine();
                let cause = cause.unless_user_quit(joined);
                handoff.target.cleanup_source_stage_if_local();
                let result = handoff
                    .target
                    .refusal(&handoff.staging_lease, refusal, cause);
                drop(handoff.staging_lease);
                let _ = handoff.reply.send(result);
                if joined {
                    return self.execute_quit(hwnd);
                }
                self.refresh_tray(hwnd, Refresh::StateChanged);
                0
            };
        let Some((lease_slot, update_draining)) = self.keep_awake_apply.handoff_state() else {
            let refusal = InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: blocked_by(handoff.target.gates()),
                quit_outcome: None,
            };
            return refused_before_routine(handoff, refusal, RefusalCause::Phase2(None));
        };

        // Phase 1 step 5: fence, then re-admit with live state under the install's own policy.
        self.core.borrow().quit.set_updating_draining(true);
        update_draining.store(true, Ordering::Release);
        if let Err(refusal) = (handoff.readmit)() {
            update_draining.store(false, Ordering::Release);
            return refused_before_routine(handoff, refusal, RefusalCause::Gate);
        }

        let ui_pids = self
            .section_pipe
            .borrow()
            .as_ref()
            .map(Pipe::ui_client_pids)
            .unwrap_or_default();

        // Phase 1 step 6: stop keep-awake, close the settings window and drain monitor workers
        // under the existing shared update.lock and exclusive staging.lock.
        let mut keep_awake_hook = SupervisorKeepAwakeHook::default();
        let outcome = {
            let mut core = self.core.borrow_mut();
            let mut observer = self.observer.borrow_mut();
            core.stop_keep_awake_for_quit(&mut keep_awake_hook);
            let ui_exited = crate::ui_launcher::close_real_ui(
                crate::quit::UI_CLOSE_TIMEOUT,
                &ui_pids,
                self.logger,
            );
            observer.on_explicit_quit(self.logger).with_ui(ui_exited)
        };
        // The cutoff before Phase 2 (ADR 0038 §3, D2). This thread was busy draining, so a
        // `WM_CLOSE` that Windows queued meanwhile has not run yet: it counts as a request before
        // Phase 2 and joins here. It stays queued and runs once the attempt ends.
        if wm_close_queued(hwnd) {
            let _ = self
                .core
                .borrow()
                .quit
                .admit_local(crate::quit::QuitRequest::unclassified_wm_close());
        }
        let decision = self.core.borrow().quit.decide(outcome);

        // Commits the exit after the quit routine: answers joined requests, tears down and
        // leaves the message loop. The staged build stays unless a supervisor took over.
        let commit_exit = |decision: crate::quit::Decision| {
            {
                let mut core = self.core.borrow_mut();
                let mut observer = self.observer.borrow_mut();
                // A user quit that won over the updater restores the lighting (ADR 0032 §6).
                let _ = crate::core::commit_quit_exit(
                    &mut core,
                    &mut **observer,
                    self.logger,
                    decision,
                );
            }
            self.begin_section_shutdown(false);
            if !self.quit_posted.replace(true) {
                // SAFETY: PostQuitMessage(0) exits the thread's GetMessageW loop with code 0.
                unsafe { PostQuitMessage(0) };
            }
        };

        // `decide` read the joined flag atomically with the move to `Finishing`, so no quit can
        // join after this point: it is the cutoff before Phase 2 (ADR 0038 §3, D2).
        let refused = RefusalCause::after_stop(decision.exit, decision.user_quit_joined);
        if let Some(cause) = refused
            && decision.exit
        {
            handoff.target.cleanup_source_stage_if_local();
            let refusal = InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: blocked_by(handoff.target.gates()),
                quit_outcome: Some(outcome),
            };
            let result = handoff
                .target
                .refusal(&handoff.staging_lease, refusal, cause);
            drop(handoff.staging_lease);
            let _ = handoff.reply.send(result);
            commit_exit(decision);
            return 0;
        }

        // The core stays: the stop was not clean for the updater or for the quit that joined.
        if let Some(cause) = refused {
            {
                let mut core = self.core.borrow_mut();
                let mut observer = self.observer.borrow_mut();
                observer.on_quit_refused();
                core.rearm_keep_awake_after_quit_refusal();
                keep_awake_hook.on_refused();
                let _ = core
                    .quit
                    .finish_and_flush(decision, std::time::Duration::ZERO);
            }
            update_draining.store(false, Ordering::Release);
            let refusal = InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: blocked_by(handoff.target.gates()),
                quit_outcome: Some(outcome),
            };
            handoff.target.cleanup_source_stage_if_local();
            let result = handoff
                .target
                .refusal(&handoff.staging_lease, refusal, cause);
            drop(handoff.staging_lease);
            let _ = handoff.reply.send(result);
            self.refresh_tray(hwnd, Refresh::StateChanged);
            return 0;
        }

        // Phase 2: drop shared update.lock, acquire exclusive update.lock, prepare transaction,
        // and spawn the known-good supervisor with zero-gap inheritance.
        let lock = UpdateLock::open(handoff.target.data_dir());
        let phase2 = phase2_handoff(
            &lease_slot,
            &lock,
            &handoff.target,
            keep_awake_hook.handed_off,
            other_session_active,
            verify_staged,
            spawn_supervisor,
        );
        match phase2 {
            Phase2Outcome::AbortedKeepRunning(mut refusal, reason) => {
                refusal.quit_outcome = Some(outcome);
                // A user quit held during Phase 2 now exits as one before Phase 2 would,
                // keeping the staged build (ADR 0038 §3, D2). Bound first: the borrow must end
                // before `commit_exit` borrows `core` mutably (#448).
                let held_exit = self
                    .core
                    .borrow()
                    .quit
                    .end_phase2_recovered(decision, outcome);
                if let Some(decision) = held_exit {
                    let result = handoff.target.refusal(
                        &handoff.staging_lease,
                        refusal,
                        RefusalCause::UserQuit,
                    );
                    let _ = handoff.reply.send(result);
                    commit_exit(decision);
                    drop(handoff.staging_lease);
                    return 0;
                }
                {
                    let mut core = self.core.borrow_mut();
                    let mut observer = self.observer.borrow_mut();
                    observer.on_quit_refused();
                    core.rearm_keep_awake_after_quit_refusal();
                    keep_awake_hook.on_refused();
                }
                update_draining.store(false, Ordering::Release);
                let result = handoff.target.refusal(
                    &handoff.staging_lease,
                    refusal,
                    RefusalCause::Phase2(reason),
                );
                drop(handoff.staging_lease);
                let _ = handoff.reply.send(result);
                // A tray Quit or WM_CLOSE sent during Phase 2 waited in the message queue and
                // now runs the ordinary quit against the idle coordinator.
                self.refresh_tray(hwnd, Refresh::StateChanged);
            }
            Phase2Outcome::SpawnedSupervisor => {
                let _ = handoff.reply.send(HandoffResult::CommittedAndExiting);
                commit_exit(decision);
                drop(handoff.staging_lease);
            }
            Phase2Outcome::ExitWithoutSupervisor(mut refusal, lost) => {
                let (cause, os_error) = match lost {
                    LockLost::Lock(LockError::Held) => ("sharing_violation", 0u64),
                    LockLost::Lock(LockError::Io { code }) => ("io_error", u64::from(code)),
                    LockLost::SessionEnd => ("session_end", 0u64),
                };
                let lost_reason = match lost {
                    LockLost::Lock(_) => "update_lock_lost",
                    LockLost::SessionEnd => "session_end",
                };
                let holders = update_lock_path(handoff.target.data_dir());
                let holders = crate::updater::lock::lock_holders(&holders).join(",");
                self.logger.error(
                    "update_lock_lost",
                    &[
                        ("cause", FieldValue::Str(cause)),
                        ("os_error", FieldValue::U64(os_error)),
                        ("holders", FieldValue::Str(&holders)),
                    ],
                );
                refusal.quit_outcome = Some(outcome);
                let result = handoff.target.refusal(
                    &handoff.staging_lease,
                    refusal,
                    RefusalCause::OwnerUnknown(lost_reason),
                );
                let _ = handoff.reply.send(result);
                commit_exit(decision);
                drop(handoff.staging_lease);
            }
            Phase2Outcome::ExitJournalUnreconciled(mut refusal) => {
                // No process holds update.lock, but the journal is not this core's to remove:
                // the next start reconciles it (ADR 0038 §3, ADR 0009 §3 step 6).
                self.logger.error(
                    "update_lock_lost",
                    &[("cause", FieldValue::Str("journal_unreconciled"))],
                );
                refusal.quit_outcome = Some(outcome);
                let result = handoff.target.refusal(
                    &handoff.staging_lease,
                    refusal,
                    RefusalCause::OwnerUnknown("journal_unreconciled"),
                );
                let _ = handoff.reply.send(result);
                commit_exit(decision);
                drop(handoff.staging_lease);
            }
            Phase2Outcome::ExitSupervisorUnresolved {
                mut refusal,
                supervisor,
                session_end,
            } => {
                // update-tx.json stays: a live supervisor goes on once this core exits, and the
                // next start reconciles it otherwise (ADR 0038 §3).
                let holders = update_lock_path(handoff.target.data_dir());
                let holders = crate::updater::lock::lock_holders(&holders).join(",");
                let unresolved_reason = if session_end {
                    "session_end"
                } else {
                    "supervisor_unresolved"
                };
                self.logger.error(
                    "update_lock_lost",
                    &[
                        ("cause", FieldValue::Str(unresolved_reason)),
                        ("supervisor", FieldValue::Str(supervisor.reason)),
                        ("holders", FieldValue::Str(&holders)),
                    ],
                );
                refusal.quit_outcome = Some(outcome);
                let result = handoff.target.refusal(
                    &handoff.staging_lease,
                    refusal,
                    RefusalCause::OwnerUnknown(unresolved_reason),
                );
                let _ = handoff.reply.send(result);
                commit_exit(decision);
                drop(handoff.staging_lease);
                // The process handle stays open until this core exits.
                std::mem::forget(supervisor);
            }
        }
        0
    }

    fn developer_mode(&self) -> bool {
        #[cfg(powertamer_mock)]
        {
            crate::mock_launcher::effective_developer_mode(crate::build_info::channel(), None)
        }
        #[cfg(not(powertamer_mock))]
        {
            false
        }
    }

    fn tray_adapter(&self, hwnd: HWND) -> Adapter<'_> {
        let adapter = Adapter::new(hwnd, self.logger, self.language.get().effective())
            .with_autostart_notice(self.autostart_change.borrow().notice_key())
            .with_ui_notice(self.ui_launch_notice.get());
        #[cfg(powertamer_mock)]
        let adapter = adapter.with_mock_notice(*self.notifier.mock_launch_notice.lock().unwrap());
        adapter
    }

    fn open_app(&self, hwnd: HWND) {
        if self.core.borrow().quit.quitting() {
            return;
        }
        let next_notice = crate::ui_launcher::launch_real_ui(self.logger).err();
        if self.ui_launch_notice.replace(next_notice) != next_notice {
            self.refresh_tray(hwnd, Refresh::StateChanged);
        }
    }

    fn refresh_language(&self, hwnd: HWND) {
        let mut language = self.language.get();
        let cause = language.refresh(&self.notifier, windows_ui_language);
        self.language.set(language);
        self.core
            .borrow_mut()
            .refresh_keep_awake_language(language.effective());
        self.refresh_tray(hwnd, cause);
    }

    fn tray_state(&self) -> TrayState {
        let monitors = self.observer.borrow().tray_monitor_status();
        let mut state = self.core.borrow().tray_state(monitors);
        state.can_toggle_keep_awake &= self.keep_awake_toggle.borrow().is_none();
        state
    }

    fn collect_keep_awake_toggle(&self) -> bool {
        let mut pending = self.keep_awake_toggle.borrow_mut();
        let Some(receiver) = pending.as_ref() else {
            return false;
        };
        let (result, permit) = match receiver.try_recv() {
            Ok((result, permit)) => (result, Some(permit)),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => (Err(std::io::ErrorKind::BrokenPipe.into()), None),
        };
        *pending = None;
        drop(pending);
        self.core
            .borrow_mut()
            .complete_keep_awake_toggle(result, permit, self.logger);
        true
    }

    fn refresh_tray(&self, hwnd: HWND, cause: Refresh) {
        if !self.quit_posted.get() && !self.window_destroyed.get() {
            self.collect_keep_awake_toggle();
            let shell = self.tray_adapter(hwnd);
            let state = self.tray_state();
            let invalidated = self
                .open_tray_menu
                .borrow_mut()
                .as_mut()
                .is_some_and(|open| {
                    !open.invalidated
                        && open.invalidate_if_changed(&shell.menu_model(
                            &state,
                            self.log_path.is_some(),
                            open.autostart,
                            self.developer_mode(),
                        ))
                });
            if invalidated {
                dismiss_menu(true);
                if self.quit_posted.get() || self.window_destroyed.get() {
                    return;
                }
            }
            // Ending a popup can dispatch more window messages before returning.
            let (shell, state) = if invalidated {
                (self.tray_adapter(hwnd), self.tray_state())
            } else {
                (shell, state)
            };
            self.tray.refresh(&shell, self.logger, state, cause);
        }
    }

    fn request_tray_menu(&self, hwnd: HWND, request: MenuRequest) -> LRESULT {
        if self.quit_posted.get()
            || self.core.borrow().quit.quitting()
            || self.open_tray_menu.borrow().is_some()
            || self.tray_menu_query.borrow().pending_tray_menu.is_some()
        {
            return 0;
        }
        // Claim foreground while handling the shell's input event. The popup adapter repeats
        // this immediately before tracking, after the scheduler reply or menu deadline.
        // SAFETY: This is the live hidden window that received the tray callback.
        unsafe { SetForegroundWindow(hwnd) };
        self.collect_autostart_change(hwnd);
        let mut query = self.tray_menu_query.borrow_mut();
        query.collect_result();
        if query.in_flight.is_some()
            || matches!(
                *self.autostart_change.borrow(),
                AutostartChange::Pending { .. }
            )
        {
            drop(query);
            return self.tray_menu(hwnd, request, AutostartItem::default());
        }
        let deadline = Instant::now() + Duration::from_millis(u64::from(TRAY_MENU_WAIT_MS));
        // SAFETY: The window belongs to this thread and uses WM_TIMER, with no callback pointer.
        if unsafe { SetTimer(hwnd, TIMER_ID_TRAY_MENU, TRAY_MENU_WAIT_MS, None) } == 0 {
            drop(query);
            return self.tray_menu(hwnd, request, AutostartItem::default());
        }
        let logger = Arc::clone(self.logger);
        let notifier = self.notifier.clone();
        let (send, autostart) = mpsc::channel();
        // Query the scheduler off the message thread so power and session events still dispatch.
        match std::thread::Builder::new().spawn(move || {
            let item =
                AutostartItem::on_menu_open(|| super::autostart::run(Action::Status, &logger));
            if send.send(item).is_ok() {
                notifier.post(WM_APP_TRAY_MENU_READY, &logger);
            }
        }) {
            Ok(_) => {
                query.in_flight = Some(autostart);
                query.pending_tray_menu = Some(PendingTrayMenu { request, deadline });
                0
            }
            Err(err) => {
                drop(query);
                // SAFETY: The window and its timer belong to this thread.
                unsafe { KillTimer(hwnd, TIMER_ID_TRAY_MENU) };
                self.log_autostart_worker_error(Action::Status, &err);
                self.tray_menu(hwnd, request, AutostartItem::default())
            }
        }
    }

    fn cancel_tray_menu(&self, hwnd: HWND, cancel_native: bool) {
        if self
            .tray_menu_query
            .borrow_mut()
            .pending_tray_menu
            .take()
            .is_some()
        {
            // SAFETY: This is the timer on the core's window.
            unsafe { KillTimer(hwnd, TIMER_ID_TRAY_MENU) };
        }
        let active = self
            .open_tray_menu
            .borrow_mut()
            .as_mut()
            .is_some_and(|open| {
                if cancel_native {
                    open.invalidate();
                }
                true
            });
        if active {
            dismiss_menu(cancel_native);
        }
    }

    fn finish_tray_menu(&self, hwnd: HWND) -> LRESULT {
        let ready = self.tray_menu_query.borrow_mut().finish(Instant::now());
        let Some((request, item)) = ready else {
            self.drain_late_autostart_status();
            return 0;
        };
        // SAFETY: The window and its timer belong to this thread. Leave an active
        // timer in place if a stale message arrives before the current deadline.
        unsafe { KillTimer(hwnd, TIMER_ID_TRAY_MENU) };
        self.tray_menu(hwnd, request, item)
    }

    /// Drains an autostart status that arrives after its pending menu request timed out.
    ///
    /// An open menu keeps the entry it was drawn and validated with: applying the late result
    /// would change its model, so the menu would close under the cursor and any selection would
    /// be rejected. If the menu already closed, draining still clears the finished query. The
    /// next opening starts a fresh one.
    fn drain_late_autostart_status(&self) {
        self.tray_menu_query.borrow_mut().drain_late();
    }

    fn log_autostart_worker_error(&self, action: Action, err: &std::io::Error) {
        use windows_sys::Win32::Foundation::ERROR_GEN_FAILURE;
        let code = err
            .raw_os_error()
            .map_or(ERROR_GEN_FAILURE, |code| code as u32);
        self.logger.try_warn(
            "autostart_failed",
            &[
                ("action", FieldValue::Str(action.code())),
                ("stage", FieldValue::Str("tray_worker")),
                ("os_error", FieldValue::U64(u64::from(code))),
            ],
        );
    }

    fn collect_autostart_change(&self, hwnd: HWND) {
        let changed = self.autostart_change.borrow_mut().collect();
        if changed {
            self.refresh_tray(hwnd, Refresh::AppearanceChanged);
        }
    }

    fn change_autostart(&self, hwnd: HWND, action: Action) {
        if matches!(
            *self.autostart_change.borrow(),
            AutostartChange::Pending { .. }
        ) {
            return;
        }
        let logger = Arc::clone(self.logger);
        let notifier = self.notifier.clone();
        let (send, result) = mpsc::channel();
        let worker = std::thread::Builder::new().spawn(move || {
            let outcome = super::autostart::run(action, &logger).map(|_| ());
            if send.send(outcome).is_ok() {
                notifier.post(WM_APP_AUTOSTART_CHANGED, &logger);
            }
        });
        *self.autostart_change.borrow_mut() = match worker {
            Ok(worker) => AutostartChange::Pending { result, worker },
            Err(err) => {
                self.log_autostart_worker_error(action, &err);
                AutostartChange::Failed("tray-status-autostart-failed")
            }
        };
        self.refresh_tray(hwnd, Refresh::AppearanceChanged);
    }

    fn tray_menu(&self, hwnd: HWND, request: MenuRequest, autostart: AutostartItem) -> LRESULT {
        if self.quit_posted.get()
            || self.window_destroyed.get()
            || self.open_tray_menu.borrow().is_some()
        {
            return 0;
        }
        let completed = self.collect_keep_awake_toggle();
        let shell = self.tray_adapter(hwnd);
        let model = shell.menu_model(
            &self.tray_state(),
            self.log_path.is_some(),
            autostart,
            self.developer_mode(),
        );
        self.open_tray_menu.replace(Some(OpenTrayMenu {
            model: model.clone(),
            autostart,
            invalidated: false,
        }));
        if completed {
            self.refresh_tray(hwnd, Refresh::StateChanged);
        }
        let invalidated = self
            .open_tray_menu
            .borrow()
            .as_ref()
            .is_some_and(|open| open.invalidated);
        let selected = if invalidated {
            Ok(None)
        } else {
            shell.show_menu(&model, request)
        };
        if !self.quit_posted.get() && !self.window_destroyed.get() {
            self.drain_late_autostart_status();
            if self.collect_keep_awake_toggle() {
                self.refresh_tray(hwnd, Refresh::StateChanged);
            }
        }
        let open = self.open_tray_menu.take().expect("tracked tray menu");
        if self.quit_posted.get() || self.window_destroyed.get() {
            return 0;
        }
        let item = match selected {
            Ok(Some(item)) => item,
            Ok(None) => return 0,
            Err(failure) => {
                failure.log(self.logger);
                return 0;
            }
        };
        let live = self.tray_state();
        let shell = self.tray_adapter(hwnd);
        if !open.accepts_selection(&shell.menu_model(
            &live,
            self.log_path.is_some(),
            open.autostart,
            self.developer_mode(),
        )) {
            return 0;
        }
        item.log(self.logger);
        if let Some(observation) = item.observation() {
            if matches!(item, MenuAction::Quit) {
                return self.admit_and_run_local_quit(hwnd, crate::quit::QuitRequest::tray_quit());
            }
            return dispatch_window_observation(self, hwnd, WM_CLOSE, observation);
        }
        match item {
            MenuAction::OpenApp => {
                self.open_app(hwnd);
            }
            MenuAction::SetKeepAwake(enabled) => {
                if self.core.borrow().quit.quitting() {
                    return 0;
                }
                let config = self.core.borrow().keep_awake_config();
                if live.can_toggle_keep_awake
                    && live.keep_awake_enabled != enabled
                    && let Some(config) = config
                {
                    if let Some(permit) = config.try_write()
                        && self.keep_awake_apply.available()
                    {
                        let (completion, receiver) = mpsc::channel();
                        self.observer
                            .borrow_mut()
                            .on_tray_toggle_keep_awake(config, enabled, permit, completion);
                        *self.keep_awake_toggle.borrow_mut() = Some(receiver);
                    } else {
                        self.core.borrow_mut().complete_keep_awake_toggle(
                            Err(std::io::ErrorKind::WouldBlock.into()),
                            None,
                            self.logger,
                        );
                    }
                }
                self.refresh_tray(hwnd, Refresh::StateChanged);
            }
            MenuAction::OpenLogs => {
                if let Some(path) = self.log_path
                    && let Err(failure) = shell.open_logs(path)
                {
                    failure.log(self.logger);
                }
            }
            MenuAction::ToggleAutostart => {
                if self.core.borrow().quit.quitting() {
                    return 0;
                }
                if let Some(action) = open.autostart.action() {
                    self.change_autostart(hwnd, action);
                }
            }
            #[cfg(powertamer_mock)]
            MenuAction::LaunchMockConformance | MenuAction::LaunchMockExploratory => {
                let profile = match item {
                    MenuAction::LaunchMockConformance => {
                        powertamer_contracts::MockProfile::Conformance
                    }
                    MenuAction::LaunchMockExploratory => {
                        powertamer_contracts::MockProfile::Exploratory
                    }
                    _ => unreachable!(),
                };
                crate::ui_launcher::allow_any_foreground();
                let logger = Arc::clone(self.logger);
                let notifier = self.notifier.clone();
                crate::mock_launcher::launch_mock_in_background(
                    profile,
                    Arc::clone(&logger),
                    move |notice| notifier.notify_mock_launch_completed(notice, &logger),
                );
            }
            _ => {}
        }
        0
    }
}

// COM must be uninitialized on the thread that acquired it.
struct MessageThreadCom(PhantomData<*mut ()>);

impl MessageThreadCom {
    fn enter() -> Option<Self> {
        // SAFETY: Initializes the calling thread's apartment.
        let status = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        if status < 0 {
            // The caller's existing apartment, if any, stays in place.
            return None;
        }
        Some(Self(PhantomData))
    }
}

impl Drop for MessageThreadCom {
    fn drop(&mut self) {
        // SAFETY: This guard owns one successful initialization on this thread.
        unsafe { CoUninitialize() };
    }
}

#[test]
fn message_thread_com_balances_sta_initialization_and_preserves_an_existing_mta() {
    use windows_sys::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE};
    use windows_sys::Win32::System::Com::COINIT_MULTITHREADED;

    std::thread::spawn(|| {
        // SAFETY: Initializes only this test thread. Each success is balanced below.
        let enter_mta = || unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
        let sta = MessageThreadCom::enter().unwrap();
        drop(MessageThreadCom::enter().unwrap());
        assert_eq!(enter_mta(), RPC_E_CHANGED_MODE);
        drop(sta);

        assert!(enter_mta() >= 0);
        assert!(MessageThreadCom::enter().is_none());
        assert_eq!(enter_mta(), S_FALSE);
        // SAFETY: Balances the two successful MTA initializations above.
        unsafe {
            CoUninitialize();
            CoUninitialize();
        }
    })
    .join()
    .unwrap();
}

/// Creates the hidden top-level notification window and runs the Win32 message loop until exit.
pub(crate) fn run_event_loop(
    logger: &Arc<Logger>,
    core: &mut CoreState,
    observer: &mut dyn WindowObserver,
    log_path: Option<&Path>,
    language: WindowLanguage,
    keep_awake_apply: Arc<KeepAwakeApply>,
    on_ready: impl FnOnce(&mut CoreState, &mut dyn WindowObserver) -> Result<Option<Pipe>, &'static str>,
) -> Result<u8, &'static str> {
    // UI Automation and ShellExecute share this STA across every popup and nested dispatch.
    let _com = MessageThreadCom::enter();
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

    let notifier = keep_awake_apply.notifier.clone();
    // Convert to a raw pointer before CreateWindowExW and only access it via shared
    // references (&WindowContext) so re-entrant wnd_proc callbacks never alias &mut.
    let ctx_ptr = Box::into_raw(Box::new(WindowContext {
        logger,
        core: RefCell::new(core),
        observer: RefCell::new(observer),
        notifier: notifier.clone(),
        taskbar_created_msg,
        registrations: Registrations::default(),
        window_destroyed: Cell::new(false),
        quit_posted: Cell::new(false),
        panicked: Cell::new(false),
        tray: Presentation::default(),
        tray_appearance_pending: Cell::new(false),
        open_tray_menu: RefCell::default(),
        tray_menu_query: RefCell::default(),
        autostart_change: RefCell::default(),
        ui_launch_notice: Cell::new(None),
        keep_awake_toggle: RefCell::new(None),
        keep_awake_apply: keep_awake_apply.clone(),
        section_pipe: RefCell::default(),
        log_path,
        keep_awake_language_pending: Cell::new(false),
        language: Cell::new(language),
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

    notifier.set_hwnd(hwnd);
    // SAFETY: ctx_ptr remains valid until reclaimed below and is only accessed via shared &.
    let ctx_ref = unsafe { &*ctx_ptr };
    ctx_ref.registrations.register(hwnd, logger);
    let display_registered = ctx_ref.registrations.display_state.get() != 0;
    // Do not arm policy timers, publish a tray icon or pump any messages until
    // the candidate has explicit confirmation of its durable update commit.
    let mut loop_result = if ctx_ref.quit_posted.get() {
        Err("startup_interrupted")
    } else {
        on_ready(
            &mut ctx_ref.core.borrow_mut(),
            *ctx_ref.observer.borrow_mut(),
        )
        .map(|pipe| {
            ctx_ref.section_pipe.replace(pipe);
        })
    };
    if loop_result.is_ok() {
        let init_cmds = ctx_ref.observer.borrow_mut().on_window_ready(
            logger,
            display_registered,
            notifier.clone(),
        );
        apply_window_commands(hwnd, logger, &init_cmds);
        ctx_ref.refresh_tray(hwnd, Refresh::StateChanged);
        keep_awake_apply.queue.set_ready(true);
    }

    // SAFETY: MSG is a plain C struct where zeroed initialization is valid.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while loop_result.is_ok() {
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

    ctx_ref.begin_section_shutdown(ctx_ref.core.borrow().is_end_session_ending());
    ctx_ref.keep_awake_toggle.take();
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

    // SAFETY: The context is still live. The message loop and window callbacks have returned.
    let ctx = unsafe { &*ctx_ptr };
    let panicked = ctx.panicked.get();
    if let Some(pipe) = ctx.section_pipe.take() {
        pipe.stop(ctx.core.borrow().is_end_session_ending());
    }
    if !ctx.core.borrow().is_end_session_ending()
        && let AutostartChange::Pending { worker, .. } = ctx.autostart_change.take()
    {
        // Finish any accepted write before returning to core and releasing its singleton.
        let _ = worker.join();
    }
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

fn apply_window_commands(hwnd: HWND, logger: &Logger, cmds: &[WindowCommand]) {
    for cmd in cmds {
        match *cmd {
            WindowCommand::ArmTimer { id, delay_ms } => {
                let clamped = delay_ms.clamp(10, 0x7FFF_FFFF);
                // SAFETY: hwnd is a valid window owned by the current thread; lpTimerFunc is None.
                let res = unsafe { SetTimer(hwnd, id, clamped, None) };
                if res == 0 {
                    // SAFETY: GetLastError has no preconditions.
                    let err = unsafe { GetLastError() };
                    logger.warn(
                        "set_timer_failed",
                        &[
                            ("timer_id", FieldValue::U64(id as u64)),
                            ("error_code", FieldValue::U64(u64::from(err))),
                        ],
                    );
                }
            }
            WindowCommand::CancelTimer { id } => {
                // SAFETY: hwnd is a valid window owned by the current thread.
                let _ = unsafe { KillTimer(hwnd, id) };
            }
        }
    }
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
                ctx.begin_section_shutdown(false);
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
        ctx.begin_section_shutdown(false);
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
        ctx.begin_section_shutdown(false);
        ctx.window_destroyed.set(true);
        ctx.cancel_tray_menu(hwnd, true);
        if !ctx.core.borrow().is_end_session_ending() {
            ctx.tray.remove(&ctx.tray_adapter(hwnd), ctx.logger);
        }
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

    if msg == WM_APP_SYNC_LOCK_TIMER {
        let cmds = {
            let core = ctx.core.borrow();
            ctx.observer
                .borrow_mut()
                .on_sync_lock_timer(ctx.logger, &core)
        };
        apply_window_commands(hwnd, ctx.logger, &cmds);
        return 0;
    }

    if msg == WM_APP_SYNC_RESTORE_TIMER {
        let cmds = ctx.observer.borrow_mut().on_sync_restore_timer();
        apply_window_commands(hwnd, ctx.logger, &cmds);
        return 0;
    }

    if msg == WM_TRAY_CALLBACK {
        return if opens_menu(lparam) {
            ctx.request_tray_menu(hwnd, MenuRequest::from_callback(hwnd, wparam, lparam))
        } else if activates_icon(lparam) {
            ctx.open_app(hwnd);
            0
        } else {
            if let Some(id) = crate::platform::tray::finished_balloon_id(lparam)
                && ctx
                    .tray
                    .balloon_finished(&ctx.tray_adapter(hwnd), ctx.logger, id)
            {
                ctx.refresh_tray(hwnd, Refresh::StateChanged);
            }
            0
        };
    }
    if msg == WM_APP_TRAY_MENU_READY || (msg == WM_TIMER && wparam == TIMER_ID_TRAY_MENU) {
        return ctx.finish_tray_menu(hwnd);
    }
    if msg == WM_APP_AUTOSTART_CHANGED {
        ctx.collect_autostart_change(hwnd);
        return 0;
    }

    if msg == WM_APP_TRAY_STATUS {
        ctx.notifier
            .tray_status_pending
            .store(false, Ordering::Release);
        ctx.refresh_tray(hwnd, Refresh::StateChanged);
        return 0;
    }

    if msg == WM_APP_QUIT {
        if ctx.core.borrow().quit.begin_run(wparam) {
            if let Some(handoff) = ctx.keep_awake_apply.take_pending_updater(wparam) {
                return ctx.execute_updater_quit(hwnd, handoff);
            }
            return ctx.execute_quit(hwnd);
        }
        return 0;
    }

    if msg == WM_APP_APPLY_KEEP_AWAKE {
        if let Some(enabled) = ctx.keep_awake_apply.queue.begin(wparam) {
            let result = ctx.core.borrow_mut().apply_keep_awake(enabled);
            ctx.keep_awake_apply.queue.finish(wparam, result);
            ctx.refresh_tray(hwnd, Refresh::StateChanged);
        }
        return 0;
    }
    if msg == WM_APP_TRAY_APPEARANCE {
        ctx.tray_appearance_pending.set(false);
        ctx.refresh_tray(hwnd, Refresh::AppearanceChanged);
        return 0;
    }
    if matches!(msg, WM_DPICHANGED | WM_CANCELMODE) {
        ctx.cancel_tray_menu(hwnd, msg != WM_CANCELMODE);
    }
    if (matches!(msg, WM_DPICHANGED | WM_SYSCOLORCHANGE)
        || (msg == WM_SETTINGCHANGE
            // SAFETY: This is the lParam of the active WM_SETTINGCHANGE dispatch.
            && (wparam == SPI_SETHIGHCONTRAST as usize || unsafe { is_immersive_color_set(lparam) })))
        && !ctx.tray_appearance_pending.replace(true)
        && !ctx.notifier.post(WM_APP_TRAY_APPEARANCE, ctx.logger)
    {
        ctx.tray_appearance_pending.set(false);
    }

    if msg == WM_APP_KEEP_AWAKE_LANGUAGE {
        ctx.keep_awake_language_pending.set(false);
        ctx.refresh_language(hwnd);
        return 0;
    }
    // The broadcast can be reentrant. Coalesce it and recheck after returning to the loop.
    if msg == WM_SETTINGCHANGE
        && !ctx.keep_awake_language_pending.replace(true)
        && !ctx.notifier.post(WM_APP_KEEP_AWAKE_LANGUAGE, ctx.logger)
    {
        ctx.keep_awake_language_pending.set(false);
    }

    if msg == WM_TIMER {
        // Make all timers strictly one-shot by killing the timer immediately on receipt.
        // SAFETY: hwnd is a valid window owned by this thread.
        let _ = unsafe { KillTimer(hwnd, wparam) };
    }

    let observation = match msg {
        WM_WTSSESSION_CHANGE => Some(map_wts_session_change(wparam as u32, lparam as u32)),
        WM_POWERBROADCAST => decode_power_broadcast(wparam as u32, lparam),
        WM_DISPLAYCHANGE => Some(Observation::DisplayChange),
        WM_TIMER => match wparam {
            TIMER_ID_LOCK_DEADLINE => Some(Observation::LockDeadline),
            TIMER_ID_STARTUP_RECONCILE => Some(Observation::StartupReconcileTimeout),
            TIMER_ID_LEASE_STABILIZE => Some(Observation::LeaseStabilizeTimeout),
            TIMER_ID_RESTORE_FOLLOWUP => Some(Observation::RestoreFollowupTimeout),
            _ => None,
        },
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

    dispatch_window_observation(ctx, hwnd, msg, obs)
}

/// Whether Windows queued a `WM_CLOSE` for `hwnd` while this thread was busy. The message stays
/// queued. `PM_QS_POSTMESSAGE` asks for posted messages only; should Windows still dispatch a sent
/// message here, no `RefCell` borrow is held by the caller.
fn wm_close_queued(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PM_NOREMOVE, PM_QS_POSTMESSAGE, PeekMessageW,
    };
    // SAFETY: MSG is a plain C struct where zeroed initialization is valid.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: `hwnd` is this thread's window and `msg` outlives the call; the message stays queued.
    unsafe {
        PeekMessageW(
            &mut msg,
            hwnd,
            WM_CLOSE,
            WM_CLOSE,
            PM_NOREMOVE | PM_QS_POSTMESSAGE,
        ) != 0
    }
}

fn dispatch_window_observation(
    ctx: &WindowContext<'_>,
    hwnd: HWND,
    msg: u32,
    obs: Observation,
) -> LRESULT {
    if observation_dismisses_tray_menu(obs) {
        ctx.cancel_tray_menu(hwnd, true);
    }
    if matches!(obs, Observation::EndSession { ending: true, .. }) {
        ctx.begin_section_shutdown(true);
    } else if matches!(obs, Observation::Close) {
        return ctx
            .admit_and_run_local_quit(hwnd, crate::quit::QuitRequest::unclassified_wm_close());
    }
    // Bind `action` and observer commands first so RefCell borrows are dropped before Win32 calls.
    let (action, cmds, keep_awake_changed) = {
        let mut core = ctx.core.borrow_mut();
        let mut observer = ctx.observer.borrow_mut();
        let before = core.keep_awake_observation();
        let (action, cmds) =
            crate::core::dispatch_observation(&mut core, &mut **observer, ctx.logger, obs);
        (action, cmds, before != core.keep_awake_observation())
    };
    apply_window_commands(hwnd, ctx.logger, &cmds);

    match action {
        EventAction::Continue => {
            if let Some(refresh) = Refresh::for_observation(obs, keep_awake_changed) {
                ctx.refresh_tray(hwnd, refresh);
            }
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
                ctx.cancel_tray_menu(hwnd, true);
                // SAFETY: PostQuitMessage(0) exits the thread's GetMessageW loop with code 0.
                unsafe { PostQuitMessage(0) };
            }
            0
        }
    }
}

fn observation_dismisses_tray_menu(obs: Observation) -> bool {
    matches!(
        obs,
        Observation::SessionLock { .. }
            | Observation::DisplayChange
            | Observation::TaskbarCreated
            | Observation::Close
            | Observation::EndSession { ending: true, .. }
    )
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

#[cfg(test)]
#[test]
fn closing_the_window_cancels_a_queued_power_request_apply() {
    let queue = ApplyQueue::default();
    queue.set_ready(true);
    assert_eq!(
        queue.request(true, Duration::from_secs(1), |generation| {
            queue.set_ready(false);
            assert_eq!(queue.begin(generation), None);
            true
        }),
        ApplyOutcome::NotApplied("keep_awake_apply_unavailable")
    );
    assert!(!queue.available());
}

#[cfg(test)]
#[test]
fn timed_out_queued_apply_and_stale_completion_cannot_affect_the_next_generation() {
    let queue = ApplyQueue::default();
    queue.set_ready(true);
    let old = Cell::new(0);
    assert_eq!(
        queue.request(true, Duration::ZERO, |generation| {
            old.set(generation);
            true
        }),
        ApplyOutcome::NotApplied("keep_awake_apply_cancelled")
    );
    assert!(queue.available());
    assert_eq!(
        queue.request(false, Duration::ZERO, |generation| {
            assert_ne!(old.get(), generation);
            assert_eq!(queue.begin(old.get()), None);
            assert_eq!(queue.begin(generation), Some(false));
            queue.finish(
                old.get(),
                Err(PowerFailure {
                    code: "stale",
                    error_code: 0,
                }),
            );
            queue.finish(generation, Ok(()));
            true
        }),
        ApplyOutcome::Completed(Ok(()))
    );
}

#[cfg(test)]
#[test]
fn started_apply_fences_retries_until_its_late_completion() {
    let queue = ApplyQueue::default();
    queue.set_ready(true);
    let started = Cell::new(0);
    assert_eq!(
        queue.request(true, Duration::from_millis(20), |generation| {
            started.set(generation);
            assert_eq!(queue.begin(generation), Some(true));
            true
        }),
        ApplyOutcome::Uncertain("keep_awake_apply_timeout")
    );
    assert!(!queue.available());
    assert_eq!(
        queue.request(false, Duration::ZERO, |_| unreachable!()),
        ApplyOutcome::NotApplied("keep_awake_apply_unavailable")
    );
    queue.finish(started.get(), Ok(()));
    assert!(queue.available());
}

#[cfg(test)]
#[test]
fn closing_after_dispatch_returns_uncertain_and_keeps_admission_closed() {
    let queue = ApplyQueue::default();
    queue.set_ready(true);
    let started = Cell::new(0);
    assert_eq!(
        queue.request(true, Duration::from_secs(1), |generation| {
            started.set(generation);
            assert_eq!(queue.begin(generation), Some(true));
            queue.set_ready(false);
            true
        }),
        ApplyOutcome::Uncertain("keep_awake_completion_lost")
    );
    queue.finish(started.get(), Ok(()));
    assert!(!queue.available());
}

#[cfg(test)]
#[test]
fn queued_ipc_and_late_keep_awake_changes_invalidate_only_the_affected_menu() {
    let logger = Logger::open_or_degraded(None);
    let shell = Adapter::new(std::ptr::null_mut(), &logger, "en");
    let autostart = AutostartItem::default();
    let model = |core: &CoreState, tray_pending: bool| {
        let mut state = core.tray_state(MonitorStatus::default());
        // Give the fixture a configured Keep-awake lane without using a machine config.
        state.can_toggle_keep_awake = !tray_pending;
        shell.menu_model(&state, true, autostart, false)
    };
    let mut core = CoreState::new(None, false);
    let mut open = OpenTrayMenu {
        model: model(&core, false),
        autostart,
        invalidated: false,
    };
    let queue = ApplyQueue::default();
    queue.set_ready(true);
    let late = Cell::new(0);
    assert_eq!(
        queue.request(true, Duration::ZERO, |generation| {
            assert!(!queue.available());
            assert!(open.accepts_selection(&model(&core, false)));
            assert_eq!(queue.begin(generation), Some(true));
            late.set(generation);
            true
        }),
        ApplyOutcome::Uncertain("keep_awake_apply_timeout")
    );
    assert!(!queue.available());
    let applied = core.apply_keep_awake(true);
    queue.finish(late.get(), applied);
    assert!(queue.available());
    assert!(open.invalidate_if_changed(&model(&core, false)));
    assert!(!open.accepts_selection(&model(&core, false)));

    let mut open = OpenTrayMenu {
        model: model(&core, false),
        autostart,
        invalidated: false,
    };
    assert!(
        open.invalidate_if_changed(&model(&core, true)),
        "tray save pending"
    );
    assert!(
        !open.accepts_selection(&model(&core, false)),
        "completion cannot revive an old menu"
    );
    let mut open = OpenTrayMenu {
        model: model(&core, true),
        autostart,
        invalidated: false,
    };
    assert!(
        open.invalidate_if_changed(&model(&core, false)),
        "tray save completed"
    );
    let mut open = OpenTrayMenu {
        model: model(&core, false),
        autostart,
        invalidated: false,
    };
    let _ = core.handle_observation(
        &logger,
        Observation::UserPresence(crate::events::UserPresence::Present),
    );
    assert!(
        !open.invalidate_if_changed(&model(&core, false)),
        "unrelated observation"
    );
    assert!(open.accepts_selection(&model(&core, false)));
}

#[cfg(test)]
#[test]
fn autostart_status_locale_lock_and_quit_invalidate_tracked_selections() {
    use crate::autostart::Status;

    let logger = Logger::open_or_degraded(None);
    let hwnd = std::ptr::null_mut();
    let off = AutostartItem::on_menu_open(|| Ok(Status::Off));
    let on = AutostartItem::on_menu_open(|| Ok(Status::On));
    let state = TrayState::from_core(MonitorStatus::default(), false, false, true);
    let shell = Adapter::new(hwnd, &logger, "en");
    let open = || OpenTrayMenu {
        model: shell.menu_model(&state, true, off, false),
        autostart: off,
        invalidated: false,
    };

    let mut error = state.clone();
    error.keep_awake_toggle_failed = true;
    for current in [
        shell.menu_model(&state, true, on, false),
        shell.menu_model(&state, true, AutostartItem::default(), false),
        shell.menu_model(&error, true, off, false),
        Adapter::new(hwnd, &logger, "en")
            .with_autostart_notice(Some("tray-status-autostart-failed"))
            .menu_model(&state, true, off, false),
        Adapter::new(hwnd, &logger, "fr").menu_model(&state, true, off, false),
    ] {
        let mut open = open();
        assert!(!open.accepts_selection(&current));
        assert!(open.invalidate_if_changed(&current));
        assert!(!open.invalidate_if_changed(&current));
    }
    for observation in [
        Observation::SessionLock { session_id: 1 },
        MenuAction::Quit.observation().unwrap(),
    ] {
        let mut open = open();
        let current = shell.menu_model(&state, true, off, false);
        assert!(open.accepts_selection(&current));
        assert!(observation_dismisses_tray_menu(observation));
        assert!(open.invalidate());
        assert!(!open.accepts_selection(&current));
    }
}

#[cfg(test)]
#[test]
fn startup_and_locale_notifications_use_the_same_language_for_tray_and_active_request() {
    use crate::gate::{ConfigLock, win32::Win32ConfigLock};
    use crate::platform::keep_awake::tests::FakePower;
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_MESSAGE, PM_REMOVE, PeekMessageW};

    let dir =
        std::env::temp_dir().join(powertamer_contracts::windows_pipe::new_instance_id().unwrap());
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(
        dir.join("general.json"),
        r#"{"schema_version":1,"settings":{"locale":"fr"}}"#,
    )
    .unwrap();
    let lock = Win32ConfigLock::new(crate::paths::monitors_config_lock_path(&dir));
    let config = Config::new(dir.clone(), lock.try_acquire_shared().unwrap().into());
    let logger = Arc::new(Logger::open(&dir).unwrap());
    let bridge = KeepAwakeApply::new(Arc::default(), logger.clone());
    // SAFETY: STATIC is a system class. The message-only test window is owned by this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    bridge.notifier.set_hwnd(hwnd);

    let english = || Some("en-US".into());
    let mut language = WindowLanguage::startup(Some(&config), english);
    let power = FakePower::default();
    let mut runtime = power.runtime(language.effective());
    assert_eq!(runtime.set_live_enabled(true), Ok(()));
    let reason = |locale| crate::i18n::keep_awake_reason(Some(locale), |_, code| panic!("{code}"));
    let tray_text = |locale| {
        Adapter::new(hwnd, &logger, locale).text(MenuAction::SetKeepAwake(true).key(), None)
    };
    assert_eq!(language.effective(), "fr");
    assert_eq!(*power.reasons.borrow(), [reason("fr")]);
    let french_menu = tray_text(language.effective());
    assert_ne!(french_menu, tray_text("en"));

    for (saved, resolved) in [("system", "en"), ("fr", "fr"), ("system", "en")] {
        bridge.locale_changed(LocalePreference::from_saved(Some(saved)));
        let mut msg = MSG::default();
        // SAFETY: The live window belongs to this thread and msg has writable storage.
        assert_ne!(
            unsafe {
                PeekMessageW(
                    &mut msg,
                    hwnd,
                    WM_APP_KEEP_AWAKE_LANGUAGE,
                    WM_APP_KEEP_AWAKE_LANGUAGE,
                    PM_REMOVE,
                )
            },
            0
        );
        assert_eq!(
            language.refresh(&bridge.notifier, english),
            Refresh::AppearanceChanged
        );
        runtime.refresh_language(language.effective());
        assert!(runtime.active());
        assert_eq!(language.effective(), resolved);
        assert_eq!(power.reasons.borrow().last(), Some(&reason(resolved)));
        assert_eq!(
            tray_text(language.effective()) == french_menu,
            resolved == "fr"
        );
        if saved == "fr" {
            assert_eq!(
                language.refresh(&bridge.notifier, || panic!("pinned locale queried Windows")),
                Refresh::StateChanged
            );
        }
    }
    assert_eq!(
        language.refresh(&bridge.notifier, || Some("fr-CA".into())),
        Refresh::AppearanceChanged
    );
    runtime.refresh_language(language.effective());
    assert!(runtime.active());
    assert_eq!(tray_text(language.effective()), french_menu);
    assert_eq!(
        *power.reasons.borrow(),
        [
            reason("fr"),
            reason("en"),
            reason("fr"),
            reason("en"),
            reason("fr")
        ]
    );

    bridge.close();
    // SAFETY: This thread owns the test window and the notifier has been cleared.
    assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
    drop(config);
    drop(bridge);
    drop(logger);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn failed_window_initialization_never_opens_pipe_admission() {
    struct Observer;

    impl WindowObserver for Observer {
        fn on_window_ready(
            &mut self,
            _: &Logger,
            _: bool,
            _: WindowNotifier,
        ) -> Vec<WindowCommand> {
            unreachable!()
        }

        fn on_observation(
            &mut self,
            _: &Logger,
            _: &CoreState,
            _: Observation,
        ) -> Vec<WindowCommand> {
            unreachable!()
        }

        fn on_sync_lock_timer(&mut self, _: &Logger, _: &CoreState) -> Vec<WindowCommand> {
            unreachable!()
        }

        fn on_sync_restore_timer(&mut self) -> Vec<WindowCommand> {
            unreachable!()
        }

        fn on_end_session_true(&mut self, _: &Logger) {}

        fn on_explicit_quit(&mut self, _: &Logger) -> crate::quit::MonitorOutcome {
            unreachable!()
        }
        fn on_quit_refused(&mut self) {
            unreachable!()
        }
    }

    let dir =
        std::env::temp_dir().join(powertamer_contracts::windows_pipe::new_instance_id().unwrap());
    std::fs::create_dir(&dir).unwrap();
    let logger = Arc::new(Logger::open(&dir).unwrap());
    let class_name = to_wide(WINDOW_CLASS_NAME);
    // SAFETY: GetModuleHandleW(null) returns this executable's module handle.
    let module = unsafe { GetModuleHandleW(std::ptr::null()) };
    // SAFETY: Zero is valid for unused WNDCLASSEXW fields.
    let mut class: WNDCLASSEXW = unsafe { std::mem::zeroed() };
    class.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    class.hInstance = module;
    class.lpszClassName = class_name.as_ptr();
    class.lpfnWndProc = Some(DefWindowProcW);
    // SAFETY: The structure and class name live through registration. No window uses the class.
    assert_ne!(unsafe { RegisterClassExW(&class) }, 0);
    let window = Arc::new(KeepAwakeApply::new(Arc::default(), logger.clone()));
    let started = Cell::new(false);
    let result = run_event_loop(
        &logger,
        &mut CoreState::default(),
        &mut Observer,
        None,
        WindowLanguage::startup(None, || None),
        window.clone(),
        |_, _| {
            started.set(true);
            Ok(None)
        },
    );
    unregister_class(&class_name, module, &logger);
    assert_eq!(result, Err("register_class"));
    assert!(!started.get());
    assert_eq!(window.notifier.hwnd.load(Ordering::Acquire), 0);
    drop(window);
    drop(logger);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
mod autostart_tests {
    use super::*;
    use crate::autostart::Status;

    #[test]
    fn a_late_autostart_status_is_drained_after_the_menu_closed() {
        let (send, receive) = mpsc::channel();
        let mut query = TrayMenuQuery {
            pending_tray_menu: None,
            in_flight: Some(receive),
        };
        query.drain_late();
        assert!(query.in_flight.is_some(), "the worker is still running");
        send.send(AutostartItem::default()).unwrap();
        query.drain_late();
        assert!(
            query.in_flight.is_none(),
            "a finished query must not block the next opening"
        );
    }

    fn pending_query(deadline: Instant) -> (TrayMenuQuery, mpsc::Sender<AutostartItem>) {
        let (send, receive) = mpsc::channel();
        (
            TrayMenuQuery {
                pending_tray_menu: Some(PendingTrayMenu {
                    request: MenuRequest {
                        anchor: windows_sys::Win32::Foundation::POINT { x: 42, y: 0 },
                        keyboard: true,
                    },
                    deadline,
                }),
                in_flight: Some(receive),
            },
            send,
        )
    }

    #[test]
    fn tray_menu_uses_ready_results_and_clears_a_scheduler_failure() {
        let now = Instant::now();
        for result in [Ok(Status::On), Err(Failure::os("query_task", 5))] {
            let (mut query, send) = pending_query(now + Duration::from_secs(1));
            let item = AutostartItem::on_menu_open(|| result);
            assert!(query.finish(now).is_none());
            send.send(item).unwrap();
            let (request, selected) = query.finish(now).unwrap();
            assert_eq!(request.anchor.x, 42);
            assert!(request.keyboard);
            assert_eq!(selected, item);
            assert!(query.pending_tray_menu.is_none());
            assert!(query.in_flight.is_none());
            assert!(query.finish(now).is_none());
        }
    }

    #[test]
    fn tray_menu_times_out_without_releasing_the_in_flight_query_or_reopening() {
        let deadline = Instant::now();
        let (mut query, send) = pending_query(deadline);
        let (request, item) = query.finish(deadline).unwrap();
        assert_eq!(request.anchor.x, 42);
        assert!(request.keyboard);
        assert_eq!(item, AutostartItem::default());
        assert!(query.pending_tray_menu.is_none());
        assert_eq!(query.collect_result(), None);
        assert!(query.in_flight.is_some());

        let late = AutostartItem::on_menu_open(|| Ok(Status::On));
        send.send(late).unwrap();
        assert!(query.finish(deadline).is_none());
        assert_eq!(query.collect_result(), Some(late));
        assert!(query.in_flight.is_none());
    }

    #[test]
    fn tray_menu_deadline_handles_a_lost_wakeup_or_disconnected_worker() {
        let deadline = Instant::now();
        for send_result in [true, false] {
            let (mut query, send) = pending_query(deadline);
            if send_result {
                send.send(AutostartItem::on_menu_open(|| Ok(Status::On)))
                    .unwrap();
            }
            drop(send);
            let (request, item) = query.finish(deadline).unwrap();
            assert_eq!(request.anchor.x, 42);
            assert!(request.keyboard);
            assert_eq!(item, AutostartItem::default());
            assert!(query.pending_tray_menu.is_none());
            assert!(query.collect_result().is_some());
            assert!(query.in_flight.is_none());
        }
    }

    #[test]
    fn autostart_change_shows_pending_then_visibly_reports_failure() {
        use crate::autostart::{BUSY_OR_BLOCKED, PATH_CONTAINS_PERCENT};

        let percent = Failure::os(PATH_CONTAINS_PERCENT, 123);
        let rejected = Failure::os(BUSY_OR_BLOCKED, 170);
        let timeout = Failure::uncertain("create_task", 1460);
        for (failure, key) in [
            (percent, "tray-status-autostart-path-percent"),
            (rejected, "tray-status-autostart-busy-or-blocked"),
            (timeout, "tray-status-autostart-uncertain"),
            (
                Failure::schtasks("create_task", 5),
                "tray-status-autostart-failed",
            ),
        ] {
            let (send, result) = mpsc::channel();
            let mut state = AutostartChange::Pending {
                result,
                worker: std::thread::spawn(|| ()),
            };
            assert_eq!(state.notice_key(), Some("tray-status-autostart-pending"));
            assert!(!state.collect());
            send.send(Err(failure)).unwrap();
            assert!(state.collect());
            assert_eq!(state.notice_key(), Some(key));
        }
    }
}

#[cfg(test)]
mod local_quit_tests {
    use super::*;

    struct Observer;

    impl WindowObserver for Observer {
        fn on_window_ready(
            &mut self,
            _: &Logger,
            _: bool,
            _: WindowNotifier,
        ) -> Vec<WindowCommand> {
            Vec::new()
        }

        fn on_observation(
            &mut self,
            _: &Logger,
            _: &CoreState,
            _: Observation,
        ) -> Vec<WindowCommand> {
            Vec::new()
        }

        fn on_sync_lock_timer(&mut self, _: &Logger, _: &CoreState) -> Vec<WindowCommand> {
            Vec::new()
        }

        fn on_sync_restore_timer(&mut self) -> Vec<WindowCommand> {
            Vec::new()
        }

        fn on_end_session_true(&mut self, _: &Logger) {}

        fn on_explicit_quit(&mut self, _: &Logger) -> crate::quit::MonitorOutcome {
            unreachable!("the test closure stands in for the quit routine")
        }

        fn on_quit_refused(&mut self) {}
    }

    fn with_context(test: impl FnOnce(&WindowContext<'_>)) {
        let dir = std::env::temp_dir()
            .join(powertamer_contracts::windows_pipe::new_instance_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let logger = Arc::new(Logger::open(&dir).unwrap());
        let mut core = CoreState::default();
        let mut observer = Observer;
        let keep_awake_apply = Arc::new(KeepAwakeApply::new(Arc::default(), logger.clone()));
        let ctx = WindowContext {
            logger: &logger,
            core: RefCell::new(&mut core),
            observer: RefCell::new(&mut observer),
            notifier: keep_awake_apply.notifier.clone(),
            taskbar_created_msg: 0,
            registrations: Registrations::default(),
            window_destroyed: Cell::new(false),
            quit_posted: Cell::new(false),
            panicked: Cell::new(false),
            keep_awake_language_pending: Cell::new(false),
            language: Cell::new(WindowLanguage::startup(None, || None)),
            tray: Presentation::default(),
            tray_appearance_pending: Cell::new(false),
            open_tray_menu: RefCell::default(),
            tray_menu_query: RefCell::default(),
            autostart_change: RefCell::default(),
            ui_launch_notice: Cell::new(None),
            keep_awake_toggle: RefCell::new(None),
            keep_awake_apply: keep_awake_apply.clone(),
            section_pipe: RefCell::default(),
            log_path: None,
        };
        test(&ctx);
        drop(ctx);
        drop(keep_awake_apply);
        drop(logger);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// #448: a tray Quit or `WM_CLOSE` must reach the quit routine with `core` free for its
    /// `borrow_mut`. A closure stands in for `execute_quit`, which closes the session's real
    /// settings window (`close_real_ui`).
    #[test]
    fn local_quit_runs_the_routine_with_core_free() {
        with_context(|ctx| {
            let mut runs = 0;
            for req in [
                crate::quit::QuitRequest::tray_quit(),
                crate::quit::QuitRequest::unclassified_wm_close(),
            ] {
                let result =
                    ctx.admit_and_run_local_quit_with(std::ptr::null_mut(), req, |ctx, _| {
                        // Panics with `already borrowed` if the admission still holds `core`.
                        let _core = ctx.core.borrow_mut();
                        runs += 1;
                        0
                    });
                assert_eq!(result, 0);
            }
            // The tray Quit runs the routine; the `WM_CLOSE` joins the routine already running.
            assert_eq!(runs, 1);
        });
    }

    /// ADR 0038 §3: a local stop that arrives while the updater's attempt waits in the queue
    /// never runs the routine (and so never the updater's handoff); it joins as a plain quit.
    #[test]
    fn local_quit_during_an_updater_attempt_joins_instead_of_running() {
        with_context(|ctx| {
            let _wait = ctx
                .core
                .borrow()
                .quit
                .request_updater(false, |_| true)
                .unwrap();
            for req in [
                crate::quit::QuitRequest::tray_quit(),
                crate::quit::QuitRequest::unclassified_wm_close(),
            ] {
                let result =
                    ctx.admit_and_run_local_quit_with(std::ptr::null_mut(), req, |_, _| {
                        panic!("a local stop must not run the routine of an updater attempt")
                    });
                assert_eq!(result, 0);
            }
            assert!(ctx.keep_awake_apply.take_pending_updater(1).is_none());
        });
    }
}

/// ADR 0038 §3: a `WM_CLOSE` queued while the window thread drains is seen at the cutoff before
/// Phase 2, and it stays queued so the ordinary quit still runs it afterwards. This covers the
/// check only; its call in `execute_updater_quit` needs a staged install and is not driven here.
#[cfg(test)]
#[test]
fn a_wm_close_queued_during_the_drain_is_seen_and_left_queued() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, HWND_MESSAGE, PM_REMOVE, PeekMessageW,
    };
    // SAFETY: STATIC is a system class. The message-only test window is owned by this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    assert!(!wm_close_queued(hwnd));
    // SAFETY: the window belongs to this thread.
    assert_ne!(unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) }, 0);
    assert!(wm_close_queued(hwnd));
    assert!(wm_close_queued(hwnd), "peeking leaves the message queued");
    let mut msg = MSG::default();
    // SAFETY: the window belongs to this thread and msg has writable storage.
    assert_ne!(
        unsafe { PeekMessageW(&mut msg, hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE) },
        0
    );
    assert_eq!(msg.message, WM_CLOSE);
    assert!(!wm_close_queued(hwnd));
    // SAFETY: the window belongs to this thread.
    unsafe { DestroyWindow(hwnd) };
}
