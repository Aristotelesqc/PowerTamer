//! Per-monitor serial workers, bounded global DDC concurrency, and write-ahead transactions.

use crate::clock::Clock;
use crate::events::DisplayState;
use crate::gate::GateLease;
use crate::journal::model::{
    Confidence, EntryPhase, JournalEntry, MutationKind, Operation, PolicyLayer, resource_hash,
};
use crate::journal::reconcile::{
    ReconcileAction, ReconcileContext, log_recovery_device_missing, migrate_inactive_sessions,
    plan_reconciliation_action,
};
use crate::journal::store::JournalWriter;
use crate::log::{FieldValue, Logger};
use crate::monitors::ddc::{DdcBackend, DdcError};
use crate::monitors::discovery::MonitorDiscovery;
use crate::monitors::identity::{DiscoverySnapshot, MonitorPresence};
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
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Maximum concurrent in-flight DDC/CI calls across all monitors (shared I2C/DDC buses).
pub const DEFAULT_MAX_CONCURRENT_DDC: usize = 2;

/// Normal bounded retry count for runtime DDC/CI writes.
pub const NORMAL_DDC_MAX_ATTEMPTS: u32 = 3;

/// Retry backoff between normal runtime DDC/CI attempts.
pub const NORMAL_DDC_RETRY_BACKOFF_MS: u64 = 500;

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
    Restore,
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
}

struct PoolState {
    gate_lease: Option<Box<dyn GateLease>>,
    auth: SessionAuth,
    control_mode: ControlMode,
    display_yielded: bool,
    shutting_down: bool,
    instance_settings: HashMap<String, MonitorInstanceSettings>,
    latest_snapshot: DiscoverySnapshot,
    slots: HashMap<String, MonitorSlot>,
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
    state: Mutex<PoolState>,
    completion_cv: Condvar,
}

/// Coordinates serial per-monitor DDC workers, global concurrency, yields, and reconciliation.
pub struct MonitorWorkerPool {
    shared: Arc<PoolShared>,
}

impl MonitorWorkerPool {
    /// Creates a new worker pool holding an acquired per-user [`GateLease`].
    #[cfg(any(windows, test))]
    pub fn new(
        gate_lease: Option<Box<dyn GateLease>>,
        auth: SessionAuth,
        journal: Arc<JournalWriter>,
        ddc: Arc<dyn DdcBackend>,
        discovery: Arc<dyn MonitorDiscovery>,
        clock: Arc<dyn Clock>,
        logger: Arc<Logger>,
    ) -> Self {
        Self::with_options(
            gate_lease,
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
        gate_lease: Option<Box<dyn GateLease>>,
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
                state: Mutex::new(PoolState {
                    gate_lease,
                    auth,
                    control_mode: ControlMode::Active,
                    display_yielded: false,
                    shutting_down: false,
                    instance_settings: HashMap::new(),
                    latest_snapshot: DiscoverySnapshot::default(),
                    slots: HashMap::new(),
                }),
                completion_cv: Condvar::new(),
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

    /// Updates per-instance settings for `resource_id` (keyed independently of model ID).
    #[allow(dead_code)]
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
        let lost_console = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            state.auth = auth;
            !auth.holds_physical_console()
        };
        if lost_console {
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
        display_state: DisplayState,
        is_startup: bool,
        live_sessions: Option<&HashSet<u32>>,
    ) {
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

        let (auth, gate_held, control_mode, display_yielded, instance_settings) = {
            let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            (
                state.auth,
                state.gate_lease.is_some(),
                state.control_mode,
                state.display_yielded,
                state.instance_settings.clone(),
            )
        };

        let mut to_restore: Vec<String> = Vec::new();
        let now_utc = self.shared.clock.now_utc_rfc3339();

        for entry in entries {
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
                    let _ = self.shared.journal.mutate_batch(
                        |list| {
                            if let Some(target) =
                                list.iter_mut().find(|e| e.record_id == entry.record_id)
                            {
                                target.phase = EntryPhase::Relinquished;
                                target.generation = target.generation.saturating_add(1);
                                target.updated_at_utc = now_utc.clone();
                                let mut s =
                                    self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
                                s.slots
                                    .entry(Self::key(&entry.resource_id))
                                    .or_default()
                                    .relinquished = true;
                                return true;
                            }
                            false
                        },
                        &self.shared.logger,
                    );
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
                    to_restore.push(entry.resource_id);
                }
            }
        }

        if gate_held && !self.shared.journal.is_degraded() && !display_yielded {
            for resource_id in to_restore {
                self.enqueue_restore(&resource_id, NORMAL_DDC_MAX_ATTEMPTS, None);
            }
        }
    }

    /// Requests protective Off on all managed, opted-in, unambiguous monitors.
    pub fn request_off_managed(&self, trigger: OffTrigger) {
        let targets: Vec<(String, MonitorQuirk)> = {
            let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.gate_lease.is_none()
                || self.shared.journal.is_degraded()
                || !state.auth.holds_physical_console()
                || state.display_yielded
                || state.shutting_down
                || state.control_mode != ControlMode::Active
            {
                return;
            }

            state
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
                .collect()
        };

        let existing = self.shared.journal.entries();
        for (resource_id, quirk) in targets {
            // Skip if an active owned-off or relinquished/degraded slot already exists.
            let already_owned = existing.iter().any(|e| {
                e.resource_id.eq_ignore_ascii_case(&resource_id) && e.phase.is_active_owned()
            });
            if already_owned {
                continue;
            }
            self.enqueue_off(&resource_id, trigger, quirk);
        }
    }

    /// Requests restoration (`0xD6 = 1`) for all monitors with an authorizing journal record.
    ///
    /// When `at_lock_screen` is `true`, monitors with `wake_at_lock_screen == false` are skipped
    /// until unlock.
    pub fn request_restore_owned(&self, at_lock_screen: bool) {
        let entries = self.shared.journal.entries();
        if entries.is_empty() {
            return;
        }

        let mut seen = HashSet::new();
        for entry in entries {
            if !entry.phase.authorizes_automatic_restore() {
                continue;
            }
            let key = Self::key(&entry.resource_id);
            if !seen.insert(key.clone()) {
                continue;
            }

            let allow = {
                let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
                let settings =
                    Self::instance_settings_from_map(&state.instance_settings, &entry.resource_id);
                let slot_relinquished = state.slots.get(&key).is_some_and(|s| s.relinquished);
                let shared_ok = can_authorize_shared(
                    &state.auth,
                    state.gate_lease.is_some(),
                    !self.shared.journal.is_degraded(),
                    state.display_yielded,
                    slot_relinquished,
                )
                .is_ok();
                shared_ok
                    && !state.shutting_down
                    && (!at_lock_screen || settings.wake_at_lock_screen)
            };

            if allow {
                self.enqueue_restore(&entry.resource_id, NORMAL_DDC_MAX_ATTEMPTS, None);
            }
        }
    }

    /// Bounded synchronous `WM_ENDSESSION(TRUE)` cleanup (`<= 1500 ms` total path budget).
    ///
    /// Never writes to monitors yielded to `display_yielded` (`stream_lease`) or a foreign owner
    /// (`Passive / Yielded` / `relinquished`), never depends on the Win32 message loop, and leaves
    /// unfinished recovery records durably on disk for the next startup.
    pub fn shutdown_restore_bounded(&self, budget_ms: u64) {
        let start_wall = Instant::now();
        let mono_deadline = self
            .shared
            .clock
            .now_monotonic_ms()
            .saturating_add(budget_ms);

        let targets: Vec<String> = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            state.shutting_down = true;
            // Cancel queued Off writes immediately.
            for slot in state.slots.values_mut() {
                slot.generation = slot.generation.saturating_add(1);
                slot.pending = None;
            }

            if state.gate_lease.is_none()
                || self.shared.journal.is_degraded()
                || !state.auth.holds_physical_console()
                || state.display_yielded
            {
                Vec::new()
            } else {
                let entries = self.shared.journal.entries();
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for entry in entries {
                    if !entry.phase.authorizes_automatic_restore() {
                        continue;
                    }
                    let key = Self::key(&entry.resource_id);
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    if state.slots.get(&key).is_some_and(|s| s.relinquished) {
                        continue;
                    }
                    if matches!(
                        state.latest_snapshot.find_monitor(&entry.resource_id),
                        MonitorPresence::Present(_)
                    ) {
                        out.push(entry.resource_id);
                    }
                }
                out
            }
        };

        for resource_id in targets {
            self.enqueue_restore(&resource_id, 1, Some(mono_deadline));
        }

        self.wait_all_workers_until(start_wall + Duration::from_millis(budget_ms));
    }

    /// Explicit quit (`WM_CLOSE`): restores eligible owned monitors with normal bounded retries
    /// and cleans up an empty healthy journal file.
    #[cfg(any(windows, test))]
    pub fn quit_restore(&self) {
        self.request_restore_owned(false);
        self.wait_all_workers_until(Instant::now() + Duration::from_secs(10));
        self.shared.journal.close_clean(&self.shared.logger);
    }

    fn wait_all_workers_until(&self, deadline: Instant) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            let any_running = state.slots.values().any(|s| s.worker_running);
            if !any_running {
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                let remaining = state.slots.values().filter(|s| s.worker_running).count();
                self.shared.logger.warn(
                    "shutdown_restore_budget_reached",
                    &[("pending_workers", FieldValue::U64(remaining as u64))],
                );
                break;
            }
            let (next, _) = self
                .shared
                .completion_cv
                .wait_timeout(state, deadline.saturating_duration_since(now))
                .unwrap_or_else(|p| p.into_inner());
            state = next;
        }
    }

    fn enqueue_off(&self, resource_id: &str, trigger: OffTrigger, quirk: MonitorQuirk) {
        let key = Self::key(resource_id);
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let persisted_max = self.shared.journal.max_generation_for_resource(resource_id);
        let slot = state.slots.entry(key.clone()).or_default();
        if slot.degraded || slot.relinquished {
            return;
        }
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
            slot.worker_running = true;
            if !spawn_worker(Arc::clone(&self.shared), key, resource_id.to_string()) {
                // No worker means no write: keep the intent pending and mark the slot degraded.
                slot.worker_running = false;
                slot.degraded = true;
                self.shared.completion_cv.notify_all();
            }
        }
    }

    fn enqueue_restore(&self, resource_id: &str, max_attempts: u32, deadline_ms: Option<u64>) {
        let key = Self::key(resource_id);
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let persisted_max = self.shared.journal.max_generation_for_resource(resource_id);
        let slot = state.slots.entry(key.clone()).or_default();
        if slot.degraded || slot.relinquished {
            return;
        }
        slot.generation = slot.generation.max(persisted_max).saturating_add(1);
        let generation = slot.generation;
        slot.latest_intent = Some(DesiredIntent::On);
        slot.pending = Some(WorkerCommand {
            generation,
            intent: WorkerIntent::Restore,
            max_attempts,
            deadline_ms,
        });

        if !slot.worker_running {
            slot.worker_running = true;
            if !spawn_worker(Arc::clone(&self.shared), key, resource_id.to_string()) {
                // No worker means no write: keep the intent pending and mark the slot degraded.
                slot.worker_running = false;
                slot.degraded = true;
                self.shared.completion_cv.notify_all();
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
        self.wait_all_workers_until(Instant::now() + Duration::from_secs(5));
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

/// Starts a worker thread; returns false if the OS refused the thread.
///
/// Called with the pool state locked, so a failure is reported to the caller rather than
/// handled here (re-locking would deadlock).
fn spawn_worker(shared: Arc<PoolShared>, key: String, resource_id: String) -> bool {
    std::thread::Builder::new()
        .name("powertamer-ddc".to_string())
        .spawn(move || worker_loop(&shared, &key, &resource_id))
        .is_ok()
}

fn worker_loop(shared: &PoolShared, key: &str, resource_id: &str) {
    loop {
        let next_cmd = {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(slot) = state.slots.get_mut(key) else {
                shared.completion_cv.notify_all();
                return;
            };
            let Some(cmd) = slot.pending.take() else {
                slot.worker_running = false;
                slot.in_flight = false;
                shared.completion_cv.notify_all();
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
            WorkerIntent::Restore => {
                execute_restore_command(shared, key, resource_id, &next_cmd);
            }
        }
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
    // 1. Authorization & snapshot check.
    let pre_ok = {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let settings =
            MonitorWorkerPool::instance_settings_from_map(&state.instance_settings, resource_id);
        let slot = state.slots.get(key);
        let slot_ok =
            slot.is_some_and(|s| !s.degraded && !s.relinquished && s.generation == generation);
        let shared_ok = can_authorize_shared(
            &state.auth,
            state.gate_lease.is_some(),
            !shared.journal.is_degraded(),
            state.display_yielded,
            slot.is_some_and(|s| s.relinquished),
        )
        .is_ok();
        let off_ok = can_authorize_new_off(
            settings.opted_in,
            state.control_mode,
            allows_protective_off(&quirk),
            state.shutting_down,
        )
        .is_ok();
        let present = matches!(
            state.latest_snapshot.find_monitor(resource_id),
            MonitorPresence::Present(_)
        );
        slot_ok && shared_ok && off_ok && present
    };
    if !pre_ok {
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
            let rhash = resource_hash(resource_id);
            shared.logger.info(
                "ddc_off_skipped_non_on",
                &[
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("trigger", FieldValue::Str(trigger.as_str())),
                    ("observed", FieldValue::U64(u64::from(observed))),
                ],
            );
            return;
        }
    };

    // 3. Persist durable `intent` BEFORE calling SetVCPFeature.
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
    };
    if shared
        .journal
        .persist_intent(intent_entry.clone(), &shared.logger)
        .is_err()
    {
        return;
    }

    // 4. Pre-call recheck immediately before touching hardware.
    let recheck_ok = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let settings =
            MonitorWorkerPool::instance_settings_from_map(&state.instance_settings, resource_id);
        let slot_valid = state
            .slots
            .get(key)
            .is_some_and(|s| !s.degraded && !s.relinquished && s.generation == generation);
        let auth_valid = can_authorize_shared(
            &state.auth,
            state.gate_lease.is_some(),
            !shared.journal.is_degraded(),
            state.display_yielded,
            false,
        )
        .is_ok()
            && can_authorize_new_off(
                settings.opted_in,
                state.control_mode,
                true,
                state.shutting_down,
            )
            .is_ok();
        if slot_valid && auth_valid {
            if let Some(slot) = state.slots.get_mut(key) {
                slot.in_flight = true;
            }
            true
        } else {
            false
        }
    };

    if !recheck_ok {
        // Hardware was NOT touched yet; drop the unexecuted `intent`.
        let _ = shared.journal.remove_record(&record_id, &shared.logger);
        let rhash = resource_hash(resource_id);
        shared.logger.info(
            "ddc_off_precall_aborted",
            &[("resource_hash", FieldValue::Str(&rhash))],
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
                write_err = None;
                break;
            }
            Err(err) => {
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
            let rhash = resource_hash(resource_id);
            shared.logger.warn(
                "ddc_off_failed",
                &[
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("error", FieldValue::Str(err.as_str())),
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

    if shared
        .journal
        .persist_outcome(outcome_entry, &shared.logger)
        .is_err()
    {
        mark_slot_degraded(shared, key);
        return;
    }

    // 7. Late-completion reconciliation (ADR 0005 section 5).
    reconcile_late_off_completion(shared, key, resource_id, generation);
}

fn reconcile_late_off_completion(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    completed_gen: u64,
) {
    let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    let auth_ok = state.auth.holds_physical_console()
        && state.gate_lease.is_some()
        && !shared.journal.is_degraded()
        && !state.display_yielded
        && !state.shutting_down;
    let Some(slot) = state.slots.get_mut(key) else {
        return;
    };
    if completed_gen >= slot.generation || slot.degraded || slot.relinquished {
        return;
    }
    if matches!(slot.latest_intent, Some(DesiredIntent::On)) && slot.pending.is_none() && auth_ok {
        let gen_now = slot.generation;
        slot.pending = Some(WorkerCommand {
            generation: gen_now,
            intent: WorkerIntent::Restore,
            max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
            deadline_ms: None,
        });
        let rhash = resource_hash(resource_id);
        shared.logger.info(
            "ddc_late_off_converge_on",
            &[("resource_hash", FieldValue::Str(&rhash))],
        );
    }
}

fn execute_restore_command(shared: &PoolShared, key: &str, resource_id: &str, cmd: &WorkerCommand) {
    let Some(prior_entry) = shared.journal.entries().into_iter().find(|e| {
        e.resource_id.eq_ignore_ascii_case(resource_id) && e.phase.authorizes_automatic_restore()
    }) else {
        return;
    };

    let pre_ok = {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let slot = state.slots.get(key);
        let slot_ok =
            slot.is_some_and(|s| !s.degraded && !s.relinquished && s.generation == cmd.generation);
        let shared_ok = can_authorize_shared(
            &state.auth,
            state.gate_lease.is_some(),
            !shared.journal.is_degraded(),
            state.display_yielded,
            slot.is_some_and(|s| s.relinquished),
        )
        .is_ok();
        let present = matches!(
            state.latest_snapshot.find_monitor(resource_id),
            MonitorPresence::Present(_)
        );
        let within_deadline = cmd
            .deadline_ms
            .is_none_or(|d| shared.clock.now_monotonic_ms() < d);
        slot_ok && shared_ok && present && within_deadline
    };
    if !pre_ok {
        return;
    }

    // 1. Persist `intent` preserving `record_id` and `value_before`.
    let restore_intent = JournalEntry {
        operation: Operation::Restore,
        command_sent: VCP_POWER_ON,
        phase: EntryPhase::Intent,
        confidence: Confidence::Uncertain,
        generation: cmd.generation,
        updated_at_utc: shared.clock.now_utc_rfc3339(),
        ..prior_entry.clone()
    };
    if shared
        .journal
        .persist_intent(restore_intent.clone(), &shared.logger)
        .is_err()
    {
        return;
    }

    // 2. Pre-call recheck immediately before SetVCPFeature.
    let recheck_ok = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let slot_valid = state
            .slots
            .get(key)
            .is_some_and(|s| !s.degraded && !s.relinquished && s.generation == cmd.generation);
        let auth_valid = can_authorize_shared(
            &state.auth,
            state.gate_lease.is_some(),
            !shared.journal.is_degraded(),
            state.display_yielded,
            false,
        )
        .is_ok();
        let within_deadline = cmd
            .deadline_ms
            .is_none_or(|d| shared.clock.now_monotonic_ms() < d);
        if slot_valid && auth_valid && within_deadline {
            if let Some(slot) = state.slots.get_mut(key) {
                slot.in_flight = true;
            }
            true
        } else {
            false
        }
    };

    if !recheck_ok {
        // Hardware was NOT touched yet; revert to prior evidence (or mark relinquished if YieldLoss).
        let is_yield_loss = {
            let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            matches!(
                state.slots.get(key).and_then(|s| s.latest_intent.as_ref()),
                Some(DesiredIntent::YieldLoss { .. })
            )
        };
        let mut reverted = prior_entry;
        if is_yield_loss {
            reverted.phase = EntryPhase::Relinquished;
        }
        reverted.updated_at_utc = shared.clock.now_utc_rfc3339();
        let _ = shared.journal.persist_outcome(reverted, &shared.logger);
        return;
    }

    // 3. Execute SetVCPFeature(..., 0xD6, 1) with bounded retries.
    let mut write_err: Option<DdcError> = None;
    for attempt in 1..=cmd.max_attempts.max(1) {
        if attempt > 1 {
            let still_current = {
                let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                state
                    .slots
                    .get(key)
                    .is_some_and(|s| s.generation == cmd.generation)
                    && !state.display_yielded
                    && state.auth.holds_physical_console()
                    && cmd
                        .deadline_ms
                        .is_none_or(|d| shared.clock.now_monotonic_ms() < d)
            };
            if !still_current {
                break;
            }
            shared.clock.sleep_ms(shared.retry_backoff_ms);
        }

        let Some(_permit) = shared.semaphore.acquire(&*shared.clock, cmd.deadline_ms) else {
            write_err = Some(DdcError::ApiError {
                op: "shutdown_budget",
                code: 0,
            });
            break;
        };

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

        match shared
            .ddc
            .set_vcp(resource_id, VCP_POWER_MODE, VCP_POWER_ON)
        {
            Ok(()) => {
                write_err = None;
                break;
            }
            Err(err) => {
                write_err = Some(err);
            }
        }
    }

    // Read back 0xD6 if within budget.
    let post_read = if cmd
        .deadline_ms
        .is_none_or(|d| shared.clock.now_monotonic_ms() < d)
    {
        shared
            .semaphore
            .acquire(&*shared.clock, cmd.deadline_ms)
            .and_then(|_permit| shared.ddc.get_vcp(resource_id, VCP_POWER_MODE).ok())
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

    if matches!(latest_intent, Some(DesiredIntent::YieldLoss { .. })) {
        if post_read == Some(VCP_POWER_ON) {
            let _ = shared
                .journal
                .remove_record(&restore_intent.record_id, &shared.logger);
        } else {
            let mut rel = restore_intent;
            rel.phase = EntryPhase::Relinquished;
            rel.observed_state = post_read;
            rel.generation = latest_gen;
            rel.updated_at_utc = shared.clock.now_utc_rfc3339();
            if shared.journal.persist_outcome(rel, &shared.logger).is_err() {
                mark_slot_degraded(shared, key);
            }
        }
        return;
    }

    match write_err {
        None => match verify_restore_readback(post_read) {
            VerificationOutcome::Match(_) => {
                if shared
                    .journal
                    .remove_record(&restore_intent.record_id, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
            }
            VerificationOutcome::Unavailable(_) => {
                let rhash = resource_hash(resource_id);
                shared.logger.warn(
                    "restore_applied_unverified",
                    &[
                        ("record_id", FieldValue::Str(&restore_intent.record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                    ],
                );
                let unverified = JournalEntry {
                    observed_state: post_read,
                    phase: EntryPhase::RestoreUnverified,
                    confidence: Confidence::Presumed,
                    updated_at_utc: shared.clock.now_utc_rfc3339(),
                    ..restore_intent
                };
                if shared
                    .journal
                    .persist_outcome(unverified, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
            }
            VerificationOutcome::Contradiction(obs) => {
                let rhash = resource_hash(resource_id);
                shared.logger.error(
                    "restore_contradiction",
                    &[
                        ("record_id", FieldValue::Str(&restore_intent.record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("observed", FieldValue::U64(u64::from(obs))),
                    ],
                );
                let failed = JournalEntry {
                    observed_state: Some(obs),
                    phase: EntryPhase::Failed,
                    confidence: Confidence::Uncertain,
                    updated_at_utc: shared.clock.now_utc_rfc3339(),
                    ..restore_intent
                };
                if shared
                    .journal
                    .persist_outcome(failed, &shared.logger)
                    .is_err()
                {
                    mark_slot_degraded(shared, key);
                    return;
                }
            }
        },
        Some(err) => {
            let rhash = resource_hash(resource_id);
            shared.logger.warn(
                "ddc_restore_failed",
                &[
                    ("record_id", FieldValue::Str(&restore_intent.record_id)),
                    ("resource_hash", FieldValue::Str(&rhash)),
                    ("error", FieldValue::Str(err.as_str())),
                ],
            );
            let failed = JournalEntry {
                observed_state: post_read,
                phase: EntryPhase::Failed,
                confidence: Confidence::Uncertain,
                updated_at_utc: shared.clock.now_utc_rfc3339(),
                ..restore_intent
            };
            if shared
                .journal
                .persist_outcome(failed, &shared.logger)
                .is_err()
            {
                mark_slot_degraded(shared, key);
                return;
            }
        }
    }

    // Late-completion reconciliation if Off was requested after Restore started.
    let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    let auth_ok = state.auth.holds_physical_console()
        && state.gate_lease.is_some()
        && !shared.journal.is_degraded()
        && !state.display_yielded
        && !state.shutting_down
        && state.control_mode == ControlMode::Active;
    let settings =
        MonitorWorkerPool::instance_settings_from_map(&state.instance_settings, resource_id);
    if let Some(slot) = state.slots.get_mut(key)
        && cmd.generation < slot.generation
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
            Some(lease),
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
        };
        h.journal
            .persist_intent(intent, &h.logger)
            .expect("seed intent");
        // Hardware is still 1 (On); startup unlocked drops it with zero writes.
        h.pool
            .refresh_discovery_and_reconcile(Some(false), DisplayState::On, true, None);
        assert!(h.journal.entries().is_empty());
        assert_eq!(h.ddc.write_count(), 0);

        // Case 2: Crash after hardware write (hardware is 5), before outcome commit.
        let h2 = make_harness("case2", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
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
        };
        h2.journal
            .persist_intent(intent2, &h2.logger)
            .expect("seed intent");
        // Locked startup re-adopts without waking!
        h2.pool
            .refresh_discovery_and_reconcile(Some(true), DisplayState::On, true, None);
        assert_eq!(h2.ddc.write_count(), 0);
        assert_eq!(h2.journal.entries().len(), 1);
        assert_eq!(h2.journal.entries()[0].generation, 2);

        // Unlocked startup restores to On (1) and removes record.
        h2.pool
            .refresh_discovery_and_reconcile(Some(false), DisplayState::On, false, None);
        h2.pool.wait_idle_for_test();
        assert_eq!(h2.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h2.journal.entries().is_empty());
    }

    #[test]
    fn case_3_intent_persistence_failure_blocks_hardware_write() {
        let h = make_harness("case3", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
        h.fs.set_fail_all_writes(true);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.write_count(), 0);
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    }

    #[test]
    fn case_4_outcome_persistence_failure_blocks_conflicting_writes_and_keeps_intent() {
        let h = make_harness("case4", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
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
            .refresh_discovery_and_reconcile(Some(false), DisplayState::On, false, None);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(h.journal.entries().is_empty());
    }

    #[test]
    fn case_7_and_18_ownership_yield_during_inflight_off_retains_relinquished_and_never_restores() {
        let h = make_harness("case7", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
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
            .refresh_discovery_and_reconcile(Some(false), DisplayState::On, true, None);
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
            .refresh_discovery_and_reconcile(Some(false), DisplayState::On, false, None);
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
            .refresh_discovery_and_reconcile(Some(false), DisplayState::On, false, None);
        assert!(h.journal.entries().is_empty());

        // Case 12: Restore succeeds, read-back contradicts On -> failed / uncertain retained.
        let h2 = make_harness("case12", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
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
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();

        let writes_before = h.ddc.write_count();
        h.pool.set_display_yield(true);
        h.pool.shutdown_restore_bounded(100);
        assert_eq!(h.ddc.write_count(), writes_before);
        assert_eq!(h.journal.entries().len(), 1);
    }
}
