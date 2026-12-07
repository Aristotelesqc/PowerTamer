//! Per-monitor serial workers, bounded global DDC concurrency, and write-ahead transactions.

use crate::clock::Clock;
use crate::events::DisplayState;
use crate::journal::model::{
    Confidence, EntryPhase, JournalEntry, MutationKind, Operation, PolicyLayer, resource_hash,
};
use crate::journal::reconcile::{
    ReconcileAction, ReconcileContext, log_recovery_device_missing, migrate_inactive_sessions,
    plan_reconciliation_action,
};
use crate::journal::store::JournalWriter;
use crate::log::{FieldValue, Logger, push_json_string};
use crate::monitors::connection::{
    ConnectionEvidence, ConnectionQuery, ConnectorCandidate, evidence_for_instance,
    find_connector_candidate,
};
use crate::monitors::ddc::{DdcBackend, DdcError, RestoreMonitor};
use crate::monitors::discovery::MonitorDiscovery;
use crate::monitors::identity::{
    DiscoverySnapshot, MonitorPresence, RawDisplayOutput, extract_edid_model_id, resource_ids_equal,
};
use crate::monitors::policy::{
    ControlMode, MonitorInstanceSettings, OffTrigger, PreCheckDecision, SessionAuth, YieldCause,
    can_authorize_new_off, can_authorize_shared, evaluate_off_hardware_precheck,
};
use crate::monitors::quirks::{
    MonitorQuirk, QUIRKS_TABLE, VerificationOutcome, allows_protective_off, lookup_quirk_in,
    verify_off_readback, verify_restore_readback,
};
use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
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
    lost_records: HashSet<String>,
    monitor_name: Option<String>,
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
        let mut status = crate::tray::MonitorStatus::from_journal(
            entries.iter().map(|entry| {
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
        );
        let mut named = HashMap::new();
        for entry in entries {
            use crate::tray::{MonitorAlert, MonitorAlertKind};
            let key = Self::key(&entry.resource_id);
            let slot = state.slots.get(&key);
            let lost = entry.missing_since_utc.is_some()
                && entry.phase != EntryPhase::Relinquished
                && !relinquished_keys.contains(&key)
                && slot.is_some_and(|slot| slot.lost_records.contains(&entry.record_id));
            let kind = if lost {
                MonitorAlertKind::Lost
            } else if entry.phase == EntryPhase::Failed {
                MonitorAlertKind::Failed
            } else {
                continue;
            };
            if let Some(name) = slot
                .and_then(|slot| slot.monitor_name.clone())
                .or_else(|| extract_edid_model_id(&entry.resource_id))
            {
                let alert = MonitorAlert {
                    record_id: entry.record_id,
                    name,
                    kind,
                };
                let selected = named.entry(key).or_insert_with(|| alert.clone());
                // A resource may have multiple journal lineages. Prefer its lost incident.
                if (alert.kind, &alert.record_id) < (selected.kind, &selected.record_id) {
                    *selected = alert;
                }
            }
        }
        status.alerts = named.into_values().collect();
        status
            .alerts
            .sort_by(|a, b| (a.kind, &a.record_id).cmp(&(b.kind, &b.record_id)));
        status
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
                        followup: RestoreFollowup::Timed(
                            followups.authorization,
                            followups.next - 1,
                        ),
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
        let mut return_keys = HashSet::new();
        let now_utc = self.shared.clock.now_utc_rfc3339();

        for entry in entries {
            let key = Self::key(&entry.resource_id);
            if skip_keys.contains(&key) {
                continue;
            }
            let presence = snapshot.find_monitor(&entry.resource_id);
            if entry.missing_since_utc.is_some()
                && entry.phase != EntryPhase::Relinquished
                && !shutting_down
                && can_authorize_shared(
                    &auth,
                    gate_held,
                    !self.shared.journal.is_degraded(),
                    display_yielded,
                    false,
                )
                .is_ok()
                && has_active_display_path(&self.shared, &presence)
            {
                if return_keys.insert(key) {
                    self.enqueue_restore(
                        &entry.resource_id,
                        RestoreIntent {
                            return_only: true,
                            ..RestoreIntent::default()
                        },
                    );
                }
                continue;
            }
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

    /// Checks reappeared monitors, retries pending allowed restores, and reconciles other entries.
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
                    } else if matches!(presence, MonitorPresence::Missing)
                        && (slot.worker_running || slot.followups.is_some())
                    {
                        // An unrelated topology change must not restart a bounded wake sequence.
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
                        ..RestoreIntent::default()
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
                    followup: RestoreFollowup::Timed(..),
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

fn worker_loop(shared: &PoolShared, key: &str, resource_id: &str) {
    loop {
        let next_cmd = {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(slot) = state.slots.get_mut(key) else {
                return;
            };
            let Some(cmd) = slot.pending.take() else {
                slot.worker_running = false;
                slot.in_flight = false;
                return;
            };
            cmd
        };

        match next_cmd.intent.clone() {
            WorkerIntent::Off { trigger, quirk } => {
                execute_off_command(
                    shared,
                    key,
                    resource_id,
                    next_cmd.generation,
                    trigger,
                    quirk,
                );
            }
            WorkerIntent::Restore(intent) => {
                execute_restore_command(shared, key, resource_id, &next_cmd, intent);
                if matches!(intent.followup, RestoreFollowup::Timed(_, index) if index + 1 == RESTORE_FOLLOWUP_DELAYS_MS.len())
                {
                    finish_lost_monitor_check(shared, key, resource_id, &next_cmd);
                }
            }
        }
        #[cfg(windows)]
        shared.notify_tray_status_changed();
    }
}

fn check_off_preconditions(
    shared: &PoolShared,
    state: &PoolState,
    key: &str,
    resource_id: &str,
    generation: u64,
    quirk: &MonitorQuirk,
) -> Result<(), &'static str> {
    let slot = state.slots.get(key);
    if slot.is_some_and(|s| s.degraded) {
        return Err("slot_degraded");
    }
    if slot.is_some_and(|s| s.relinquished) {
        return Err("relinquished");
    }
    if !slot.is_some_and(|s| s.generation == generation) {
        return Err("generation_stale");
    }
    can_authorize_shared(
        &state.auth,
        shared.journal.holds_gate(),
        !shared.journal.is_degraded(),
        state.display_yielded,
        false,
    )?;
    let settings =
        MonitorWorkerPool::instance_settings_from_map(&state.instance_settings, resource_id);
    can_authorize_new_off(
        settings.opted_in,
        state.control_mode,
        allows_protective_off(quirk),
        state.shutting_down,
    )?;
    match state.latest_snapshot.find_monitor(resource_id) {
        MonitorPresence::Present(_) => Ok(()),
        MonitorPresence::Ambiguous => Err("ambiguous_identity"),
        MonitorPresence::Missing => Err("device_missing"),
    }
}

fn execute_off_command(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    generation: u64,
    trigger: OffTrigger,
    quirk: MonitorQuirk,
) {
    let rhash = resource_hash(resource_id);
    // 1. Authorization & snapshot check.
    let pre_res = {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        check_off_preconditions(shared, &state, key, resource_id, generation, &quirk)
    };
    if let Err(reason) = pre_res {
        shared.logger.info(
            "ddc_off_skipped",
            &[
                ("resource_hash", FieldValue::Str(&rhash)),
                ("trigger", FieldValue::Str(trigger.as_str())),
                ("reason", FieldValue::Str(reason)),
            ],
        );
        return;
    }

    // 2. Hardware pre-check (GetVCPFeatureAndVCPFeatureReply).
    let pre_read = {
        let _permit = shared.semaphore.acquire(&*shared.clock, None);
        shared.ddc.get_vcp(resource_id, VCP_POWER_MODE).ok()
    };
    let value_before = match evaluate_off_hardware_precheck(pre_read, trigger, &quirk) {
        PreCheckDecision::Proceed { value_before } => value_before,
        PreCheckDecision::SkipAlreadyNonOn { observed } => {
            shared.logger.info(
                "ddc_off_skipped",
                &[
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("trigger", FieldValue::Str(trigger.as_str())),
                    ("reason", FieldValue::Str("already_non_on")),
                    ("observed", FieldValue::U64(u64::from(observed))),
                ],
            );
            return;
        }
    };

    // 3. Capture the connection while the exact interface is available, then persist intent.
    let targets = shared
        .discovery
        .connection_targets(ConnectionQuery::Instance(resource_id))
        .unwrap_or_default();
    let connection = evidence_for_instance(&targets, resource_id);
    let monitor_name = targets
        .into_iter()
        .find(|target| target.available && resource_ids_equal(&target.resource_id, resource_id))
        .and_then(|target| target.monitor_name);
    {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(slot) = state.slots.get_mut(key) {
            slot.monitor_name = monitor_name;
        }
    }
    let record_id = shared.journal.next_record_id();
    let intent_entry = JournalEntry {
        record_id: record_id.clone(),
        resource_id: resource_id.to_string(),
        kind: MutationKind::MonitorDdcPower,
        policy_layer: PolicyLayer::TierPolicy,
        operation: Operation::Off,
        command_sent: quirk.off_command,
        value_before,
        observed_state: pre_read,
        phase: EntryPhase::Intent,
        confidence: Confidence::Uncertain,
        generation,
        updated_at_utc: shared.clock.now_utc_rfc3339(),
        missing_since_utc: None,
        unseen_startups: 0,
        connection,
    };
    if shared
        .journal
        .persist_intent(intent_entry.clone(), &shared.logger)
        .is_err()
    {
        shared.logger.warn(
            "ddc_off_skipped",
            &[
                ("record_id", FieldValue::Str(&record_id)),
                ("resource_hash", FieldValue::Str(&rhash)),
                ("trigger", FieldValue::Str(trigger.as_str())),
                ("reason", FieldValue::Str("intent_persist_failed")),
            ],
        );
        return;
    }

    // 4. Pre-call recheck immediately before touching hardware.
    let recheck_res = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let res = check_off_preconditions(shared, &state, key, resource_id, generation, &quirk);
        if res.is_ok()
            && let Some(slot) = state.slots.get_mut(key)
        {
            slot.in_flight = true;
        }
        res
    };

    if let Err(reason) = recheck_res {
        // Hardware was NOT touched yet; drop the unexecuted `intent`.
        let _ = shared.journal.remove_record(&record_id, &shared.logger);
        shared.logger.info(
            "ddc_off_skipped",
            &[
                ("record_id", FieldValue::Str(&record_id)),
                ("resource_hash", FieldValue::Str(&rhash)),
                ("trigger", FieldValue::Str(trigger.as_str())),
                ("reason", FieldValue::Str(reason)),
            ],
        );
        return;
    }

    // 5. Execute bounded SetVCPFeature retries.
    let mut write_err: Option<DdcError> = None;
    for attempt in 1..=NORMAL_DDC_MAX_ATTEMPTS {
        if attempt > 1 {
            let still_current = {
                let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                state
                    .slots
                    .get(key)
                    .is_some_and(|s| s.generation == generation)
                    && !state.display_yielded
                    && !state.shutting_down
                    && state.auth.holds_physical_console()
            };
            if !still_current {
                shared.logger.info(
                    "ddc_off_skipped",
                    &[
                        ("record_id", FieldValue::Str(&record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str("superseded_during_retry")),
                    ],
                );
                break;
            }
            shared.clock.sleep_ms(shared.retry_backoff_ms);
        }

        let res = {
            let _permit = shared.semaphore.acquire(&*shared.clock, None);
            shared
                .ddc
                .set_vcp(resource_id, VCP_POWER_MODE, quirk.off_command)
        };
        match res {
            Ok(()) => {
                shared.logger.info(
                    "ddc_off_attempt",
                    &[
                        ("record_id", FieldValue::Str(&record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("command", FieldValue::U64(u64::from(quirk.off_command))),
                        ("attempt", FieldValue::U64(u64::from(attempt))),
                        (
                            "max_attempts",
                            FieldValue::U64(u64::from(NORMAL_DDC_MAX_ATTEMPTS)),
                        ),
                        ("result", FieldValue::Str("ok")),
                        ("error_code", FieldValue::U64(0)),
                    ],
                );
                write_err = None;
                break;
            }
            Err(err) => {
                shared.logger.warn(
                    "ddc_off_attempt",
                    &[
                        ("record_id", FieldValue::Str(&record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("command", FieldValue::U64(u64::from(quirk.off_command))),
                        ("attempt", FieldValue::U64(u64::from(attempt))),
                        (
                            "max_attempts",
                            FieldValue::U64(u64::from(NORMAL_DDC_MAX_ATTEMPTS)),
                        ),
                        ("result", FieldValue::Str(err.as_str())),
                        ("error_code", FieldValue::U64(u64::from(err.error_code()))),
                    ],
                );
                write_err = Some(err);
            }
        }
    }

    if write_err.is_none()
        && let Some(delay) = quirk.settle_delay_ms
    {
        shared.clock.sleep_ms(delay);
    }

    let post_read = {
        let _permit = shared.semaphore.acquire(&*shared.clock, None);
        shared.ddc.get_vcp(resource_id, VCP_POWER_MODE).ok()
    };

    // 6. Inspect post-call latest_intent & persist durable outcome.
    let (latest_gen, latest_intent) = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let Some(slot) = state.slots.get_mut(key) else {
            return;
        };
        slot.in_flight = false;
        (slot.generation, slot.latest_intent.clone())
    };

    if matches!(latest_intent, Some(DesiredIntent::YieldLoss { .. })) {
        let mut rel = intent_entry;
        rel.phase = EntryPhase::Relinquished;
        rel.observed_state = post_read;
        rel.generation = latest_gen;
        rel.updated_at_utc = shared.clock.now_utc_rfc3339();
        if shared.journal.persist_outcome(rel, &shared.logger).is_err() {
            mark_slot_degraded(shared, key);
        }
        return;
    }

    let outcome_entry = match write_err {
        None => match verify_off_readback(&quirk, post_read) {
            VerificationOutcome::Match(obs) => JournalEntry {
                observed_state: Some(obs),
                phase: EntryPhase::Verified,
                confidence: Confidence::Confirmed,
                updated_at_utc: shared.clock.now_utc_rfc3339(),
                ..intent_entry
            },
            VerificationOutcome::Unavailable(obs) => JournalEntry {
                observed_state: obs,
                phase: EntryPhase::Applied,
                confidence: Confidence::Presumed,
                updated_at_utc: shared.clock.now_utc_rfc3339(),
                ..intent_entry
            },
            VerificationOutcome::Contradiction(obs) => JournalEntry {
                observed_state: Some(obs),
                phase: EntryPhase::Failed,
                confidence: Confidence::Uncertain,
                updated_at_utc: shared.clock.now_utc_rfc3339(),
                ..intent_entry
            },
        },
        Some(err) => {
            shared.logger.warn(
                "ddc_off_failed",
                &[
                    ("record_id", FieldValue::Str(&record_id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("error", FieldValue::Str(err.as_str())),
                    ("error_code", FieldValue::U64(u64::from(err.error_code()))),
                ],
            );
            if post_read == Some(VCP_POWER_ON) {
                let _ = shared.journal.remove_record(&record_id, &shared.logger);
                reconcile_late_off_completion(shared, key, resource_id, generation);
                return;
            }
            JournalEntry {
                observed_state: post_read,
                phase: EntryPhase::Failed,
                confidence: Confidence::Uncertain,
                updated_at_utc: shared.clock.now_utc_rfc3339(),
                ..intent_entry
            }
        }
    };

    let outcome_phase = outcome_entry.phase;
    let outcome_confidence = outcome_entry.confidence;
    if shared
        .journal
        .persist_outcome(outcome_entry, &shared.logger)
        .is_err()
    {
        mark_slot_degraded(shared, key);
        return;
    }
    shared.logger.info(
        "ddc_off_outcome",
        &[
            ("record_id", FieldValue::Str(&record_id)),
            ("resource_hash", FieldValue::Str(&rhash)),
            ("command", FieldValue::U64(u64::from(quirk.off_command))),
            ("phase", FieldValue::Str(outcome_phase.as_str())),
            ("confidence", FieldValue::Str(outcome_confidence.as_str())),
        ],
    );

    // 7. Late-completion reconciliation (ADR 0005 section 5).
    reconcile_late_off_completion(shared, key, resource_id, generation);
}

fn reconcile_late_off_completion(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    completed_gen: u64,
) {
    let converged = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let auth_ok = state.auth.holds_physical_console()
            && shared.journal.holds_gate()
            && !shared.journal.is_degraded()
            && !state.display_yielded
            && !state.shutting_down;
        let Some(slot) = state.slots.get_mut(key) else {
            return;
        };
        if completed_gen >= slot.generation || slot.degraded || slot.relinquished {
            return;
        }
        if matches!(slot.latest_intent, Some(DesiredIntent::On))
            && slot.pending.is_none()
            && auth_ok
        {
            let gen_now = slot.generation;
            slot.pending = Some(WorkerCommand {
                generation: gen_now,
                intent: WorkerIntent::Restore(RestoreIntent::default()),
                max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
                deadline_ms: None,
            });
            true
        } else {
            false
        }
    };
    if converged {
        let rhash = resource_hash(resource_id);
        shared.logger.info(
            "ddc_late_off_converge_on",
            &[("resource_hash", FieldValue::Str(&rhash))],
        );
    }
}

fn check_restore_preconditions(
    shared: &PoolShared,
    state: &PoolState,
    key: &str,
    cmd: &WorkerCommand,
) -> Result<(), &'static str> {
    let slot = state.slots.get(key);
    if slot.is_some_and(|s| s.degraded) {
        return Err("slot_degraded");
    }
    if slot.is_some_and(|s| s.relinquished) || shared.journal.has_relinquished_record(key) {
        return Err("relinquished");
    }
    if !slot.is_some_and(|s| s.generation == cmd.generation) {
        return Err("generation_stale");
    }
    if let WorkerIntent::Restore(intent) = cmd.intent {
        if intent.check_already_on && state.shutting_down {
            return Err("shutting_down");
        }
        if let RestoreFollowup::Timed(authorization, _) = intent.followup {
            check_followup_authorization(shared, state, key, authorization)?;
        }
    }
    can_authorize_shared(
        &state.auth,
        shared.journal.holds_gate(),
        !shared.journal.is_degraded(),
        state.display_yielded,
        false,
    )?;
    if cmd
        .deadline_ms
        .is_some_and(|d| shared.clock.now_monotonic_ms() >= d)
    {
        return Err("deadline_expired");
    }
    Ok(())
}

fn check_followup_authorization(
    shared: &PoolShared,
    state: &PoolState,
    key: &str,
    authorization: FollowupAuthorization,
) -> Result<(), &'static str> {
    let observations = shared
        .restore_observations
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if authorization.epoch != state.followup_epoch
        || authorization.observation_generation != observations.generation
        || state.shutting_down
        || !state.followups_enabled
        || observations.display_off
        || observations.remote_or_disconnected
        || observations
            .locked
            .is_some_and(|locked| locked != authorization.at_lock_screen)
    {
        return Err("followup_cancelled");
    }
    drop(observations);
    if authorization.at_lock_screen
        && !MonitorWorkerPool::effective_wake_at_lock_screen(
            &state.instance_settings,
            shared.quirks,
            key,
        )
    {
        return Err("wake_at_lock_screen_disabled");
    }
    Ok(())
}

fn schedule_restore_followups(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    verification: Option<Vec<JournalEntry>>,
) {
    let WorkerIntent::Restore(intent) = cmd.intent else {
        return;
    };
    let (authorization, timed) = match intent.followup {
        RestoreFollowup::Schedule(authorization) => (authorization, false),
        RestoreFollowup::Timed(authorization, _) if verification.is_some() => (authorization, true),
        _ => return,
    };
    let callback = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        if check_followup_authorization(shared, &state, key, authorization).is_err()
            || check_restore_preconditions(shared, &state, key, cmd).is_err()
        {
            return;
        }
        let Some(slot) = state.slots.get_mut(key) else {
            return;
        };
        let verification = verification.map(Arc::from);
        if timed {
            // Keep the original deadlines, including any follow-up already queued.
            if let Some(followups) = &mut slot.followups {
                followups.verification = verification;
            }
        } else {
            slot.followups = Some(RestoreFollowups {
                generation: cmd.generation,
                authorization,
                started_ms: shared.clock.now_monotonic_ms(),
                next: 0,
                verification,
            });
        }
        state.on_followups_changed.clone()
    };
    if let Some(callback) = callback {
        callback();
    }
}

fn check_fallback_instance(
    shared: &PoolShared,
    state: &PoolState,
    resource_id: &str,
    evidence: &ConnectionEvidence,
    candidate: &ConnectorCandidate,
) -> Result<(), &'static str> {
    if !state.fallback_config_known {
        return Err("config_unavailable");
    }
    let entries = shared.journal.entries();
    let mut other_known_ids = state
        .instance_settings
        .keys()
        .map(String::as_str)
        .chain(entries.iter().map(|entry| entry.resource_id.as_str()))
        .filter(|id| !resource_ids_equal(id, resource_id));
    if other_known_ids
        .clone()
        .any(|id| resource_ids_equal(id, &candidate.resource_id))
    {
        return Err("known_other_instance");
    }
    let same_model_journal_entry = entries.iter().any(|entry| {
        !resource_ids_equal(&entry.resource_id, resource_id)
            && entry
                .connection
                .as_ref()
                .is_some_and(|other| other.edid_model == evidence.edid_model)
    });
    // Config and legacy journal entries still use the existing inventory model classification.
    let same_model_inventory_entry = extract_edid_model_id(resource_id).is_some_and(|model| {
        other_known_ids.any(|id| extract_edid_model_id(id).as_deref() == Some(&model))
    });
    if same_model_journal_entry || same_model_inventory_entry {
        return Err("multiple_known_instances");
    }
    Ok(())
}

fn find_restore_fallback(
    shared: &PoolShared,
    resource_id: &str,
    outputs: &[RawDisplayOutput],
    prior_entries: &[JournalEntry],
) -> Result<(ConnectionEvidence, ConnectorCandidate), &'static str> {
    let evidence = prior_entries[0]
        .connection
        .as_ref()
        .ok_or("missing_connection_evidence")?;
    for prior in &prior_entries[1..] {
        match &prior.connection {
            None => return Err("missing_connection_evidence"),
            Some(other) if other != evidence => return Err("conflicting_connection_evidence"),
            Some(_) => {}
        }
    }
    let targets = shared
        .discovery
        .connection_targets(ConnectionQuery::Connector(evidence))
        .map_err(|_| "connector_query_failed")?;
    let candidate = find_connector_candidate(outputs, &targets, evidence)?;
    if resource_ids_equal(resource_id, &candidate.resource_id) {
        return Err("exact_identity_unavailable");
    }
    let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    check_fallback_instance(shared, &state, resource_id, evidence, &candidate)?;
    Ok((evidence.clone(), candidate))
}

fn log_fallback_rejection(logger: &Logger, record_id: &str, hash: &str, reason: &str) {
    logger.warn(
        "ddc_restore_fallback_rejected",
        &[
            ("record_id", FieldValue::Str(record_id)),
            ("resource_hash", FieldValue::Str(hash)),
            ("reason", FieldValue::Str(reason)),
        ],
    );
}

fn revert_restore_intents(
    shared: &PoolShared,
    intents: &[JournalEntry],
    prior_entries: &[JournalEntry],
) -> Result<(), crate::journal::store::JournalWriteError> {
    shared.journal.mutate_batch(
        |entries| {
            let mut changed = false;
            // A concurrent ownership change may have replaced or removed the intent.
            for (intent, prior) in intents.iter().zip(prior_entries) {
                if let Some(entry) = entries.iter_mut().find(|entry| **entry == *intent) {
                    *entry = prior.clone();
                    changed = true;
                }
            }
            changed
        },
        &shared.logger,
    )
}

fn log_missing_restore_attempt(
    logger: &Logger,
    record_id: &str,
    hash: &str,
    attempt: u32,
    max_attempts: u32,
    outputs: &[RawDisplayOutput],
) {
    logger.info(
        "ddc_restore_attempt",
        &[
            ("record_id", FieldValue::Str(record_id)),
            ("resource_hash", FieldValue::Str(hash)),
            ("attempt", FieldValue::U64(u64::from(attempt))),
            ("max_attempts", FieldValue::U64(u64::from(max_attempts))),
            ("result", FieldValue::Str("device_missing")),
            ("error_code", FieldValue::U64(0)),
        ],
    );
    let mut json = String::from("[");
    let mut truncated = false;
    for (i, output) in outputs.iter().enumerate() {
        let output_start = json.len();
        if i != 0 {
            json.push(',');
        }
        json.push_str(r#"{"display_name":"#);
        push_json_string(&mut json, &output.display_name);
        let _ = write!(
            json,
            r#","physical_monitor_count":{},"children":["#,
            output.physical_monitor_count,
        );
        // Leave space for the closing bracket and brace of this output and the final bracket.
        if json.len() + 3 > SNAPSHOT_OUTPUTS_MAX_BYTES {
            json.truncate(output_start);
            truncated = true;
            break;
        }
        for (i, child) in output.devices.iter().enumerate() {
            let child_start = json.len();
            if i != 0 {
                json.push(',');
            }
            json.push_str(r#"{"edid_model_id":"#);
            if let Some(model) = extract_edid_model_id(&child.device_interface_id) {
                push_json_string(&mut json, &model);
            } else {
                json.push_str("null");
            }
            let _ = write!(
                json,
                r#","device_hash":"{}","state_flags":{}}}"#,
                resource_hash(&child.device_interface_id),
                child.state_flags,
            );
            if json.len() + 3 > SNAPSHOT_OUTPUTS_MAX_BYTES {
                json.truncate(child_start);
                truncated = true;
                break;
            }
        }
        json.push_str("]}");
        if truncated {
            break;
        }
    }
    json.push(']');
    let record_id_end = record_id.floor_char_boundary(SNAPSHOT_RECORD_ID_MAX_BYTES);
    logger.info(
        "ddc_restore_missing_snapshot",
        &[
            ("record_id", FieldValue::Str(&record_id[..record_id_end])),
            ("resource_hash", FieldValue::Str(hash)),
            ("attempt", FieldValue::U64(u64::from(attempt))),
            ("outputs", FieldValue::Json(&json)),
            (
                "truncated",
                FieldValue::Bool(truncated || record_id_end < record_id.len()),
            ),
        ],
    );
}

fn restore_observation_generation(shared: &PoolShared) -> u64 {
    shared
        .restore_observations
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .generation
}

fn verify_fallback_wake(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    monitor: &dyn RestoreMonitor,
    observation_generation: u64,
) -> bool {
    let clock = &*shared.clock;
    let deadline = clock
        .now_monotonic_ms()
        .saturating_add(FALLBACK_VERIFY_WINDOW_MS)
        .min(cmd.deadline_ms.unwrap_or(u64::MAX));
    let authorized = || {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        check_restore_preconditions(shared, &state, key, cmd).is_ok()
            && restore_observation_generation(shared) == observation_generation
            && match cmd.intent {
                WorkerIntent::Restore(RestoreIntent {
                    followup: RestoreFollowup::Schedule(authorization),
                    ..
                }) => check_followup_authorization(shared, &state, key, authorization).is_ok(),
                _ => true,
            }
    };
    for attempt in 0..FALLBACK_VERIFY_MAX_READS {
        if attempt > 0 {
            if deadline.saturating_sub(clock.now_monotonic_ms()) <= FALLBACK_VERIFY_INTERVAL_MS {
                break;
            }
            clock.sleep_ms(FALLBACK_VERIFY_INTERVAL_MS);
        }
        let Some(permit) = shared.semaphore.acquire(clock, Some(deadline)) else {
            break;
        };
        // A native DDC call is synchronous. Start and accept reads only inside the budget.
        if !authorized() || clock.now_monotonic_ms() >= deadline {
            break;
        }
        let on = monitor.read_power() == Ok(VCP_POWER_ON);
        drop(permit);
        if on {
            return authorized() && clock.now_monotonic_ms() < deadline;
        }
    }
    false
}

fn read_exact_on(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    resource_id: &str,
) -> Result<bool, &'static str> {
    let authorize = || {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        check_restore_preconditions(shared, &state, key, cmd)
    };
    authorize()?;
    let permit = shared
        .semaphore
        .acquire(&*shared.clock, cmd.deadline_ms)
        .ok_or("ddc_permit_unavailable")?;
    authorize()?;
    let result = shared.ddc.get_vcp(resource_id, VCP_POWER_MODE);
    drop(permit);
    log_followup_read(shared, resource_id, cmd, &result);
    authorize()?;
    Ok(result == Ok(VCP_POWER_ON))
}

fn log_followup_read(
    shared: &PoolShared,
    resource_id: &str,
    cmd: &WorkerCommand,
    result: &Result<u32, DdcError>,
) {
    let WorkerIntent::Restore(RestoreIntent {
        followup: RestoreFollowup::Timed(_, index),
        ..
    }) = cmd.intent
    else {
        return;
    };
    let (code, error_code) = match result {
        Ok(VCP_POWER_ON) => ("on", 0),
        Ok(_) => ("non_on", 0),
        Err(error) => (error.as_str(), error.error_code()),
    };
    shared.logger.info(
        "ddc_restore_followup_read",
        &[
            (
                "resource_hash",
                FieldValue::Str(&resource_hash(resource_id)),
            ),
            (
                "delay_ms",
                FieldValue::U64(RESTORE_FOLLOWUP_DELAYS_MS[index]),
            ),
            ("result", FieldValue::Str(code)),
            ("error_code", FieldValue::U64(u64::from(error_code))),
        ],
    );
}

fn has_active_display_path(shared: &PoolShared, presence: &MonitorPresence) -> bool {
    let MonitorPresence::Present(monitor) = presence else {
        return false;
    };
    shared
        .discovery
        .connection_targets(ConnectionQuery::Topology)
        .is_ok_and(|targets| {
            let mut exact = targets
                .iter()
                .filter(|target| resource_ids_equal(&target.resource_id, &monitor.resource_id));
            exact.next().is_some_and(|target| {
                target.available
                    && target
                        .display_name
                        .eq_ignore_ascii_case(&monitor.display_name)
            }) && exact.next().is_none()
        })
}

fn finish_lost_monitor_check(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
) {
    let missing: Vec<_> = shared
        .journal
        .entries()
        .into_iter()
        .filter(|entry| {
            resource_ids_equal(&entry.resource_id, resource_id)
                && entry.phase.authorizes_automatic_restore()
                && entry.missing_since_utc.is_some()
        })
        .collect();
    if missing.is_empty() {
        return;
    }
    let Ok(snapshot) = shared.discovery.enumerate() else {
        return;
    };
    let presence = snapshot.find_monitor(resource_id);
    if has_active_display_path(shared, &presence) {
        resolve_observed_restore(shared, key, resource_id, cmd, &missing, "active_path");
    } else if presence == MonitorPresence::Missing {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        if check_restore_preconditions(shared, &state, key, cmd).is_ok()
            && let Some(slot) = state.slots.get_mut(key)
        {
            slot.lost_records
                .extend(missing.into_iter().map(|entry| entry.record_id));
        }
    }
}

fn resolve_observed_restore(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
    expected: &[JournalEntry],
    observation: &'static str,
) {
    let authorized = {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        check_restore_preconditions(shared, &state, key, cmd).is_ok()
    };
    if !authorized {
        return;
    }

    let mut removed = Vec::new();
    if shared
        .journal
        .mutate_batch(
            |entries| {
                if entries.iter().any(|entry| {
                    entry.phase == EntryPhase::Relinquished
                        && resource_ids_equal(&entry.resource_id, resource_id)
                }) {
                    return false;
                }
                entries.retain(|entry| {
                    if expected.contains(entry) {
                        removed.push(entry.record_id.clone());
                        false
                    } else {
                        true
                    }
                });
                !removed.is_empty()
            },
            &shared.logger,
        )
        .is_err()
    {
        mark_slot_degraded(shared, key);
        return;
    }
    if removed.is_empty() {
        return;
    }
    let rhash = resource_hash(resource_id);
    if observation == "already_on" {
        shared.logger.info(
            "ddc_restore_already_on",
            &[("resource_hash", FieldValue::Str(&rhash))],
        );
    }
    for id in &removed {
        if observation == "active_path" {
            shared.logger.info(
                "recovery_device_found",
                &[
                    ("record_id", FieldValue::Str(id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                ],
            );
        }
        shared.logger.info(
            "ddc_restore_outcome",
            &[
                ("record_id", FieldValue::Str(id)),
                ("resource_hash", FieldValue::Str(&rhash)),
                ("outcome", FieldValue::Str("verified_on")),
                ("restore_path", FieldValue::Str("exact")),
                ("observation", FieldValue::Str(observation)),
                ("observed", FieldValue::U64(u64::from(VCP_POWER_ON))),
            ],
        );
    }
    let callback = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let Some(slot) = state
            .slots
            .get_mut(key)
            .filter(|slot| slot.generation == cmd.generation)
        else {
            return;
        };
        slot.followups = None;
        slot.lost_records.clear();
        slot.latest_intent = None;
        state.on_restore_succeeded.clone()
    };
    if let Some(callback) = callback {
        callback();
    }
}

fn execute_restore_command(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
    intent: RestoreIntent,
) {
    let timed = matches!(intent.followup, RestoreFollowup::Timed(..));
    if timed {
        let verification = {
            let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(followups) = state
                .slots
                .get(key)
                .and_then(|slot| slot.followups.as_ref())
            else {
                return;
            };
            if followups.generation != cmd.generation {
                return;
            }
            followups.verification.clone()
        };
        if let Some(expected) = verification {
            // A reopened connector match cannot prove a transition on the original write handle.
            if expected
                .iter()
                .any(|entry| entry.missing_since_utc.is_some())
                && let Ok(snapshot) = shared.discovery.enumerate()
                && has_active_display_path(shared, &snapshot.find_monitor(resource_id))
            {
                resolve_observed_restore(shared, key, resource_id, cmd, &expected, "active_path");
            } else if read_exact_on(shared, key, cmd, resource_id) == Ok(true) {
                resolve_observed_restore(shared, key, resource_id, cmd, &expected, "readback");
            }
            return;
        }
    }
    let rhash = resource_hash(resource_id);
    let (prior_entries, unverified): (Vec<_>, Vec<_>) = shared
        .journal
        .entries()
        .into_iter()
        .filter(|e| {
            e.resource_id.eq_ignore_ascii_case(resource_id)
                && (e.phase.authorizes_automatic_restore()
                    || (intent.check_already_on || intent.return_only)
                        && e.phase == EntryPhase::RestoreUnverified)
        })
        .partition(|e| e.phase.authorizes_automatic_restore());
    let Some(first) = prior_entries.first().or_else(|| unverified.first()) else {
        shared.logger.info(
            "ddc_restore_skipped",
            &[
                ("resource_hash", FieldValue::Str(&rhash)),
                ("reason", FieldValue::Str("no_authorizing_record")),
            ],
        );
        return;
    };
    let primary_record_id = first.record_id.as_str();

    // 1. Authorization & generation check (never filtered on stale snapshot or missing_since_utc).
    let pre_res = {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        check_restore_preconditions(shared, &state, key, cmd)
    };
    if let Err(reason) = pre_res {
        for entry in prior_entries.iter().chain(&unverified) {
            shared.logger.info(
                "ddc_restore_skipped",
                &[
                    ("record_id", FieldValue::Str(&entry.record_id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("reason", FieldValue::Str(reason)),
                ],
            );
        }
        return;
    }

    let max_attempts = if prior_entries.is_empty() {
        1
    } else {
        cmd.max_attempts.max(1)
    };
    let mut restore_intents: Option<Vec<JournalEntry>> = None;
    let mut hardware_attempted = false;
    let mut last_write_was_fallback = false;
    let mut fallback_verified = false;
    let mut write_err: Option<DdcError> = None;
    let mut saw_missing = false;
    let mut left_device_list = false;
    let mut attempts_made: u32 = 0;
    let mut connector_allowed = !timed && !prior_entries.is_empty();
    let mut check_on_first = intent.check_already_on;

    // 2. Enumerate fresh and execute SetVCPFeature(..., 0xD6, 1) across bounded retries.
    for attempt in 1..=max_attempts {
        if attempt > 1 {
            let recheck = {
                let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                check_restore_preconditions(shared, &state, key, cmd)
            };
            if let Err(reason) = recheck {
                for entry in &prior_entries {
                    shared.logger.info(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("reason", FieldValue::Str(reason)),
                        ],
                    );
                }
                if hardware_attempted {
                    break;
                }
                return;
            }
            shared.clock.sleep_ms(shared.retry_backoff_ms);
        }

        if cmd
            .deadline_ms
            .is_some_and(|d| shared.clock.now_monotonic_ms() >= d)
        {
            write_err = Some(DdcError::ApiError {
                op: "shutdown_budget",
                code: 0,
            });
            break;
        }

        attempts_made = attempt;
        let (snapshot, outputs) = match shared.discovery.enumerate_for_restore() {
            Ok((s, outputs)) => {
                let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                state.latest_snapshot = s.clone();
                (s, outputs)
            }
            Err(code) => {
                shared.logger.warn(
                    "ddc_restore_attempt",
                    &[
                        ("record_id", FieldValue::Str(primary_record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("attempt", FieldValue::U64(u64::from(attempt))),
                        ("max_attempts", FieldValue::U64(u64::from(max_attempts))),
                        ("result", FieldValue::Str("discovery_failed")),
                        ("error_code", FieldValue::U64(u64::from(code))),
                    ],
                );
                continue;
            }
        };

        let fallback = match snapshot.find_monitor(resource_id) {
            MonitorPresence::Missing => {
                if intent.return_only {
                    return;
                }
                left_device_list = true;
                let candidate = if connector_allowed {
                    match find_restore_fallback(shared, resource_id, &outputs, &prior_entries) {
                        Ok(candidate) => Some(candidate),
                        Err(reason) => {
                            log_fallback_rejection(
                                &shared.logger,
                                primary_record_id,
                                &rhash,
                                reason,
                            );
                            connector_allowed = false;
                            None
                        }
                    }
                } else {
                    None
                };
                if candidate.is_none() {
                    saw_missing = true;
                    log_missing_restore_attempt(
                        &shared.logger,
                        primary_record_id,
                        &rhash,
                        attempt,
                        max_attempts,
                        &outputs,
                    );
                    continue;
                }
                candidate
            }
            MonitorPresence::Ambiguous => {
                if intent.return_only {
                    return;
                }
                shared.logger.warn(
                    "ddc_restore_attempt",
                    &[
                        ("record_id", FieldValue::Str(primary_record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("attempt", FieldValue::U64(u64::from(attempt))),
                        ("max_attempts", FieldValue::U64(u64::from(max_attempts))),
                        ("result", FieldValue::Str("ambiguous_identity")),
                        ("error_code", FieldValue::U64(0)),
                    ],
                );
                for entry in &prior_entries {
                    shared.logger.warn(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("reason", FieldValue::Str("ambiguous_identity")),
                        ],
                    );
                }
                if hardware_attempted {
                    break;
                }
                let verification = prior_entries.is_empty().then_some(unverified);
                schedule_restore_followups(shared, key, cmd, verification);
                return;
            }
            presence @ MonitorPresence::Present(_) => {
                if (left_device_list
                    || prior_entries
                        .iter()
                        .chain(&unverified)
                        .any(|e| e.missing_since_utc.is_some()))
                    && has_active_display_path(shared, &presence)
                {
                    let expected: Vec<_> = restore_intents
                        .as_deref()
                        .unwrap_or(&prior_entries)
                        .iter()
                        .chain(&unverified)
                        .cloned()
                        .collect();
                    resolve_observed_restore(
                        shared,
                        key,
                        resource_id,
                        cmd,
                        &expected,
                        "active_path",
                    );
                    return;
                }
                if intent.return_only {
                    return;
                }
                None
            }
        };

        if check_on_first && fallback.is_none() && !hardware_attempted {
            check_on_first = false;
            let read_on = || read_exact_on(shared, key, cmd, resource_id);
            let log_skip = |reason| {
                shared.logger.info(
                    "ddc_restore_skipped",
                    &[
                        ("record_id", FieldValue::Str(primary_record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
            };
            let confirmed_on = read_on().and_then(|on| {
                if !on {
                    return Ok(false);
                }
                // Give a delayed Off time to settle before trusting the first On reply.
                shared.clock.sleep_ms(shared.retry_backoff_ms);
                read_on()
            });
            match confirmed_on {
                Err(reason) => {
                    log_skip(reason);
                    return;
                }
                Ok(true) => {
                    let expected: Vec<_> = prior_entries.into_iter().chain(unverified).collect();
                    resolve_observed_restore(
                        shared,
                        key,
                        resource_id,
                        cmd,
                        &expected,
                        "already_on",
                    );
                    return;
                }
                Ok(false) if prior_entries.is_empty() => {
                    // Restore-unverified records permit an On observation only.
                    log_skip("on_not_confirmed");
                    schedule_restore_followups(shared, key, cmd, Some(unverified));
                    return;
                }
                Ok(false) => {}
            }
        }

        if cmd
            .deadline_ms
            .is_some_and(|d| shared.clock.now_monotonic_ms() >= d)
        {
            write_err = Some(DdcError::ApiError {
                op: "shutdown_budget",
                code: 0,
            });
            break;
        }

        let Some(_permit) = shared.semaphore.acquire(&*shared.clock, cmd.deadline_ms) else {
            write_err = Some(DdcError::ApiError {
                op: "shutdown_budget",
                code: 0,
            });
            break;
        };

        let monitor = if let Some((evidence, candidate)) = &fallback {
            let monitor = shared
                .ddc
                .open_restore_connector(resource_id, evidence, candidate)
                .map_err(|error| error.as_str())
                .and_then(|monitor| match monitor.read_power() {
                    Ok(VCP_POWER_ON) => Err("fallback_ambiguous"),
                    Ok(_) => {
                        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                        check_fallback_instance(shared, &state, resource_id, evidence, candidate)?;
                        Ok(monitor)
                    }
                    Err(_) => Err("fallback_pre_read_unavailable"),
                });
            match monitor {
                Ok(monitor) => monitor,
                Err(reason) => {
                    log_fallback_rejection(&shared.logger, primary_record_id, &rhash, reason);
                    connector_allowed = false;
                    saw_missing = true;
                    log_missing_restore_attempt(
                        &shared.logger,
                        primary_record_id,
                        &rhash,
                        attempt,
                        max_attempts,
                        &outputs,
                    );
                    continue;
                }
            }
        } else {
            match shared.ddc.open_restore_exact(resource_id) {
                Ok(monitor) => monitor,
                Err(err) => {
                    if err == DdcError::DeviceNotFound {
                        saw_missing = true;
                        log_missing_restore_attempt(
                            &shared.logger,
                            primary_record_id,
                            &rhash,
                            attempt,
                            max_attempts,
                            &outputs,
                        );
                    } else {
                        shared.logger.warn(
                            "ddc_restore_attempt",
                            &[
                                ("record_id", FieldValue::Str(primary_record_id)),
                                ("resource_hash", FieldValue::Str(&rhash)),
                                ("attempt", FieldValue::U64(u64::from(attempt))),
                                ("max_attempts", FieldValue::U64(u64::from(max_attempts))),
                                ("result", FieldValue::Str(err.as_str())),
                                ("error_code", FieldValue::U64(u64::from(err.error_code()))),
                            ],
                        );
                    }
                    continue;
                }
            }
        };

        let recheck_before_intent = {
            let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            check_restore_preconditions(shared, &state, key, cmd)
        };
        if let Err(reason) = recheck_before_intent {
            shared.logger.info(
                "ddc_restore_skipped",
                &[
                    ("record_id", FieldValue::Str(primary_record_id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("reason", FieldValue::Str(reason)),
                ],
            );
            if hardware_attempted {
                break;
            }
            return;
        }

        // Persist write-ahead intent only after opening the target and checking its eligibility.
        if restore_intents.is_none() {
            let now_utc = shared.clock.now_utc_rfc3339();
            let intents: Vec<JournalEntry> = prior_entries
                .iter()
                .map(|prior| JournalEntry {
                    operation: Operation::Restore,
                    command_sent: VCP_POWER_ON,
                    phase: EntryPhase::Intent,
                    confidence: Confidence::Uncertain,
                    generation: cmd.generation,
                    updated_at_utc: now_utc.clone(),
                    missing_since_utc: prior
                        .missing_since_utc
                        .clone()
                        .or_else(|| left_device_list.then(|| now_utc.clone())),
                    ..prior.clone()
                })
                .collect();
            if shared
                .journal
                .persist_intents(&intents, &shared.logger)
                .is_err()
            {
                for entry in &prior_entries {
                    shared.logger.warn(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("reason", FieldValue::Str("intent_persist_failed")),
                        ],
                    );
                }
                return;
            }
            restore_intents = Some(intents);
        }

        // Check again after persisting intent, including any newly known fallback identity.
        let (recheck_res, fallback_rejection) = {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let res = check_restore_preconditions(shared, &state, key, cmd);
            let fallback_rejection = res.as_ref().ok().and_then(|()| {
                fallback.as_ref().and_then(|(evidence, candidate)| {
                    check_fallback_instance(shared, &state, resource_id, evidence, candidate).err()
                })
            });
            if res.is_ok()
                && fallback_rejection.is_none()
                && let Some(slot) = state.slots.get_mut(key)
            {
                slot.in_flight = true;
            }
            (res, fallback_rejection)
        };

        if let Some(reason) = fallback_rejection {
            drop(monitor);
            drop(_permit);
            log_fallback_rejection(&shared.logger, primary_record_id, &rhash, reason);
            saw_missing = true;
            log_missing_restore_attempt(
                &shared.logger,
                primary_record_id,
                &rhash,
                attempt,
                max_attempts,
                &outputs,
            );
            if !hardware_attempted
                && let Some(intents) = restore_intents.take()
                && revert_restore_intents(shared, &intents, &prior_entries).is_err()
            {
                mark_slot_degraded(shared, key);
                return;
            }
            continue;
        }

        if let Err(reason) = recheck_res {
            drop(monitor);
            drop(_permit);
            if !hardware_attempted {
                let is_yield_loss = {
                    let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                    matches!(
                        state.slots.get(key).and_then(|s| s.latest_intent.as_ref()),
                        Some(DesiredIntent::YieldLoss { .. })
                    )
                };
                let now_utc = shared.clock.now_utc_rfc3339();
                let reverted: Vec<JournalEntry> = prior_entries
                    .iter()
                    .map(|prior| {
                        let mut entry = prior.clone();
                        if is_yield_loss {
                            entry.phase = EntryPhase::Relinquished;
                        }
                        entry.updated_at_utc = now_utc.clone();
                        entry
                    })
                    .collect();
                let _ = shared.journal.persist_outcomes(&reverted, &shared.logger);
                for entry in &prior_entries {
                    shared.logger.info(
                        "ddc_restore_skipped",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("reason", FieldValue::Str(reason)),
                        ],
                    );
                }
                return;
            }
            break;
        }

        hardware_attempted = true;
        last_write_was_fallback = fallback.is_some();
        let restore_path = if last_write_was_fallback {
            "connector"
        } else {
            "exact"
        };
        let observation_generation = fallback
            .as_ref()
            .map(|_| restore_observation_generation(shared));
        let result = monitor.wake();
        drop(_permit);
        if let Some((_, candidate)) = fallback {
            fallback_verified = result.is_ok()
                && observation_generation.is_some_and(|generation| {
                    verify_fallback_wake(shared, key, cmd, &*monitor, generation)
                });
            shared.logger.info(
                "ddc_restore_fallback_connector_match",
                &[
                    ("record_id", FieldValue::Str(primary_record_id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("display_name", FieldValue::Str(&candidate.display_name)),
                    ("restore_path", FieldValue::Str("connector")),
                    ("same_physical_unit_verified", FieldValue::Bool(false)),
                    (
                        "device_hash",
                        FieldValue::Str(&resource_hash(&candidate.resource_id)),
                    ),
                    (
                        "state_flags",
                        FieldValue::U64(u64::from(candidate.state_flags)),
                    ),
                    ("physical_monitor_count", FieldValue::U64(1)),
                ],
            );
        }
        // Physical handles are opened and released within each attempt.
        drop(monitor);
        match result {
            Ok(()) => {
                shared.logger.info(
                    "ddc_restore_attempt",
                    &[
                        ("record_id", FieldValue::Str(primary_record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("attempt", FieldValue::U64(u64::from(attempt))),
                        ("max_attempts", FieldValue::U64(u64::from(max_attempts))),
                        ("result", FieldValue::Str("ok")),
                        ("restore_path", FieldValue::Str(restore_path)),
                        ("error_code", FieldValue::U64(0)),
                    ],
                );
                write_err = None;
                break;
            }
            Err(err) => {
                shared.logger.warn(
                    "ddc_restore_attempt",
                    &[
                        ("record_id", FieldValue::Str(primary_record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("attempt", FieldValue::U64(u64::from(attempt))),
                        ("max_attempts", FieldValue::U64(u64::from(max_attempts))),
                        ("result", FieldValue::Str(err.as_str())),
                        ("restore_path", FieldValue::Str(restore_path)),
                        ("error_code", FieldValue::U64(u64::from(err.error_code()))),
                    ],
                );
                write_err = Some(err);
            }
        }
    }

    if !hardware_attempted {
        // Every attempt saw missing/unenumerable hardware; preserve owned-off records for
        // WM_DISPLAYCHANGE retries or subsequent unlock/startup recovery.
        let missing_ids: HashSet<&str> = prior_entries
            .iter()
            .filter(|e| e.missing_since_utc.is_none())
            .map(|e| e.record_id.as_str())
            .collect();
        if left_device_list && !missing_ids.is_empty() {
            let now_utc = shared.clock.now_utc_rfc3339();
            let _ = shared.journal.mutate_batch(
                |list| {
                    let mut changed = false;
                    for target in list.iter_mut() {
                        if missing_ids.contains(target.record_id.as_str())
                            && target.missing_since_utc.is_none()
                        {
                            target.missing_since_utc = Some(now_utc.clone());
                            target.updated_at_utc = now_utc.clone();
                            changed = true;
                        }
                    }
                    changed
                },
                &shared.logger,
            );
        }
        let reason = if saw_missing {
            "missing_after_retries"
        } else if write_err.is_some() {
            "deadline_expired"
        } else {
            "discovery_failed"
        };
        for entry in &prior_entries {
            shared.logger.warn(
                "ddc_restore_skipped",
                &[
                    ("record_id", FieldValue::Str(&entry.record_id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("reason", FieldValue::Str(reason)),
                    ("outcome", FieldValue::Str("incomplete")),
                    ("attempts", FieldValue::U64(u64::from(attempts_made))),
                ],
            );
        }
        {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(slot) = state.slots.get_mut(key) {
                slot.in_flight = false;
            }
        }
        if saw_missing {
            let verification = prior_entries.is_empty().then_some(unverified);
            schedule_restore_followups(shared, key, cmd, verification);
        }
        return;
    }

    let Some(restore_intents) = restore_intents else {
        return;
    };

    // Only an exact read is evidence about the journaled instance.
    let post_read = if !last_write_was_fallback
        && cmd
            .deadline_ms
            .is_none_or(|d| shared.clock.now_monotonic_ms() < d)
    {
        shared
            .semaphore
            .acquire(&*shared.clock, cmd.deadline_ms)
            .and_then(|_permit| {
                let result = shared.ddc.get_vcp(resource_id, VCP_POWER_MODE);
                log_followup_read(shared, resource_id, cmd, &result);
                result.ok()
            })
    } else {
        None
    };

    let (latest_gen, latest_intent) = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let Some(slot) = state.slots.get_mut(key) else {
            return;
        };
        slot.in_flight = false;
        (slot.generation, slot.latest_intent.clone())
    };

    let record_ids: Vec<&str> = restore_intents
        .iter()
        .map(|e| e.record_id.as_str())
        .collect();

    if matches!(latest_intent, Some(DesiredIntent::YieldLoss { .. })) {
        if post_read == Some(VCP_POWER_ON) || (last_write_was_fallback && fallback_verified) {
            let _ = shared.journal.remove_records(&record_ids, &shared.logger);
        } else {
            let now_utc = shared.clock.now_utc_rfc3339();
            let rel: Vec<JournalEntry> = restore_intents
                .into_iter()
                .map(|mut entry| {
                    entry.phase = EntryPhase::Relinquished;
                    if !last_write_was_fallback {
                        entry.observed_state = post_read;
                    }
                    entry.generation = latest_gen;
                    entry.updated_at_utc = now_utc.clone();
                    entry
                })
                .collect();
            if shared
                .journal
                .persist_outcomes(&rel, &shared.logger)
                .is_err()
            {
                mark_slot_degraded(shared, key);
            }
        }
        return;
    }

    let mut restored_ok = false;
    let mut verification = None;
    match (last_write_was_fallback, write_err) {
        (true, _) => {
            let outcome = if fallback_verified {
                if shared
                    .journal
                    .remove_records(&record_ids, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
                restored_ok = true;
                "verified_fallback_transition"
            } else {
                // A candidate's state cannot update the owned instance's evidence.
                let missing: Vec<_> = prior_entries
                    .into_iter()
                    .zip(&restore_intents)
                    .map(|(entry, intent)| JournalEntry {
                        missing_since_utc: intent.missing_since_utc.clone(),
                        ..entry
                    })
                    .collect();
                if revert_restore_intents(shared, &restore_intents, &missing).is_err() {
                    mark_slot_degraded(shared, key);
                    return;
                }
                verification = Some(missing);
                "fallback_incomplete"
            };
            for id in &record_ids {
                shared.logger.info(
                    "ddc_restore_outcome",
                    &[
                        ("record_id", FieldValue::Str(id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("outcome", FieldValue::Str(outcome)),
                        ("restore_path", FieldValue::Str("connector")),
                        ("same_physical_unit_verified", FieldValue::Bool(false)),
                    ],
                );
            }
        }
        (false, None) => match verify_restore_readback(post_read) {
            VerificationOutcome::Match(obs) => {
                if shared
                    .journal
                    .remove_records(&record_ids, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
                for id in &record_ids {
                    shared.logger.info(
                        "ddc_restore_outcome",
                        &[
                            ("record_id", FieldValue::Str(id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("outcome", FieldValue::Str("verified_on")),
                            ("observed", FieldValue::U64(u64::from(obs))),
                        ],
                    );
                }
                restored_ok = true;
            }
            VerificationOutcome::Unavailable(_) => {
                let now_utc = shared.clock.now_utc_rfc3339();
                let unverified: Vec<JournalEntry> = restore_intents
                    .into_iter()
                    .map(|entry| JournalEntry {
                        observed_state: post_read,
                        phase: EntryPhase::RestoreUnverified,
                        confidence: Confidence::Presumed,
                        updated_at_utc: now_utc.clone(),
                        ..entry
                    })
                    .collect();
                if shared
                    .journal
                    .persist_outcomes(&unverified, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
                for entry in &unverified {
                    shared.logger.warn(
                        "restore_applied_unverified",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                        ],
                    );
                    shared.logger.info(
                        "ddc_restore_outcome",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("outcome", FieldValue::Str("restore_unverified")),
                        ],
                    );
                }
                restored_ok = true;
                verification = Some(unverified);
            }
            VerificationOutcome::Contradiction(obs) => {
                let now_utc = shared.clock.now_utc_rfc3339();
                let failed: Vec<JournalEntry> = restore_intents
                    .into_iter()
                    .map(|entry| JournalEntry {
                        observed_state: Some(obs),
                        phase: EntryPhase::Failed,
                        confidence: Confidence::Uncertain,
                        updated_at_utc: now_utc.clone(),
                        ..entry
                    })
                    .collect();
                if shared
                    .journal
                    .persist_outcomes(&failed, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
                for entry in &failed {
                    shared.logger.error(
                        "restore_contradiction",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("observed", FieldValue::U64(u64::from(obs))),
                        ],
                    );
                    shared.logger.warn(
                        "ddc_restore_outcome",
                        &[
                            ("record_id", FieldValue::Str(&entry.record_id)),
                            ("resource_hash", FieldValue::Str(&rhash)),
                            ("outcome", FieldValue::Str("contradiction")),
                            ("observed", FieldValue::U64(u64::from(obs))),
                        ],
                    );
                }
                verification = Some(failed);
            }
        },
        (false, Some(err)) => {
            let now_utc = shared.clock.now_utc_rfc3339();
            let failed: Vec<JournalEntry> = restore_intents
                .into_iter()
                .map(|entry| JournalEntry {
                    observed_state: post_read,
                    phase: EntryPhase::Failed,
                    confidence: Confidence::Uncertain,
                    updated_at_utc: now_utc.clone(),
                    ..entry
                })
                .collect();
            if shared
                .journal
                .persist_outcomes(&failed, &shared.logger)
                .is_err()
            {
                mark_slot_degraded(shared, key);
                return;
            }
            for entry in &failed {
                shared.logger.warn(
                    "ddc_restore_failed",
                    &[
                        ("record_id", FieldValue::Str(&entry.record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("error", FieldValue::Str(err.as_str())),
                        ("error_code", FieldValue::U64(u64::from(err.error_code()))),
                    ],
                );
            }
            verification = Some(failed);
        }
    }
    if let Some(entries) = verification {
        schedule_restore_followups(shared, key, cmd, Some(entries));
    }

    finish_restore_command(shared, key, resource_id, cmd, restored_ok);
}

fn finish_restore_command(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
    restored_ok: bool,
) {
    let callback = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let auth_ok = state.auth.holds_physical_console()
            && shared.journal.holds_gate()
            && !shared.journal.is_degraded()
            && !state.display_yielded
            && !state.shutting_down
            && state.control_mode == ControlMode::Active;
        let settings =
            MonitorWorkerPool::instance_settings_from_map(&state.instance_settings, resource_id);
        let mut cb = None;
        if let Some(slot) = state.slots.get_mut(key) {
            if restored_ok && cmd.generation == slot.generation {
                slot.latest_intent = None;
                if slot
                    .followups
                    .as_ref()
                    .is_some_and(|followups| followups.verification.is_none())
                {
                    slot.followups = None;
                }
                cb = state.on_restore_succeeded.clone();
            } else if cmd.generation < slot.generation
                && !slot.degraded
                && !slot.relinquished
                && auth_ok
                && settings.opted_in
                && let Some(DesiredIntent::Off { trigger, quirk }) = slot.latest_intent.clone()
                && slot.pending.is_none()
            {
                let gen_now = slot.generation;
                slot.pending = Some(WorkerCommand {
                    generation: gen_now,
                    intent: WorkerIntent::Off { trigger, quirk },
                    max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
                    deadline_ms: None,
                });
            }
        }
        cb
    };
    if let Some(cb) = callback {
        cb();
    }
}

fn mark_slot_degraded(shared: &PoolShared, key: &str) {
    let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(slot) = state.slots.get_mut(key) {
        slot.degraded = true;
        slot.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::test_support::FakeClock;
    use crate::gate::MutationGate;
    use crate::gate::test_support::FakeGate;
    use crate::journal::store::test_support::FakeJournalFs;
    use crate::monitors::connection::{DisplayTarget, EdidSerial};
    use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
    use crate::monitors::discovery::test_support::FakeDiscovery;
    use crate::monitors::quirks::{Capability, ProtectivePolicy};
    use std::path::PathBuf;

    const MON_A: &str =
        r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
    const MON_B: &str =
        r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

    static TEST_SEMANTIC_QUIRKS: &[MonitorQuirk] = &[MonitorQuirk {
        edid_model_id: "SEM4005",
        evidence_label: "test",
        protective_policy: Some(ProtectivePolicy::OffBeforeWindowsTimeout),
        off_command: 5,
        wake_command: 1,
        acceptable_off_readback: &[4, 5],
        readback_while_off: Capability::Yes,
        settle_delay_ms: None,
        hpd_retained: Capability::Yes,
        ddc_wake_works: Capability::Yes,
        protective_lead_time_sec: Some(10),
        allow_dpms_upgrade_on_display_off: true,
        default_wake_at_lock_screen: true,
    }];

    struct Harness {
        pool: MonitorWorkerPool,
        journal: Arc<JournalWriter>,
        fs: Arc<FakeJournalFs>,
        ddc: Arc<FakeDdcBackend>,
        discovery: Arc<FakeDiscovery>,
        _gate: FakeGate,
        logger: Arc<Logger>,
        log_dir: PathBuf,
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.log_dir);
        }
    }

    fn auth_console(sid: u32) -> SessionAuth {
        SessionAuth {
            own_session_id: Some(sid),
            active_console_session_id: Some(sid),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        }
    }

    fn opt_in(pool: &MonitorWorkerPool, resource_id: &str) {
        pool.set_instance_settings(
            resource_id,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
    }

    fn make_harness(
        name: &str,
        monitors: &[(&str, &str)],
        quirks: &'static [MonitorQuirk],
    ) -> Harness {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire fake gate");
        let journal = Arc::new(JournalWriter::open(
            lease,
            PathBuf::from("journal"),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        let mut snap = DiscoverySnapshot::default();
        for &(disp, id) in monitors {
            snap.monitors.push(FakeDiscovery::make_monitor(disp, id));
            ddc.set_monitor(id, FakeMonitorBehavior::default());
        }
        let discovery = Arc::new(FakeDiscovery::new(snap));

        let pool = MonitorWorkerPool::with_options(
            auth_console(1),
            journal.clone(),
            ddc.clone(),
            discovery.clone(),
            clock,
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            quirks,
            0,
        );
        let _ = pool.refresh_discovery_only();

        Harness {
            pool,
            journal,
            fs,
            ddc,
            discovery,
            _gate: gate,
            logger,
            log_dir,
        }
    }

    const REAPPEARED: &str = r"DISPLAY#AUS2700#new_test_interface";
    const OTHER_REAPPEARED: &str = r"DISPLAY#AUS2700#other_test_interface";
    const TEST_ADAPTER: &str = r"\\?\adapter#test";
    const TEST_MODEL: u32 = 0x1234_5678;

    fn connector_target(display_name: &str, resource_id: &str) -> DisplayTarget {
        DisplayTarget {
            resource_id: resource_id.to_string(),
            display_name: display_name.to_string(),
            monitor_name: None,
            available: true,
            adapter_path: TEST_ADAPTER.to_string(),
            target_id: 17,
            output_technology: 10,
            edid_model: Some(TEST_MODEL),
            serial: EdidSerial {
                numeric: Some(0x1234_4321),
                text: Some("test-serial".to_string()),
            },
        }
    }

    fn restore_fallback_harness(name: &str) -> Harness {
        let h = make_harness(name, &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        h.ddc.set_connector_discovery((*h.discovery).clone());
        h.discovery.set_connection_targets(vec![connector_target(
            r"\\.\DISPLAY1",
            &MON_A.to_ascii_lowercase(),
        )]);
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.journal.entries().len(), 1);
        assert_eq!(
            h.journal.entries()[0]
                .connection
                .as_ref()
                .unwrap()
                .target_id,
            17
        );
        h.discovery
            .set_connection_targets(vec![connector_target(r"\\.\DISPLAY2", REAPPEARED)]);
        h
    }

    fn raw_output(name: &str, count: u32, child: &str, flags: u32) -> RawDisplayOutput {
        RawDisplayOutput {
            display_name: name.to_string(),
            physical_monitor_count: count,
            devices: vec![crate::monitors::identity::RawMonitorDevice {
                device_interface_id: child.to_string(),
                state_flags: flags,
            }],
        }
    }

    fn restore_log(h: &Harness) -> String {
        h.logger.flush();
        std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log")
    }

    fn assert_fallback_rejected(h: &Harness, reason: &str) {
        assert_eq!(h.ddc.write_count(), 1);
        let entries = h.journal.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].operation, Operation::Off);
        let log = restore_log(h);
        assert!(log.lines().any(|line| {
            line.contains(r#""event":"ddc_restore_fallback_rejected""#)
                && line.contains(&format!(r#""reason":"{reason}""#))
        }));
        assert!(log.contains(r#""reason":"missing_after_retries""#));
    }

    #[test]
    fn restore_prefers_exact_identity_over_connector_candidate() {
        let h = restore_fallback_harness("restore_prefers_exact");
        h.discovery.set_outputs(vec![
            raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0),
            raw_output(r"\\.\DISPLAY3", 1, MON_A, 1),
        ]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.write_count(), 2);
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
        let log = restore_log(&h);
        assert!(log.contains(r#""restore_path":"exact""#));
        assert!(!log.contains("ddc_restore_fallback_"));
    }

    #[test]
    fn restore_wakes_unique_connector_match_even_when_gdi_child_is_inactive() {
        let h = restore_fallback_harness("restore_inactive_fallback");
        let record_id = h.journal.entries()[0].record_id.clone();
        let candidate = r"display#aus2700#new_test_interface";
        let mut target = connector_target(r"\\.\DISPLAY2", &candidate.to_ascii_uppercase());
        target.adapter_path = TEST_ADAPTER.to_ascii_uppercase();
        h.discovery.set_connection_targets(vec![target]);
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, candidate, 0)]);
        h.ddc.set_monitor(
            candidate,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(true);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.write_count(), 2);
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.ddc.current_vcp_0xd6(candidate), Some(1));
        assert!(h.journal.entries().is_empty());
        let log = restore_log(&h);
        let line = log
            .lines()
            .find(|line| line.contains(r#""event":"ddc_restore_fallback_connector_match""#))
            .expect("fallback event");
        for fields in [
            format!(r#""record_id":"{record_id}""#),
            format!(r#""resource_hash":"{}""#, resource_hash(MON_A)),
            format!(r#""device_hash":"{}""#, resource_hash(candidate)),
            r#""display_name":"\\\\.\\DISPLAY2""#.to_string(),
            r#""state_flags":0"#.to_string(),
            r#""physical_monitor_count":1"#.to_string(),
            r#""restore_path":"connector""#.to_string(),
            r#""same_physical_unit_verified":false"#.to_string(),
        ] {
            assert!(line.contains(&fields), "{line}");
        }
        assert!(!log.contains(candidate));
    }

    fn expose_off_candidate(h: &Harness) {
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
    }

    #[test]
    fn restore_rejects_same_model_on_another_target_or_adapter() {
        let h = restore_fallback_harness("restore_wrong_connector");
        expose_off_candidate(&h);
        for (adapter, target_id) in [(TEST_ADAPTER, 18), (r"\\?\adapter#other-test", 17)] {
            let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
            target.target_id = target_id;
            target.adapter_path = adapter.to_string();
            h.discovery.set_connection_targets(vec![target]);
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();
            assert_fallback_rejected(&h, "connector_missing");
        }
    }

    #[test]
    fn restore_rejects_different_model_or_output_technology_on_recorded_connector() {
        for (name, model, technology, reason) in [
            ("wrong_model", Some(0x1234_5679), 10, "contradictory_model"),
            (
                "wrong_technology",
                Some(TEST_MODEL),
                5,
                "contradictory_output_technology",
            ),
            ("missing_model", None, 10, "model_unavailable"),
        ] {
            let h = restore_fallback_harness(name);
            expose_off_candidate(&h);
            let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
            target.edid_model = model;
            target.output_technology = technology;
            h.discovery.set_connection_targets(vec![target]);
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();
            assert_fallback_rejected(&h, reason);
        }
    }

    #[test]
    fn restore_rejects_contradictory_numeric_or_text_serial_on_recorded_connector() {
        for (name, serial) in [
            (
                "wrong_numeric_serial",
                EdidSerial {
                    numeric: Some(0x1234_4322),
                    text: None,
                },
            ),
            (
                "wrong_text_serial",
                EdidSerial {
                    numeric: Some(0x0101_0101),
                    text: Some("other-serial".to_string()),
                },
            ),
        ] {
            let h = restore_fallback_harness(name);
            expose_off_candidate(&h);
            let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
            target.serial = serial;
            h.discovery.set_connection_targets(vec![target]);
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();
            assert_fallback_rejected(&h, "contradictory_serial");
        }
    }

    #[test]
    fn restore_accepts_missing_and_placeholder_serial_evidence() {
        for (name, numeric, text) in [
            ("missing_serial", None, None),
            ("zero_serial", Some(0), Some("  ")),
            ("one_serial", Some(0x0101_0101), Some("0x01010101")),
            ("repeated_serial", Some(0xabab_abab), Some("ABABABAB")),
        ] {
            let h = restore_fallback_harness(name);
            expose_off_candidate(&h);
            let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
            target.serial = EdidSerial {
                numeric,
                text: text.map(str::to_string),
            };
            h.discovery.set_connection_targets(vec![target]);
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();
            assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(1));
            assert!(h.journal.entries().is_empty());
        }
    }

    #[test]
    fn old_record_without_connection_evidence_can_only_restore_exactly() {
        let h = restore_fallback_harness("restore_old_record");
        h.journal
            .mutate_batch(
                |entries| {
                    entries[0].connection = None;
                    true
                },
                &h.logger,
            )
            .unwrap();
        expose_off_candidate(&h);
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "missing_connection_evidence");
        assert!(h.journal.entries()[0].connection.is_none());
        assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn restore_rejects_connector_without_hmonitor() {
        let h = restore_fallback_harness("restore_no_hmonitor");
        expose_off_candidate(&h);
        h.discovery.set_outputs(Vec::new());
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "no_hmonitor");
        assert!(
            h.ddc
                .calls()
                .iter()
                .all(|call| call.resource_id != REAPPEARED)
        );
    }

    #[test]
    fn topology_change_between_connector_selection_and_native_open_prevents_write_ahead_intent() {
        let h = restore_fallback_harness("restore_topology_changed_at_open");
        expose_off_candidate(&h);
        let discovery = h.discovery.clone();
        h.ddc.set_before_connector_open(Arc::new(move || {
            let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
            target.target_id += 1;
            discovery.set_connection_targets(vec![target]);
        }));
        let ops_before = h.fs.ops().len();
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "connector_missing");
        assert_eq!(h.fs.ops().len(), ops_before + 1);
        assert!(
            h.ddc
                .calls()
                .iter()
                .all(|call| call.resource_id != REAPPEARED)
        );
    }

    #[test]
    fn writes_off_intent_with_connector_evidence_before_hpd_loss() {
        let h = make_harness(
            "off_connection_evidence",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        let original = connector_target(r"\\.\DISPLAY1", MON_A);
        let expected = evidence_for_instance(std::slice::from_ref(&original), MON_A).unwrap();
        h.discovery.set_connection_targets(vec![original]);
        let writer = h.journal.clone();
        let discovery = h.discovery.clone();
        h.ddc.set_on_write(Arc::new(move |id, value| {
            assert_eq!(id, MON_A);
            assert_eq!(value, 5);
            let entries = writer.entries();
            assert_eq!(entries[0].phase, EntryPhase::Intent);
            assert_eq!(entries[0].connection.as_ref(), Some(&expected));
            discovery.set_connection_targets(Vec::new());
        }));
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries()[0].phase, EntryPhase::Applied);
        assert!(h.journal.entries()[0].connection.is_some());
    }

    #[test]
    fn already_on_unseen_twin_does_not_resolve_owned_restore() {
        let h = restore_fallback_harness("restore_already_on_twin");
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 1)]);
        h.ddc
            .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_fallback_rejected(&h, "fallback_ambiguous");
        assert!(restore_log(&h).contains(r#""outcome":"incomplete""#));
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(1));
    }

    #[test]
    fn fallback_requires_a_successful_pre_write_read() {
        let h = restore_fallback_harness("restore_unreadable_before_wake");
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                read_result_override: Some(Err(DdcError::ApiError {
                    op: "GetVCPFeatureAndVCPFeatureReply",
                    code: 31,
                })),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_fallback_rejected(&h, "fallback_pre_read_unavailable");
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
    }

    #[test]
    fn fallback_off_to_on_resolves_without_exact_instance_evidence() {
        let h = restore_fallback_harness("restore_fallback_transition");
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 1)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 4,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        let calls: Vec<_> = h
            .ddc
            .calls()
            .into_iter()
            .filter(|call| call.resource_id == REAPPEARED)
            .map(|call| call.kind)
            .collect();
        assert_eq!(calls, ["get", "set", "get"]);
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        let log = restore_log(&h);
        assert!(log.contains(r#""outcome":"verified_fallback_transition""#));
        assert!(!log.contains(r#""outcome":"verified_on""#));
    }

    #[test]
    fn fallback_verifies_on_the_second_post_write_read() {
        let h = restore_fallback_harness("restore_slow_fallback_transition");
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                scripted_reads: [Ok(5), Ok(5), Ok(1)].into(),
                ..FakeMonitorBehavior::default()
            },
        );
        let started = h.pool.shared.clock.now_monotonic_ms();
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        let calls: Vec<_> = h
            .ddc
            .calls()
            .into_iter()
            .filter(|call| call.resource_id == REAPPEARED)
            .map(|call| call.kind)
            .collect();
        assert_eq!(calls, ["get", "set", "get", "get"]);
        assert_eq!(h.pool.shared.clock.now_monotonic_ms() - started, 1_000);
        assert!(h.journal.entries().is_empty());
        assert!(restore_log(&h).contains(r#""outcome":"verified_fallback_transition""#));
    }

    #[test]
    fn fallback_without_post_write_proof_preserves_original_evidence() {
        for (name, readback) in [
            ("restore_fallback_still_off", Ok(4)),
            ("restore_fallback_unreadable", Err(DdcError::DeviceNotFound)),
        ] {
            let h = restore_fallback_harness(name);
            let prior = h.journal.entries();
            h.discovery
                .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
            h.ddc.set_monitor(
                REAPPEARED,
                FakeMonitorBehavior {
                    vcp_0xd6: 5,
                    post_write_readback_override: Some(readback),
                    ..FakeMonitorBehavior::default()
                },
            );
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();

            assert_eq!(h.ddc.write_count(), 2);
            let mut prior = prior;
            prior[0].missing_since_utc = Some(prior[0].updated_at_utc.clone());
            assert_eq!(h.journal.entries(), prior);
            assert!(restore_log(&h).contains(r#""outcome":"fallback_incomplete""#));
        }
    }

    #[test]
    fn fallback_vetoes_block_even_an_off_candidate() {
        for (name, reason, known_config) in [
            ("fallback_opted_out_twin", "known_other_instance", true),
            (
                "fallback_unknown_configuration",
                "config_unavailable",
                false,
            ),
        ] {
            let h = restore_fallback_harness(name);
            h.pool.set_fallback_config_known(known_config);
            if known_config {
                h.pool
                    .set_instance_settings(REAPPEARED, MonitorInstanceSettings::default());
            }
            h.discovery
                .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
            h.ddc.set_monitor(
                REAPPEARED,
                FakeMonitorBehavior {
                    vcp_0xd6: 5,
                    ..FakeMonitorBehavior::default()
                },
            );
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();

            assert_fallback_rejected(&h, reason);
            assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
            assert!(
                h.ddc
                    .calls()
                    .iter()
                    .all(|call| call.resource_id != REAPPEARED)
            );
        }
    }

    #[test]
    fn failed_restore_open_leaves_only_the_missing_metadata_update() {
        for (name, target) in [
            ("open_exact_missing", MON_A),
            ("open_fallback_missing", REAPPEARED),
        ] {
            let h = restore_fallback_harness(name);
            h.discovery
                .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, target, 0)]);
            h.ddc.set_monitor(
                target,
                FakeMonitorBehavior {
                    missing: true,
                    ..FakeMonitorBehavior::default()
                },
            );
            let before = h.fs.ops().len();
            h.pool.request_restore_owned(false);
            h.pool.wait_idle_for_test();

            assert_eq!(h.ddc.write_count(), 1);
            let left_device_list = target != MON_A;
            assert_eq!(h.fs.ops().len(), before + usize::from(left_device_list));
            let entries = h.journal.entries();
            assert_eq!(entries[0].operation, Operation::Off);
            assert_eq!(entries[0].missing_since_utc.is_some(), left_device_list);
            assert!(restore_log(&h).contains(r#""reason":"missing_after_retries""#));
        }
    }

    #[test]
    fn restore_rejects_ambiguous_connector_and_non_single_physical_counts() {
        let h = restore_fallback_harness("restore_ambiguous_outputs");
        h.discovery.set_connection_targets(vec![
            connector_target(r"\\.\DISPLAY2", REAPPEARED),
            connector_target(r"\\.\DISPLAY3", OTHER_REAPPEARED),
        ]);
        h.discovery.set_outputs(vec![
            raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0),
            raw_output(r"\\.\DISPLAY3", 0, OTHER_REAPPEARED, 0),
        ]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "multiple_candidates");

        h.discovery
            .set_connection_targets(vec![connector_target(r"\\.\DISPLAY2", REAPPEARED)]);
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 2, REAPPEARED, 0)]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "physical_count");

        let mut output = raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0);
        output
            .devices
            .push(crate::monitors::identity::RawMonitorDevice {
                device_interface_id: "DISPLAY#ABC1234#other_child".to_string(),
                state_flags: 1,
            });
        h.discovery.set_outputs(vec![output]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "conflicting_child");
    }

    #[test]
    fn unavailable_config_blocks_the_fallback_and_allows_exact_restore() {
        let h = restore_fallback_harness("restore_unknown_config");
        h.pool.set_fallback_config_known(false);
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc
            .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "config_unavailable");

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY3", 1, MON_A, 1)]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn restore_rejects_explicitly_opted_out_same_model_candidate() {
        let h = restore_fallback_harness("restore_opted_out_candidate");
        h.pool
            .set_instance_settings(REAPPEARED, MonitorInstanceSettings::default());
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "known_other_instance");
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
    }

    #[test]
    fn restore_rejects_unknown_candidate_when_another_opted_in_instance_is_absent() {
        let h = restore_fallback_harness("restore_opted_in_other");
        opt_in(&h.pool, MON_B);
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc
            .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "multiple_known_instances");
    }

    #[test]
    fn restore_rejects_unknown_candidate_when_another_instance_is_journaled() {
        let h = restore_fallback_harness("restore_journaled_other");
        let mut other = h.journal.entries()[0].clone();
        other.record_id.push_str("-other");
        other.resource_id = MON_B.to_string();
        other.phase = EntryPhase::Relinquished;
        h.journal.persist_outcomes(&[other], &h.logger).unwrap();
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc
            .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.write_count(), 1);
        assert_eq!(h.journal.entries().len(), 2);
        let log = restore_log(&h);
        assert!(log.contains(r#""reason":"multiple_known_instances""#));
        assert!(log.contains(r#""reason":"missing_after_retries""#));
    }

    #[test]
    fn off_never_uses_same_model_fallback() {
        let h = make_harness("off_exact_only", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                missing: true,
                ..FakeMonitorBehavior::default()
            },
        );
        h.ddc
            .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();
        // DDC may still try the cached exact identity when Windows changes topology.
        assert!(
            h.ddc
                .calls()
                .iter()
                .all(|call| resource_ids_equal(&call.resource_id, MON_A))
        );
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(1));
        assert!(!restore_log(&h).contains("ddc_restore_fallback_"));
    }

    #[test]
    fn missing_restore_logs_every_raw_output_without_instance_paths() {
        let h = restore_fallback_harness("restore_missing_snapshot");
        let mut unavailable = raw_output(r"\\.\DISPLAY2", 0, "DISPLAY#ABC1234#volatile_id", 0);
        unavailable
            .devices
            .push(crate::monitors::identity::RawMonitorDevice {
                device_interface_id: "DISPLAY#DEF1234#another_id".to_string(),
                state_flags: 2,
            });
        let other = raw_output(r"\\.\DISPLAY3", 1, "DISPLAY#GHI5678#third_id", 1);
        h.discovery.set_outputs(vec![unavailable, other]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        let log = restore_log(&h);
        let snapshots: Vec<_> = log
            .lines()
            .filter(|line| line.contains(r#""event":"ddc_restore_missing_snapshot""#))
            .collect();
        assert_eq!(snapshots.len(), 3);
        for line in snapshots {
            assert!(line.contains(
                r#""outputs":[{"display_name":"\\\\.\\DISPLAY2","physical_monitor_count":0"#
            ));
            assert!(
                line.contains(r#"{"display_name":"\\\\.\\DISPLAY3","physical_monitor_count":1"#)
            );
            for (model, id, flags) in [
                ("ABC1234", "DISPLAY#ABC1234#volatile_id", 0),
                ("DEF1234", "DISPLAY#DEF1234#another_id", 2),
                ("GHI5678", "DISPLAY#GHI5678#third_id", 1),
            ] {
                assert!(line.contains(&format!(
                    r#""edid_model_id":"{model}","device_hash":"{}","state_flags":{flags}"#,
                    resource_hash(id),
                )));
                assert!(!line.contains(id));
            }
        }
    }

    #[test]
    fn missing_restore_caps_the_snapshot_at_valid_json_boundaries() {
        let h = restore_fallback_harness("restore_bounded_snapshot");
        let mut output = raw_output(
            r#"\\.\DISPLAY"escaped"#,
            1,
            "DISPLAY#ABC1234#volatile_id",
            0,
        );
        output.devices = (0..64)
            .map(|index| crate::monitors::identity::RawMonitorDevice {
                device_interface_id: format!("DISPLAY#ABC1234#{index}"),
                state_flags: u32::MAX,
            })
            .collect();
        let outputs = vec![output; 10];
        let record_id = "\u{0001}".repeat(511) + "é";
        log_missing_restore_attempt(&h.logger, &record_id, &resource_hash(MON_A), 1, 3, &outputs);

        let log = restore_log(&h);
        let line = log
            .lines()
            .find(|line| line.contains(r#""event":"ddc_restore_missing_snapshot""#))
            .unwrap();
        assert!(line.len() < 8 * 1024);
        assert!(line.contains(r#""truncated":true"#));
        assert!(line.contains(r#""outputs":[{"display_name":"#));
        assert!(crate::journal::codec::parse_json_document(line).is_ok());
    }

    #[test]
    fn missing_restore_schedules_three_one_shots_and_never_reschedules_from_them() {
        let h = restore_fallback_harness("restore_followup_offsets");
        let notifications = Arc::new(AtomicUsize::new(0));
        let callback_count = Arc::clone(&notifications);
        h.pool.set_on_followups_changed(Arc::new(move || {
            callback_count.fetch_add(1, Ordering::SeqCst);
        }));
        h.discovery.set_outputs(Vec::new());
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(notifications.load(Ordering::SeqCst), 1);

        for delay in [2_000, 3_000, 10_000] {
            assert_eq!(h.pool.next_restore_followup_delay(), Some(delay));
            h.pool.shared.clock.sleep_ms(u64::from(delay));
            h.pool.run_due_restore_followups();
            h.pool.wait_idle_for_test();
        }
        assert_eq!(h.pool.next_restore_followup_delay(), None);
        assert_eq!(h.ddc.write_count(), 1);
        assert_eq!(
            restore_log(&h)
                .matches(r#""event":"ddc_restore_missing_snapshot""#)
                .count(),
            6,
        );
    }

    #[test]
    fn lost_monitor_incident_waits_for_the_last_followup_and_closes_on_active_return() {
        for return_early in [true, false] {
            let h = restore_fallback_harness(if return_early {
                "return_before_exhaustion"
            } else {
                "return_after_exhaustion"
            });
            let record_id = h.journal.entries()[0].record_id.clone();
            let incident = || {
                h.pool.shared.state.lock().unwrap().slots[&MonitorWorkerPool::key(MON_A)]
                    .lost_records
                    .contains(&record_id)
            };
            let badge = || {
                crate::tray::TrayState::from_core(h.pool.tray_status(), false, false, true).badge
            };
            h.discovery.set_outputs(Vec::new());
            h.pool.request_restore_with_followups(false);
            h.pool.wait_idle_for_test();
            assert!(!incident());

            let return_monitor = || {
                h.discovery
                    .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
                h.discovery
                    .set_connection_targets(vec![connector_target(r"\\.\DISPLAY1", MON_A)]);
                h.ddc.set_monitor(
                    MON_A,
                    FakeMonitorBehavior {
                        post_write_readback_override: Some(Err(DdcError::DeviceNotFound)),
                        ..FakeMonitorBehavior::default()
                    },
                );
            };
            for delay in [2_000, 3_000, 10_000] {
                assert!(!incident());
                assert_eq!(badge(), crate::tray::Badge::None);
                assert_eq!(h.pool.next_restore_followup_delay(), Some(delay));
                if delay == 10_000 && return_early {
                    return_monitor();
                }
                h.pool.shared.clock.sleep_ms(u64::from(delay));
                h.pool.run_due_restore_followups();
                h.pool.wait_idle_for_test();
            }
            assert_eq!(incident(), !return_early);
            if !return_early {
                assert_eq!(badge(), crate::tray::Badge::Error);
                assert_eq!(h.pool.tray_status().alerts[0].name, "AUS2700");
                assert_eq!(h.journal.entries().len(), 1);
                return_monitor();
                h.pool.on_display_change(Some(false), DisplayState::On);
                h.pool.wait_idle_for_test();
            }
            assert!(!incident());
            assert_eq!(badge(), crate::tray::Badge::None);
            assert!(h.journal.entries().is_empty());
            assert_eq!(h.ddc.write_count(), 1); // Only the original Off.
            assert_eq!(h.pool.next_restore_followup_delay(), None);
            assert!(restore_log(&h).contains(r#""observation":"active_path""#));
        }
    }

    #[test]
    fn timed_restore_is_exact_only_and_clears_later_one_shots_on_success() {
        let h = restore_fallback_harness("restore_followup_fallback");
        h.discovery.set_outputs(Vec::new());
        h.pool.request_restore_with_followups(true);
        h.pool.wait_idle_for_test();
        assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
        assert_eq!(h.ddc.write_count(), 1);
        assert!(h.journal.entries()[0].phase.authorizes_automatic_restore());
        assert_eq!(h.pool.next_restore_followup_delay(), Some(3_000));

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
        h.pool.shared.clock.sleep_ms(3_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.pool.next_restore_followup_delay(), None);
    }

    #[test]
    fn unverified_fallback_schedules_exact_only_reads() {
        let h = restore_fallback_harness("timed_verify_fallback");
        let prior = h.journal.entries();
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                missing: true,
                ..FakeMonitorBehavior::default()
            },
        );
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                // The candidate becomes readable as On only after the same-handle budget.
                scripted_reads: [Ok(5), Ok(5), Ok(5), Ok(5)].into(),
                ..FakeMonitorBehavior::default()
            },
        );
        let started = h.pool.shared.clock.now_monotonic_ms();
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.pool.shared.clock.now_monotonic_ms() - started, 2_000);
        assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));
        let mut prior = prior;
        prior[0].missing_since_utc = Some(prior[0].updated_at_utc.clone());
        assert_eq!(h.journal.entries(), prior);

        let call_count = h.ddc.calls().len();
        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();
        let calls = h.ddc.calls();
        assert_eq!(calls.len(), call_count + 1);
        assert_eq!(calls[call_count].kind, "get");
        assert!(resource_ids_equal(&calls[call_count].resource_id, MON_A));
        assert_eq!(h.journal.entries(), prior);

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
        h.ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        assert_eq!(h.pool.next_restore_followup_delay(), Some(3_000));
        h.pool.shared.clock.sleep_ms(3_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();

        assert!(h.journal.entries().is_empty());
        assert_eq!(h.ddc.write_count(), 2);
        assert_eq!(h.pool.next_restore_followup_delay(), None);
    }

    #[test]
    fn exact_restore_unverified_is_resolved_by_a_timed_read() {
        let h = restore_fallback_harness("timed_verify_exact");
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                scripted_reads: [Err(DdcError::DeviceNotFound)].into(),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries()[0].phase, EntryPhase::RestoreUnverified);
        assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();

        assert!(h.journal.entries().is_empty());
        assert_eq!(h.ddc.write_count(), 2);
        assert_eq!(h.pool.next_restore_followup_delay(), None);
        assert!(restore_log(&h).contains(r#""delay_ms":2000,"result":"on","error_code":0"#));
    }

    #[test]
    fn unavailable_followup_reads_are_logged_and_leave_no_badge_or_retry() {
        let h = restore_fallback_harness("unavailable_followup_reads");
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                post_write_readback_override: Some(Err(DdcError::ApiError {
                    op: "GetVCPFeatureAndVCPFeatureReply",
                    code: 31,
                })),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        for delay in [2_000, 3_000, 10_000] {
            assert_eq!(h.pool.next_restore_followup_delay(), Some(delay));
            h.pool.shared.clock.sleep_ms(u64::from(delay));
            h.pool.run_due_restore_followups();
            h.pool.wait_idle_for_test();
        }
        assert_eq!(h.pool.next_restore_followup_delay(), None);
        assert_eq!(h.journal.entries()[0].phase, EntryPhase::RestoreUnverified);
        assert_eq!(h.ddc.write_count(), 2);
        assert_eq!(
            crate::tray::TrayState::from_core(h.pool.tray_status(), false, false, true).badge,
            crate::tray::Badge::None
        );
        let log = restore_log(&h);
        for delay in [2_000, 5_000, 15_000] {
            assert!(log.contains(&format!(
                r#""delay_ms":{delay},"result":"win32_api_error","error_code":31"#
            )));
        }
    }

    #[test]
    fn a_failed_restore_while_present_names_the_monitor() {
        let h = restore_fallback_harness("present_restore_failed");
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                write_error: Some(DdcError::ApiError {
                    op: "SetVCPFeature",
                    code: 31,
                }),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries()[0].phase, EntryPhase::Failed);
        let status = h.pool.tray_status();
        assert_eq!(status.alerts.len(), 1);
        assert_eq!(status.alerts[0].kind, crate::tray::MonitorAlertKind::Failed);
        assert_eq!(status.alerts[0].name, "AUS2700");
        assert_eq!(
            crate::tray::TrayState::from_core(status, false, false, true).badge,
            crate::tray::Badge::Error
        );
    }

    #[test]
    fn unverified_timed_write_leaves_only_reads_at_remaining_offsets() {
        let h = restore_fallback_harness("timed_verify_after_timed_write");
        h.discovery.set_outputs(Vec::new());
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                post_write_readback_override: Some(Ok(5)),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();
        let prior = h.journal.entries();
        assert_eq!(prior[0].phase, EntryPhase::Failed);
        assert_eq!(h.ddc.write_count(), 2);

        for delay in [3_000, 10_000] {
            assert_eq!(h.pool.next_restore_followup_delay(), Some(delay));
            let calls = h.ddc.calls().len();
            h.pool.shared.clock.sleep_ms(u64::from(delay));
            h.pool.run_due_restore_followups();
            h.pool.wait_idle_for_test();
            assert_eq!(h.ddc.calls().len(), calls + 1);
            assert_eq!(h.ddc.write_count(), 2);
            assert_eq!(h.journal.entries(), prior);
        }
        assert_eq!(h.pool.next_restore_followup_delay(), None);
    }

    #[test]
    fn timed_restore_rechecks_observations_and_lock_wake_setting() {
        for (name, at_lock, display, locked, disable_lock_wake, expected_reason) in [
            (
                "timed_restore_locked",
                false,
                DisplayState::On,
                true,
                false,
                "followup_cancelled",
            ),
            (
                "timed_restore_display_off",
                false,
                DisplayState::Off,
                false,
                false,
                "followup_cancelled",
            ),
            (
                "timed_restore_lock_wake_off",
                true,
                DisplayState::On,
                true,
                true,
                "wake_at_lock_screen_disabled",
            ),
        ] {
            let h = restore_fallback_harness(name);
            h.pool
                .observe_restore_context(Some(at_lock), Some(DisplayState::On), false, false);
            h.discovery.set_outputs(Vec::new());
            h.pool.request_restore_with_followups(at_lock);
            h.pool.wait_idle_for_test();
            assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

            // Keep the timed slot scheduled, as when the coordinator has not handled cancellation.
            h.pool
                .observe_restore_context(Some(locked), Some(display), false, false);
            if disable_lock_wake {
                h.pool.set_instance_settings(
                    MON_A,
                    MonitorInstanceSettings {
                        opted_in: true,
                        wake_at_lock_screen: false,
                    },
                );
            }
            h.discovery
                .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
            h.pool.shared.clock.sleep_ms(2_000);
            h.pool.run_due_restore_followups();
            h.pool.wait_idle_for_test();

            assert_eq!(h.ddc.write_count(), 1);
            assert!(h.journal.entries()[0].phase.authorizes_automatic_restore());
            assert!(restore_log(&h).contains(&format!(r#""reason":"{expected_reason}""#)));
        }
    }

    #[test]
    fn newer_generation_lock_off_and_shutdown_cancel_scheduled_restore_one_shots() {
        type Cancel = fn(&MonitorWorkerPool);
        let cases: [(&str, Cancel); 5] = [
            ("new_generation", |pool| pool.request_restore_owned(false)),
            ("session_lock", MonitorWorkerPool::cancel_restore_followups),
            ("lock_deadline", |pool| {
                pool.request_off_managed(OffTrigger::LockDeadline)
            }),
            ("display_off", |pool| {
                pool.request_off_managed(OffTrigger::DisplayOff)
            }),
            ("shutdown", |pool| {
                pool.shutdown_restore_bounded(END_SESSION_BUDGET_MS)
            }),
        ];
        for (name, cancel) in cases {
            let h = restore_fallback_harness(name);
            h.discovery.set_outputs(Vec::new());
            h.pool.request_restore_with_followups(false);
            h.pool.wait_idle_for_test();
            assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

            cancel(&h.pool);
            h.pool.wait_idle_for_test();
            assert_eq!(h.pool.next_restore_followup_delay(), None);
            h.discovery
                .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
            h.ddc
                .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
            h.pool.shared.clock.sleep_ms(16_000);
            h.pool.run_due_restore_followups();
            h.pool.wait_idle_for_test();
            assert_eq!(h.ddc.write_count(), 1);
        }
    }

    #[test]
    fn tray_restore_exact_instance_reads_before_wake_and_verifies_afterward() {
        let h = restore_fallback_harness("tray_exact_restore");
        h.discovery.set_outputs(vec![
            raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0),
            raw_output(r"\\.\DISPLAY1", 1, MON_A, 1),
        ]);
        let initial_calls = h.ddc.calls().len();

        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();

        let calls = h.ddc.calls();
        let restore_calls = &calls[initial_calls..];
        assert_eq!(
            restore_calls
                .iter()
                .map(|call| (call.kind, call.value))
                .collect::<Vec<_>>(),
            [("get", None), ("set", Some(VCP_POWER_ON)), ("get", None)]
        );
        assert!(restore_calls.iter().all(|call| call.resource_id == MON_A));
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.pool.next_restore_followup_delay(), None);
    }

    #[test]
    fn tray_restore_uses_connector_transition_and_exact_only_followups() {
        let h = restore_fallback_harness("tray_connector_restore");
        let prior = h.journal.entries();
        expose_off_candidate(&h);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                scripted_reads: [Ok(5), Ok(5), Ok(5), Ok(5)].into(),
                ..FakeMonitorBehavior::default()
            },
        );
        let initial_calls = h.ddc.calls().len();

        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();

        let calls = h.ddc.calls();
        let connector_calls = &calls[initial_calls..];
        assert_eq!(
            connector_calls
                .iter()
                .map(|call| call.kind)
                .collect::<Vec<_>>(),
            ["get", "set", "get", "get", "get"]
        );
        assert!(
            connector_calls
                .iter()
                .all(|call| call.resource_id == REAPPEARED)
        );
        let mut prior = prior;
        prior[0].missing_since_utc = Some(prior[0].updated_at_utc.clone());
        assert_eq!(h.journal.entries(), prior);
        assert!(restore_log(&h).contains(r#""outcome":"fallback_incomplete""#));

        // The original identity is still absent while the timer verification reads run.
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                missing: true,
                ..FakeMonitorBehavior::default()
            },
        );
        for delay in [2_000, 3_000, 10_000] {
            assert_eq!(h.pool.next_restore_followup_delay(), Some(delay));
            h.pool.shared.clock.sleep_ms(u64::from(delay));
            h.pool.run_due_restore_followups();
            h.pool.wait_idle_for_test();
        }
        let calls_after_timers = h.ddc.calls();
        let timer_calls = &calls_after_timers[calls.len()..];
        assert_eq!(timer_calls.len(), 3);
        assert!(
            timer_calls
                .iter()
                .all(|call| { call.kind == "get" && resource_ids_equal(&call.resource_id, MON_A) })
        );
        assert_eq!(h.journal.entries(), prior);
        assert_eq!(h.pool.next_restore_followup_delay(), None);

        // A new explicit request can use the connector again and verify the transition.
        expose_off_candidate(&h);
        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(VCP_POWER_ON));
        assert_eq!(h.ddc.write_count(), 3);
        assert!(h.journal.entries().is_empty());
        assert!(restore_log(&h).contains(r#""outcome":"verified_fallback_transition""#));
    }

    #[test]
    fn tray_restore_racing_in_flight_followup_uses_its_outcome_without_another_write() {
        let h = restore_fallback_harness("tray_restore_followup_race");
        h.discovery.set_outputs(Vec::new());
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                next_read_result: Some(Err(DdcError::DeviceNotFound)),
                ..FakeMonitorBehavior::default()
            },
        );
        let initial_calls = h.ddc.calls().len();
        h.ddc.block_writes_for(MON_A);
        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.ddc.wait_until_write_entered(MON_A);
        h.pool.request_tray_restore();
        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();

        let calls = h.ddc.calls();
        assert_eq!(
            calls[initial_calls..]
                .iter()
                .map(|call| call.kind)
                .collect::<Vec<_>>(),
            ["set", "get", "get", "get"]
        );
        assert_eq!(h.ddc.max_concurrent_observed(), 1);
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.pool.next_restore_followup_delay(), None);
        let log = restore_log(&h);
        assert!(log.contains(r#""outcome":"restore_unverified""#));
        assert!(log.contains(r#""event":"ddc_restore_already_on""#));
    }

    #[test]
    fn tray_restore_already_on_clears_only_after_two_exact_reads() {
        let h = restore_fallback_harness("tray_already_on");
        h.ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let initial_calls = h.ddc.calls().len();

        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();

        let calls = h.ddc.calls();
        let restore_calls = &calls[initial_calls..];
        assert_eq!(restore_calls.len(), 2);
        assert!(
            restore_calls
                .iter()
                .all(|call| call.kind == "get" && call.resource_id == MON_A)
        );
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.pool.next_restore_followup_delay(), None);
    }

    #[test]
    fn tray_restore_refuses_persisted_ownership_conflict_before_reconciliation() {
        let h = make_harness(
            "tray_ownership_conflict",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        let owned = tray_test_record(&h, MON_A, EntryPhase::Applied);
        let unverified = tray_test_record(&h, MON_A, EntryPhase::RestoreUnverified);
        let conflict = tray_test_record(&h, &MON_A.to_ascii_lowercase(), EntryPhase::Relinquished);
        h.journal
            .persist_outcomes(&[owned, unverified, conflict], &h.logger)
            .unwrap();
        let prior = h.journal.entries();

        let status = h.pool.tray_status();
        assert!(status.readonly);
        assert!(!status.can_restore);
        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();

        assert!(h.ddc.calls().is_empty());
        assert_eq!(h.journal.entries(), prior);
        assert_eq!(h.pool.next_restore_followup_delay(), None);
        assert!(restore_log(&h).contains(r#""reason":"relinquished""#));
    }

    #[test]
    fn tray_restore_resolves_confirmed_on_without_writing_unverified_records() {
        let h = make_harness(
            "tray_restore",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        h.ddc.set_monitor(
            MON_B,
            FakeMonitorBehavior {
                vcp_0xd6: 4,
                ..FakeMonitorBehavior::default()
            },
        );
        let owned = JournalEntry {
            record_id: "tray-owned".into(),
            resource_id: MON_A.into(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(VCP_POWER_ON),
            observed_state: Some(4),
            phase: EntryPhase::Verified,
            confidence: Confidence::Confirmed,
            generation: 1,
            updated_at_utc: h.journal.clock().now_utc_rfc3339(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };
        let unverified = JournalEntry {
            record_id: "tray-unverified".into(),
            resource_id: MON_B.into(),
            operation: Operation::Restore,
            command_sent: VCP_POWER_ON,
            observed_state: None,
            phase: EntryPhase::RestoreUnverified,
            confidence: Confidence::Presumed,
            ..owned.clone()
        };
        h.journal
            .persist_outcomes(&[owned, unverified.clone()], &h.logger)
            .unwrap();
        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries(), [unverified]);
        assert_eq!(h.ddc.write_count(), 0);

        h.ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.ddc.write_count(), 0);
    }

    #[test]
    fn tray_restore_availability_uses_records_and_current_authorization() {
        let h = make_harness(
            "tray_availability",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        h.pool.set_instance_settings(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                ..MonitorInstanceSettings::default()
            },
        );
        assert!(!h.pool.tray_status().can_restore);
        h.pool.request_tray_restore();
        let log = std::fs::read_to_string(h.log_dir.join("core.log")).unwrap();
        assert!(log.contains(r#""reason":"no_authorizing_record""#));

        let record = tray_test_record(&h, MON_A, EntryPhase::Applied);
        h.journal.persist_outcome(record, &h.logger).unwrap();
        assert!(h.pool.tray_status().can_restore);
        h.pool.set_display_yield(true);
        let yielded = h.pool.tray_status();
        assert!(!yielded.can_restore);
        assert!(yielded.readonly);
        h.pool.set_display_yield(false);
        h.journal.mark_degraded();
        let degraded = h.pool.tray_status();
        assert!(!degraded.can_restore);
        assert_eq!(
            crate::tray::TrayState::from_core(degraded, false, false, true).restore_item_key(),
            "tray-restore-monitors-journal-degraded"
        );
        h.pool.update_auth(SessionAuth {
            active_console_session_id: Some(2),
            ..auth_console(1)
        });
        assert!(h.pool.tray_status().readonly);
        assert_eq!(h.ddc.write_count(), 0);
    }

    #[test]
    fn tray_restore_requires_two_on_reads_to_discard_evidence_without_writing() {
        let h = make_harness(
            "tray_stale_on",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        for resource in [MON_A, MON_B] {
            h.ddc.set_monitor(
                resource,
                FakeMonitorBehavior {
                    vcp_0xd6: 4,
                    next_read_result: Some(Ok(VCP_POWER_ON)),
                    ..FakeMonitorBehavior::default()
                },
            );
        }
        let owned = tray_test_record(&h, MON_A, EntryPhase::Applied);
        let unverified = tray_test_record(&h, MON_B, EntryPhase::RestoreUnverified);
        h.journal
            .persist_outcomes(&[owned, unverified.clone()], &h.logger)
            .unwrap();

        h.pool.request_tray_restore();
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries(), [unverified]);
        let calls = h.ddc.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.resource_id == MON_A)
                .map(|call| call.kind)
                .collect::<Vec<_>>(),
            ["get", "get", "set", "get"]
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.resource_id == MON_B)
                .map(|call| call.kind)
                .collect::<Vec<_>>(),
            ["get", "get"]
        );
        let log = std::fs::read_to_string(h.log_dir.join("core.log")).unwrap();
        assert!(log.contains(r#""reason":"on_not_confirmed""#));
    }

    fn tray_test_record(h: &Harness, resource: &str, phase: EntryPhase) -> JournalEntry {
        let (operation, command_sent) = if phase == EntryPhase::RestoreUnverified {
            (Operation::Restore, VCP_POWER_ON)
        } else {
            (Operation::Off, 5)
        };
        JournalEntry {
            record_id: h.journal.next_record_id(),
            resource_id: resource.into(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation,
            command_sent,
            value_before: Some(VCP_POWER_ON),
            observed_state: None,
            phase,
            confidence: Confidence::Presumed,
            generation: 1,
            updated_at_utc: h.journal.clock().now_utc_rfc3339(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        }
    }

    #[test]
    fn case_1_and_2_crash_after_intent_recovery_rules() {
        // Case 1: Crash after durable intent, before hardware write (hardware still On = 1).
        let h = make_harness("case1", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        let intent = JournalEntry {
            record_id: "rec-crash-before-hw".to_string(),
            resource_id: MON_A.to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };
        h.journal
            .persist_intent(intent, &h.logger)
            .expect("seed intent");
        // Hardware is still 1 (On); startup unlocked drops it with zero writes.
        h.pool
            .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), true, None);
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.ddc.write_count(), 0);

        // Case 2: Crash after hardware write (hardware is 5), before outcome commit.
        let h2 = make_harness("case2", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h2.pool, MON_A);
        h2.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        let intent2 = JournalEntry {
            record_id: "rec-crash-after-hw".to_string(),
            resource_id: MON_A.to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: Some(1),
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };
        h2.journal
            .persist_intent(intent2, &h2.logger)
            .expect("seed intent");
        // Locked startup re-adopts without waking!
        h2.pool
            .refresh_discovery_and_reconcile(Some(true), Some(DisplayState::On), true, None);
        assert_eq!(h2.ddc.write_count(), 0);
        assert_eq!(h2.journal.entries().len(), 1);
        assert_eq!(h2.journal.entries()[0].generation, 2);

        // Unlocked startup restores to On (1) and removes record.
        h2.pool
            .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
        h2.pool.wait_idle_for_test();
        assert_eq!(h2.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h2.journal.entries().is_empty());
    }

    #[test]
    fn case_3_intent_persistence_failure_blocks_hardware_write() {
        let h = make_harness("case3", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.fs.set_fail_all_writes(true);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.write_count(), 0);
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    }

    #[test]
    fn case_4_outcome_persistence_failure_blocks_conflicting_writes_and_keeps_intent() {
        let h = make_harness("case4", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        // Fail the 2nd write (intent succeeds, outcome fails).
        h.fs.queue_write_failures(&[false, true]);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        assert!(h.journal.is_degraded());
        assert!(h.pool.is_slot_degraded(MON_A));
        let entries = h.journal.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].phase, EntryPhase::Intent);

        // Conflicting restore write is now blocked!
        let writes_before = h.ddc.write_count();
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.write_count(), writes_before);
    }

    #[test]
    fn case_5_unlock_during_inflight_off_converges_to_on() {
        let h = make_harness("case5", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.ddc.block_writes_for(MON_A);
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.ddc.wait_until_write_entered(MON_A);

        // Unlock arrives while Off SetVCPFeature is in flight.
        h.pool.request_restore_owned(false);
        // Never spawned a second worker while one was in flight.
        assert!(h.pool.is_worker_running(MON_A));

        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn case_6_lease_acquisition_during_off_suppresses_competing_writes_and_keeps_record() {
        let h = make_harness("case6", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.ddc.block_writes_for(MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.ddc.wait_until_write_entered(MON_A);

        // Lease acquired while Off is in flight.
        h.pool.set_display_yield(true);
        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();

        // Off outcome preserved in journal, monitor stayed off, no restore attempted.
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.ddc.write_count(), 1);
        assert_eq!(h.journal.entries().len(), 1);

        // Even an explicit unlock restore while yielded is blocked.
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.write_count(), 1);

        // After lease ends, fresh reconciliation restores monitor.
        h.pool.set_display_yield(false);
        h.pool
            .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn case_7_and_18_ownership_yield_during_inflight_off_retains_relinquished_and_never_restores() {
        let h = make_harness("case7", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.ddc.block_writes_for(MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.ddc.wait_until_write_entered(MON_A);

        // Another console session becomes active during the in-flight Off.
        h.pool.update_auth(SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(2),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        });
        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();

        // Only the already-in-flight Off ran; NO restore write was issued; record is relinquished.
        assert_eq!(h.ddc.write_count(), 1);
        let entries = h.journal.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].phase, EntryPhase::Relinquished);

        // Even after reclaiming console, relinquished record is never auto-restored.
        h.pool.update_auth(auth_console(1));
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.write_count(), 1);
    }

    #[test]
    fn case_8_hpd_loss_on_off_never_writes_other_monitor_and_retains_missing_record() {
        let h = make_harness(
            "case8",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);
        h.pool.set_instance_settings(
            MON_B,
            MonitorInstanceSettings {
                opted_in: false,
                wake_at_lock_screen: true,
            },
        );

        let discovery_ref = h.discovery.clone();
        let ddc_ref = h.ddc.clone();
        h.ddc.set_on_write(Arc::new(move |res_id, val| {
            if res_id.eq_ignore_ascii_case(MON_A) && val == 5 {
                // Simulate DisplayPort HPD loss on MON_A when powered off.
                discovery_ref.set_snapshot(DiscoverySnapshot {
                    monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B)],
                    ambiguous: Vec::new(),
                });
                ddc_ref.set_monitor(
                    MON_A,
                    FakeMonitorBehavior {
                        vcp_0xd6: 5,
                        missing: true,
                        ..FakeMonitorBehavior::default()
                    },
                );
            }
        }));

        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        // MON_B was never written or queried; MON_A received 0xD6 = 5 and retains a pending record.
        let calls = h.ddc.calls();
        assert!(
            calls
                .iter()
                .all(|c| !c.resource_id.eq_ignore_ascii_case(MON_B))
        );
        assert!(calls.iter().all(|c| c.vcp_code == VCP_POWER_MODE));
        assert!(calls.iter().any(|c| {
            c.kind == "set" && c.resource_id.eq_ignore_ascii_case(MON_A) && c.value == Some(5)
        }));
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));
        assert_eq!(h.journal.entries().len(), 1);

        // Reconcile while missing marks missing_since_utc and increments unseen_startups.
        h.pool
            .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), true, None);
        let missing_entry = &h.journal.entries()[0];
        assert!(missing_entry.missing_since_utc.is_some());
        assert_eq!(missing_entry.unseen_startups, 1);
        assert_eq!(h.ddc.write_count(), 1);

        // On WM_DISPLAYCHANGE after monitor reconnects, reconciliation restores it.
        h.discovery.set_snapshot(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
            ],
            ambiguous: Vec::new(),
        });
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                missing: false,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool
            .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn case_9_two_identical_monitors_configured_differently_act_independently() {
        let h = make_harness(
            "case9",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        h.pool.set_instance_settings(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        h.pool.set_instance_settings(
            MON_B,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: false,
            },
        );

        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(5));

        // Displays on while still locked: only MON_A wakes; MON_B stays off until unlock!
        h.pool.request_restore_owned(true);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(5));

        // On unlock: MON_B wakes too.
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn case_10_semantic_off_5_reads_back_4_as_verified_confirmed() {
        let mon_sem =
            r"\\?\DISPLAY#SEM4005#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let h = make_harness(
            "case10",
            &[(r"\\.\DISPLAY1", mon_sem)],
            TEST_SEMANTIC_QUIRKS,
        );
        opt_in(&h.pool, mon_sem);
        h.ddc.set_monitor(
            mon_sem,
            FakeMonitorBehavior {
                map_5_to_4_on_write: true,
                ..FakeMonitorBehavior::default()
            },
        );

        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        let entries = h.journal.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command_sent, 5);
        assert_eq!(entries[0].observed_state, Some(4));
        assert_eq!(entries[0].phase, EntryPhase::Verified);
        assert_eq!(entries[0].confidence, Confidence::Confirmed);
    }

    #[test]
    fn case_11_and_12_restore_readback_unavailable_and_contradiction() {
        // Case 11: Restore succeeds, read-back unavailable -> restore_unverified, no endless retry.
        let h = make_harness("case11", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                post_write_readback_override: Some(Err(DdcError::ApiError {
                    op: "GetVCPFeatureAndVCPFeatureReply",
                    code: 31,
                })),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        let entries = h.journal.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].phase, EntryPhase::RestoreUnverified);
        assert_eq!(entries[0].confidence, Confidence::Presumed);

        let writes_before = h.ddc.write_count();
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.write_count(), writes_before);

        // Resolved when a later reliable On observation is available.
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 1,
                read_result_override: None,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool
            .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
        assert!(h.journal.entries().is_empty());

        // Case 12: Restore succeeds, read-back contradicts On -> failed / uncertain retained.
        let h2 = make_harness("case12", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h2.pool, MON_A);
        h2.pool.request_off_managed(OffTrigger::DisplayOff);
        h2.pool.wait_idle_for_test();
        h2.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                post_write_readback_override: Some(Ok(5)),
                ..FakeMonitorBehavior::default()
            },
        );
        h2.pool.request_restore_owned(false);
        h2.pool.wait_idle_for_test();
        let entries2 = h2.journal.entries();
        assert_eq!(entries2.len(), 1);
        assert_eq!(entries2[0].phase, EntryPhase::Failed);
        assert_eq!(entries2[0].confidence, Confidence::Uncertain);
    }

    #[test]
    fn case_13_blocked_ddc_never_spawns_duplicate_worker_and_bounds_global_concurrency() {
        let mon_c =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0003#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let h = make_harness(
            "case13",
            &[
                (r"\\.\DISPLAY1", MON_A),
                (r"\\.\DISPLAY2", MON_B),
                (r"\\.\DISPLAY3", mon_c),
            ],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);
        opt_in(&h.pool, MON_B);
        opt_in(&h.pool, mon_c);
        h.ddc.set_monitor(
            MON_B,
            FakeMonitorBehavior {
                write_delay_ms: 25,
                ..FakeMonitorBehavior::default()
            },
        );
        h.ddc.set_monitor(
            mon_c,
            FakeMonitorBehavior {
                write_delay_ms: 25,
                ..FakeMonitorBehavior::default()
            },
        );
        h.ddc.block_writes_for(MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.ddc.wait_until_write_entered(MON_A);

        // Coalesce multiple updates while MON_A is blocked: still one worker.
        h.pool.request_restore_owned(false);
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        assert!(h.pool.is_worker_running(MON_A));

        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();

        assert!(h.ddc.max_concurrent_observed() <= DEFAULT_MAX_CONCURRENT_DDC);
    }

    #[test]
    fn case_20_shutdown_deadline_with_blocked_worker_returns_bounded_and_keeps_durable_record() {
        let h = make_harness("case20", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries().len(), 1);

        // Block restore SetVCPFeature so shutdown hits its deadline.
        h.ddc.block_writes_for(MON_A);
        let t0 = Instant::now();
        h.pool.shutdown_restore_bounded(60);
        let elapsed = t0.elapsed();

        assert!(elapsed < Duration::from_millis(500));
        // Unresolved record survives durably on disk!
        let on_disk =
            h.fs.read_raw(&PathBuf::from("journal").join("session-1.json"))
                .expect("journal file");
        let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
        assert_eq!(parsed.entries.len(), 1);

        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();
    }

    #[test]
    fn shutdown_never_writes_while_display_yielded() {
        let h = make_harness("shutdown_yield", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        let writes_before = h.ddc.write_count();
        h.pool.set_display_yield(true);
        h.pool.shutdown_restore_bounded(100);
        assert_eq!(h.ddc.write_count(), writes_before);
        assert_eq!(h.journal.entries().len(), 1);
    }

    #[test]
    fn real_test_1_scenario_lock_off_hpd_drop_display_on_reappear_unlock() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        // Step 1: Lock with two monitors (MON_A managed AUS2700, MON_B unmanaged other model).
        let other_mon =
            r"\\?\DISPLAY#OTH2768#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let h = make_harness(
            "real_test_1",
            &[(r"\\.\DISPLAY2", MON_A), (r"\\.\DISPLAY1", other_mon)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);
        let restored_callbacks = Arc::new(AtomicUsize::new(0));
        let cb_count = Arc::clone(&restored_callbacks);
        h.pool.set_on_restore_succeeded(Arc::new(move || {
            cb_count.fetch_add(1, Ordering::SeqCst);
        }));

        // AUS2700 has default_wake_at_lock_screen == true without explicit per-instance override.
        assert!(h.pool.has_managed_monitor_to_turn_off());

        let discovery_ref = h.discovery.clone();
        let ddc_ref = h.ddc.clone();
        h.ddc.set_on_write(Arc::new(move |res_id, val| {
            if res_id.eq_ignore_ascii_case(MON_A) && val == 5 {
                // Step 3: After DDC Off, DisplayPort HPD drops and MON_A disappears.
                discovery_ref.set_snapshot(DiscoverySnapshot {
                    monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", other_mon)],
                    ambiguous: Vec::new(),
                });
                ddc_ref.set_monitor(
                    MON_A,
                    FakeMonitorBehavior {
                        vcp_0xd6: 5,
                        missing: true,
                        ..FakeMonitorBehavior::default()
                    },
                );
            }
        }));

        // Step 2: Lock deadline fires -> turns MON_A off (0xD6 = 5).
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.ddc.current_vcp_0xd6(other_mon), Some(1));
        assert_eq!(h.journal.entries().len(), 1);
        assert!(!h.pool.has_managed_monitor_to_turn_off());

        // Step 3 (cont.): WM_DISPLAYCHANGE arrives while MON_A is gone -> marks missing_since_utc.
        h.pool.on_display_change(Some(true), DisplayState::On);
        h.pool.wait_idle_for_test();
        assert!(h.journal.entries()[0].missing_since_utc.is_some());

        // Step 4: Displays go Off, then Displays come On at the lock screen while MON_A is still missing.
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();
        h.pool.request_restore_owned(true);
        h.pool.wait_idle_for_test();
        // 3 bounded enumeration retries failed as missing; record remains and nothing else touched.
        assert_eq!(h.journal.entries().len(), 1);
        assert!(!h.pool.has_managed_monitor_to_turn_off());
        assert_eq!(restored_callbacks.load(Ordering::SeqCst), 0);

        h.discovery
            .set_connection_targets(vec![connector_target(r"\\.\DISPLAY3", MON_A)]);
        // Step 5: MON_A reappears with an active display path on a different \\.\DISPLAYn through WM_DISPLAYCHANGE.
        h.discovery.set_snapshot(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY3", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", other_mon),
            ],
            ambiguous: Vec::new(),
        });
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 1,
                missing: false,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.on_display_change(Some(true), DisplayState::On);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
        assert_eq!(restored_callbacks.load(Ordering::SeqCst), 1);
        assert!(h.pool.has_managed_monitor_to_turn_off());

        assert_eq!(h.ddc.write_count(), 1);

        // Step 6: Unlock runs cleanly; other_mon was never written.
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        let calls = h.ddc.calls();
        assert!(
            calls
                .iter()
                .all(|c| !c.resource_id.eq_ignore_ascii_case(other_mon))
        );

        h.logger.flush();
        let log_contents =
            std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log");
        assert!(log_contents.contains(r#""event":"ddc_off_attempt""#));
        assert!(log_contents.contains(r#""event":"ddc_off_outcome""#));
        assert!(log_contents.contains(r#""event":"recovery_device_missing""#));
        assert!(log_contents.contains(r#""event":"ddc_restore_skipped""#));
        assert!(log_contents.contains(r#""reason":"missing_after_retries""#));
        assert!(log_contents.contains(r#""event":"recovery_device_found""#));
        assert!(log_contents.contains(r#""event":"ddc_restore_retry_on_display_change""#));
        assert!(log_contents.contains(r#""observation":"active_path""#));
        assert!(log_contents.contains(r#""event":"ddc_restore_outcome""#));
    }

    #[test]
    fn restore_retry_exhaustion_retains_record_and_logs_skip() {
        let h = make_harness(
            "retry_exhaustion",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);
        h.pool.set_instance_settings(
            MON_B,
            MonitorInstanceSettings {
                opted_in: false,
                wake_at_lock_screen: true,
            },
        );
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries().len(), 1);

        // 1. Disappear completely -> 3 restore tries all miss -> record preserved, skip logged.
        h.discovery.set_snapshot(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B)],
            ambiguous: Vec::new(),
        });
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries().len(), 1);
        assert_eq!(h.journal.entries()[0].operation, Operation::Off);

        // 2. Reappear without an active path, then SetVCPFeature fails 3 times -> retains missing evidence
        //    and persists Failed with error code 31 logged on each attempt.
        h.discovery.set_snapshot(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY3", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
            ],
            ambiguous: Vec::new(),
        });
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                write_error: Some(DdcError::ApiError {
                    op: "SetVCPFeature",
                    code: 31,
                }),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.on_display_change(Some(false), DisplayState::On);
        h.pool.wait_idle_for_test();

        let entries = h.journal.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].phase, EntryPhase::Failed);
        assert!(entries[0].missing_since_utc.is_some());
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));

        h.logger.flush();
        let log_contents =
            std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log");
        assert!(log_contents.contains(r#""reason":"missing_after_retries""#));
        assert!(log_contents.contains(r#""event":"ddc_restore_failed""#));
        assert!(log_contents.contains(r#""error_code":31"#));
    }

    #[test]
    fn multi_record_same_monitor_restore_resolves_all_lineages() {
        let h = make_harness(
            "multi_lineage_restore",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        let entry_a = JournalEntry {
            record_id: "rec-lineage-a".to_string(),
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
        };
        let entry_b = JournalEntry {
            record_id: "rec-lineage-b".to_string(),
            generation: 4,
            phase: EntryPhase::Failed,
            confidence: Confidence::Uncertain,
            ..entry_a.clone()
        };
        h.journal
            .persist_intent(entry_a, &h.logger)
            .expect("seed entry_a");
        h.journal
            .persist_intent(entry_b, &h.logger)
            .expect("seed entry_b");
        assert_eq!(h.journal.entries().len(), 2);

        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn on_display_change_reconciles_missing_startup_record_alongside_pending_restore() {
        let h = make_harness(
            "display_change_missing_startup",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);

        // MON_A has an active pending On intent (e.g., missed earlier restore while unplugged).
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();
        h.discovery.set_snapshot(DiscoverySnapshot::default());
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                missing: true,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        // MON_B is seeded as a missing startup record (latest_intent == None for MON_B).
        let mon_b_startup = JournalEntry {
            record_id: "rec-startup-b".to_string(),
            resource_id: MON_B.to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: Some(4),
            phase: EntryPhase::Applied,
            confidence: Confidence::Presumed,
            generation: 1,
            updated_at_utc: "2024-02-29T12:00:00.000Z".to_string(),
            missing_since_utc: Some("2024-02-29T12:01:00.000Z".to_string()),
            unseen_startups: 1,
            connection: None,
        };
        h.journal
            .persist_intent(mon_b_startup, &h.logger)
            .expect("seed MON_B");

        // Both MON_A and MON_B reappear on WM_DISPLAYCHANGE while unlocked and DisplayState::On.
        h.discovery.set_snapshot(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
            ],
            ambiguous: Vec::new(),
        });
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                missing: false,
                ..FakeMonitorBehavior::default()
            },
        );
        h.ddc.set_monitor(
            MON_B,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                missing: false,
                ..FakeMonitorBehavior::default()
            },
        );

        h.pool.on_display_change(Some(false), DisplayState::On);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn issue17_recognized_aus2700_without_config_never_writes_off() {
        let h = make_harness(
            "issue17_default_optout",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        assert!(!h.pool.has_managed_monitor_to_turn_off());

        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.pool.wait_idle_for_test();

        assert!(h.ddc.calls().is_empty());
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn issue17_explicit_per_instance_opt_in_only_turns_off_that_instance() {
        let h = make_harness(
            "issue17_single_optin",
            &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
            QUIRKS_TABLE,
        );
        // Only MON_A is opted in; MON_B is left unconfigured (opted_in: false).
        opt_in(&h.pool, MON_A);
        assert!(h.pool.has_managed_monitor_to_turn_off());

        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));
        assert!(
            h.ddc
                .calls()
                .iter()
                .all(|c| !c.resource_id.eq_ignore_ascii_case(MON_B))
        );
        assert_eq!(h.journal.entries().len(), 1);
        assert!(
            h.journal.entries()[0]
                .resource_id
                .eq_ignore_ascii_case(MON_A)
        );
    }

    #[test]
    fn issue17_opt_out_and_restart_retains_recovery_only_while_locked_and_restores_on_unlock() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-issue17_optout_restart-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let jdir = PathBuf::from("journal");

        // Run 1: MON_A is opted in and turned off.
        {
            let lease1 = gate.try_acquire().expect("acquire gate 1");
            let journal1 = Arc::new(JournalWriter::open(
                lease1,
                jdir.clone(),
                Some(1),
                fs.clone(),
                clock.clone(),
                &logger,
            ));
            let pool1 = MonitorWorkerPool::with_options(
                auth_console(1),
                journal1.clone(),
                ddc.clone(),
                discovery.clone(),
                clock.clone(),
                logger.clone(),
                DEFAULT_MAX_CONCURRENT_DDC,
                QUIRKS_TABLE,
                0,
            );
            let _ = pool1.refresh_discovery_only();
            opt_in(&pool1, MON_A);
            pool1.request_off_managed(OffTrigger::DisplayOff);
            pool1.wait_idle_for_test();
            assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(5));
            assert_eq!(journal1.entries().len(), 1);
        }

        // Run 2 (after --opt-out): MON_A is NOT opted in, and startup occurs while locked/displays off.
        {
            let lease2 = gate.try_acquire().expect("acquire gate 2");
            let journal2 = Arc::new(JournalWriter::open(
                lease2,
                jdir,
                Some(1),
                fs,
                clock.clone(),
                &logger,
            ));
            let pool2 = MonitorWorkerPool::with_options(
                auth_console(1),
                journal2.clone(),
                ddc.clone(),
                discovery,
                clock,
                logger.clone(),
                DEFAULT_MAX_CONCURRENT_DDC,
                QUIRKS_TABLE,
                0,
            );
            pool2.set_instance_settings(
                MON_A,
                MonitorInstanceSettings {
                    opted_in: false,
                    wake_at_lock_screen: true,
                },
            );

            // While locked + displays off, owned Off record is retained as recovery_only (no wake).
            let writes_before = ddc.write_count();
            pool2.refresh_discovery_and_reconcile(Some(true), Some(DisplayState::Off), true, None);
            assert_eq!(ddc.write_count(), writes_before);
            assert_eq!(journal2.entries().len(), 1);
            assert_eq!(journal2.entries()[0].phase, EntryPhase::RecoveryOnly);

            // On unlock + authorized local console, recovery_only record is automatically restored.
            pool2.refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
            pool2.wait_idle_for_test();
            assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(1));
            assert!(journal2.entries().is_empty());
        }

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn issue17_unknown_edid_model_remains_untouched_even_when_opted_in() {
        let unknown_mon =
            r"\\?\DISPLAY#OTH2768#5&00000001&0&UID0009#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let h = make_harness(
            "issue17_unknown_model",
            &[(r"\\.\DISPLAY1", unknown_mon)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, unknown_mon);
        assert!(!h.pool.has_managed_monitor_to_turn_off());

        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        assert!(h.ddc.calls().is_empty());
        assert_eq!(h.ddc.current_vcp_0xd6(unknown_mon), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn issue36_loser_failing_gate_performs_zero_mutations_across_reconcile_yield_quit() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-issue36_loser_valid-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let jdir = PathBuf::from("journal");

        // Preexisting valid journal from session 1 and dead session 99.
        let valid_doc =
            crate::journal::codec::serialize_journal(&crate::journal::model::JournalFile {
                schema_version: 1,
                entries: vec![JournalEntry {
                    record_id: "rec-existing".to_string(),
                    resource_id: MON_A.to_string(),
                    kind: MutationKind::MonitorDdcPower,
                    policy_layer: PolicyLayer::TierPolicy,
                    operation: Operation::Off,
                    command_sent: 5,
                    value_before: Some(1),
                    observed_state: Some(4),
                    phase: EntryPhase::Applied,
                    confidence: Confidence::Presumed,
                    generation: 1,
                    updated_at_utc: "2024-02-29T12:00:00.000Z".to_string(),
                    missing_since_utc: None,
                    unseen_startups: 0,
                    connection: None,
                }],
            });
        fs.seed_file(&jdir.join("session-1.json"), &valid_doc);
        fs.seed_file(&jdir.join("session-99.json"), &valid_doc);

        // Winner holds the gate; loser fails gate acquisition and opens unavailable writer.
        let _winner_lease = gate.try_acquire().expect("winner holds gate");
        assert_eq!(
            gate.try_acquire().err(),
            Some(crate::gate::GateError::AlreadyHeld)
        );

        let loser_journal = Arc::new(JournalWriter::open_unavailable(
            Some(2),
            fs.clone(),
            clock.clone(),
        ));
        let loser_pool = MonitorWorkerPool::with_options(
            auth_console(2),
            loser_journal,
            ddc.clone(),
            discovery,
            clock,
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );
        opt_in(&loser_pool, MON_A);

        let live: HashSet<u32> = [2].into_iter().collect();
        loser_pool.refresh_discovery_and_reconcile(
            Some(false),
            Some(DisplayState::On),
            true,
            Some(&live),
        );
        loser_pool.on_display_change(Some(false), DisplayState::On);
        loser_pool.request_off_managed(OffTrigger::DisplayOff);
        loser_pool.request_restore_owned(false);
        loser_pool.yield_ownership_all(YieldCause::OtherSessionActive);
        loser_pool.yield_ownership_resource(MON_A, YieldCause::ExternalOwner, false);
        loser_pool.quit_restore();
        loser_pool.wait_idle_for_test();

        assert!(fs.ops().is_empty());
        assert!(ddc.calls().is_empty());
        assert_eq!(
            fs.read_raw(&jdir.join("session-1.json")).as_deref(),
            Some(valid_doc.as_str())
        );
        assert_eq!(
            fs.read_raw(&jdir.join("session-99.json")).as_deref(),
            Some(valid_doc.as_str())
        );

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn issue36_loser_failing_gate_leaves_corrupt_journal_and_tmp_untouched() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-issue36_loser_corrupt-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let ddc = Arc::new(FakeDdcBackend::new());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let jdir = PathBuf::from("journal");

        fs.seed_file(&jdir.join("session-2.json"), "{corrupt_json");
        fs.seed_file(&jdir.join("session-2.json.tmp"), "partial_tmp");
        fs.seed_file(&jdir.join("session-9.json"), "{corrupt_dead");
        fs.seed_file(&jdir.join("session-9.json.tmp"), "dead_tmp");

        let _winner_lease = gate.try_acquire().expect("winner holds gate");
        assert_eq!(
            gate.try_acquire().err(),
            Some(crate::gate::GateError::AlreadyHeld)
        );

        let loser_journal = Arc::new(JournalWriter::open_unavailable(
            Some(2),
            fs.clone(),
            clock.clone(),
        ));
        let loser_pool = MonitorWorkerPool::with_options(
            auth_console(2),
            loser_journal,
            ddc.clone(),
            discovery,
            clock,
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );

        let live: HashSet<u32> = [2].into_iter().collect();
        loser_pool.refresh_discovery_and_reconcile(
            Some(false),
            Some(DisplayState::On),
            true,
            Some(&live),
        );
        loser_pool.quit_restore();

        assert!(fs.ops().is_empty());
        assert!(ddc.calls().is_empty());
        assert_eq!(fs.all_paths().len(), 4);
        assert_eq!(
            fs.read_raw(&jdir.join("session-2.json")).as_deref(),
            Some("{corrupt_json")
        );
        assert_eq!(
            fs.read_raw(&jdir.join("session-2.json.tmp")).as_deref(),
            Some("partial_tmp")
        );

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn idle_wait_returns_only_after_workers_release_the_pool_and_its_gate_lease() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-worker-exit-release-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));

        // Repeat so a worker that signals completion before dropping its pool reference would
        // be caught with high probability.
        for round in 0..30_u64 {
            let lease = gate
                .try_acquire()
                .expect("gate free at the start of each round");
            let journal = Arc::new(JournalWriter::open(
                lease,
                PathBuf::from(format!("journal-{round}")),
                Some(1),
                fs.clone(),
                clock.clone(),
                &logger,
            ));
            let pool = MonitorWorkerPool::with_options(
                auth_console(1),
                journal,
                ddc.clone(),
                discovery.clone(),
                clock.clone(),
                logger.clone(),
                DEFAULT_MAX_CONCURRENT_DDC,
                QUIRKS_TABLE,
                0,
            );
            let _ = pool.refresh_discovery_only();
            opt_in(&pool, MON_A);
            pool.request_off_managed(OffTrigger::DisplayOff);
            pool.wait_idle_for_test();
            assert_eq!(
                Arc::strong_count(&pool.shared),
                1,
                "round {round}: a finished worker still holds the pool"
            );
            drop(pool);
            assert!(
                !gate.is_held(),
                "round {round}: dropping an idle pool must release the gate lease"
            );
        }
    }

    #[test]
    fn issue36_same_account_session_handoff_migrates_dead_session_after_gate_release() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-issue36_handoff-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let jdir = PathBuf::from("journal");

        // Session 1 acquires gate, turns MON_A off, then exits/drops writer+lease with entry intact.
        {
            let lease1 = gate.try_acquire().expect("session 1 acquires gate");
            let journal1 = Arc::new(JournalWriter::open(
                lease1,
                jdir.clone(),
                Some(1),
                fs.clone(),
                clock.clone(),
                &logger,
            ));
            let pool1 = MonitorWorkerPool::with_options(
                auth_console(1),
                journal1.clone(),
                ddc.clone(),
                discovery.clone(),
                clock.clone(),
                logger.clone(),
                DEFAULT_MAX_CONCURRENT_DDC,
                QUIRKS_TABLE,
                0,
            );
            let _ = pool1.refresh_discovery_only();
            opt_in(&pool1, MON_A);
            pool1.request_off_managed(OffTrigger::DisplayOff);
            pool1.wait_idle_for_test();
            assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(5));
            assert!(fs.read_raw(&jdir.join("session-1.json")).is_some());
        }
        assert!(!gate.is_held());

        // Session 2 acquires gate, opens new JournalWriter, and migrates dead session 1 cleanly.
        let lease2 = gate.try_acquire().expect("session 2 acquires gate");
        let journal2 = Arc::new(JournalWriter::open(
            lease2,
            jdir.clone(),
            Some(2),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let pool2 = MonitorWorkerPool::with_options(
            auth_console(2),
            journal2.clone(),
            ddc.clone(),
            discovery,
            clock,
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );
        let live: HashSet<u32> = [2].into_iter().collect();
        pool2.refresh_discovery_and_reconcile(
            Some(false),
            Some(DisplayState::On),
            true,
            Some(&live),
        );
        pool2.wait_idle_for_test();

        assert!(fs.read_raw(&jdir.join("session-1.json")).is_none());
        assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(journal2.entries().is_empty());

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    struct BlockingJournalFs {
        inner: FakeJournalFs,
        stall_writes: std::sync::atomic::AtomicBool,
        entered: Mutex<bool>,
        cv: Condvar,
        released: std::sync::atomic::AtomicBool,
    }

    impl BlockingJournalFs {
        fn new() -> Self {
            Self {
                inner: FakeJournalFs::new(),
                stall_writes: std::sync::atomic::AtomicBool::new(false),
                entered: Mutex::new(false),
                cv: Condvar::new(),
                released: std::sync::atomic::AtomicBool::new(false),
            }
        }

        fn arm_stall(&self) {
            self.stall_writes.store(true, Ordering::SeqCst);
        }

        fn wait_entered(&self) {
            let mut g = self.entered.lock().unwrap_or_else(|p| p.into_inner());
            while !*g {
                g = self.cv.wait(g).unwrap_or_else(|p| p.into_inner());
            }
        }

        fn release_all(&self) {
            self.released.store(true, Ordering::SeqCst);
            self.stall_writes.store(false, Ordering::SeqCst);
            self.cv.notify_all();
        }
    }

    impl crate::journal::store::JournalFs for BlockingJournalFs {
        fn ensure_dir(&self, dir: &std::path::Path) -> std::io::Result<()> {
            self.inner.ensure_dir(dir)
        }

        fn read_to_string(&self, path: &std::path::Path) -> std::io::Result<Option<String>> {
            self.inner.read_to_string(path)
        }

        fn list_session_files(
            &self,
            dir: &std::path::Path,
        ) -> std::io::Result<Vec<crate::journal::store::SessionFileEntry>> {
            self.inner.list_session_files(dir)
        }

        fn write_atomic_replace(
            &self,
            target: &std::path::Path,
            tmp: &std::path::Path,
            contents: &[u8],
        ) -> std::io::Result<()> {
            if self.stall_writes.load(Ordering::SeqCst) {
                let mut g = self.entered.lock().unwrap_or_else(|p| p.into_inner());
                *g = true;
                self.cv.notify_all();
                while !self.released.load(Ordering::SeqCst) {
                    g = self.cv.wait(g).unwrap_or_else(|p| p.into_inner());
                }
            }
            self.inner.write_atomic_replace(target, tmp, contents)
        }

        fn quarantine_file(
            &self,
            src: &std::path::Path,
            dst: &std::path::Path,
        ) -> std::io::Result<()> {
            self.inner.quarantine_file(src, dst)
        }

        fn remove_file_if_exists(&self, path: &std::path::Path) -> std::io::Result<()> {
            self.inner.remove_file_if_exists(path)
        }
    }

    #[test]
    fn issue36_shutdown_bounded_with_stalled_journal_returns_promptly_and_keeps_record() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-issue36_stalled_journal-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(BlockingJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire gate");
        let jdir = PathBuf::from("journal");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));

        let pool = MonitorWorkerPool::with_options(
            auth_console(1),
            journal.clone(),
            ddc,
            discovery,
            clock,
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );
        let _ = pool.refresh_discovery_only();
        opt_in(&pool, MON_A);
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 1);

        // Stall io_lock inside a background journal write so restore's persist_intents blocks.
        fs.arm_stall();
        let bg_journal = Arc::clone(&journal);
        let bg_logger = Arc::clone(&logger);
        let bg_entry = JournalEntry {
            record_id: "rec-unrelated-bg".to_string(),
            resource_id: MON_B.to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: None,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: 1,
            updated_at_utc: "2024-02-29T12:34:56.789Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        };
        let bg_handle = std::thread::spawn(move || {
            let _ = bg_journal.persist_intent(bg_entry, &bg_logger);
        });
        fs.wait_entered();

        let t0 = Instant::now();
        pool.shutdown_restore_bounded(150);
        let elapsed = t0.elapsed();
        assert!(elapsed < Duration::from_millis(750), "elapsed: {elapsed:?}");

        // Unresolved Off record for MON_A survived intact on disk.
        let on_disk = fs
            .inner
            .read_raw(&jdir.join("session-1.json"))
            .expect("on disk");
        let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
        assert!(
            parsed
                .entries
                .iter()
                .any(|e| e.resource_id.eq_ignore_ascii_case(MON_A))
        );

        fs.release_all();
        bg_handle.join().expect("join bg writer");
        pool.wait_idle_for_test();
        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn issue36_shutdown_bounded_with_blocked_ddc_and_exhausted_semaphore_spawns_no_duplicate_workers()
     {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-issue36_exhausted_sem-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire gate");
        let jdir = PathBuf::from("journal");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
            ],
            ambiguous: Vec::new(),
        }));

        // Concurrency limit = 1 so blocking MON_A exhausts the global DDC semaphore.
        let pool = MonitorWorkerPool::with_options(
            auth_console(1),
            journal.clone(),
            ddc.clone(),
            discovery,
            clock,
            logger.clone(),
            1,
            QUIRKS_TABLE,
            0,
        );
        let _ = pool.refresh_discovery_only();
        pool.set_instance_settings(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        pool.set_instance_settings(
            MON_B,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: false,
            },
        );
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 2);

        // Hold the sole semaphore permit inside MON_A's restore worker; MON_B remains idle.
        ddc.block_writes_for(MON_A);
        pool.request_restore_owned(true);
        ddc.wait_until_write_entered(MON_A);
        assert!(pool.is_worker_running(MON_A));
        assert!(!pool.is_worker_running(MON_B));

        let t0 = Instant::now();
        pool.shutdown_restore_bounded(150);
        let elapsed = t0.elapsed();
        assert!(elapsed < Duration::from_millis(750), "elapsed: {elapsed:?}");

        assert_eq!(ddc.max_concurrent_observed(), 1);
        let on_disk = fs.read_raw(&jdir.join("session-1.json")).expect("on disk");
        let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
        assert_eq!(parsed.entries.len(), 2);

        ddc.release_writes_for(MON_A);
        pool.wait_idle_for_test();
        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn issue36_shutdown_bounded_does_not_deadlock_when_logger_or_state_lock_is_contended() {
        use std::sync::Barrier;

        // 1. Contended logger lock: shutdown uses try_info / try_warn and returns immediately.
        let h1 = make_harness(
            "issue36_contended_log",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        opt_in(&h1.pool, MON_A);
        h1.pool.request_off_managed(OffTrigger::DisplayOff);
        h1.pool.wait_idle_for_test();
        h1.pool.set_display_yield(true);

        {
            let _held_log = h1.logger.lock_for_test();
            let t0 = Instant::now();
            h1.pool.shutdown_restore_bounded(150);
            assert!(t0.elapsed() < Duration::from_millis(300));
        }

        // 2. Held pool state lock: lock_state_until bounds wait by budget_ms without deadlocking.
        let h2 = Arc::new(make_harness(
            "issue36_contended_state",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        ));
        let entered = Arc::new(Barrier::new(2));
        let h2_bg = Arc::clone(&h2);
        let entered_bg = Arc::clone(&entered);
        let holder = std::thread::spawn(move || {
            let _guard = h2_bg
                .pool
                .shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            entered_bg.wait();
            std::thread::sleep(Duration::from_millis(250));
        });

        entered.wait();
        let t0 = Instant::now();
        h2.pool.shutdown_restore_bounded(150);
        let elapsed = t0.elapsed();
        assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");
        holder.join().expect("join state holder");
    }

    #[test]
    fn pr92_inflight_off_completing_inside_shutdown_budget_chains_authorized_restore() {
        let h = make_harness(
            "pr92_late_off_inside",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);

        h.ddc.block_writes_for(MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.ddc.wait_until_write_entered(MON_A);
        assert!(h.pool.is_worker_running(MON_A));

        let ddc_bg = Arc::clone(&h.ddc);
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            ddc_bg.release_writes_for(MON_A);
        });

        let t0 = Instant::now();
        h.pool.shutdown_restore_bounded(1_500);
        let elapsed = t0.elapsed();
        releaser.join().expect("join releaser");

        assert!(
            elapsed < Duration::from_millis(1_000),
            "elapsed: {elapsed:?}"
        );
        // Single serialized worker executed Off (5) then chained Restore (1) with no duplicate worker.
        assert_eq!(h.ddc.max_concurrent_observed(), 1);
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
        let sets: Vec<Option<u32>> = h
            .ddc
            .calls()
            .into_iter()
            .filter(|c| c.kind == "set")
            .map(|c| c.value)
            .collect();
        assert_eq!(sets, vec![Some(5), Some(1)]);
    }

    #[test]
    fn pr92_inflight_off_completing_outside_shutdown_budget_skips_post_deadline_restore() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-pr92_late_off_outside-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire gate");
        let jdir = PathBuf::from("journal");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        }));
        let pool = MonitorWorkerPool::with_options(
            auth_console(1),
            journal.clone(),
            ddc.clone(),
            discovery,
            clock.clone(),
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );
        let _ = pool.refresh_discovery_only();
        opt_in(&pool, MON_A);

        ddc.block_writes_for(MON_A);
        pool.request_off_managed(OffTrigger::DisplayOff);
        ddc.wait_until_write_entered(MON_A);

        let t0 = Instant::now();
        pool.shutdown_restore_bounded(100);
        let elapsed = t0.elapsed();
        assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");

        // Advance clock past the 100 ms shutdown deadline before releasing the blocked Off call.
        clock.advance_ms(150);
        ddc.release_writes_for(MON_A);
        pool.wait_idle_for_test();

        // Only the already-in-flight Off (5) ran; zero post-deadline SetVCPFeature restore calls.
        let sets: Vec<Option<u32>> = ddc
            .calls()
            .into_iter()
            .filter(|c| c.kind == "set")
            .map(|c| c.value)
            .collect();
        assert_eq!(sets, vec![Some(5)]);
        assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(5));

        let on_disk = fs.read_raw(&jdir.join("session-1.json")).expect("on disk");
        let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].operation, Operation::Off);

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn pr92_worker_stalled_in_persist_intent_for_off_returns_bounded_without_duplicate_worker() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-pr92_stalled_off_intent-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(BlockingJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire gate");
        let jdir = PathBuf::from("journal");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
            ],
            ambiguous: Vec::new(),
        }));
        let pool = MonitorWorkerPool::with_options(
            auth_console(1),
            journal.clone(),
            ddc.clone(),
            discovery,
            clock.clone(),
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );
        let _ = pool.refresh_discovery_only();

        // Seed MON_B as already owned-off, then start Off on MON_A whose persist_intent stalls.
        opt_in(&pool, MON_B);
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 1);
        let writes_after_mon_b = ddc.write_count();

        opt_in(&pool, MON_A);
        fs.arm_stall();
        pool.request_off_managed(OffTrigger::DisplayOff);
        fs.wait_entered();
        assert!(pool.is_worker_running(MON_A));

        let t0 = Instant::now();
        pool.shutdown_restore_bounded(100);
        let elapsed = t0.elapsed();
        assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");
        // Only MON_A (still stalled in Off persist_intent) + MON_B (blocked on io_lock for Restore)
        // — zero duplicate worker spawned for MON_A.
        assert_eq!(pool.shared.active_workers.load(Ordering::SeqCst), 2);

        // MON_B's durable record survived intact on disk while stalled.
        let on_disk = fs
            .inner
            .read_raw(&jdir.join("session-1.json"))
            .expect("on disk");
        let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
        assert!(
            parsed
                .entries
                .iter()
                .any(|e| e.resource_id.eq_ignore_ascii_case(MON_B))
        );

        // Advance clock past budget, release journal stall, and confirm MON_A never touched hardware.
        clock.advance_ms(200);
        fs.release_all();
        pool.wait_idle_for_test();
        assert_eq!(ddc.write_count(), writes_after_mon_b);

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn pr92_quit_restore_with_budget_when_io_lock_stalled_returns_promptly_and_preserves_journal() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-workers-test-pr92_quit_stalled-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
        let fs = Arc::new(BlockingJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire gate");
        let jdir = PathBuf::from("journal");
        let journal = Arc::new(JournalWriter::open(
            lease,
            jdir.clone(),
            Some(1),
            fs.clone(),
            clock.clone(),
            &logger,
        ));
        let ddc = Arc::new(FakeDdcBackend::new());
        ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
        ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
        let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![
                FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
                FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
            ],
            ambiguous: Vec::new(),
        }));
        let pool = MonitorWorkerPool::with_options(
            auth_console(1),
            journal.clone(),
            ddc,
            discovery,
            clock,
            logger.clone(),
            DEFAULT_MAX_CONCURRENT_DDC,
            QUIRKS_TABLE,
            0,
        );
        let _ = pool.refresh_discovery_only();
        opt_in(&pool, MON_A);
        pool.request_off_managed(OffTrigger::DisplayOff);
        pool.wait_idle_for_test();
        assert_eq!(journal.entries().len(), 1);

        // Hold io_lock inside a stalled worker persisting Off intent for MON_B.
        opt_in(&pool, MON_B);
        fs.arm_stall();
        pool.request_off_managed(OffTrigger::DisplayOff);
        fs.wait_entered();

        let t0 = Instant::now();
        pool.quit_restore_with_budget(100);
        let elapsed = t0.elapsed();
        assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");

        // Skipped close_clean; session-1.json is preserved on disk.
        let on_disk = fs
            .inner
            .read_raw(&jdir.join("session-1.json"))
            .expect("journal preserved");
        assert!(
            crate::journal::codec::parse_journal(&on_disk)
                .expect("valid json")
                .entries
                .iter()
                .any(|e| e.resource_id.eq_ignore_ascii_case(MON_A))
        );

        fs.release_all();
        pool.wait_idle_for_test();
        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn pr92_wait_all_workers_until_ignores_held_state_and_shutdown_does_zero_blocking_logger_io() {
        // 1. Permanently held state mutex during wait_all_workers_until: returns right at deadline.
        let h = make_harness(
            "pr92_wait_state_held",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);
        h.ddc.block_writes_for(MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.ddc.wait_until_write_entered(MON_A);

        {
            let _held_state = h
                .pool
                .shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let t0 = Instant::now();
            let quiesced = h
                .pool
                .wait_all_workers_until(Instant::now() + Duration::from_millis(80));
            let elapsed = t0.elapsed();
            assert!(!quiesced);
            assert!(
                elapsed >= Duration::from_millis(60) && elapsed < Duration::from_millis(400),
                "elapsed: {elapsed:?}"
            );
        }

        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();

        // 2. Contended logger lock during shutdown_restore_bounded performs zero blocking I/O and
        //    zero logger calls (zero contended drops).
        let h2 = make_harness(
            "pr92_zero_log_io",
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        opt_in(&h2.pool, MON_A);
        h2.pool.request_off_managed(OffTrigger::DisplayOff);
        h2.pool.wait_idle_for_test();
        h2.pool.set_display_yield(true);

        {
            let _held_log = h2.logger.lock_for_test();
            let t0 = Instant::now();
            h2.pool.shutdown_restore_bounded(150);
            assert!(t0.elapsed() < Duration::from_millis(100));
        }
        assert_eq!(h2.logger.dropped_lines(), 0);
    }
}
