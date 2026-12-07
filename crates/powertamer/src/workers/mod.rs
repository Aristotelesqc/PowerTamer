//! Per-monitor serial workers, bounded global DDC concurrency, and write-ahead transactions.

mod worker;

use self::worker::worker_loop;
use crate::clock::Clock;
use crate::events::DisplayState;
use crate::journal::model::{Confidence, EntryPhase, JournalEntry, Operation, resource_hash};
use crate::journal::reconcile::{
    ReconcileAction, ReconcileContext, log_recovery_device_missing, migrate_inactive_sessions,
    plan_reconciliation_action,
};
use crate::journal::store::JournalWriter;
use crate::log::{FieldValue, Logger};
use crate::monitors::VCP_POWER_MODE;
use crate::monitors::ddc::DdcBackend;
use crate::monitors::discovery::MonitorDiscovery;
use crate::monitors::identity::{DiscoverySnapshot, MonitorPresence, extract_edid_model_id};
use crate::monitors::policy::{
    ControlMode, MonitorInstanceSettings, OffTrigger, SessionAuth, YieldCause, can_authorize_shared,
};
use crate::monitors::quirks::{MonitorQuirk, QUIRKS_TABLE, allows_protective_off, lookup_quirk_in};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Maximum concurrent in-flight DDC/CI calls across all monitors (shared I2C/DDC buses).
pub const DEFAULT_MAX_CONCURRENT_DDC: usize = 2;

/// Normal bounded retry count for runtime DDC/CI writes.
pub const NORMAL_DDC_MAX_ATTEMPTS: u32 = 3;

/// Retry backoff between normal runtime DDC/CI attempts.
pub const NORMAL_DDC_RETRY_BACKOFF_MS: u64 = 500;

const RESTORE_FOLLOWUP_DELAYS_MS: [u64; 3] = [2_000, 5_000, 15_000];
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
    check_already_on: bool,
    followup: RestoreFollowup,
}

#[derive(Debug, Clone, Copy, Default)]
enum RestoreFollowup {
    #[default]
    None,
    Schedule(FollowupAuthorization),
    Timed(FollowupAuthorization),
}

#[derive(Debug, Clone, Copy)]
struct FollowupAuthorization {
    epoch: u64,
    observation_generation: u64,
    at_lock_screen: bool,
}

#[derive(Default)]
struct RestoreObservations {
    generation: u64,
    locked: Option<bool>,
    display_off: bool,
    remote_or_disconnected: bool,
}

#[derive(Debug)]
struct RestoreFollowups {
    generation: u64,
    authorization: FollowupAuthorization,
    started_ms: u64,
    next: usize,
    verification: Option<Arc<[JournalEntry]>>,
}

impl RestoreFollowups {
    fn deadline(&self, slot_generation: u64) -> Option<u64> {
        if self.generation != slot_generation {
            return None;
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
    relinquished: bool,
    followups: Option<RestoreFollowups>,
}

type RestoreCallback = Arc<dyn Fn() + Send + Sync>;

struct PoolState {
    auth: SessionAuth,
    control_mode: ControlMode,
    display_yielded: bool,
    shutting_down: bool,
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
    state: Mutex<PoolState>,
    restore_observations: Mutex<RestoreObservations>,
    active_workers: Arc<AtomicUsize>,
    done: Arc<WorkerDone>,
}

/// Lock-independent completion signal for worker threads.
///
/// Kept outside `PoolShared` so an exiting worker can release its `Arc<PoolShared>` (and with it
/// the journal and its gate lease) before it signals completion.
struct WorkerDone {
    mu: Mutex<()>,
    cv: Condvar,
}

/// Coordinates serial per-monitor DDC workers, global concurrency, yields, and reconciliation.
pub struct MonitorWorkerPool {
    shared: Arc<PoolShared>,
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
                state: Mutex::new(PoolState {
                    auth,
                    control_mode: ControlMode::Active,
                    display_yielded: false,
                    shutting_down: false,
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

    /// Registers a callback invoked whenever a DDC restore succeeds or ends `restore_unverified`.
    #[cfg(any(windows, test))]
    pub fn set_on_restore_succeeded(&self, cb: RestoreCallback) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.on_restore_succeeded = Some(cb);
    }

    #[cfg(windows)]
    pub fn set_on_tray_status_changed(&self, cb: RestoreCallback) {
        let _ = self.shared.on_tray_status_changed.set(cb);
    }

    #[cfg(windows)]
    pub fn notify_tray_status_changed(&self) {
        self.shared.notify_tray_status_changed();
    }

    #[cfg(any(windows, test))]
    pub fn tray_status(&self) -> crate::tray::MonitorStatus {
        let entries = self.shared.journal.entries();
        let relinquished_keys: HashSet<_> = entries
            .iter()
            .filter(|entry| entry.phase == EntryPhase::Relinquished)
            .map(|entry| Self::key(&entry.resource_id))
            .collect();
        let degraded = self.shared.journal.is_degraded();
        let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let foreign_console = state
            .auth
            .own_session_id
            .zip(state.auth.active_console_session_id)
            .is_some_and(|(own, console)| own != console);
        let yielded = foreign_console
            || state.display_yielded
            || state.slots.values().any(|s| s.relinquished);
        let authorized = !state.shutting_down
            && can_authorize_shared(
                &state.auth,
                self.shared.journal.holds_gate(),
                !degraded,
                state.display_yielded,
                false,
            )
            .is_ok();
        crate::tray::MonitorStatus::from_journal(
            entries.into_iter().map(|entry| {
                let key = Self::key(&entry.resource_id);
                let blocked = relinquished_keys.contains(&key)
                    || state
                        .slots
                        .get(&key)
                        .is_some_and(|slot| slot.degraded || slot.relinquished);
                (entry.phase, authorized && !blocked)
            }),
            degraded,
            yielded,
        )
    }

    #[cfg(any(windows, test))]
    pub fn set_fallback_config_known(&self, known: bool) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.fallback_config_known = known;
    }

    #[cfg(any(windows, test))]
    pub fn set_on_followups_changed(&self, cb: RestoreCallback) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.on_followups_changed = Some(cb);
    }

    /// Cancels one-shots and invalidates any timed restore that is already queued.
    pub fn cancel_restore_followups(&self) {
        let callback = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            clear_restore_followups(&mut state);
            state.on_followups_changed.clone()
        };
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Publishes window observations before sending coordinator jobs. This lock only
    /// protects cached values and is never held across I/O or a coordinator operation.
    #[cfg(any(windows, test))]
    pub fn observe_restore_context(
        &self,
        locked: Option<bool>,
        display: Option<DisplayState>,
        remote_or_disconnected: bool,
        invalidate: bool,
    ) {
        let mut current = self
            .shared
            .restore_observations
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let display_off = display == Some(DisplayState::Off);
        if invalidate
            || current.locked != locked
            || current.display_off != display_off
            || current.remote_or_disconnected != remote_or_disconnected
        {
            current.generation = current.generation.wrapping_add(1);
        }
        current.locked = locked;
        current.display_off = display_off;
        current.remote_or_disconnected = remote_or_disconnected;
    }

    /// Returns the delay for the window's one-shot timer, using the earliest current slot deadline.
    #[cfg(any(windows, test))]
    pub fn next_restore_followup_delay(&self) -> Option<u32> {
        let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let now_ms = self.shared.clock.now_monotonic_ms();
        state
            .slots
            .values()
            .filter_map(restore_followup_deadline)
            .min()
            .map(|deadline| u32::try_from(deadline.saturating_sub(now_ms)).unwrap_or(u32::MAX))
    }

    /// Dispatches due one-shots via the existing serial workers without creating a new intent.
    #[cfg(any(windows, test))]
    pub fn run_due_restore_followups(&self) {
        let mut spawn_failures = Vec::new();
        let callback = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let now_ms = self.shared.clock.now_monotonic_ms();
            for (key, slot) in &mut state.slots {
                if !restore_followup_deadline(slot).is_some_and(|deadline| deadline <= now_ms) {
                    continue;
                }
                let Some(followups) = &mut slot.followups else {
                    continue;
                };
                followups.next += 1;
                if slot.pending.is_some() {
                    continue;
                }
                slot.pending = Some(WorkerCommand {
                    generation: slot.generation,
                    intent: WorkerIntent::Restore(RestoreIntent {
                        followup: RestoreFollowup::Timed(followups.authorization),
                        ..RestoreIntent::default()
                    }),
                    max_attempts: 1,
                    deadline_ms: None,
                });
                if !slot.worker_running
                    && !try_start_slot_worker(&self.shared, slot, key.clone(), key.clone())
                {
                    spawn_failures.push(resource_hash(key));
                }
            }
            state.on_followups_changed.clone()
        };
        for hash in spawn_failures {
            notify_worker_exited(&self.shared.active_workers, &self.shared.done);
            self.shared.logger.error(
                "ddc_restore_skipped",
                &[
                    ("resource_hash", FieldValue::Str(&hash)),
                    ("reason", FieldValue::Str("worker_spawn_failed")),
                ],
            );
        }
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Returns whether any managed, opted-in monitor is currently active (not already owned off).
    pub fn has_managed_monitor_to_turn_off(&self) -> bool {
        let active_owned_keys: HashSet<String> = self
            .shared
            .journal
            .entries()
            .into_iter()
            .filter(|e| e.phase.is_active_owned())
            .map(|e| Self::key(&e.resource_id))
            .collect();
        let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.latest_snapshot.monitors.iter().any(|mon| {
            if active_owned_keys.contains(&Self::key(&mon.resource_id)) {
                return false;
            }
            let settings =
                Self::instance_settings_from_map(&state.instance_settings, &mon.resource_id);
            if !settings.opted_in {
                return false;
            }
            mon.edid_model_id
                .as_deref()
                .and_then(|m| lookup_quirk_in(self.shared.quirks, m))
                .is_some_and(allows_protective_off)
        })
    }

    /// Returns whether the journal currently holds any active owned-off record.
    pub fn has_any_owned_off_record(&self) -> bool {
        self.shared
            .journal
            .entries()
            .into_iter()
            .any(|e| e.phase.is_active_owned())
    }

    /// Updates per-instance settings for `resource_id` (keyed independently of model ID).
    pub fn set_instance_settings(&self, resource_id: &str, settings: MonitorInstanceSettings) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .instance_settings
            .insert(Self::key(resource_id), settings);
    }

    /// Updates the module control mode (`Active`, `Paused`, `Disabled`, `ManualOverride`).
    #[allow(dead_code)]
    pub fn set_control_mode(&self, mode: ControlMode) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.control_mode = mode;
    }

    /// Updates console session authorization; relinquishes ownership if console is lost.
    pub fn update_auth(&self, auth: SessionAuth) {
        let callback = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let changed = state.auth != auth;
            state.auth = auth;
            if changed {
                clear_restore_followups(&mut state);
                state.on_followups_changed.clone()
            } else {
                None
            }
        };
        if let Some(callback) = callback {
            callback();
        }
        if !auth.holds_physical_console() {
            self.yield_ownership_all(YieldCause::OtherSessionActive);
        }
    }

    /// Internal v0.1 hook for temporary display yield (`stream_lease` in ADR 0004 / ADR 0005).
    ///
    /// Enabling cancels queued writes, bumps generations, keeps owned-off records intact,
    /// and prevents any new DDC writes while active. Disabling re-allows reconciliation.
    pub fn set_display_yield(&self, active: bool) {
        let changed = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let prev = state.display_yielded;
            state.display_yielded = active;
            if active {
                for slot in state.slots.values_mut() {
                    slot.generation = slot.generation.saturating_add(1);
                    slot.latest_intent = Some(DesiredIntent::LeaseYield);
                    slot.pending = None;
                }
            }
            prev != active
        };

        if changed {
            self.shared.logger.info(
                if active {
                    "display_yield_enabled"
                } else {
                    "display_yield_disabled"
                },
                &[],
            );
        }
    }

    /// Returns whether any temporary display yield (`stream_lease` hook) is currently active.
    #[allow(dead_code)]
    pub fn is_display_yielded(&self) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .display_yielded
    }

    /// Permanently yields ownership of all owned entries (for example `other_session_active`).
    pub fn yield_ownership_all(&self, cause: YieldCause) {
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            for slot in state.slots.values_mut() {
                slot.generation = slot.generation.saturating_add(1);
                slot.latest_intent = Some(DesiredIntent::YieldLoss { cause });
                slot.pending = None;
                slot.relinquished = true;
            }
        }

        if !self.shared.journal.holds_gate() {
            return;
        }

        let now = self.shared.clock.now_utc_rfc3339();
        let _ = self.shared.journal.mutate_batch(
            |entries| {
                let mut changed = false;
                for entry in entries.iter_mut() {
                    if entry.phase.authorizes_automatic_restore() {
                        entry.phase = EntryPhase::Relinquished;
                        entry.generation = entry.generation.saturating_add(1);
                        entry.updated_at_utc = now.clone();
                        changed = true;
                    }
                }
                changed
            },
            &self.shared.logger,
        );

        self.shared.logger.warn(
            "ownership_relinquished",
            &[("cause", FieldValue::Str(cause.as_str()))],
        );
    }

    /// Permanently yields ownership for a single monitor `resource_id`.
    ///
    /// If `confirmed_on` is `true`, removes the record; otherwise retains a non-authorizing
    /// `relinquished` record so PowerTamer never pretends yield was restoration.
    #[allow(dead_code)]
    pub fn yield_ownership_resource(
        &self,
        resource_id: &str,
        cause: YieldCause,
        confirmed_on: bool,
    ) {
        let key = Self::key(resource_id);
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let slot = state.slots.entry(key).or_default();
            slot.generation = slot.generation.saturating_add(1);
            slot.latest_intent = Some(DesiredIntent::YieldLoss { cause });
            slot.pending = None;
            slot.relinquished = !confirmed_on;
        }

        if !self.shared.journal.holds_gate() {
            return;
        }

        let now = self.shared.clock.now_utc_rfc3339();
        let _ = self.shared.journal.mutate_batch(
            |entries| {
                let mut changed = false;
                if confirmed_on {
                    let before = entries.len();
                    entries.retain(|e| !e.resource_id.eq_ignore_ascii_case(resource_id));
                    changed = entries.len() != before;
                } else {
                    for entry in entries.iter_mut() {
                        if entry.resource_id.eq_ignore_ascii_case(resource_id)
                            && entry.phase.authorizes_automatic_restore()
                        {
                            entry.phase = EntryPhase::Relinquished;
                            entry.generation = entry.generation.saturating_add(1);
                            entry.updated_at_utc = now.clone();
                            changed = true;
                        }
                    }
                }
                changed
            },
            &self.shared.logger,
        );

        let rhash = resource_hash(resource_id);
        self.shared.logger.warn(
            "resource_ownership_relinquished",
            &[
                ("resource_hash", FieldValue::Str(&rhash)),
                ("cause", FieldValue::Str(cause.as_str())),
                ("confirmed_on", FieldValue::Bool(confirmed_on)),
            ],
        );
    }

    /// Cancels queued writes without touching hardware (used on `PBT_APMSUSPEND`).
    pub fn cancel_queued_writes(&self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        for slot in state.slots.values_mut() {
            slot.generation = slot.generation.saturating_add(1);
            slot.pending = None;
        }
        drop(state);
        self.cancel_restore_followups();
    }

    /// Clears `shutting_down` flag when `WM_ENDSESSION(FALSE)` cancels shutdown.
    pub fn cancel_shutdown(&self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.shutting_down = false;
    }

    /// Returns the shortest protective lead time (seconds) across managed monitors, defaulting to `10`.
    #[cfg(any(windows, test))]
    pub fn min_protective_lead_time_sec(&self) -> u64 {
        let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .latest_snapshot
            .monitors
            .iter()
            .filter_map(|mon| {
                let settings =
                    Self::instance_settings_from_map(&state.instance_settings, &mon.resource_id);
                if !settings.opted_in {
                    return None;
                }
                let quirk = mon
                    .edid_model_id
                    .as_deref()
                    .and_then(|m| lookup_quirk_in(self.shared.quirks, m))?;
                if !allows_protective_off(quirk) {
                    return None;
                }
                quirk.protective_lead_time_sec
            })
            .min()
            .unwrap_or(10)
    }

    /// Enumerates monitors without writing hardware (also useful on `WM_DISPLAYCHANGE`).
    pub fn refresh_discovery_only(&self) -> Result<DiscoverySnapshot, u32> {
        let snapshot = self.shared.discovery.enumerate()?;
        for amb in &snapshot.ambiguous {
            self.shared.logger.warn(
                "monitor_identity_ambiguous",
                &[
                    ("reason", FieldValue::Str(amb.reason)),
                    (
                        "physical_count",
                        FieldValue::U64(u64::from(amb.physical_monitor_count)),
                    ),
                ],
            );
        }
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.latest_snapshot = snapshot.clone();
        Ok(snapshot)
    }

    /// Runs dead-session migration (when `is_startup`), topology discovery, and ADR 0005
    /// Section 3 startup/resume/display-change reconciliation.
    pub fn refresh_discovery_and_reconcile(
        &self,
        locked: Option<bool>,
        display_state: Option<DisplayState>,
        is_startup: bool,
        live_sessions: Option<&HashSet<u32>>,
    ) {
        if !self.shared.journal.holds_gate() {
            return;
        }
        if is_startup {
            let own_sid = self.shared.journal.session_id();
            migrate_inactive_sessions(
                &self.shared.journal,
                own_sid,
                live_sessions,
                false,
                &self.shared.logger,
            );
        }

        let snapshot = match self.refresh_discovery_only() {
            Ok(s) => s,
            Err(err) => {
                self.shared.logger.warn(
                    "monitor_discovery_failed",
                    &[("error_code", FieldValue::U64(u64::from(err)))],
                );
                return;
            }
        };

        self.reconcile_with_snapshot(
            &snapshot,
            locked,
            display_state,
            is_startup,
            &HashSet::new(),
        );
    }

    fn reconcile_with_snapshot(
        &self,
        snapshot: &DiscoverySnapshot,
        locked: Option<bool>,
        display_state: Option<DisplayState>,
        is_startup: bool,
        skip_keys: &HashSet<String>,
    ) {
        if !self.shared.journal.holds_gate() {
            return;
        }
        let entries = self.shared.journal.entries();
        if entries.is_empty() {
            return;
        }

        // Seed slot generations above any persisted generation.
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            for entry in &entries {
                let slot = state
                    .slots
                    .entry(Self::key(&entry.resource_id))
                    .or_default();
                if slot.generation <= entry.generation {
                    slot.generation = entry.generation.saturating_add(1);
                }
                if entry.phase == EntryPhase::Relinquished {
                    slot.relinquished = true;
                }
            }
        }

        let gate_held = self.shared.journal.holds_gate();
        let (auth, control_mode, display_yielded, shutting_down, instance_settings) = {
            let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            (
                state.auth,
                state.control_mode,
                state.display_yielded,
                state.shutting_down,
                state.instance_settings.clone(),
            )
        };

        let mut to_restore: Vec<String> = Vec::new();
        let mut to_restore_keys: HashSet<String> = HashSet::new();
        let now_utc = self.shared.clock.now_utc_rfc3339();

        for entry in entries {
            let key = Self::key(&entry.resource_id);
            if skip_keys.contains(&key) {
                continue;
            }
            let presence = snapshot.find_monitor(&entry.resource_id);
            let is_opted_in =
                Self::instance_settings_from_map(&instance_settings, &entry.resource_id).opted_in
                    && match &presence {
                        MonitorPresence::Present(mon) => mon
                            .edid_model_id
                            .as_deref()
                            .and_then(|m| lookup_quirk_in(self.shared.quirks, m))
                            .is_some_and(allows_protective_off),
                        _ => false,
                    };

            // Read 0xD6 only when monitor is present, console is authorized, gate is held,
            // journal is healthy, and display writes are not yielded.
            let can_read_hw = matches!(presence, MonitorPresence::Present(_))
                && auth.holds_physical_console()
                && gate_held
                && !self.shared.journal.is_degraded()
                && !display_yielded
                && entry.phase != EntryPhase::Relinquished;

            let readback = if can_read_hw {
                let _permit = self.shared.semaphore.acquire(&*self.shared.clock, None);
                self.shared
                    .ddc
                    .get_vcp(&entry.resource_id, VCP_POWER_MODE)
                    .ok()
            } else {
                None
            };

            let ctx = ReconcileContext {
                auth: &auth,
                locked,
                display_state,
                control_mode,
                display_yielded,
                monitor_presence: &presence,
                is_opted_in,
                readback_0xd6: readback,
                is_startup,
            };

            let action = plan_reconciliation_action(&entry, &ctx);
            match action {
                ReconcileAction::HoldYielded | ReconcileAction::NoOp => {}
                ReconcileAction::Relinquish { cause } => {
                    self.shared.logger.warn(
                        "reconcile_relinquished",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("cause", FieldValue::Str(cause.as_str())),
                        ],
                    );
                    let mut relinquished_in_journal = false;
                    let _ = self.shared.journal.mutate_batch(
                        |list| {
                            if let Some(target) =
                                list.iter_mut().find(|e| e.record_id == entry.record_id)
                            {
                                target.phase = EntryPhase::Relinquished;
                                target.generation = target.generation.saturating_add(1);
                                target.updated_at_utc = now_utc.clone();
                                relinquished_in_journal = true;
                                return true;
                            }
                            false
                        },
                        &self.shared.logger,
                    );
                    if relinquished_in_journal {
                        let mut s = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        s.slots
                            .entry(Self::key(&entry.resource_id))
                            .or_default()
                            .relinquished = true;
                    }
                }
                ReconcileAction::KeepAmbiguous => {
                    let rhash = resource_hash(&entry.resource_id);
                    self.shared.logger.warn(
                        "recovery_identity_ambiguous",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                        ],
                    );
                }
                ReconcileAction::MarkMissing {
                    increment_unseen_startups,
                } => {
                    let mut logged_entry = entry.clone();
                    let _ = self.shared.journal.mutate_batch(
                        |list| {
                            if let Some(target) =
                                list.iter_mut().find(|e| e.record_id == entry.record_id)
                            {
                                if target.missing_since_utc.is_none() {
                                    target.missing_since_utc = Some(now_utc.clone());
                                }
                                if increment_unseen_startups {
                                    target.unseen_startups =
                                        target.unseen_startups.saturating_add(1);
                                }
                                target.updated_at_utc = now_utc.clone();
                                logged_entry = target.clone();
                                return true;
                            }
                            false
                        },
                        &self.shared.logger,
                    );
                    log_recovery_device_missing(&self.shared.logger, &logged_entry);
                }
                ReconcileAction::DropConfirmedOn => {
                    let rhash = resource_hash(&entry.resource_id);
                    self.shared.logger.info(
                        "reconcile_confirmed_on",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                        ],
                    );
                    let _ = self
                        .shared
                        .journal
                        .remove_record(&entry.record_id, &self.shared.logger);
                }
                ReconcileAction::ReAdopt { observed_state } => {
                    let rhash = resource_hash(&entry.resource_id);
                    self.shared.logger.info(
                        "reconcile_readopt",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                        ],
                    );
                    let _ = self.shared.journal.mutate_batch(
                        |list| {
                            if let Some(target) =
                                list.iter_mut().find(|e| e.record_id == entry.record_id)
                            {
                                target.operation = Operation::Off;
                                target.generation = target.generation.saturating_add(1);
                                target.observed_state = observed_state;
                                target.missing_since_utc = None;
                                target.updated_at_utc = now_utc.clone();
                                if observed_state.is_none() {
                                    target.phase = EntryPhase::Applied;
                                    target.confidence = Confidence::Presumed;
                                }
                                return true;
                            }
                            false
                        },
                        &self.shared.logger,
                    );
                }
                ReconcileAction::RetainRecoveryOnly { observed_state } => {
                    let rhash = resource_hash(&entry.resource_id);
                    self.shared.logger.info(
                        "reconcile_recovery_only",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                        ],
                    );
                    let _ = self.shared.journal.mutate_batch(
                        |list| {
                            if let Some(target) =
                                list.iter_mut().find(|e| e.record_id == entry.record_id)
                            {
                                target.phase = EntryPhase::RecoveryOnly;
                                target.generation = target.generation.saturating_add(1);
                                target.observed_state = observed_state;
                                target.missing_since_utc = None;
                                target.updated_at_utc = now_utc.clone();
                                return true;
                            }
                            false
                        },
                        &self.shared.logger,
                    );
                }
                ReconcileAction::Restore {
                    best_effort_usability,
                } => {
                    let rhash = resource_hash(&entry.resource_id);
                    self.shared.logger.info(
                        "reconcile_restore_scheduled",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            (
                                "best_effort_usability",
                                FieldValue::Bool(best_effort_usability),
                            ),
                        ],
                    );
                    if to_restore_keys.insert(key) {
                        to_restore.push(entry.resource_id);
                    }
                }
            }
        }

        if gate_held && !self.shared.journal.is_degraded() && !display_yielded && !shutting_down {
            for resource_id in to_restore {
                self.enqueue_restore(&resource_id, RestoreIntent::default());
            }
        }
    }

    /// Handles `WM_DISPLAYCHANGE`: clears `missing_since_utc` for reappeared monitors, retries
    /// any pending allowed restore, and reconciles remaining entries.
    pub fn on_display_change(&self, locked: Option<bool>, display_state: DisplayState) {
        if !self.shared.journal.holds_gate() {
            return;
        }
        let snapshot = match self.refresh_discovery_only() {
            Ok(s) => s,
            Err(err) => {
                self.shared.logger.warn(
                    "monitor_discovery_failed",
                    &[("error_code", FieldValue::U64(u64::from(err)))],
                );
                return;
            }
        };

        let entries = self.shared.journal.entries();
        if entries.is_empty() {
            return;
        }

        let now_utc = self.shared.clock.now_utc_rfc3339();
        let mut found_ids: HashSet<String> = HashSet::new();
        for entry in &entries {
            if entry.missing_since_utc.is_some()
                && matches!(
                    snapshot.find_monitor(&entry.resource_id),
                    MonitorPresence::Present(_)
                )
            {
                let rhash = resource_hash(&entry.resource_id);
                self.shared.logger.info(
                    "recovery_device_found",
                    &[
                        ("record_id", FieldValue::Str(&entry.record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                    ],
                );
                found_ids.insert(entry.record_id.clone());
            }
        }
        if !found_ids.is_empty() {
            let _ = self.shared.journal.mutate_batch(
                |list| {
                    let mut changed = false;
                    for target in list.iter_mut() {
                        if found_ids.contains(&target.record_id)
                            && target.missing_since_utc.is_some()
                        {
                            target.missing_since_utc = None;
                            target.updated_at_utc = now_utc.clone();
                            changed = true;
                        }
                    }
                    changed
                },
                &self.shared.logger,
            );
        }

        // Seed slot generations and determine which entries have a pending Restore intent.
        enum DisplayChangeLog {
            SkipInfo {
                record_id: String,
                rhash: String,
                reason: &'static str,
            },
            SkipWarn {
                record_id: String,
                rhash: String,
                reason: &'static str,
            },
            RetryInfo {
                record_id: String,
                rhash: String,
                presence: &'static str,
            },
        }
        let mut pending_restore_resources: Vec<String> = Vec::new();
        let mut seen_pending: HashSet<String> = HashSet::new();
        let mut deferred_logs: Vec<DisplayChangeLog> = Vec::new();
        let gate_held = self.shared.journal.holds_gate();
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let auth = state.auth;
            let display_yielded = state.display_yielded;
            let shutting_down = state.shutting_down;
            let settings_map = state.instance_settings.clone();

            for entry in &entries {
                let key = Self::key(&entry.resource_id);
                let slot = state.slots.entry(key.clone()).or_default();
                if slot.generation <= entry.generation {
                    slot.generation = entry.generation.saturating_add(1);
                }
                if entry.phase == EntryPhase::Relinquished {
                    slot.relinquished = true;
                }

                if entry.phase.authorizes_automatic_restore()
                    && matches!(slot.latest_intent, Some(DesiredIntent::On))
                    && seen_pending.insert(key)
                {
                    let slot_relinquished = slot.relinquished;
                    let slot_degraded = slot.degraded;
                    let wake_at_lock = Self::effective_wake_at_lock_screen(
                        &settings_map,
                        self.shared.quirks,
                        &entry.resource_id,
                    );
                    let wake_allowed =
                        locked != Some(true) || (display_state == DisplayState::On && wake_at_lock);
                    let presence = snapshot.find_monitor(&entry.resource_id);
                    let rhash = resource_hash(&entry.resource_id);

                    if slot_degraded {
                        deferred_logs.push(DisplayChangeLog::SkipInfo {
                            record_id: entry.record_id.clone(),
                            rhash,
                            reason: "slot_degraded",
                        });
                    } else if shutting_down {
                        deferred_logs.push(DisplayChangeLog::SkipInfo {
                            record_id: entry.record_id.clone(),
                            rhash,
                            reason: "shutting_down",
                        });
                    } else if let Err(reason) = can_authorize_shared(
                        &auth,
                        gate_held,
                        !self.shared.journal.is_degraded(),
                        display_yielded,
                        slot_relinquished,
                    ) {
                        deferred_logs.push(DisplayChangeLog::SkipInfo {
                            record_id: entry.record_id.clone(),
                            rhash,
                            reason,
                        });
                    } else if !wake_allowed {
                        deferred_logs.push(DisplayChangeLog::SkipInfo {
                            record_id: entry.record_id.clone(),
                            rhash,
                            reason: if display_state == DisplayState::Off {
                                "displays_off"
                            } else {
                                "wake_at_lock_screen_disabled"
                            },
                        });
                    } else if matches!(presence, MonitorPresence::Ambiguous) {
                        deferred_logs.push(DisplayChangeLog::SkipWarn {
                            record_id: entry.record_id.clone(),
                            rhash,
                            reason: "ambiguous_identity",
                        });
                    } else {
                        let presence_str = match presence {
                            MonitorPresence::Present(_) => "present",
                            MonitorPresence::Missing => "missing",
                            MonitorPresence::Ambiguous => "ambiguous",
                        };
                        deferred_logs.push(DisplayChangeLog::RetryInfo {
                            record_id: entry.record_id.clone(),
                            rhash,
                            presence: presence_str,
                        });
                        pending_restore_resources.push(entry.resource_id.clone());
                    }
                }
            }
        }
        for item in &deferred_logs {
            match item {
                DisplayChangeLog::SkipInfo {
                    record_id,
                    rhash,
                    reason,
                } => {
                    self.shared.logger.info(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(record_id)),
                            ("resource_hash", FieldValue::Str(rhash)),
                            ("reason", FieldValue::Str(reason)),
                        ],
                    );
                }
                DisplayChangeLog::SkipWarn {
                    record_id,
                    rhash,
                    reason,
                } => {
                    self.shared.logger.warn(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(record_id)),
                            ("resource_hash", FieldValue::Str(rhash)),
                            ("reason", FieldValue::Str(reason)),
                        ],
                    );
                }
                DisplayChangeLog::RetryInfo {
                    record_id,
                    rhash,
                    presence,
                } => {
                    self.shared.logger.info(
                        "ddc_restore_retry_on_display_change",
                        &[
                            ("record_id", FieldValue::Str(record_id)),
                            ("resource_hash", FieldValue::Str(rhash)),
                            ("presence", FieldValue::Str(presence)),
                        ],
                    );
                }
            }
        }

        let pending_keys: HashSet<String> = pending_restore_resources
            .iter()
            .map(|id| Self::key(id))
            .collect();
        for resource_id in pending_restore_resources {
            self.enqueue_restore(&resource_id, RestoreIntent::default());
        }
        // Reconcile any remaining records (such as missing startup records with latest_intent == None).
        self.reconcile_with_snapshot(&snapshot, locked, Some(display_state), false, &pending_keys);
    }

    /// Requests protective Off on all managed, opted-in, unambiguous monitors.
    pub fn request_off_managed(&self, trigger: OffTrigger) {
        self.cancel_restore_followups();
        let existing = self.shared.journal.entries();
        let active_owned_keys: HashSet<String> = existing
            .iter()
            .filter(|e| e.phase.is_active_owned())
            .map(|e| Self::key(&e.resource_id))
            .collect();

        let targets_res: Result<Vec<(String, MonitorQuirk)>, &'static str> = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            // Entering DisplayOff supersedes any stale pending On intent on already-owned-off slots.
            for key in &active_owned_keys {
                if let Some(slot) = state.slots.get_mut(key)
                    && matches!(slot.latest_intent, Some(DesiredIntent::On))
                {
                    slot.generation = slot.generation.saturating_add(1);
                    slot.latest_intent = None;
                    slot.pending = None;
                }
            }

            if !self.shared.journal.holds_gate() {
                Err("gate_not_held")
            } else if self.shared.journal.is_degraded() {
                Err("journal_degraded")
            } else if !state.auth.holds_physical_console() {
                Err("not_console_session")
            } else if state.display_yielded {
                Err("display_yielded")
            } else if state.shutting_down {
                Err("shutting_down")
            } else if state.control_mode != ControlMode::Active {
                Err(match state.control_mode {
                    ControlMode::Active => "active",
                    #[cfg(test)]
                    ControlMode::Paused => "policy_paused",
                    #[cfg(test)]
                    ControlMode::Disabled => "policy_disabled",
                    #[cfg(test)]
                    ControlMode::ManualOverride => "manual_override",
                })
            } else {
                let list = state
                    .latest_snapshot
                    .monitors
                    .iter()
                    .filter_map(|mon| {
                        let settings = Self::instance_settings_from_map(
                            &state.instance_settings,
                            &mon.resource_id,
                        );
                        if !settings.opted_in {
                            return None;
                        }
                        let quirk = mon
                            .edid_model_id
                            .as_deref()
                            .and_then(|m| lookup_quirk_in(self.shared.quirks, m))?;
                        if !allows_protective_off(quirk) {
                            return None;
                        }
                        Some((mon.resource_id.clone(), *quirk))
                    })
                    .collect();
                Ok(list)
            }
        };

        let targets = match targets_res {
            Ok(list) => list,
            Err(reason) => {
                self.shared.logger.info(
                    "ddc_off_skipped",
                    &[
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
                return;
            }
        };

        if targets.is_empty() {
            let reason = if active_owned_keys.is_empty() {
                "no_managed_monitors"
            } else {
                "already_owned"
            };
            self.shared.logger.info(
                "ddc_off_skipped",
                &[
                    ("trigger", FieldValue::Str(trigger.as_str())),
                    ("reason", FieldValue::Str(reason)),
                ],
            );
            return;
        }

        for (resource_id, quirk) in targets {
            let already_owned = active_owned_keys.contains(&Self::key(&resource_id));
            if already_owned {
                let rhash = resource_hash(&resource_id);
                self.shared.logger.info(
                    "ddc_off_skipped",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str("already_owned")),
                    ],
                );
                continue;
            }
            self.enqueue_off(&resource_id, trigger, quirk);
        }
    }

    /// Requests restoration (`0xD6 = 1`) for all monitors with an authorizing journal record.
    ///
    /// When `at_lock_screen` is `true`, monitors with effective `wake_at_lock_screen == false`
    /// are skipped until unlock.
    pub fn request_restore_owned(&self, at_lock_screen: bool) {
        self.request_restore(at_lock_screen, false, false);
    }

    /// Runs explicit recovery under the live core's ownership checks and workers.
    /// As in offline recovery, confirmed On resolves the record without a write.
    #[cfg(any(windows, test))]
    pub fn request_tray_restore(&self) {
        self.request_restore(false, true, true);
    }

    /// Display-on and unlock can warrant a few later retries or read-only verification checks.
    #[cfg(any(windows, test))]
    pub fn request_restore_with_followups(&self, at_lock_screen: bool) {
        self.request_restore(at_lock_screen, true, false);
    }

    fn request_restore(&self, at_lock_screen: bool, followups: bool, check_already_on: bool) {
        let entries = self.shared.journal.entries();
        if entries.is_empty() {
            if check_already_on {
                self.shared.logger.info(
                    "ddc_restore_skipped",
                    &[("reason", FieldValue::Str("no_authorizing_record"))],
                );
            }
            return;
        }

        let mut seen = HashSet::new();
        for entry in entries {
            let key = Self::key(&entry.resource_id);
            let rhash = resource_hash(&entry.resource_id);
            if !(entry.phase.authorizes_automatic_restore()
                || check_already_on && entry.phase == EntryPhase::RestoreUnverified)
            {
                self.shared.logger.info(
                    "ddc_restore_skipped",
                    &[
                        ("record_id", FieldValue::Str(&entry.record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("reason", FieldValue::Str(entry.phase.as_str())),
                    ],
                );
                continue;
            }
            if !seen.insert(key.clone()) {
                continue;
            }

            let decision = {
                let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
                let wake_at_lock = Self::effective_wake_at_lock_screen(
                    &state.instance_settings,
                    self.shared.quirks,
                    &entry.resource_id,
                );
                let relinquished = state.slots.get(&key).is_some_and(|s| s.relinquished)
                    || self.shared.journal.has_relinquished_record(&key);
                if let Err(reason) = can_authorize_shared(
                    &state.auth,
                    self.shared.journal.holds_gate(),
                    !self.shared.journal.is_degraded(),
                    state.display_yielded,
                    relinquished,
                ) {
                    Err(reason)
                } else if state.shutting_down {
                    Err("shutting_down")
                } else if at_lock_screen && !wake_at_lock {
                    Err("wake_at_lock_screen_disabled")
                } else {
                    let followup = if followups && state.followups_enabled {
                        let observations = self
                            .shared
                            .restore_observations
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        RestoreFollowup::Schedule(FollowupAuthorization {
                            epoch: state.followup_epoch,
                            observation_generation: observations.generation,
                            at_lock_screen,
                        })
                    } else {
                        RestoreFollowup::None
                    };
                    Ok(RestoreIntent {
                        check_already_on,
                        followup,
                    })
                }
            };

            match decision {
                Ok(intent) => self.enqueue_restore(&entry.resource_id, intent),
                Err(reason) => {
                    self.shared.logger.info(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("reason", FieldValue::Str(reason)),
                        ],
                    );
                }
            }
        }
    }

    fn lock_state_until(&self, deadline: Instant) -> Option<std::sync::MutexGuard<'_, PoolState>> {
        loop {
            match self.shared.state.try_lock() {
                Ok(guard) => return Some(guard),
                Err(std::sync::TryLockError::Poisoned(p)) => return Some(p.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }

    /// Bounded synchronous `WM_ENDSESSION(TRUE)` cleanup (`<= 1500 ms` total path budget).
    ///
    /// Executes zero synchronous disk logging on the `WndProc` critical shutdown path, never
    /// writes to monitors yielded to `display_yielded` (`stream_lease`) or a foreign owner
    /// (`Passive / Yielded` / `relinquished`), never depends on the Win32 message loop, and leaves
    /// unfinished recovery records durably on disk for the next startup.
    pub fn shutdown_restore_bounded(&self, budget_ms: u64) {
        let wall_deadline = Instant::now() + Duration::from_millis(budget_ms);
        let mono_deadline = self
            .shared
            .clock
            .now_monotonic_ms()
            .saturating_add(budget_ms);

        let gate_held = self.shared.journal.holds_gate();
        let journal_healthy = !self.shared.journal.is_degraded();
        let mut spawn_failed_count = 0usize;

        {
            let Some(mut state) = self.lock_state_until(wall_deadline) else {
                return;
            };
            state.shutting_down = true;
            clear_restore_followups(&mut state);
            let shared_auth_ok = can_authorize_shared(
                &state.auth,
                gate_held,
                journal_healthy,
                state.display_yielded,
                false,
            )
            .is_ok();

            let mut handled_keys = HashSet::new();
            let entries = if shared_auth_ok {
                self.shared.journal.entries()
            } else {
                Vec::new()
            };

            // Cancel queued Off writes immediately; for already-running eligible slots
            // (including an in-flight Off worker that has not yet persisted its intent),
            // chain a bounded Restore on that same worker without spawning a duplicate.
            for (key, slot) in state.slots.iter_mut() {
                slot.generation = slot.generation.saturating_add(1);
                slot.pending = None;
                if shared_auth_ok && slot.worker_running && !slot.relinquished && !slot.degraded {
                    let persisted_max = self.shared.journal.max_generation_for_resource(key);
                    slot.generation = slot.generation.max(persisted_max).saturating_add(1);
                    let generation = slot.generation;
                    slot.latest_intent = Some(DesiredIntent::On);
                    slot.pending = Some(WorkerCommand {
                        generation,
                        intent: WorkerIntent::Restore(RestoreIntent::default()),
                        max_attempts: 1,
                        deadline_ms: Some(mono_deadline),
                    });
                    handled_keys.insert(key.clone());
                }
            }

            if shared_auth_ok {
                for entry in entries {
                    if !entry.phase.authorizes_automatic_restore() {
                        continue;
                    }
                    let key = Self::key(&entry.resource_id);
                    if !handled_keys.insert(key.clone()) {
                        continue;
                    }
                    let persisted_max = self
                        .shared
                        .journal
                        .max_generation_for_resource(&entry.resource_id);
                    let slot = state.slots.entry(key.clone()).or_default();
                    if slot.relinquished || slot.degraded || slot.worker_running {
                        continue;
                    }
                    slot.generation = slot.generation.max(persisted_max).saturating_add(1);
                    let generation = slot.generation;
                    slot.latest_intent = Some(DesiredIntent::On);
                    slot.pending = Some(WorkerCommand {
                        generation,
                        intent: WorkerIntent::Restore(RestoreIntent::default()),
                        max_attempts: 1,
                        deadline_ms: Some(mono_deadline),
                    });
                    if !try_start_slot_worker(&self.shared, slot, key, entry.resource_id) {
                        spawn_failed_count += 1;
                    }
                }
            }
        }

        for _ in 0..spawn_failed_count {
            notify_worker_exited(&self.shared.active_workers, &self.shared.done);
        }

        let _ = self.wait_all_workers_until(wall_deadline);
    }

    /// Explicit quit (`WM_CLOSE`): restores eligible owned monitors with normal bounded retries
    /// and calls [`Self::quit_restore_with_budget`] with a `10_000 ms` wait budget.
    ///
    /// The 10-second timeout bounds software waiting on worker completion (it is not an OS
    /// real-time scheduling guarantee and excludes brief peripheral work before or after the wait).
    #[cfg(any(windows, test))]
    pub fn quit_restore(&self) {
        self.quit_restore_with_budget(10_000);
    }

    /// Bounded explicit quit (`WM_CLOSE`): restores eligible owned monitors, waits up to `wait_ms`
    /// for workers to complete, and only calls `close_clean` when all workers quiesced before the
    /// wait expired.
    ///
    /// `wait_ms` bounds software waiting on worker completion (distinct from OS real-time
    /// scheduling guarantees and peripheral work before or after the wait, such as
    /// `request_restore_owned`, logging on timeout, or `close_clean`).
    #[cfg(any(windows, test))]
    pub fn quit_restore_with_budget(&self, wait_ms: u64) {
        if !self.shared.journal.holds_gate() {
            return;
        }
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            state.followups_enabled = false;
            clear_restore_followups(&mut state);
        }
        self.request_restore_owned(false);
        let quiesced = self.wait_all_workers_until(Instant::now() + Duration::from_millis(wait_ms));
        if !quiesced {
            let remaining = self.shared.active_workers.load(Ordering::SeqCst);
            self.shared.logger.warn(
                "quit_restore_timeout",
                &[
                    ("wait_ms", FieldValue::U64(wait_ms)),
                    ("pending_workers", FieldValue::U64(remaining as u64)),
                ],
            );
            return;
        }
        self.shared.journal.close_clean(&self.shared.logger);
    }

    /// Waits on the lock-independent `done` completion primitive until
    /// `active_workers == 0` or `deadline` expires, without ever acquiring `state`, `journal`,
    /// `ddc`, or `logger`.
    pub(crate) fn wait_all_workers_until(&self, deadline: Instant) -> bool {
        if self.shared.active_workers.load(Ordering::SeqCst) == 0 {
            return true;
        }
        let mut done = self
            .shared
            .done
            .mu
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        loop {
            if self.shared.active_workers.load(Ordering::SeqCst) == 0 {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (next, _) = self
                .shared
                .done
                .cv
                .wait_timeout(done, deadline.saturating_duration_since(now))
                .unwrap_or_else(|p| p.into_inner());
            done = next;
        }
    }

    fn enqueue_off(&self, resource_id: &str, trigger: OffTrigger, quirk: MonitorQuirk) {
        let key = Self::key(resource_id);
        let rhash = resource_hash(resource_id);
        let mut spawn_failed = false;
        let outcome: Option<(&'static str, bool)> = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let persisted_max = self.shared.journal.max_generation_for_resource(resource_id);
            let slot = state.slots.entry(key.clone()).or_default();
            if slot.degraded || slot.relinquished {
                Some((
                    if slot.degraded {
                        "slot_degraded"
                    } else {
                        "relinquished"
                    },
                    false,
                ))
            } else {
                slot.generation = slot.generation.max(persisted_max).saturating_add(1);
                let generation = slot.generation;
                slot.latest_intent = Some(DesiredIntent::Off { trigger, quirk });
                slot.pending = Some(WorkerCommand {
                    generation,
                    intent: WorkerIntent::Off { trigger, quirk },
                    max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
                    deadline_ms: None,
                });

                if !slot.worker_running {
                    if !try_start_slot_worker(&self.shared, slot, key, resource_id.to_string()) {
                        spawn_failed = true;
                        Some(("worker_spawn_failed", true))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        };
        if spawn_failed {
            notify_worker_exited(&self.shared.active_workers, &self.shared.done);
        }
        if let Some((reason, is_error)) = outcome {
            if is_error {
                self.shared.logger.error(
                    "ddc_off_skipped",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
            } else {
                self.shared.logger.info(
                    "ddc_off_skipped",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
            }
        }
    }

    fn enqueue_restore(&self, resource_id: &str, intent: RestoreIntent) {
        let key = Self::key(resource_id);
        let rhash = resource_hash(resource_id);
        let mut spawn_failed = false;
        let mut followup_callback = None;
        let outcome: Option<(&'static str, bool)> = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let persisted_max = self.shared.journal.max_generation_for_resource(resource_id);
            let on_followups_changed = state.on_followups_changed.clone();
            let slot = state.slots.entry(key.clone()).or_default();
            if slot.degraded || slot.relinquished {
                Some((
                    if slot.degraded {
                        "slot_degraded"
                    } else {
                        "relinquished"
                    },
                    false,
                ))
            } else {
                if slot.followups.take().is_some() {
                    followup_callback = on_followups_changed;
                }
                slot.generation = slot.generation.max(persisted_max).saturating_add(1);
                let generation = slot.generation;
                slot.latest_intent = Some(DesiredIntent::On);
                slot.pending = Some(WorkerCommand {
                    generation,
                    intent: WorkerIntent::Restore(intent),
                    max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
                    deadline_ms: None,
                });

                if !slot.worker_running {
                    if !try_start_slot_worker(&self.shared, slot, key, resource_id.to_string()) {
                        spawn_failed = true;
                        Some(("worker_spawn_failed", true))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        };
        if spawn_failed {
            notify_worker_exited(&self.shared.active_workers, &self.shared.done);
        }
        if let Some(callback) = followup_callback {
            callback();
        }
        if let Some((reason, is_error)) = outcome {
            if is_error {
                self.shared.logger.error(
                    "ddc_restore_skipped",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
            } else {
                self.shared.logger.info(
                    "ddc_restore_skipped",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
            }
        }
    }

    /// Test helper returning whether a worker thread is currently active for `resource_id`.
    #[cfg(test)]
    pub fn is_worker_running(&self, resource_id: &str) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .slots
            .get(&Self::key(resource_id))
            .is_some_and(|s| s.worker_running)
    }

    /// Test helper waiting until all monitor workers finish.
    #[cfg(test)]
    pub fn wait_idle_for_test(&self) {
        let _ = self.wait_all_workers_until(Instant::now() + Duration::from_secs(5));
    }

    /// Test helper returning whether the slot for `resource_id` is marked degraded.
    #[cfg(test)]
    pub fn is_slot_degraded(&self, resource_id: &str) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .slots
            .get(&Self::key(resource_id))
            .is_some_and(|s| s.degraded)
    }
}

fn clear_restore_followups(state: &mut PoolState) {
    state.followup_epoch = state.followup_epoch.saturating_add(1);
    for slot in state.slots.values_mut() {
        slot.followups = None;
        if slot.pending.as_ref().is_some_and(|command| {
            matches!(
                command.intent,
                WorkerIntent::Restore(RestoreIntent {
                    followup: RestoreFollowup::Timed(_),
                    ..
                })
            )
        }) {
            slot.pending = None;
        }
    }
}

#[cfg(any(windows, test))]
fn restore_followup_deadline(slot: &MonitorSlot) -> Option<u64> {
    let followups = slot.followups.as_ref()?;
    if slot.degraded
        || slot.relinquished
        || (followups.verification.is_none()
            && !matches!(slot.latest_intent, Some(DesiredIntent::On)))
    {
        return None;
    }
    followups.deadline(slot.generation)
}

fn try_start_slot_worker(
    shared: &Arc<PoolShared>,
    slot: &mut MonitorSlot,
    key: String,
    resource_id: String,
) -> bool {
    slot.worker_running = true;
    shared.active_workers.fetch_add(1, Ordering::SeqCst);
    if spawn_worker(Arc::clone(shared), key, resource_id) {
        true
    } else {
        // No worker means no write: keep the intent pending and mark the slot degraded.
        slot.worker_running = false;
        slot.degraded = true;
        false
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

fn notify_worker_exited(active_workers: &AtomicUsize, done: &WorkerDone) {
    let _done = done.mu.lock().unwrap_or_else(|p| p.into_inner());
    active_workers.fetch_sub(1, Ordering::SeqCst);
    done.cv.notify_all();
}

/// Ends a worker: releases its pool reference first, then signals completion (also on panic).
///
/// A waiter that observes zero active workers therefore also observes every worker-held
/// `Arc<PoolShared>` released, so dropping the pool afterwards releases the journal's gate lease
/// synchronously.
struct WorkerExitGuard {
    shared: Option<Arc<PoolShared>>,
    active_workers: Arc<AtomicUsize>,
    done: Arc<WorkerDone>,
}

impl Drop for WorkerExitGuard {
    fn drop(&mut self) {
        drop(self.shared.take());
        notify_worker_exited(&self.active_workers, &self.done);
    }
}

/// Starts a worker thread; returns false if the OS refused the thread.
///
/// Called with the pool state locked, so a failure is reported to the caller rather than
/// handled here (re-locking would deadlock).
fn spawn_worker(shared: Arc<PoolShared>, key: String, resource_id: String) -> bool {
    let active_workers = Arc::clone(&shared.active_workers);
    let done = Arc::clone(&shared.done);
    std::thread::Builder::new()
        .name("powertamer-ddc".to_string())
        .spawn(move || {
            let guard = WorkerExitGuard {
                shared: Some(shared),
                active_workers,
                done,
            };
            if let Some(shared) = guard.shared.as_deref() {
                worker_loop(shared, &key, &resource_id);
            }
        })
        .is_ok()
}

#[cfg(test)]
mod tests;
