//! Per-monitor serial workers, bounded global DDC concurrency, and write-ahead transactions.

mod pool;
mod reconcile;
mod worker;

pub use self::pool::MonitorWorkerPool;
use crate::clock::Clock;
use crate::events::DisplayState;
use crate::journal::store::JournalWriter;
use crate::log::{FieldValue, Logger};
use crate::monitors::ddc::DdcBackend;
use crate::monitors::discovery::{DetailsSink, MonitorDiscovery, WmiGap};
use crate::monitors::identity::{DiscoverySnapshot, MonitorDetails, extract_edid_model_id};
use crate::monitors::policy::{
    ControlMode, MonitorInstanceSettings, OffTrigger, SessionAuth, YieldCause,
};
use crate::monitors::quirks::{MonitorQuirk, QUIRKS_TABLE, lookup_quirk_in};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Maximum concurrent in-flight DDC/CI calls across all monitors (shared I2C/DDC buses).
pub const DEFAULT_MAX_CONCURRENT_DDC: usize = 2;

/// Normal bounded retry count for runtime DDC/CI writes.
pub const NORMAL_DDC_MAX_ATTEMPTS: u32 = 3;

/// Retry backoff between normal runtime DDC/CI attempts.
pub const NORMAL_DDC_RETRY_BACKOFF_MS: u64 = 500;

const RESTORE_FOLLOWUP_DELAYS_MS: [u64; 3] = [2_000, 5_000, 15_000];
const INITIAL_RESTORE_BUDGET_MS: u64 = 15_000;
const TERMINAL_CHECK_GRACE_MS: u64 = 3_000;
const FALLBACK_VERIFY_MAX_READS: u32 = 3;
const FALLBACK_VERIFY_WINDOW_MS: u64 = 3_000;
const FALLBACK_VERIFY_INTERVAL_MS: u64 = 1_000;
// Reserve the remaining space in an 8 KiB log line for the envelope and record ID.
const SNAPSHOT_OUTPUTS_MAX_BYTES: usize = 6 * 1024;
const SNAPSHOT_RECORD_ID_MAX_BYTES: usize = 128;

/// Total synchronous budget for `WM_ENDSESSION(TRUE)` cleanup (ADR 0005 section 4).
#[cfg(any(windows, test))]
pub const END_SESSION_BUDGET_MS: u64 = 1_500;

struct DdcSemaphore {
    permits: Mutex<usize>,
    cv: Condvar,
}

struct SemaphorePermit<'a> {
    sem: &'a DdcSemaphore,
}

impl Drop for SemaphorePermit<'_> {
    fn drop(&mut self) {
        let mut count = self.sem.permits.lock().unwrap_or_else(|p| p.into_inner());
        *count = count.saturating_add(1);
        self.sem.cv.notify_one();
    }
}

impl DdcSemaphore {
    fn new(max_permits: usize) -> Self {
        Self {
            permits: Mutex::new(max_permits.max(1)),
            cv: Condvar::new(),
        }
    }

    fn acquire(&self, clock: &dyn Clock, deadline_ms: Option<u64>) -> Option<SemaphorePermit<'_>> {
        let mut count = self.permits.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if *count > 0 {
                *count -= 1;
                return Some(SemaphorePermit { sem: self });
            }
            if let Some(deadline) = deadline_ms {
                let now = clock.now_monotonic_ms();
                if now >= deadline {
                    return None;
                }
                let slice = (deadline - now).min(25);
                let (next, _) = self
                    .cv
                    .wait_timeout(count, Duration::from_millis(slice))
                    .unwrap_or_else(|p| p.into_inner());
                count = next;
            } else {
                count = self.cv.wait(count).unwrap_or_else(|p| p.into_inner());
            }
        }
    }
}

#[derive(Debug, Clone)]
enum DesiredIntent {
    On,
    Off {
        trigger: OffTrigger,
        quirk: MonitorQuirk,
    },
    LeaseYield,
    YieldLoss {
        #[allow(dead_code)]
        cause: YieldCause,
    },
}

#[derive(Debug, Clone)]
struct WorkerCommand {
    generation: u64,
    intent: WorkerIntent,
    max_attempts: u32,
    deadline_ms: Option<u64>,
}

#[derive(Debug, Clone)]
enum WorkerIntent {
    Off {
        trigger: OffTrigger,
        quirk: MonitorQuirk,
    },
    Restore(RestoreIntent),
}

#[derive(Debug, Clone, Copy, Default)]
struct RestoreIntent {
    return_only: bool,
    followup: RestoreFollowup,
}

#[derive(Debug, Clone, Copy, Default)]
enum RestoreFollowup {
    #[default]
    None,
    Schedule(FollowupAuthorization),
    Timed(FollowupAuthorization, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FollowupAuthorization {
    epoch: u64,
    observation_generation: u64,
    at_lock_screen: bool,
}

#[derive(Default)]
struct RestoreObservations {
    generation: u64,
    topology_generation: u64,
    locked: Option<bool>,
    display: Option<DisplayState>,
    remote_or_disconnected: bool,
}

#[derive(Debug)]
struct RestoreFollowups {
    generation: u64,
    authorization: FollowupAuthorization,
    initial_deadline_ms: Option<u64>,
    started_ms: u64,
    next: usize,
    terminal: Option<TerminalCheck>,
    lineages: Vec<String>,
    verification_only: bool,
}

#[derive(Debug)]
struct TerminalCheck {
    expires_ms: u64,
    claimed: bool,
}

impl RestoreFollowups {
    fn deadline(&self, slot_generation: u64) -> Option<u64> {
        if self.generation != slot_generation {
            return None;
        }
        if let Some(deadline) = self.initial_deadline_ms {
            return Some(deadline);
        }
        if let Some(terminal) = &self.terminal {
            return Some(terminal.expires_ms);
        }
        RESTORE_FOLLOWUP_DELAYS_MS
            .get(self.next)
            .map(|delay| self.started_ms.saturating_add(*delay))
    }
}

#[derive(Debug, Default)]
struct MonitorSlot {
    generation: u64,
    latest_intent: Option<DesiredIntent>,
    pending: Option<WorkerCommand>,
    worker_running: bool,
    in_flight: bool,
    degraded: bool,
    /// Why this session gave up this monitor. A `relinquished` journal record blocks it on its
    /// own: see [`PoolShared::is_relinquished`].
    yielded: Option<YieldCause>,
    followups: Option<RestoreFollowups>,
    lost_records: HashMap<String, u64>,
    unknown_records: HashSet<String>,
    monitor_name: Option<String>,
}

type RestoreCallback = Arc<dyn Fn() + Send + Sync>;
/// Receives every discovery result: the latest snapshot with display-only details for each of
/// its monitors (same order), or the Win32 error that prevented it.
pub type DiscoveryCallback =
    Arc<dyn Fn(Result<(&DiscoverySnapshot, &[MonitorDetails]), u32>) + Send + Sync>;

struct PoolState {
    auth: SessionAuth,
    control_mode: ControlMode,
    display_yielded: bool,
    shutting_down: bool,
    quitting: bool,
    instance_settings: HashMap<String, MonitorInstanceSettings>,
    fallback_config_known: bool,
    latest_snapshot: DiscoverySnapshot,
    slots: HashMap<String, MonitorSlot>,
    on_restore_succeeded: Option<RestoreCallback>,
    on_followups_changed: Option<RestoreCallback>,
    followup_epoch: u64,
    followups_enabled: bool,
}

struct PoolShared {
    journal: Arc<JournalWriter>,
    ddc: Arc<dyn DdcBackend>,
    discovery: Arc<dyn MonitorDiscovery>,
    clock: Arc<dyn Clock>,
    logger: Arc<Logger>,
    semaphore: DdcSemaphore,
    quirks: &'static [MonitorQuirk],
    retry_backoff_ms: u64,
    #[cfg(windows)]
    on_tray_status_changed: std::sync::OnceLock<RestoreCallback>,
    on_discovery: std::sync::OnceLock<DiscoveryCallback>,
    presentation: Arc<Presentation>,
    state: Mutex<PoolState>,
    restore_observations: Mutex<RestoreObservations>,
    active_workers: Arc<AtomicUsize>,
    done: Arc<WorkerDone>,
    #[cfg(test)]
    fail_worker_spawn: std::sync::atomic::AtomicBool,
}

/// Lock-independent completion signal for worker threads.
///
/// Kept outside `PoolShared` so an exiting worker can release its `Arc<PoolShared>` (and with it
/// the journal and its gate lease) before it signals completion.
struct WorkerDone {
    mu: Mutex<()>,
    cv: Condvar,
}

impl MonitorWorkerPool {
    /// Creates a new worker pool backed by `journal` (which owns the per-user gate lease).
    #[cfg(any(windows, test))]
    pub fn new(
        auth: SessionAuth,
        journal: Arc<JournalWriter>,
        ddc: Arc<dyn DdcBackend>,
        discovery: Arc<dyn MonitorDiscovery>,
        clock: Arc<dyn Clock>,
        logger: Arc<Logger>,
    ) -> Self {
        Self::with_options(
            auth,
            journal,
            ddc,
            discovery,
            clock,
            logger,
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            NORMAL_DDC_RETRY_BACKOFF_MS,
        )
    }

    /// Creates a worker pool with custom concurrency, quirk table, and retry backoff (for tests).
    #[allow(clippy::too_many_arguments)]
    pub fn with_options(
        auth: SessionAuth,
        journal: Arc<JournalWriter>,
        ddc: Arc<dyn DdcBackend>,
        discovery: Arc<dyn MonitorDiscovery>,
        clock: Arc<dyn Clock>,
        logger: Arc<Logger>,
        max_concurrent_ddc: usize,
        quirks: &'static [MonitorQuirk],
        retry_backoff_ms: u64,
    ) -> Self {
        Self {
            shared: Arc::new(PoolShared {
                journal,
                ddc,
                discovery,
                clock,
                logger,
                semaphore: DdcSemaphore::new(max_concurrent_ddc),
                quirks,
                retry_backoff_ms,
                #[cfg(windows)]
                on_tray_status_changed: std::sync::OnceLock::new(),
                on_discovery: std::sync::OnceLock::new(),
                presentation: Arc::new(Presentation::default()),
                state: Mutex::new(PoolState {
                    auth,
                    control_mode: ControlMode::Active,
                    display_yielded: false,
                    shutting_down: false,
                    quitting: false,
                    instance_settings: HashMap::new(),
                    fallback_config_known: true,
                    latest_snapshot: DiscoverySnapshot::default(),
                    slots: HashMap::new(),
                    on_restore_succeeded: None,
                    on_followups_changed: None,
                    followup_epoch: 0,
                    followups_enabled: true,
                }),
                restore_observations: Mutex::default(),
                active_workers: Arc::new(AtomicUsize::new(0)),
                done: Arc::new(WorkerDone {
                    mu: Mutex::new(()),
                    cv: Condvar::new(),
                }),
                #[cfg(test)]
                fail_worker_spawn: std::sync::atomic::AtomicBool::new(false),
            }),
        }
    }

    fn key(resource_id: &str) -> String {
        resource_id.to_ascii_uppercase()
    }

    fn instance_settings_from_map(
        map: &HashMap<String, MonitorInstanceSettings>,
        resource_id: &str,
    ) -> MonitorInstanceSettings {
        map.get(&Self::key(resource_id))
            .copied()
            .unwrap_or_default()
    }

    fn effective_wake_at_lock_screen(
        map: &HashMap<String, MonitorInstanceSettings>,
        quirks: &[MonitorQuirk],
        resource_id: &str,
    ) -> bool {
        if let Some(settings) = map.get(&Self::key(resource_id)) {
            return settings.wake_at_lock_screen;
        }
        extract_edid_model_id(resource_id)
            .as_deref()
            .and_then(|m| lookup_quirk_in(quirks, m))
            .is_some_and(|q| q.default_wake_at_lock_screen)
    }
}

/// Latest-wins hand-off to the one presentation worker that reads display-only details.
#[derive(Default)]
struct Presentation {
    state: Mutex<PresentationState>,
    wake: Condvar,
}

#[derive(Default)]
struct PresentationState {
    /// Sequence of the latest discovery observation, successes and failures alike. It is
    /// separate from every restore generation and from the section revision.
    sequence: u64,
    /// At most one request: a newer one replaces it.
    pending: Option<(u64, DiscoverySnapshot)>,
    started: bool,
    closed: bool,
}

impl PresentationState {
    /// Whether the observation `sequence` is still the latest one.
    fn is_current(&self, sequence: u64) -> bool {
        !self.closed && self.sequence == sequence
    }
}

impl Presentation {
    fn lock(&self) -> std::sync::MutexGuard<'_, PresentationState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Stops the worker without waiting for it; a blocked native call finishes on its own.
    fn close(&self) {
        self.lock().closed = true;
        self.wake.notify_all();
    }

    fn run(&self, discovery: &dyn MonitorDiscovery, notify: &DiscoveryCallback, logger: &Logger) {
        loop {
            let (sequence, snapshot) = {
                let mut state = self.lock();
                loop {
                    if state.closed {
                        return;
                    }
                    if let Some(request) = state.pending.take() {
                        break request;
                    }
                    state = self.wake.wait(state).unwrap_or_else(|p| p.into_inner());
                }
            };
            let mut sink = ObservedDetails {
                presentation: self,
                sequence,
                snapshot: &snapshot,
                notify,
                logger,
            };
            // No lock is held during the native calls. What was published before a panic stays.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                discovery.describe(&snapshot, &mut sink);
            }));
        }
    }
}

/// The details of one observation, published while it is the latest.
struct ObservedDetails<'a> {
    presentation: &'a Presentation,
    sequence: u64,
    snapshot: &'a DiscoverySnapshot,
    notify: &'a DiscoveryCallback,
    logger: &'a Logger,
}

impl DetailsSink for ObservedDetails<'_> {
    fn publish(&mut self, details: Vec<MonitorDetails>) {
        // The check and the publication are atomic with respect to newer observations.
        let state = self.presentation.lock();
        if state.is_current(self.sequence) {
            (self.notify)(Ok((self.snapshot, &details)));
        }
    }

    fn is_current(&self) -> bool {
        self.presentation.lock().is_current(self.sequence)
    }

    fn wmi_incomplete(&self, gap: WmiGap) {
        self.logger.info(
            "monitor_wmi_facts_incomplete",
            &[
                ("expected", FieldValue::U64(gap.expected as u64)),
                ("matched", FieldValue::U64(gap.matched as u64)),
                ("rows", FieldValue::U64(gap.rows as u64)),
                ("os_error", FieldValue::I64(gap.error.map_or(0, i64::from))),
            ],
        );
    }
}

impl Drop for PoolShared {
    fn drop(&mut self) {
        self.presentation.close();
    }
}

impl PoolShared {
    /// Stores a successful discovery as the latest topology and publishes the basic observation
    /// without display-only details. The details follow from the presentation worker, so a slow
    /// native call never delays restore. Runs on the coordinator or a DDC worker, never on the
    /// window thread.
    fn publish_discovery(&self, result: Result<&DiscoverySnapshot, u32>) {
        if let Ok(snapshot) = result {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.latest_snapshot = snapshot.clone();
        }
        let Some(notify) = self.on_discovery.get() else {
            return;
        };
        let mut state = self.presentation.lock();
        state.sequence += 1;
        match result {
            Ok(snapshot) => {
                state.pending = Some((state.sequence, snapshot.clone()));
                notify(Ok((snapshot, &[])));
                drop(state);
                self.presentation.wake.notify_one();
            }
            Err(code) => {
                state.pending = None;
                notify(Err(code));
            }
        }
    }

    /// Starts the single presentation worker once the discovery callback is known.
    fn start_presentation(&self, notify: DiscoveryCallback) {
        {
            let mut state = self.presentation.lock();
            if state.started || state.closed {
                return;
            }
            state.started = true;
        }
        let presentation = Arc::clone(&self.presentation);
        let discovery = Arc::clone(&self.discovery);
        let logger = Arc::clone(&self.logger);
        let spawned = std::thread::Builder::new()
            .name("monitor-presentation".to_owned())
            .spawn(move || presentation.run(discovery.as_ref(), &notify, &logger));
        if spawned.is_err() {
            self.logger.warn("monitor_presentation_spawn_failed", &[]);
        }
    }
}

impl PoolShared {
    /// Whether automatic writes to this monitor are blocked, by a yield of this session or by a
    /// `relinquished` record (ADR 0005 §1). Only reads the journal, so it may run under the pool
    /// lock.
    fn is_relinquished(&self, key: &str, slot: Option<&MonitorSlot>) -> bool {
        slot.is_some_and(|slot| slot.yielded.is_some()) || self.journal.has_relinquished_record(key)
    }

    /// Lifts the block set when this session lost the console, for each monitor with nothing left
    /// to resolve, once the session is verified to hold the console again (ADR 0004 §2). Returns
    /// how many were lifted; the caller reports them with [`Self::console_yield_lifted`] once the
    /// pool lock is released.
    ///
    /// A `restore_unverified` record does not keep this block: it refuses a new Off by itself
    /// (ADR 0019 §2), and this block would refuse the check that resolves it.
    fn lift_console_yield(&self, state: &mut PoolState) -> usize {
        if !state.auth.holds_physical_console()
            || !self.journal.holds_gate()
            || self.journal.is_degraded()
        {
            return 0;
        }
        let mut lifted = 0;
        for (key, slot) in &mut state.slots {
            if slot.yielded == Some(YieldCause::OtherSessionActive)
                && !slot.worker_running
                && slot.pending.is_none()
                && !slot.degraded
                && !self.journal.has_relinquished_record(key)
            {
                slot.yielded = None;
                lifted += 1;
            }
        }
        lifted
    }

    fn console_yield_lifted(&self, lifted: usize) {
        if lifted == 0 {
            return;
        }
        self.logger.info(
            "console_yield_lifted",
            &[("monitors", FieldValue::U64(lifted as u64))],
        );
        #[cfg(windows)]
        self.notify_tray_status_changed();
    }
}

#[cfg(windows)]
impl PoolShared {
    fn notify_tray_status_changed(&self) {
        if let Some(notify) = self.on_tray_status_changed.get() {
            notify();
        }
    }
}

#[cfg(test)]
mod tests;
