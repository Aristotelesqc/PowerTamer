use super::reconcile::{clear_restore_followups, end_followups_unknown};
use super::worker::{OFF_BLOCK_REASON_ALREADY_OWNED, off_block_reason, worker_loop};
use super::{
    DesiredIntent, FollowupAuthorization, INITIAL_RESTORE_BUDGET_MS, MonitorSlot,
    NORMAL_DDC_MAX_ATTEMPTS, PoolShared, PoolState, RestoreCallback, RestoreFollowup,
    RestoreFollowups, RestoreIntent, WorkerCommand, WorkerDone, WorkerIntent,
};
use crate::journal::model::{EntryPhase, resource_hash};
use crate::log::FieldValue;
use crate::monitors::identity::extract_edid_model_id;
use crate::monitors::identity::resource_ids_equal;
use crate::monitors::policy::{
    ControlMode, MonitorInstanceSettings, OffTrigger, can_authorize_shared,
};
use crate::monitors::quirks::{MonitorQuirk, allows_protective_off, lookup_quirk_in};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Coordinates serial per-monitor DDC workers, global concurrency, yields, and reconciliation.
pub struct MonitorWorkerPool {
    pub(super) shared: Arc<PoolShared>,
}

impl PoolShared {
    fn is_quitting(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .quitting
    }

    /// Saves the records again after a refused save (ADR 0005 §2), then lets the monitors go on.
    /// Never on the window thread: it waits for the disk.
    pub(super) fn reconcile_degraded_journal(&self) {
        if !self.journal.is_degraded() || self.journal.try_reconcile_degraded(&self.logger) {
            self.clear_degraded_slots();
        }
    }

    /// A slot is held back only while the journal is degraded. One whose worker could not start
    /// is marked again if the next start fails too.
    fn clear_degraded_slots(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if !self.journal.is_degraded() {
            for slot in state.slots.values_mut() {
                slot.degraded = false;
            }
            // The console may have come back while the journal could not say what was given up.
            let lifted = self.lift_console_yield(&mut state);
            drop(state);
            self.console_yield_lifted(lifted);
        }
    }
}

impl MonitorWorkerPool {
    /// Same save on its own thread, waiting for it only until `deadline`. Returns whether the
    /// journal is healthy again.
    fn reconcile_degraded_journal_until(&self, deadline: Instant) -> bool {
        let (done, saved) = std::sync::mpsc::channel();
        let shared = Arc::clone(&self.shared);
        let started = std::thread::Builder::new()
            .name("pt-journal-save".into())
            .spawn(move || {
                shared.reconcile_degraded_journal();
                drop(shared);
                let _ = done.send(());
            });
        started.is_ok()
            && saved
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .is_ok()
            && !self.shared.journal.is_degraded()
    }

    /// Registers a callback invoked whenever a DDC restore succeeds or ends `restore_unverified`.
    #[cfg(any(windows, test))]
    pub fn set_on_restore_succeeded(&self, cb: RestoreCallback) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.on_restore_succeeded = Some(cb);
    }

    /// Registers the callback that receives every monitor discovery result (once per pool).
    pub fn set_on_discovery(&self, cb: super::DiscoveryCallback) {
        if self.shared.on_discovery.set(Arc::clone(&cb)).is_ok() {
            self.shared.start_presentation(cb);
        }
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
            || state.slots.values().any(|s| s.yielded.is_some());
        let mut status = crate::tray::MonitorStatus::from_journal(
            entries.iter().map(|entry| entry.phase),
            degraded,
            yielded,
        );
        let mut ordered = Vec::new();
        for entry in entries {
            use crate::tray::{MonitorAlert, MonitorAlertKind};
            let key = Self::key(&entry.resource_id);
            let slot = state.slots.get(&key);
            let exhausted = slot
                .and_then(|slot| slot.lost_records.get(&entry.record_id))
                .copied();
            let unknown = slot.is_some_and(|slot| slot.unknown_records.contains(&entry.record_id));
            let kind = if unknown && !relinquished_keys.contains(&key) {
                MonitorAlertKind::Unknown
            } else if exhausted.is_some()
                && entry.missing_since_utc.is_some()
                && entry.phase.has_unresolved_restore()
                && !relinquished_keys.contains(&key)
            {
                MonitorAlertKind::Lost
            } else if entry.phase == EntryPhase::Failed {
                MonitorAlertKind::Failed
            } else if entry.phase == EntryPhase::RestoreUnverified {
                MonitorAlertKind::RestoreUnverified
            } else {
                continue;
            };
            // The friendly name is held in memory and lost on core restart. Fall back to the
            // EDID model ID from the resource ID, then to an empty name for the localized label.
            let name = slot
                .and_then(|slot| slot.monitor_name.clone())
                .or_else(|| extract_edid_model_id(&entry.resource_id))
                .unwrap_or_default();
            ordered.push((
                exhausted,
                key,
                MonitorAlert {
                    record_id: entry.record_id,
                    name,
                    kind,
                },
            ));
        }
        ordered.sort_by(|(time_a, key_a, a), (time_b, key_b, b)| {
            (a.kind, time_a, key_a, &a.record_id).cmp(&(b.kind, time_b, key_b, &b.record_id))
        });
        for (_, _, alert) in ordered {
            match alert.kind {
                crate::tray::MonitorAlertKind::Lost | crate::tray::MonitorAlertKind::Failed => {
                    status.alerts.push(alert);
                }
                _ => status.notices.push(alert),
            }
        }
        status
    }

    /// Returns whether any managed, opted-in monitor is currently active (not already owned off).
    pub fn has_managed_monitor_to_turn_off(&self) -> bool {
        let active_owned_keys: HashSet<String> = self
            .shared
            .journal
            .entries()
            .into_iter()
            .filter(|e| e.phase.has_unresolved_restore())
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

    /// Requests protective Off on all managed, opted-in, unambiguous monitors.
    pub fn request_off_managed(&self, trigger: OffTrigger) {
        self.cancel_restore_followups();
        let existing = self.shared.journal.entries();
        let active_owned_keys: HashSet<String> = existing
            .iter()
            .filter(|e| e.phase.has_unresolved_restore())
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
            } else if state.quitting {
                Err("quitting")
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
                OFF_BLOCK_REASON_ALREADY_OWNED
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
            if let Some(reason) = off_block_reason(&existing, &resource_id) {
                let rhash = resource_hash(&resource_id);
                self.shared.logger.info(
                    "ddc_off_skipped",
                    &[
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str(reason)),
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
        self.request_restore(at_lock_screen, false);
    }

    /// Display-on and unlock can warrant a few later retries or read-only verification checks.
    #[cfg(any(windows, test))]
    pub fn request_restore_with_followups(&self, at_lock_screen: bool) {
        self.request_restore(at_lock_screen, true);
    }

    /// Cancels an Off that is still being prepared: it has no journal record yet, so the restore
    /// below would not see it and the monitor would go dark after the return (ADR 0005 §5).
    fn supersede_unrecorded_offs(&self, at_lock_screen: bool) {
        let mut superseded = false;
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let settings = state.instance_settings.clone();
        for (key, slot) in &mut state.slots {
            if !slot.worker_running
                || !matches!(slot.latest_intent, Some(DesiredIntent::Off { .. }))
            {
                continue;
            }
            if at_lock_screen
                && !Self::effective_wake_at_lock_screen(&settings, self.shared.quirks, key)
            {
                continue;
            }
            slot.generation = slot.generation.saturating_add(1);
            slot.latest_intent = Some(DesiredIntent::On);
            superseded = true;
            if matches!(
                slot.pending.as_ref().map(|cmd| &cmd.intent),
                Some(WorkerIntent::Off { .. })
            ) {
                slot.pending = None;
            }
        }
        // The cancelled Off used up the lock timer, and no restore will run to arm it again.
        let callback = superseded
            .then(|| state.on_restore_succeeded.clone())
            .flatten();
        drop(state);
        if let Some(callback) = callback {
            callback();
        }
    }

    fn request_restore(&self, at_lock_screen: bool, followups: bool) {
        self.supersede_unrecorded_offs(at_lock_screen);
        let entries = self.shared.journal.entries();
        // Quit runs on the window thread and bounds this save itself.
        if self.shared.is_quitting() {
            self.shared.clear_degraded_slots();
        } else {
            self.shared.reconcile_degraded_journal();
        }
        let mut seen = HashSet::new();
        for entry in entries {
            let key = Self::key(&entry.resource_id);
            let rhash = resource_hash(&entry.resource_id);
            if !(entry.phase.authorizes_automatic_restore()
                || entry.phase == EntryPhase::RestoreUnverified
                    && (followups || entry.missing_since_utc.is_some()))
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
                let relinquished = self.shared.is_relinquished(&key, state.slots.get(&key));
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
            self.shared.presentation.close();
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
                if shared_auth_ok
                    && slot.worker_running
                    && !self.shared.is_relinquished(key, Some(slot))
                    && !slot.degraded
                {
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
                    if self.shared.is_relinquished(&key, Some(slot))
                        || slot.degraded
                        || slot.worker_running
                    {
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

    /// A refused clean quit keeps the core alive. Allow fresh observations
    /// and new Off writes again without replaying cancelled followups.
    #[cfg(any(windows, test))]
    pub(crate) fn resume_after_quit_refusal(&self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
        state.quitting = false;
        state.followups_enabled = true;
    }

    /// Commits clean journal closure once a quit decision is final and all
    /// workers have quiesced.
    #[cfg(any(windows, test))]
    pub(crate) fn commit_quit_cleanup(&self) {
        if self.shared.active_workers.load(Ordering::SeqCst) == 0 {
            self.shared.journal.close_clean(&self.shared.logger);
        }
    }

    /// Explicit quit (`WM_CLOSE`): restores eligible owned monitors with normal bounded retries
    /// and calls [`Self::quit_restore_with_budget`] with a `10_000 ms` wait budget.
    ///
    /// The 10-second timeout bounds software waiting on worker completion (it is not an OS
    /// real-time scheduling guarantee and excludes brief peripheral work before or after the wait).
    #[cfg(any(windows, test))]
    pub fn quit_restore(&self) -> crate::quit::MonitorOutcome {
        self.quit_restore_with_budget(10_000)
    }

    /// Bounded explicit quit (`WM_CLOSE`): restores eligible owned monitors, waits up to `wait_ms`
    /// for workers to complete, and only calls `close_clean` when all workers quiesced before the
    /// wait expired.
    ///
    /// `wait_ms` bounds software waiting on worker completion (distinct from OS real-time
    /// scheduling guarantees and peripheral work before or after the wait, such as
    /// `request_restore_owned`, logging on timeout, or `close_clean`).
    #[cfg(any(windows, test))]
    pub fn quit_restore_with_budget(&self, wait_ms: u64) -> crate::quit::MonitorOutcome {
        use crate::quit::{MonitorOutcome, Restoration};
        let journal = &self.shared.journal;
        if !journal.holds_gate() {
            return MonitorOutcome {
                restoration: Restoration::Unavailable,
                unresolved_records: 0,
                workers_in_flight: self.shared.active_workers.load(Ordering::SeqCst),
            };
        }
        let had_owned = journal
            .entries()
            .iter()
            .any(|entry| entry.phase.has_unresolved_restore());
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            state.quitting = true;
            state.followups_enabled = false;
            clear_restore_followups(&mut state);
            for slot in state.slots.values_mut() {
                if matches!(
                    slot.pending.as_ref().map(|cmd| &cmd.intent),
                    Some(WorkerIntent::Off { .. })
                ) {
                    slot.generation = slot.generation.saturating_add(1);
                    slot.latest_intent = None;
                    slot.pending = None;
                }
            }
        }
        let deadline = Instant::now() + Duration::from_millis(wait_ms);
        let was_degraded = journal.is_degraded();
        self.request_restore_owned(false);
        if (was_degraded || journal.is_degraded())
            && self.reconcile_degraded_journal_until(deadline)
        {
            self.request_restore_owned(false);
        }
        let quiesced = self.wait_all_workers_until(deadline);
        // A worker may finish just after the deadline. Keep the missed deadline
        // visible even if the journal has already been cleared by that worker.
        let workers_in_flight = self.shared.active_workers.load(Ordering::SeqCst);
        if !quiesced {
            self.shared.logger.warn(
                "quit_restore_timeout",
                &[
                    ("wait_ms", FieldValue::U64(wait_ms)),
                    ("pending_workers", FieldValue::U64(workers_in_flight as u64)),
                ],
            );
        }

        // The journal snapshot takes the state lock only, never the I/O lock
        // that can be held by a worker past the deadline.
        let entries = journal.entries();
        let mut unresolved = entries.iter().filter(|e| e.phase.has_unresolved_restore());
        let unresolved_records = unresolved.clone().count();
        let restoration = if !quiesced
            || workers_in_flight != 0
            || journal.is_degraded()
            || unresolved.any(|e| e.phase != EntryPhase::RestoreUnverified)
        {
            Restoration::Incomplete
        } else if unresolved_records != 0 {
            Restoration::RestoredUnverified
        } else if had_owned {
            Restoration::Complete
        } else {
            Restoration::NoneOwned
        };
        MonitorOutcome {
            restoration,
            unresolved_records,
            workers_in_flight,
        }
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
            if self.shared.is_coordinator_abandoned() {
                return;
            }
            if state.quitting {
                Some(("quitting", false))
            } else {
                let persisted_max = self.shared.journal.max_generation_for_resource(resource_id);
                let slot = state.slots.entry(key.clone()).or_default();
                if slot.degraded || self.shared.is_relinquished(&key, Some(slot)) {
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
                        if !try_start_slot_worker(&self.shared, slot, key, resource_id.to_string())
                        {
                            spawn_failed = true;
                            Some(("worker_spawn_failed", true))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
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

    pub(super) fn enqueue_restore(&self, resource_id: &str, intent: RestoreIntent) {
        let key = Self::key(resource_id);
        let authorization = match intent.followup {
            RestoreFollowup::Schedule(authorization) => Some(authorization),
            _ => None,
        };
        let mut unknown = Vec::new();
        let (failure, timer_callback) = {
            let mut state = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            // A job of a coordinator abandoned at exit resumed after its blocked call: every
            // restore that exit wanted has already been requested.
            if self.shared.is_coordinator_abandoned() {
                return;
            }
            if authorization.is_some_and(|authorization| {
                super::reconcile::check_followup_authorization(
                    &self.shared,
                    &state,
                    &key,
                    authorization,
                )
                .is_err()
            }) {
                return;
            }
            let timer_callback = state.on_followups_changed.clone();
            let slot = state.slots.entry(key.clone()).or_default();
            if slot.degraded || self.shared.is_relinquished(&key, Some(slot)) {
                let reason = if slot.degraded {
                    "slot_degraded"
                } else {
                    "relinquished"
                };
                (Some(reason), None)
            } else {
                let existing = slot
                    .followups
                    .as_ref()
                    .filter(|followups| followups.generation == slot.generation);
                if existing.is_some_and(|followups| Some(followups.authorization) == authorization)
                {
                    return;
                }
                // Serialize fresh topology observations behind the active restore.
                let preserve = intent.return_only && authorization.is_none() && existing.is_some();
                if preserve && slot.pending.is_some() {
                    return;
                }
                let mut timer_changed = false;
                if !preserve {
                    let old = slot.followups.take().is_some();
                    let persisted_max =
                        self.shared.journal.max_generation_for_resource(resource_id);
                    slot.generation = slot.generation.max(persisted_max).saturating_add(1);
                    let now_ms = self.shared.clock.now_monotonic_ms();
                    slot.followups = authorization.map(|authorization| RestoreFollowups {
                        generation: slot.generation,
                        authorization,
                        initial_deadline_ms: Some(now_ms.saturating_add(INITIAL_RESTORE_BUDGET_MS)),
                        started_ms: now_ms,
                        next: 0,
                        terminal: None,
                        lineages: self
                            .shared
                            .journal
                            .entries()
                            .into_iter()
                            .filter(|entry| {
                                entry.phase.has_unresolved_restore()
                                    && resource_ids_equal(&entry.resource_id, resource_id)
                            })
                            .map(|entry| entry.record_id)
                            .collect(),
                        verification_only: false,
                    });
                    timer_changed = old || slot.followups.is_some();
                    slot.latest_intent = Some(DesiredIntent::On);
                }
                slot.pending = Some(WorkerCommand {
                    generation: slot.generation,
                    intent: WorkerIntent::Restore(intent),
                    max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
                    deadline_ms: slot
                        .followups
                        .as_ref()
                        .and_then(|followups| followups.initial_deadline_ms),
                });

                let failure = if !slot.worker_running
                    && !try_start_slot_worker(
                        &self.shared,
                        slot,
                        key.clone(),
                        resource_id.to_owned(),
                    ) {
                    timer_changed |= slot.followups.is_some();
                    end_followups_unknown(
                        &self.shared,
                        &key,
                        slot,
                        "worker_spawn_failed",
                        &mut unknown,
                    );
                    Some("worker_spawn_failed")
                } else {
                    None
                };
                (failure, timer_callback.filter(|_| timer_changed))
            }
        };
        if let Some(reason) = failure {
            let log = if reason == "worker_spawn_failed" {
                notify_worker_exited(&self.shared.active_workers, &self.shared.done);
                crate::log::Logger::error
            } else {
                crate::log::Logger::info
            };
            log(
                &self.shared.logger,
                "ddc_restore_skipped",
                &[
                    (
                        "resource_hash",
                        FieldValue::Str(&resource_hash(resource_id)),
                    ),
                    ("reason", FieldValue::Str(reason)),
                ],
            );
        }
        for (entry, reason) in unknown {
            crate::log::log_monitor_discovery_unknown(&self.shared.logger, &entry, reason, None);
        }
        if let Some(callback) = timer_callback {
            callback();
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

pub(super) fn try_start_slot_worker(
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
        // No worker means no write.
        slot.worker_running = false;
        slot.pending = None;
        slot.degraded = true;
        false
    }
}

pub(super) fn notify_worker_exited(active_workers: &AtomicUsize, done: &WorkerDone) {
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
    #[cfg(test)]
    if shared.fail_worker_spawn.load(Ordering::SeqCst) {
        return false;
    }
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
