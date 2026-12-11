use super::*;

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
