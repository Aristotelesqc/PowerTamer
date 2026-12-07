use super::{
    DesiredIntent, FALLBACK_VERIFY_INTERVAL_MS, FALLBACK_VERIFY_MAX_READS,
    FALLBACK_VERIFY_WINDOW_MS, FollowupAuthorization, MonitorWorkerPool, NORMAL_DDC_MAX_ATTEMPTS,
    PoolShared, PoolState, RestoreFollowup, RestoreFollowups, RestoreIntent,
    SNAPSHOT_OUTPUTS_MAX_BYTES, SNAPSHOT_RECORD_ID_MAX_BYTES, WorkerCommand, WorkerIntent,
};
use crate::journal::model::{
    Confidence, EntryPhase, JournalEntry, MutationKind, Operation, PolicyLayer, resource_hash,
};
use crate::log::{FieldValue, Logger, push_json_string};
use crate::monitors::connection::{
    ConnectionEvidence, ConnectionQuery, ConnectorCandidate, evidence_for_instance,
    find_connector_candidate,
};
use crate::monitors::ddc::{DdcError, RestoreMonitor};
use crate::monitors::identity::{
    MonitorPresence, RawDisplayOutput, extract_edid_model_id, resource_ids_equal,
};
use crate::monitors::policy::{
    ControlMode, OffTrigger, PreCheckDecision, can_authorize_new_off, can_authorize_shared,
    evaluate_off_hardware_precheck,
};
use crate::monitors::quirks::{
    MonitorQuirk, VerificationOutcome, allows_protective_off, verify_off_readback,
    verify_restore_readback,
};
use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Arc;

pub(super) fn worker_loop(shared: &PoolShared, key: &str, resource_id: &str) {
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
    let connection = shared
        .discovery
        .connection_targets(ConnectionQuery::Instance(resource_id))
        .ok()
        .and_then(|targets| evidence_for_instance(&targets, resource_id));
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
        if let RestoreFollowup::Timed(authorization) = intent.followup {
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
        RestoreFollowup::Timed(authorization) if verification.is_some() => (authorization, true),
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
    let on = shared.ddc.get_vcp(resource_id, VCP_POWER_MODE) == Ok(VCP_POWER_ON);
    drop(permit);
    authorize()?;
    Ok(on)
}

fn resolve_observed_restore(
    shared: &PoolShared,
    key: &str,
    resource_id: &str,
    cmd: &WorkerCommand,
    expected: &[JournalEntry],
    already_on: bool,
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
    if already_on {
        shared.logger.info(
            "ddc_restore_already_on",
            &[("resource_hash", FieldValue::Str(&rhash))],
        );
    }
    for id in &removed {
        shared.logger.info(
            "ddc_restore_outcome",
            &[
                ("record_id", FieldValue::Str(id)),
                ("resource_hash", FieldValue::Str(&rhash)),
                ("outcome", FieldValue::Str("verified_on")),
                ("restore_path", FieldValue::Str("exact")),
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
    let timed = matches!(intent.followup, RestoreFollowup::Timed(_));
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
            if read_exact_on(shared, key, cmd, resource_id) == Ok(true) {
                resolve_observed_restore(shared, key, resource_id, cmd, &expected, false);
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
                    || intent.check_already_on && e.phase == EntryPhase::RestoreUnverified)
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
    let mut logged_found = false;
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
            MonitorPresence::Present(_) => {
                if !logged_found {
                    logged_found = true;
                    for entry in &prior_entries {
                        if entry.missing_since_utc.is_some() {
                            shared.logger.info(
                                "recovery_device_found",
                                &[
                                    ("record_id", FieldValue::Str(&entry.record_id)),
                                    ("resource_hash", FieldValue::Str(&rhash)),
                                ],
                            );
                        }
                    }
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
                    resolve_observed_restore(shared, key, resource_id, cmd, &expected, true);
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
                    missing_since_utc: None,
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
                        entry.missing_since_utc = None;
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
        if saw_missing && !missing_ids.is_empty() {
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
                if revert_restore_intents(shared, &restore_intents, &prior_entries).is_err() {
                    mark_slot_degraded(shared, key);
                    return;
                }
                verification = Some(prior_entries);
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
