use super::reconcile::{
    check_fallback_instance, check_followup_authorization, claim_terminal_check,
    find_restore_fallback, is_terminal_followup, log_fallback_rejection,
    log_missing_restore_attempt, schedule_restore_followups,
};
use super::{
    DesiredIntent, FALLBACK_VERIFY_INTERVAL_MS, FALLBACK_VERIFY_MAX_READS,
    FALLBACK_VERIFY_WINDOW_MS, MonitorWorkerPool, NORMAL_DDC_MAX_ATTEMPTS, PoolShared, PoolState,
    RESTORE_FOLLOWUP_DELAYS_MS, RestoreFollowup, RestoreIntent, WorkerCommand, WorkerIntent,
};
use crate::journal::model::{
    Confidence, EntryPhase, JournalEntry, MutationKind, Operation, PolicyLayer, resource_hash,
};
use crate::log::{FieldValue, log_monitor_discovery_unknown};
use crate::monitors::connection::{ConnectionQuery, DisplayTarget, evidence_for_instance};
use crate::monitors::ddc::{DdcError, RestoreMonitor};
use crate::monitors::identity::{MonitorPresence, resource_ids_equal};
use crate::monitors::policy::{
    ControlMode, OffTrigger, PreCheckDecision, can_authorize_new_off, can_authorize_shared,
    evaluate_off_hardware_precheck,
};
use crate::monitors::quirks::{
    MonitorQuirk, VerificationOutcome, allows_protective_off, verify_off_readback,
    verify_restore_readback,
};
use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};

pub(super) const OFF_BLOCK_REASON_ALREADY_OWNED: &str = "already_owned";
const OFF_BLOCK_REASON_RESTORE_UNVERIFIED: &str = EntryPhase::RestoreUnverified.as_str();

pub(super) fn worker_loop(shared: &PoolShared, key: &str, resource_id: &str) {
    loop {
        let next_cmd = {
            let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(slot) = state.slots.get_mut(key) else {
                return;
            };
            let Some(cmd) = slot
                .pending
                .take()
                .or_else(|| claim_terminal_check(slot, shared.clock.now_monotonic_ms()))
            else {
                slot.worker_running = false;
                slot.in_flight = false;
                // The console may have come back while this worker ran.
                let lifted = shared.lift_console_yield(&mut state);
                drop(state);
                shared.console_yield_lifted(lifted);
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
                // The save refused just before this restore may work again by now.
                shared.reconcile_degraded_journal();
                let mut saw_present = false;
                execute_restore_command(
                    shared,
                    key,
                    resource_id,
                    &next_cmd,
                    intent,
                    &mut saw_present,
                );
                if matches!(intent.followup, RestoreFollowup::Timed(_, index) if is_terminal_followup(index))
                {
                    finish_lost_monitor_check(shared, key, resource_id, &next_cmd, saw_present);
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
    if shared.is_relinquished(key, slot) {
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

fn blocks_off(entry: &JournalEntry, resource_id: &str) -> bool {
    entry.phase.has_unresolved_restore() && resource_ids_equal(&entry.resource_id, resource_id)
}

pub(super) fn off_block_reason(
    entries: &[JournalEntry],
    resource_id: &str,
) -> Option<&'static str> {
    // ADR 0019: an unresolved record blocks a new Off. Report unverified restore
    // even when another blocking record comes first.
    let mut reason = None;
    for entry in entries
        .iter()
        .filter(|entry| blocks_off(entry, resource_id))
    {
        if entry.phase == EntryPhase::RestoreUnverified {
            return Some(OFF_BLOCK_REASON_RESTORE_UNVERIFIED);
        }
        reason = Some(OFF_BLOCK_REASON_ALREADY_OWNED);
    }
    reason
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
        check_off_preconditions(shared, &state, key, resource_id, generation, &quirk).and_then(
            |()| off_block_reason(&shared.journal.entries(), resource_id).map_or(Ok(()), Err),
        )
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
        let _permit = shared.semaphore.acquire_normal(&*shared.clock, None);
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
    let result = shared.journal.persist_intents_if(
        std::slice::from_ref(&intent_entry),
        &shared.logger,
        |entries| !entries.iter().any(|entry| blocks_off(entry, resource_id)),
    );
    if result != Ok(true) {
        let reason = if result.is_err() {
            "intent_persist_failed"
        } else {
            OFF_BLOCK_REASON_ALREADY_OWNED
        };
        shared.logger.warn(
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

    // 4. Recheck the persisted lineage after acquiring a permit for each native call.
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
            let permit = shared.semaphore.acquire_normal(&*shared.clock, None);
            let recheck = {
                let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                check_off_preconditions(shared, &state, key, resource_id, generation, &quirk)
                    .and_then(|()| {
                        let entries = shared.journal.entries();
                        if !entries.contains(&intent_entry)
                            || entries.iter().any(|entry| {
                                entry.record_id != record_id && blocks_off(entry, resource_id)
                            })
                        {
                            return Err("off_lineage_changed");
                        }
                        if let Some(slot) = state.slots.get_mut(key) {
                            slot.in_flight = true;
                        }
                        Ok(())
                    })
            };
            if let Err(reason) = recheck {
                drop(permit);
                shared.logger.info(
                    "ddc_off_skipped",
                    &[
                        ("record_id", FieldValue::Str(&record_id)),
                        ("resource_hash", FieldValue::Str(&rhash)),
                        ("trigger", FieldValue::Str(trigger.as_str())),
                        ("reason", FieldValue::Str(reason)),
                    ],
                );
                if attempt == 1 {
                    // No command left, so this attempt cannot have turned the monitor off. Its
                    // record goes, even if losing the console just marked it `relinquished`:
                    // ADR 0005 §1 keeps such a record only while the monitor may still be off.
                    let _ = shared.journal.remove_record(&record_id, &shared.logger);
                    return;
                }
                break;
            }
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
        let _permit = shared.semaphore.acquire_normal(&*shared.clock, None);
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
        if write_err.is_some() && post_read == Some(VCP_POWER_ON) {
            // Every command failed and the monitor reads On: nothing is left to give up
            // (ADR 0005 §1).
            let _ = shared.journal.remove_record(&record_id, &shared.logger);
            return;
        }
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
        if completed_gen >= slot.generation
            || slot.degraded
            || shared.is_relinquished(key, Some(slot))
        {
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

pub(super) fn check_restore_preconditions(
    shared: &PoolShared,
    state: &PoolState,
    key: &str,
    cmd: &WorkerCommand,
) -> Result<(), &'static str> {
    let slot = state.slots.get(key);
    if slot.is_some_and(|s| s.degraded) {
        return Err("slot_degraded");
    }
    if shared.is_relinquished(key, slot) {
        return Err("relinquished");
    }
    if !slot.is_some_and(|s| s.generation == cmd.generation) {
        return Err("generation_stale");
    }
    if let WorkerIntent::Restore(intent) = cmd.intent {
        if intent.return_only && state.shutting_down {
            return Err("shutting_down");
        }
        if let RestoreFollowup::Timed(authorization, index) = intent.followup {
            check_followup_authorization(shared, state, key, authorization)?;
            if RESTORE_FOLLOWUP_DELAYS_MS.get(index).is_none()
                || !slot.is_some_and(|slot| {
                    slot.followups
                        .as_ref()
                        .is_some_and(|followups| followups.generation == cmd.generation)
                })
            {
                return Err("followup_cancelled");
            }
        }
        if let RestoreFollowup::Schedule(authorization) = intent.followup {
            check_followup_authorization(shared, state, key, authorization)?;
            if !slot.is_some_and(|slot| {
                slot.followups.as_ref().is_some_and(|sched| {
                    sched.generation == cmd.generation && sched.authorization == authorization
                })
            }) {
                return Err("followup_cancelled");
            }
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
        let Some(permit) = shared.semaphore.acquire_restore(clock, Some(deadline)) else {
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

fn read_exact_power(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    resource_id: &str,
) -> Result<Result<u32, DdcError>, &'static str> {
    let authorize = || {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        check_restore_preconditions(shared, &state, key, cmd)
    };
    authorize()?;
    let permit = shared
        .semaphore
        .acquire_restore(&*shared.clock, cmd.deadline_ms)
        .ok_or("ddc_permit_unavailable")?;
    authorize()?;
    let result = shared.ddc.get_vcp(resource_id, VCP_POWER_MODE);
    drop(permit);
    log_followup_read(shared, resource_id, cmd, &result);
    authorize()?;
    Ok(result)
}

pub(super) fn log_followup_read(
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
    let Some(&delay_ms) = RESTORE_FOLLOWUP_DELAYS_MS.get(index) else {
        return;
    };
    let (code, error_code) = match result {
        Ok(VCP_POWER_ON) => ("on", 0),
        Ok(_) => ("non_on", 0),
        Err(error) => (error.as_str(), error.error_code()),
    };
    let hash = resource_hash(resource_id);
    let mut fields = vec![
        ("resource_hash", FieldValue::Str(&hash)),
        ("delay_ms", FieldValue::U64(delay_ms)),
        ("result", FieldValue::Str(code)),
        ("error_code", FieldValue::U64(u64::from(error_code))),
    ];
    if let Ok(value) = result {
        fields.push(("observed", FieldValue::U64(u64::from(*value))));
    }
    shared.logger.info("ddc_restore_followup_read", &fields);
}

fn active_display_target(shared: &PoolShared, presence: &MonitorPresence) -> Option<DisplayTarget> {
    let MonitorPresence::Present(monitor) = presence else {
        return None;
    };
    let targets = shared
        .discovery
        .connection_targets(ConnectionQuery::Topology)
        .ok()?;
    let mut exact = targets
        .into_iter()
        .filter(|target| resource_ids_equal(&target.resource_id, &monitor.resource_id));
    let target = exact.next()?;
    (target.available
        && target
            .display_name
            .eq_ignore_ascii_case(&monitor.display_name)
        && exact.next().is_none())
    .then_some(target)
}

pub(super) fn has_active_display_path(shared: &PoolShared, presence: &MonitorPresence) -> bool {
    active_display_target(shared, presence).is_some()
}

fn recovery_entries(shared: &PoolShared, resource_id: &str) -> Vec<JournalEntry> {
    shared
        .journal
        .entries()
        .into_iter()
        .filter(|entry| {
            resource_ids_equal(&entry.resource_id, resource_id)
                && entry.phase.has_unresolved_restore()
        })
        .collect()
}

fn followup_entries(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    mut entries: Vec<JournalEntry>,
) -> (Vec<JournalEntry>, bool) {
    let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    let Some(followups) = state
        .slots
        .get(key)
        .and_then(|slot| slot.followups.as_ref())
        .filter(|followups| followups.generation == cmd.generation)
    else {
        return (Vec::new(), false);
    };
    entries.retain(|entry| followups.lineages.contains(&entry.record_id));
    (entries, followups.verification_only)
}

/// Returns the same lineages with the first confirmed disappearance persisted.
fn record_missing(
    shared: &PoolShared,
    key: &str,
    cmd: &WorkerCommand,
    expected: &mut [JournalEntry],
) -> bool {
    if expected
        .iter()
        .all(|entry| entry.missing_since_utc.is_some())
    {
        return true;
    }
    let now = shared.clock.now_utc_rfc3339();
    let mut current = false;
    let result = shared.journal.mutate_batch(
        |entries| {
            let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            if check_restore_preconditions(shared, &state, key, cmd).is_err()
                || !expected.iter().all(|entry| entries.contains(entry))
            {
                return false;
            }
            current = true;
            for target in entries
                .iter_mut()
                .filter(|target| expected.contains(target))
            {
                if target.missing_since_utc.is_none() {
                    target.missing_since_utc = Some(now.clone());
                    target.updated_at_utc = now.clone();
                }
            }
            true
        },
        &shared.logger,
    );
    if result.is_err() {
        mark_slot_degraded(shared, key);
        return false;
    }
    if current {
        for entry in expected
            .iter_mut()
            .filter(|entry| entry.missing_since_utc.is_none())
        {
            entry.missing_since_utc = Some(now.clone());
            entry.updated_at_utc = now.clone();
        }
    }
    current
}

fn record_present(shared: &PoolShared, key: &str, cmd: &WorkerCommand, expected: &[JournalEntry]) {
    let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
    if check_restore_preconditions(shared, &state, key, cmd).is_ok()
        && let Some(slot) = state.slots.get_mut(key)
    {
        for entry in expected {
            slot.lost_records.remove(&entry.record_id);
            slot.unknown_records.remove(&entry.record_id);
        }
    }
}

fn finish_lost_monitor_check(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
    saw_present: bool,
) {
    let (mut expected, _) =
        followup_entries(shared, key, cmd, recovery_entries(shared, resource_id));
    {
        let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        if check_restore_preconditions(shared, &state, key, cmd).is_err() {
            return;
        }
    }
    let generations = restore_context_generations(shared);
    let presence = if expected.is_empty() {
        Ok(MonitorPresence::Missing)
    } else {
        shared
            .discovery
            .enumerate()
            .map(|snapshot| snapshot.find_monitor(resource_id))
    };
    if !saw_present
        && expected
            .iter()
            .any(|entry| entry.missing_since_utc.is_some())
        && let Ok(presence @ MonitorPresence::Present(_)) = &presence
        && let Some(target) = active_display_target(shared, presence)
    {
        observe_exact_restore(
            shared,
            resource_id,
            cmd,
            &expected,
            presence,
            Some(target),
            generations,
        );
    }
    let topology_changed = restore_context_generations(shared).1 != generations.1;
    if matches!(presence, Ok(MonitorPresence::Missing))
        && !topology_changed
        && !record_missing(shared, key, cmd, &mut expected)
    {
        return;
    }
    let unknown = match &presence {
        Ok(MonitorPresence::Ambiguous) => Some(("ambiguous_identity", None)),
        Err(code) => Some(("discovery_failed", Some(*code))),
        Ok(_) if topology_changed => Some(("topology_changed", None)),
        _ => None,
    };
    let callback = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        // A successful restore may already have retired the follow-up sequence.
        if check_restore_preconditions(shared, &state, key, cmd).is_err() {
            return;
        }
        let current = shared.journal.entries();
        expected.retain(|entry| current.contains(entry));
        let Some(slot) = state.slots.get_mut(key) else {
            return;
        };
        let exhausted_ms = shared.clock.now_monotonic_ms();
        for entry in &expected {
            if unknown.is_some() {
                slot.unknown_records.insert(entry.record_id.clone());
            } else {
                slot.unknown_records.remove(&entry.record_id);
                if matches!(presence, Ok(MonitorPresence::Missing)) {
                    slot.lost_records
                        .entry(entry.record_id.clone())
                        .or_insert(exhausted_ms);
                } else {
                    slot.lost_records.remove(&entry.record_id);
                }
            }
        }
        slot.followups = None;
        state.on_followups_changed.clone()
    };
    if let Some((reason, code)) = unknown {
        for entry in &expected {
            log_monitor_discovery_unknown(&shared.logger, entry, reason, code);
        }
    }
    if let Some(callback) = callback {
        callback();
    }
}

fn restore_context_generations(shared: &PoolShared) -> (u64, u64) {
    let observations = shared
        .restore_observations
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    (observations.generation, observations.topology_generation)
}

fn observe_exact_restore(
    shared: &PoolShared,
    resource_id: &str,
    cmd: &WorkerCommand,
    expected: &[JournalEntry],
    presence: &MonitorPresence,
    target: Option<DisplayTarget>,
    generations: (u64, u64),
) {
    let key = &MonitorWorkerPool::key(resource_id);
    let Ok(readback) = read_exact_power(shared, key, cmd, resource_id) else {
        return;
    };
    let hash = resource_hash(resource_id);
    let (outcome, observation, observed) = match readback {
        Ok(VCP_POWER_ON) => ("verified_on", "readback", Some(VCP_POWER_ON)),
        Ok(value) => {
            let event = if target.is_some() {
                "ddc_restore_active_path_veto"
            } else {
                "ddc_restore_non_on_readback"
            };
            shared.logger.info(
                event,
                &[
                    ("resource_hash", FieldValue::Str(&hash)),
                    ("observed", FieldValue::U64(u64::from(value))),
                ],
            );
            return;
        }
        Err(_) if target.is_some() => ("resolved_by_active_path", "active_path", None),
        Err(_) => return,
    };
    let mut removed = Vec::new();
    if shared
        .journal
        .mutate_batch(
            |entries| {
                if entries.iter().any(|entry| {
                    entry.phase == EntryPhase::Relinquished
                        && resource_ids_equal(&entry.resource_id, resource_id)
                }) || !expected.iter().all(|entry| entries.contains(entry))
                {
                    return false;
                }
                // Refresh topology with the journal serialized, after the VCP read and before commit.
                let Ok(snapshot) = shared.discovery.enumerate() else {
                    return false;
                };
                let current = snapshot.find_monitor(resource_id);
                if !matches!(current, MonitorPresence::Present(_))
                    || current != *presence
                    || target.as_ref().is_some_and(|target| {
                        active_display_target(shared, &current).as_ref() != Some(target)
                    })
                {
                    return false;
                }
                let state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                if state.shutting_down
                    || state.slots.get(key).is_some_and(|slot| slot.in_flight)
                    || check_restore_preconditions(shared, &state, key, cmd).is_err()
                {
                    return false;
                }
                let observations = shared
                    .restore_observations
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                if (observations.generation, observations.topology_generation) != generations
                    || observations.remote_or_disconnected
                    || target.is_some()
                        && (observations.locked != Some(false)
                            || observations.display != Some(crate::events::DisplayState::On))
                {
                    return false;
                }
                entries.retain(|entry| {
                    let retire = expected.contains(entry)
                        && (observed.is_some() || entry.missing_since_utc.is_some());
                    if retire {
                        removed.push(entry.record_id.clone());
                    }
                    !retire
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
    for id in &removed {
        if expected
            .iter()
            .any(|entry| entry.record_id == *id && entry.missing_since_utc.is_some())
        {
            shared.logger.info(
                "recovery_device_found",
                &[
                    ("record_id", FieldValue::Str(id)),
                    ("resource_hash", FieldValue::Str(&hash)),
                ],
            );
        }
        let mut fields = vec![
            ("record_id", FieldValue::Str(id)),
            ("resource_hash", FieldValue::Str(&hash)),
            ("outcome", FieldValue::Str(outcome)),
            ("restore_path", FieldValue::Str("exact")),
            ("observation", FieldValue::Str(observation)),
        ];
        if let Some(value) = observed {
            fields.push(("observed", FieldValue::U64(u64::from(value))));
        }
        shared.logger.info("ddc_restore_outcome", &fields);
    }
    let unresolved = !recovery_entries(shared, resource_id).is_empty();
    let (callback, timer_callback) = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let Some(slot) = state
            .slots
            .get_mut(key)
            .filter(|slot| slot.generation == cmd.generation)
        else {
            return;
        };
        for id in &removed {
            slot.lost_records.remove(id);
            slot.unknown_records.remove(id);
        }
        if unresolved {
            return;
        }
        slot.followups = None;
        slot.latest_intent = None;
        (
            state.on_restore_succeeded.clone(),
            state.on_followups_changed.clone(),
        )
    };
    if let Some(callback) = callback {
        callback();
    }
    if let Some(callback) = timer_callback {
        callback();
    }
}
fn execute_restore_command(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
    intent: RestoreIntent,
    saw_present: &mut bool,
) {
    let timed = matches!(intent.followup, RestoreFollowup::Timed(..));
    let entries = recovery_entries(shared, resource_id);
    let (entries, verification_only) = if !matches!(intent.followup, RestoreFollowup::None) {
        followup_entries(shared, key, cmd, entries)
    } else {
        (entries, false)
    };
    let rhash = resource_hash(resource_id);
    let (mut prior_entries, mut unverified): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| entry.phase.authorizes_automatic_restore());
    let Some(first) = prior_entries.first().or_else(|| unverified.first()) else {
        shared.logger.info(
            "ddc_restore_skipped",
            &[
                ("resource_hash", FieldValue::Str(&rhash)),
                ("reason", FieldValue::Str("no_authorizing_record")),
            ],
        );
        // The Off this restore was queued for left no record, so the lock timer that asked for it
        // has to be armed again, as after a finished restore.
        let callback = shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .on_restore_succeeded
            .clone();
        if let Some(callback) = callback {
            callback();
        }
        return;
    };
    let primary_record = first.record_id.clone();
    let primary_record_id = primary_record.as_str();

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

    let return_only = intent.return_only || prior_entries.is_empty() || verification_only;
    let max_attempts = if return_only {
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
    let mut attempts_made: u32 = 0;
    let mut connector_allowed = !timed && !prior_entries.is_empty();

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
        let generations = restore_context_generations(shared);
        let (snapshot, outputs) = match shared.discovery.enumerate_for_restore() {
            Ok((s, outputs)) => {
                shared.publish_discovery(Ok(&s));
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
                if !record_missing(
                    shared,
                    key,
                    cmd,
                    restore_intents.as_mut().unwrap_or(&mut prior_entries),
                ) || !record_missing(shared, key, cmd, &mut unverified)
                {
                    return;
                }
                if return_only {
                    if timed && verification_only {
                        // A read reported for an absent interface is diagnostic evidence only.
                        let _ = read_exact_power(shared, key, cmd, resource_id);
                    }
                    schedule_restore_followups(shared, key, cmd, false);
                    return;
                }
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
                if return_only {
                    schedule_restore_followups(shared, key, cmd, false);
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
                schedule_restore_followups(shared, key, cmd, false);
                return;
            }
            presence @ MonitorPresence::Present(_) => {
                *saw_present = true;
                let expected: Vec<_> = restore_intents
                    .as_deref()
                    .unwrap_or(&prior_entries)
                    .iter()
                    .chain(&unverified)
                    .cloned()
                    .collect();
                record_present(shared, key, cmd, &expected);
                let at_lock_screen = matches!(
                    intent.followup,
                    RestoreFollowup::Schedule(auth) | RestoreFollowup::Timed(auth, _)
                        if auth.at_lock_screen
                );
                let target = if !at_lock_screen
                    && expected
                        .iter()
                        .any(|entry| entry.missing_since_utc.is_some())
                {
                    active_display_target(shared, &presence)
                } else {
                    None
                };
                if return_only || target.is_some() {
                    if hardware_attempted {
                        // Finish the previous native attempt before resolving from observations.
                        break;
                    }
                    observe_exact_restore(
                        shared,
                        resource_id,
                        cmd,
                        &expected,
                        &presence,
                        target,
                        generations,
                    );
                    schedule_restore_followups(shared, key, cmd, false);
                    return;
                }
                None
            }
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

        let Some(_permit) = shared
            .semaphore
            .acquire_restore(&*shared.clock, cmd.deadline_ms)
        else {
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

        // Another monitor's save may have failed while this one was listed or waited for the bus.
        if shared.journal.is_degraded() {
            shared.reconcile_degraded_journal();
        }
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
                    ..prior.clone()
                })
                .collect();
            // The console may have been lost since the check above. A record already marked
            // `relinquished` must not authorize a write again (ADR 0005 §1).
            let save = || {
                shared
                    .journal
                    .persist_intents_if(&intents, &shared.logger, |current| {
                        !current.iter().any(|entry| {
                            entry.phase == EntryPhase::Relinquished
                                && intents.iter().any(|i| i.record_id == entry.record_id)
                        })
                    })
            };
            let mut saved = save();
            if saved == Err(crate::journal::store::JournalWriteError::Degraded) {
                // Another monitor's save failed while this one waited its turn.
                shared.reconcile_degraded_journal();
                saved = save();
            }
            if saved != Ok(true) {
                let reason = if saved.is_err() {
                    "intent_persist_failed"
                } else {
                    "relinquished"
                };
                for entry in &prior_entries {
                    shared.logger.warn(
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
        schedule_restore_followups(shared, key, cmd, false);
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
            .acquire_restore(&*shared.clock, cmd.deadline_ms)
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
    let mut verification_only = false;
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
                verification_only = true;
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
                verification_only = true;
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
                verification_only = true;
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
            verification_only = true;
        }
    }
    if verification_only {
        schedule_restore_followups(shared, key, cmd, true);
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
                    .is_some_and(|followups| !followups.verification_only)
                {
                    slot.followups = None;
                }
                cb = state.on_restore_succeeded.clone();
            } else if cmd.generation < slot.generation
                && !slot.degraded
                && !shared.is_relinquished(key, Some(slot))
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

pub(super) fn mark_slot_degraded(shared: &PoolShared, key: &str) {
    let callback = {
        let mut state = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        // The coordinator may have saved the records since the failure, and then nothing would
        // ever clear this mark.
        if !shared.journal.is_degraded() {
            return;
        }
        let Some(slot) = state.slots.get_mut(key) else {
            return;
        };
        slot.degraded = true;
        if matches!(
            slot.pending.as_ref().map(|cmd| &cmd.intent),
            Some(WorkerIntent::Restore(_))
        ) {
            // The user came back during the failed save: the worker tries the save again first.
            return;
        }
        slot.pending = None;
        slot.followups
            .take()
            .and(state.on_followups_changed.clone())
    };
    if let Some(callback) = callback {
        callback();
    }
}
