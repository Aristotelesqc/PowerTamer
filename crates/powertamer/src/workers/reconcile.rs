use super::pool::{notify_worker_exited, try_start_slot_worker};
use super::worker::{check_restore_preconditions, has_active_display_path};
use super::{
    DesiredIntent, FollowupAuthorization, MonitorSlot, MonitorWorkerPool, PoolShared, PoolState,
    RECONCILE_DDC_PERMIT_BUDGET_MS, RESTORE_FOLLOWUP_DELAYS_MS, RestoreCallback, RestoreFollowup,
    RestoreIntent, SNAPSHOT_OUTPUTS_MAX_BYTES, SNAPSHOT_RECORD_ID_MAX_BYTES,
    TERMINAL_CHECK_GRACE_MS, TerminalCheck, WorkerCommand, WorkerIntent,
};
use crate::events::DisplayState;
use crate::journal::model::{Confidence, EntryPhase, JournalEntry, Operation, resource_hash};
use crate::journal::reconcile::{
    ReconcileAction, ReconcileContext, log_recovery_device_missing, migrate_inactive_sessions,
    plan_reconciliation_action,
};
use crate::log::{FieldValue, Logger, push_json_string};
use crate::monitors::VCP_POWER_MODE;
use crate::monitors::connection::{
    ConnectionEvidence, ConnectionQuery, ConnectorCandidate, find_connector_candidate,
};
use crate::monitors::identity::{
    DiscoverySnapshot, MonitorPresence, RawDisplayOutput, extract_edid_model_id, resource_ids_equal,
};
use crate::monitors::policy::{SessionAuth, YieldCause, can_authorize_shared};
use crate::monitors::quirks::{allows_protective_off, lookup_quirk_in};
use std::collections::HashSet;
use std::fmt::Write as _;

impl MonitorWorkerPool {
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
        if current.locked != locked || current.display != display {
            // Equivalent return triggers can share an episode even when they refine the
            // lock or display evidence used to decide whether a record can be retired.
            current.topology_generation = current.topology_generation.wrapping_add(1);
        }
        if invalidate
            || (current.locked == Some(true)) != (locked == Some(true))
            || (current.display == Some(DisplayState::Off)) != (display == Some(DisplayState::Off))
            || current.remote_or_disconnected != remote_or_disconnected
        {
            current.generation = current.generation.wrapping_add(1);
        }
        current.locked = locked;
        current.display = display;
        current.remote_or_disconnected = remote_or_disconnected;
    }

    #[cfg(any(windows, test))]
    pub fn observe_topology_change(&self) {
        let mut observations = self
            .shared
            .restore_observations
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        observations.topology_generation = observations.topology_generation.wrapping_add(1);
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
        let mut spawn_failures = 0;
        let mut unknown = Vec::new();
        let callback = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let now_ms = self.shared.clock.now_monotonic_ms();
            let due: Vec<_> = state
                .slots
                .iter()
                .filter_map(|(key, slot)| {
                    restore_followup_deadline(slot)
                        .filter(|deadline| *deadline <= now_ms)
                        .zip(slot.followups.as_ref())
                        .map(|(_, followups)| (key.clone(), followups.authorization))
                })
                .collect();
            if due.is_empty() {
                return;
            }
            for (key, authorization) in due {
                let authorized =
                    check_followup_authorization(&self.shared, &state, &key, authorization);
                let Some(slot) = state.slots.get_mut(&key) else {
                    continue;
                };
                let Some(followups) = &mut slot.followups else {
                    continue;
                };
                if let Err(reason) = authorized {
                    slot.followups = None;
                    self.shared.logger.info(
                        "ddc_restore_skipped",
                        &[
                            ("resource_hash", FieldValue::Str(&resource_hash(&key))),
                            ("reason", FieldValue::Str(reason)),
                        ],
                    );
                    continue;
                }
                if followups.initial_deadline_ms.is_some() || followups.terminal.is_some() {
                    let reason = if followups.initial_deadline_ms.is_some() {
                        "initial_restore_timed_out"
                    } else {
                        "terminal_check_timed_out"
                    };
                    end_followups_unknown(&self.shared, &key, slot, reason, &mut unknown);
                    continue;
                }
                let Some((index, deadline)) = RESTORE_FOLLOWUP_DELAYS_MS
                    .iter()
                    .enumerate()
                    .skip(followups.next)
                    .map(|(index, delay)| (index, followups.started_ms.saturating_add(*delay)))
                    .take_while(|&(_, deadline)| deadline <= now_ms)
                    .last()
                else {
                    continue;
                };
                followups.next = index + 1;
                if is_terminal_followup(index) {
                    let expires_ms = deadline.saturating_add(TERMINAL_CHECK_GRACE_MS);
                    followups.terminal = Some(TerminalCheck {
                        expires_ms,
                        claimed: false,
                    });
                    if now_ms >= expires_ms {
                        end_followups_unknown(
                            &self.shared,
                            &key,
                            slot,
                            "terminal_check_timed_out",
                            &mut unknown,
                        );
                        continue;
                    }
                    if !slot.worker_running {
                        slot.pending = claim_terminal_check(slot, now_ms);
                    } else if slot.pending.as_ref().is_some_and(|command| {
                        matches!(
                            command.intent,
                            WorkerIntent::Restore(RestoreIntent {
                                followup: RestoreFollowup::Timed(..),
                                ..
                            })
                        )
                    }) {
                        // The terminal observation supersedes any earlier queued one-shot.
                        slot.pending = None;
                    }
                } else if slot.pending.is_none() {
                    slot.pending = Some(timed_restore_command(
                        slot.generation,
                        authorization,
                        index,
                        None,
                    ));
                }
                if slot.pending.is_some()
                    && !slot.worker_running
                    && !try_start_slot_worker(&self.shared, slot, key.clone(), key.clone())
                {
                    spawn_failures += 1;
                    end_followups_unknown(
                        &self.shared,
                        &key,
                        slot,
                        "worker_spawn_failed",
                        &mut unknown,
                    );
                }
            }
            state.on_followups_changed.clone()
        };
        for _ in 0..spawn_failures {
            notify_worker_exited(&self.shared.active_workers, &self.shared.done);
        }
        for (entry, reason) in unknown {
            crate::log::log_monitor_discovery_unknown(&self.shared.logger, &entry, reason, None);
        }
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Updates console session authorization. Relinquishes ownership if the console is lost, and
    /// lifts that block where nothing is left to resolve once this session holds it again.
    pub fn update_auth(&self, auth: SessionAuth) {
        let (callback, lifted) = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let changed = state.auth != auth;
            state.auth = auth;
            let callback = if changed {
                clear_restore_followups(&mut state);
                state.on_followups_changed.clone()
            } else {
                None
            };
            (callback, self.shared.lift_console_yield(&mut state))
        };
        if let Some(callback) = callback {
            callback();
        }
        self.shared.console_yield_lifted(lifted);
        if !auth.holds_physical_console() {
            self.yield_ownership_all(YieldCause::OtherSessionActive);
        }
    }

    /// Whether this session is not known to hold the console.
    #[cfg(any(windows, test))]
    pub fn console_lost(&self) -> bool {
        !self
            .shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .auth
            .holds_physical_console()
    }

    /// Asks again who holds the console, only while this session is not known to hold it.
    ///
    /// Windows can give no answer at the moment of the return, and sends no event once it can.
    /// Any answer but "this session" changes nothing, so this can lift a block but never set one.
    #[cfg(any(windows, test))]
    pub fn recheck_lost_console(&self, query: impl FnOnce() -> SessionAuth) {
        if !self.console_lost() {
            return;
        }
        let auth = query();
        if auth.holds_physical_console() {
            self.update_auth(auth);
        }
    }

    /// Internal v0.1 hook for temporary display yield (`stream_lease` in ADR 0004 / ADR 0005).
    ///
    /// Enabling cancels queued writes, bumps generations, keeps owned-off records intact,
    /// and prevents any new DDC writes while active. Disabling re-allows reconciliation.
    pub fn set_display_yield(&self, active: bool) {
        let (changed, callback) = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let prev = state.display_yielded;
            state.display_yielded = active;
            if active {
                clear_restore_followups(&mut state);
                for slot in state.slots.values_mut() {
                    slot.generation = slot.generation.saturating_add(1);
                    slot.latest_intent = Some(DesiredIntent::LeaseYield);
                    slot.pending = None;
                }
            }
            (prev != active, state.on_followups_changed.clone())
        };

        if changed {
            if active && let Some(callback) = callback {
                callback();
            }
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
                slot.yielded.get_or_insert(cause);
            }
        }
        self.cancel_restore_followups();

        if !self.shared.journal.holds_gate() {
            return;
        }

        let now = self.shared.clock.now_utc_rfc3339();
        let _ = self.shared.journal.relinquish_batch(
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
        let callback = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let slot = state.slots.entry(key).or_default();
            slot.generation = slot.generation.saturating_add(1);
            slot.latest_intent = Some(DesiredIntent::YieldLoss { cause });
            slot.pending = None;
            slot.yielded = (!confirmed_on).then_some(cause);
            slot.followups
                .take()
                .and(state.on_followups_changed.clone())
        };
        if let Some(callback) = callback {
            callback();
        }

        if !self.shared.journal.holds_gate() {
            return;
        }

        let now = self.shared.clock.now_utc_rfc3339();
        let _ = self.shared.journal.relinquish_batch(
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

    /// Enumerates monitors without writing hardware (also useful on `WM_DISPLAYCHANGE`).
    pub fn refresh_discovery_only(&self) -> Result<DiscoverySnapshot, u32> {
        let snapshot = match self.shared.discovery.enumerate() {
            Ok(snapshot) => snapshot,
            Err(code) => {
                self.shared.publish_discovery(Err(code));
                return Err(code);
            }
        };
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
        self.shared.publish_discovery(Ok(&snapshot));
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
        if !self.shared.journal.holds_gate() || self.shared.is_coordinator_abandoned() {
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
                if is_startup && locked != Some(true) && display_state == Some(DisplayState::On) {
                    for entry in self.shared.journal.entries().into_iter().filter(|entry| {
                        entry.phase.has_unresolved_restore() && entry.missing_since_utc.is_some()
                    }) {
                        self.enqueue_startup_incident(&entry.resource_id);
                    }
                }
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
        if !self.shared.journal.holds_gate() || self.shared.is_coordinator_abandoned() {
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
                if !slot.worker_running && slot.followups.is_none() {
                    slot.generation = slot.generation.max(entry.generation);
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
            if self.shared.is_coordinator_abandoned() {
                return;
            }
            let key = Self::key(&entry.resource_id);
            if skip_keys.contains(&key) {
                continue;
            }
            let presence = snapshot.find_monitor(&entry.resource_id);
            if entry.missing_since_utc.is_some()
                && entry.phase.has_unresolved_restore()
                && !shutting_down
                && locked != Some(true)
                && display_state == Some(DisplayState::On)
                && can_authorize_shared(
                    &auth,
                    gate_held,
                    !self.shared.journal.is_degraded(),
                    display_yielded,
                    false,
                )
                .is_ok()
                && (has_active_display_path(&self.shared, &presence)
                    || entry.phase == EntryPhase::RestoreUnverified
                        && matches!(presence, MonitorPresence::Present(_)))
            {
                if return_keys.insert(key) {
                    if is_startup {
                        self.enqueue_startup_incident(&entry.resource_id);
                    } else {
                        self.enqueue_restore(
                            &entry.resource_id,
                            RestoreIntent {
                                return_only: true,
                                ..RestoreIntent::default()
                            },
                        );
                    }
                }
                continue;
            }
            let startup_incident = is_startup
                && entry.phase.has_unresolved_restore()
                && locked != Some(true)
                && display_state == Some(DisplayState::On)
                && (presence == MonitorPresence::Missing
                    || presence == MonitorPresence::Ambiguous && entry.missing_since_utc.is_some());
            if self
                .shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .slots
                .get(&key)
                .is_some_and(|slot| {
                    slot.worker_running
                        || matches!(presence, MonitorPresence::Present(_))
                            && slot
                                .followups
                                .as_ref()
                                .is_some_and(|followups| followups.verification_only)
                })
            {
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
                let deadline_ms = self
                    .shared
                    .clock
                    .now_monotonic_ms()
                    .saturating_add(RECONCILE_DDC_PERMIT_BUDGET_MS);
                self.shared
                    .semaphore
                    .acquire_normal(&*self.shared.clock, Some(deadline_ms))
                    .and_then(|_permit| {
                        if self.shared.is_coordinator_abandoned() {
                            return None;
                        }
                        self.shared
                            .ddc
                            .get_vcp(&entry.resource_id, VCP_POWER_MODE)
                            .ok()
                    })
            } else {
                None
            };

            // Re-check abandonment after any blocking DDC read so a coordinator abandoned at exit
            // never mutates or removes journal records or enqueues follow-up restores.
            if self.shared.is_coordinator_abandoned() {
                return;
            }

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
                    let _ = self.shared.journal.relinquish_batch(
                        |list| {
                            if let Some(target) =
                                list.iter_mut().find(|e| e.record_id == entry.record_id)
                            {
                                target.phase = EntryPhase::Relinquished;
                                target.generation = target.generation.saturating_add(1);
                                target.updated_at_utc = now_utc.clone();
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
                    if startup_incident && return_keys.insert(key) {
                        self.enqueue_startup_incident(&entry.resource_id);
                    }
                }
                ReconcileAction::MarkMissing {
                    increment_unseen_startups,
                } => {
                    let mut logged_entry = None;
                    let result = self.shared.journal.mutate_batch(
                        |list| {
                            if let Some(target) = list.iter_mut().find(|target| **target == entry) {
                                if target.missing_since_utc.is_none() {
                                    target.missing_since_utc = Some(now_utc.clone());
                                } else if !increment_unseen_startups {
                                    return false;
                                }
                                if increment_unseen_startups {
                                    target.unseen_startups =
                                        target.unseen_startups.saturating_add(1);
                                }
                                target.updated_at_utc = now_utc.clone();
                                logged_entry = Some(target.clone());
                                return true;
                            }
                            false
                        },
                        &self.shared.logger,
                    );
                    if result.is_ok()
                        && let Some(logged_entry) = logged_entry
                    {
                        log_recovery_device_missing(&self.shared.logger, &logged_entry);
                    }
                    if startup_incident && return_keys.insert(key) {
                        self.enqueue_startup_incident(&entry.resource_id);
                    }
                }
                ReconcileAction::DropConfirmedOn => {
                    if entry.missing_since_utc.is_some() {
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

        if gate_held
            && !self.shared.journal.is_degraded()
            && !display_yielded
            && !shutting_down
            && !self.shared.is_coordinator_abandoned()
        {
            for resource_id in to_restore {
                if self.shared.is_coordinator_abandoned() {
                    return;
                }
                self.enqueue_restore(&resource_id, RestoreIntent::default());
            }
        }
    }

    fn enqueue_startup_incident(&self, resource_id: &str) {
        let authorization = {
            let state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let observations = self
                .shared
                .restore_observations
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            FollowupAuthorization {
                epoch: state.followup_epoch,
                observation_generation: observations.generation,
                at_lock_screen: false,
            }
        };
        self.enqueue_restore(
            resource_id,
            RestoreIntent {
                return_only: true,
                followup: RestoreFollowup::Schedule(authorization),
            },
        );
    }

    /// Checks reappeared monitors, retries pending allowed restores, and reconciles other entries.
    pub fn on_display_change(&self, locked: Option<bool>, display_state: DisplayState) {
        if !self.shared.journal.holds_gate() || self.shared.is_coordinator_abandoned() {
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
                if !slot.worker_running && slot.followups.is_none() {
                    slot.generation = slot.generation.max(entry.generation);
                }

                if entry.phase.authorizes_automatic_restore()
                    && matches!(slot.latest_intent, Some(DesiredIntent::On))
                    && seen_pending.insert(key)
                {
                    let slot_relinquished = self
                        .shared
                        .is_relinquished(&Self::key(&entry.resource_id), Some(slot));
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
                    } else if slot.followups.is_some()
                        || matches!(presence, MonitorPresence::Missing) && slot.worker_running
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
}

pub(super) fn clear_restore_followups(state: &mut PoolState) {
    state.followup_epoch = state.followup_epoch.saturating_add(1);
    for slot in state.slots.values_mut() {
        slot.followups = None;
        if slot.pending.as_ref().is_some_and(|command| {
            matches!(
                command.intent,
                WorkerIntent::Restore(RestoreIntent {
                    followup: RestoreFollowup::Schedule(..) | RestoreFollowup::Timed(..),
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
        || slot.yielded.is_some()
        || (!followups.verification_only && !matches!(slot.latest_intent, Some(DesiredIntent::On)))
    {
        return None;
    }
    followups.deadline(slot.generation)
}

pub(super) fn is_terminal_followup(index: usize) -> bool {
    index == RESTORE_FOLLOWUP_DELAYS_MS.len() - 1
}

pub(super) fn end_followups_unknown(
    shared: &PoolShared,
    key: &str,
    slot: &mut MonitorSlot,
    reason: &'static str,
    unknown: &mut Vec<(JournalEntry, &'static str)>,
) {
    let lineages = slot
        .followups
        .take()
        .map(|followups| followups.lineages)
        .unwrap_or_default();
    if slot.pending.as_ref().is_some_and(|cmd| {
        matches!(
            cmd.intent,
            WorkerIntent::Restore(RestoreIntent {
                followup: RestoreFollowup::Schedule(..) | RestoreFollowup::Timed(..),
                ..
            })
        )
    }) {
        slot.pending = None;
    }
    for entry in shared.journal.entries().into_iter().filter(|entry| {
        entry.phase.has_unresolved_restore()
            && lineages.contains(&entry.record_id)
            && resource_ids_equal(&entry.resource_id, key)
    }) {
        slot.unknown_records.insert(entry.record_id.clone());
        unknown.push((entry, reason));
    }
}

fn timed_restore_command(
    generation: u64,
    authorization: FollowupAuthorization,
    index: usize,
    deadline_ms: Option<u64>,
) -> WorkerCommand {
    WorkerCommand {
        generation,
        intent: WorkerIntent::Restore(RestoreIntent {
            followup: RestoreFollowup::Timed(authorization, index),
            ..RestoreIntent::default()
        }),
        max_attempts: 1,
        deadline_ms,
    }
}

pub(super) fn claim_terminal_check(slot: &mut MonitorSlot, now_ms: u64) -> Option<WorkerCommand> {
    let followups = slot.followups.as_mut()?;
    let terminal = followups.terminal.as_mut()?;
    if followups.generation != slot.generation || terminal.claimed || now_ms >= terminal.expires_ms
    {
        return None;
    }
    terminal.claimed = true;
    Some(timed_restore_command(
        slot.generation,
        followups.authorization,
        RESTORE_FOLLOWUP_DELAYS_MS.len() - 1,
        Some(terminal.expires_ms),
    ))
}

pub(super) fn check_followup_authorization(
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
        || observations.display == Some(DisplayState::Off)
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

pub(super) fn schedule_restore_followups(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    verification_only: bool,
) {
    let WorkerIntent::Restore(intent) = cmd.intent else {
        return;
    };
    let (authorization, timed) = match intent.followup {
        RestoreFollowup::Schedule(authorization) => (authorization, false),
        RestoreFollowup::Timed(authorization, _) if verification_only => (authorization, true),
        _ => return,
    };
    let callback = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        if check_followup_authorization(shared, &state, key, authorization).is_err()
            || check_restore_preconditions(shared, &state, key, cmd).is_err()
        {
            return;
        }
        let Some(followups) = state
            .slots
            .get_mut(key)
            .and_then(|slot| slot.followups.as_mut())
        else {
            return;
        };
        followups.verification_only |= verification_only;
        if timed {
            // The scheduled offsets already reflect the original recovery window.
            return;
        }
        followups.initial_deadline_ms = None;
        followups.started_ms = shared.clock.now_monotonic_ms();
        state.on_followups_changed.clone()
    };
    if let Some(callback) = callback {
        callback();
    }
}

pub(super) fn check_fallback_instance(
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

pub(super) fn find_restore_fallback(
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

pub(super) fn log_fallback_rejection(logger: &Logger, record_id: &str, hash: &str, reason: &str) {
    logger.warn(
        "ddc_restore_fallback_rejected",
        &[
            ("record_id", FieldValue::Str(record_id)),
            ("resource_hash", FieldValue::Str(hash)),
            ("reason", FieldValue::Str(reason)),
        ],
    );
}

pub(super) fn log_missing_restore_attempt(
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
