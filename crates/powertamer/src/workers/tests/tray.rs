use super::*;

#[test]
fn return_restore_writes_to_exact_instance_and_verifies() {
    let h = restore_fallback_harness("tray_exact_restore");
    h.discovery.set_outputs(vec![
        raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0),
        raw_output(r"\\.\DISPLAY1", 1, MON_A, 1),
    ]);
    let initial_calls = h.ddc.calls().len();

    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();

    let calls = h.ddc.calls();
    let restore_calls = &calls[initial_calls..];
    assert_eq!(
        restore_calls
            .iter()
            .map(|call| (call.kind, call.value))
            .collect::<Vec<_>>(),
        [("set", Some(VCP_POWER_ON)), ("get", None)]
    );
    assert!(restore_calls.iter().all(|call| call.resource_id == MON_A));
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.pool.next_restore_followup_delay(), None);
}

#[test]
fn return_can_retry_connector_after_exact_followups_exhaust() {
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

    h.pool.request_restore_with_followups(false);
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

    // A new return can use the connector again and verify the transition.
    expose_off_candidate(&h);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(VCP_POWER_ON));
    assert_eq!(h.ddc.write_count(), 3);
    assert!(h.journal.entries().is_empty());
    assert!(restore_log(&h).contains(r#""outcome":"verified_fallback_transition""#));
}

#[test]
fn active_return_during_an_in_flight_restore_closes_without_another_write() {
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
            read_result_override: Some(Err(DdcError::DeviceNotFound)),
            ..FakeMonitorBehavior::default()
        },
    );
    let initial_calls = h.ddc.calls().len();
    h.ddc.block_writes_for(MON_A);
    h.pool.shared.clock.sleep_ms(2_000);
    h.pool.run_due_restore_followups();
    h.ddc.wait_until_write_entered(MON_A);
    h.discovery
        .set_connection_targets(vec![connector_target(r"\\.\DISPLAY1", MON_A)]);
    h.pool.on_display_change(Some(false), DisplayState::On);
    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();

    let calls = h.ddc.calls();
    assert_eq!(
        calls[initial_calls..]
            .iter()
            .map(|call| call.kind)
            .collect::<Vec<_>>(),
        ["set", "get", "get"]
    );
    assert_eq!(h.ddc.max_concurrent_observed(), 1);
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.pool.next_restore_followup_delay(), None);
    let log = restore_log(&h);
    assert!(log.contains(r#""outcome":"restore_unverified""#));
    assert!(log.contains(r#""observation":"active_path""#));
}

#[test]
fn return_restore_refuses_persisted_ownership_conflict_before_reconciliation() {
    let h = make_harness(
        "tray_ownership_conflict",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    let owned = recovery_test_record(&h, MON_A, EntryPhase::Applied);
    let unverified = recovery_test_record(&h, MON_A, EntryPhase::RestoreUnverified);
    let conflict = recovery_test_record(&h, &MON_A.to_ascii_lowercase(), EntryPhase::Relinquished);
    h.journal
        .persist_outcomes(&[owned, unverified, conflict], &h.logger)
        .unwrap();
    let prior = h.journal.entries();

    let status = h.pool.tray_status();
    assert!(status.readonly);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();

    assert!(h.ddc.calls().is_empty());
    assert_eq!(h.journal.entries(), prior);
    assert_eq!(h.pool.next_restore_followup_delay(), None);
    assert!(restore_log(&h).contains(r#""reason":"relinquished""#));
}

#[test]
fn reconciliation_resolves_confirmed_on_without_writing_unverified_records() {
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
    h.pool
        .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
    h.pool.wait_idle_for_test();
    assert_eq!(h.journal.entries(), [unverified]);
    assert_eq!(h.ddc.write_count(), 0);

    h.ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
    h.pool
        .refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), false, None);
    h.pool.wait_idle_for_test();
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.ddc.write_count(), 0);
}

#[test]
fn tray_reports_display_yield_journal_degradation_and_foreign_console() {
    let h = make_harness(
        "tray_availability",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    let record = recovery_test_record(&h, MON_A, EntryPhase::Applied);
    h.journal.persist_outcome(record, &h.logger).unwrap();
    h.pool.set_display_yield(true);
    let yielded = h.pool.tray_status();
    assert!(yielded.readonly);
    h.pool.set_display_yield(false);
    h.journal.mark_degraded();
    let degraded = h.pool.tray_status();
    assert!(degraded.journal_degraded);
    h.pool.update_auth(SessionAuth {
        active_console_session_id: Some(2),
        ..auth_console(1)
    });
    assert!(h.pool.tray_status().readonly);
    assert_eq!(h.ddc.write_count(), 0);
}

pub(super) fn recovery_test_record(h: &Harness, resource: &str, phase: EntryPhase) -> JournalEntry {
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
fn active_path_retirement_uses_exact_fresh_authorized_evidence_and_is_durable() {
    for scenario in [
        "unreadable",
        "on",
        "non_on",
        "unrelated_connector",
        "topology",
        "topology_event",
        "session",
        "generation",
        "lineage",
        "write_failure",
    ] {
        let h = make_harness(
            &format!("active_path_{scenario}"),
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        let mut record = recovery_test_record(&h, MON_A, EntryPhase::RestoreUnverified);
        record.missing_since_utc = Some(record.updated_at_utc.clone());
        h.journal
            .persist_outcome(record.clone(), &h.logger)
            .unwrap();
        let connection_id = if scenario == "unrelated_connector" {
            MON_B
        } else {
            MON_A
        };
        h.discovery
            .set_connection_targets(vec![connector_target(r"\\.\DISPLAY1", connection_id)]);
        let readback = match scenario {
            "on" => Ok(VCP_POWER_ON),
            "non_on" => Ok(4),
            _ => Err(DdcError::DeviceNotFound),
        };
        h.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                read_result_override: Some(readback),
                ..FakeMonitorBehavior::default()
            },
        );
        let pool = MonitorWorkerPool {
            shared: h.pool.shared.clone(),
        };
        let discovery = h.discovery.clone();
        let logger = h.logger.clone();
        let journal = h.journal.clone();
        let fs = h.fs.clone();
        h.ddc.before_next_read(Box::new(move || match scenario {
            "topology" => {
                let mut replacement = connector_target(r"\\.\DISPLAY1", MON_A);
                replacement.target_id += 1;
                discovery.set_connection_targets(vec![replacement]);
            }
            "topology_event" => pool.observe_topology_change(),
            "session" => {
                pool.observe_restore_context(Some(true), Some(DisplayState::On), false, false)
            }
            "generation" => pool.cancel_queued_writes(),
            "lineage" => journal
                .mutate_batch(
                    |entries| {
                        entries[0].generation += 1;
                        true
                    },
                    &logger,
                )
                .unwrap(),
            "write_failure" => fs.queue_write_failures(&[true]),
            _ => {}
        }));

        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.write_count(), 0, "{scenario}");
        let log = restore_log(&h);
        let retired = log
            .lines()
            .find(|line| line.contains(r#""event":"ddc_restore_outcome""#));
        match scenario {
            "unreadable" => {
                assert!(h.journal.entries().is_empty());
                let retired = retired.unwrap();
                assert!(retired.contains(r#""outcome":"resolved_by_active_path""#));
                assert!(!retired.contains(r#""observed":"#));
            }
            "on" => {
                assert!(h.journal.entries().is_empty());
                assert!(retired.unwrap().contains(r#""outcome":"verified_on","restore_path":"exact","observation":"readback","observed":1"#));
            }
            _ => {
                assert!(retired.is_none(), "{scenario}");
                let mut expected = record;
                if scenario == "lineage" {
                    expected.generation += 1;
                }
                assert_eq!(h.journal.entries(), [expected], "{scenario}");
            }
        }
        if scenario == "non_on" {
            let veto = log
                .lines()
                .find(|line| line.contains("ddc_restore_active_path_veto"))
                .unwrap();
            assert!(veto.contains(r#""observed":4"#));
        }
        if scenario == "write_failure" {
            assert!(h.journal.is_degraded());
            assert!(h.pool.is_slot_degraded(MON_A));
        }
    }
}

#[test]
fn unresolved_phases_block_off_at_admission_and_if_a_lineage_arrives_after_admission() {
    for phase in [EntryPhase::RestoreUnverified, EntryPhase::RecoveryOnly] {
        for queued_first in [false, true] {
            let h = make_harness(
                &format!("block_off_{}_{}", phase.as_str(), queued_first),
                &[(r"\\.\DISPLAY1", MON_A)],
                QUIRKS_TABLE,
            );
            opt_in(&h.pool, MON_A);
            let record = recovery_test_record(&h, MON_A, phase);
            if queued_first {
                let journal = h.journal.clone();
                let logger = h.logger.clone();
                let record = record.clone();
                h.ddc.before_next_read(Box::new(move || {
                    journal.persist_outcome(record, &logger).unwrap()
                }));
            } else {
                h.journal
                    .persist_outcome(record.clone(), &h.logger)
                    .unwrap();
                assert!(!h.pool.has_managed_monitor_to_turn_off());
            }
            h.pool.request_off_managed(OffTrigger::DisplayOff);
            h.pool.wait_idle_for_test();
            assert_eq!(h.journal.entries(), [record]);
            assert_eq!(h.ddc.write_count(), 0);
            assert_eq!(h.ddc.calls().len(), usize::from(queued_first));
        }
    }
}

#[test]
fn startup_reestablishes_a_lost_incident_from_the_reopened_journal() {
    let h = restore_fallback_harness("lost_restart");
    h.discovery.set_outputs(vec![]);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    for delay in [2_000, 3_000, 10_000] {
        h.pool.shared.clock.sleep_ms(delay);
        h.pool.run_due_restore_followups();
        h.pool.wait_idle_for_test();
    }
    let incident = h.pool.tray_status().alerts.remove(0);
    let journal_dir = h.journal.journal_dir().to_owned();
    let prior = h.journal.entries();
    let (gate, fs, clock) = (h._gate.clone(), h.fs.clone(), h.journal.clock().clone());
    let (discovery, ddc) = (h.discovery.clone(), h.ddc.clone());
    drop(h);

    let logger = Arc::new(Logger::open_or_degraded(None));
    let journal = Arc::new(JournalWriter::open(
        gate.try_acquire().expect("restart should acquire the gate"),
        journal_dir,
        Some(1),
        fs,
        clock.clone(),
        &logger,
    ));
    assert_eq!(journal.entries(), prior);
    let pool = MonitorWorkerPool::new(
        auth_console(1),
        journal.clone(),
        ddc.clone(),
        discovery.clone(),
        clock.clone(),
        logger.clone(),
    );
    pool.observe_restore_context(Some(false), Some(DisplayState::On), false, false);
    pool.refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), true, None);
    pool.wait_idle_for_test();
    assert!(pool.tray_status().alerts.is_empty());
    for delay in [2_000, 3_000, 10_000] {
        clock.sleep_ms(delay);
        pool.run_due_restore_followups();
        pool.wait_idle_for_test();
    }
    let status = pool.tray_status();
    assert_eq!(status.alerts, [incident]);
    assert_eq!(
        crate::tray::TrayState::from_core(status, false, false, false).badge,
        crate::tray::Badge::Error
    );
    assert_eq!(
        journal.entries()[0].missing_since_utc,
        prior[0].missing_since_utc
    );
    assert_eq!(ddc.write_count(), 1);
}

#[test]
fn lost_alerts_sort_by_exhaustion_then_exact_identity() {
    let h = make_harness("lost_ordering", &[], QUIRKS_TABLE);
    let mut a = recovery_test_record(&h, MON_A, EntryPhase::RecoveryOnly);
    let mut b = recovery_test_record(&h, MON_B, EntryPhase::RestoreUnverified);
    a.record_id = "second-id".into();
    b.record_id = "first-id".into();
    a.missing_since_utc = Some(a.updated_at_utc.clone());
    b.missing_since_utc = Some(b.updated_at_utc.clone());
    h.journal
        .persist_outcomes(&[b.clone(), a.clone()], &h.logger)
        .unwrap();

    let sorted = || {
        h.pool
            .tray_status()
            .alerts
            .into_iter()
            .map(|alert| alert.record_id)
            .collect::<Vec<_>>()
    };
    let exhaust_at = |a_time, b_time| {
        let mut state = h.pool.shared.state.lock().unwrap();
        for (entry, time) in [(&a, a_time), (&b, b_time)] {
            let slot = state
                .slots
                .entry(MonitorWorkerPool::key(&entry.resource_id))
                .or_default();
            slot.lost_records.insert(entry.record_id.clone(), time);
        }
    };
    exhaust_at(20, 10);
    assert_eq!(sorted(), [b.record_id.clone(), a.record_id.clone()]);
    exhaust_at(20, 20);
    assert_eq!(sorted(), [a.record_id, b.record_id]);
}
