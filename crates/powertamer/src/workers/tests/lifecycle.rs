use super::*;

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
    // Fail all 4 outcome save attempts (intent succeeds, outcome fails with bounded retries).
    h.fs.queue_write_failures(&[false, true, true, true, true]);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();

    assert!(h.journal.is_degraded());
    assert!(h.pool.is_slot_degraded(MON_A));
    let entries = h.journal.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].phase, EntryPhase::Intent);

    // While saving continues to fail, conflicting restore write is still blocked.
    h.fs.set_fail_all_writes(true);
    let writes_before = h.ddc.write_count();
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.write_count(), writes_before);
    assert!(h.journal.is_degraded());
    assert!(h.pool.is_slot_degraded(MON_A));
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
    h.pool.wait_idle_for_test();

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
    let mon_c = r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0003#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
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
    let log_contents = std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log");
    assert!(log_contents.contains(r#""event":"ddc_off_attempt""#));
    assert!(log_contents.contains(r#""event":"ddc_off_outcome""#));
    assert!(log_contents.contains(r#""event":"recovery_device_missing""#));
    assert!(log_contents.contains(r#""event":"ddc_restore_skipped""#));
    assert!(log_contents.contains(r#""reason":"missing_after_retries""#));
    assert!(log_contents.contains(r#""event":"recovery_device_found""#));
    assert!(log_contents.contains(r#""event":"ddc_restore_retry_on_display_change""#));
    assert!(log_contents.contains(r#""observation":"readback","observed":1"#));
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
    let log_contents = std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log");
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
    let valid_doc = crate::journal::codec::serialize_journal(&crate::journal::model::JournalFile {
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
    assert_eq!(
        loser_pool.quit_restore().restoration,
        crate::quit::Restoration::Unavailable
    );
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
fn a_journal_that_was_set_aside_does_not_stop_protection() {
    let unreadable: [&[u8]; 2] = [b"{broken", b"{\xff\xfe"];
    for (index, contents) in unreadable.into_iter().enumerate() {
        let fs = FakeJournalFs::new();
        fs.seed_bytes(&PathBuf::from("journal").join("session-1.json"), contents);
        let h = make_harness_with_fs(
            &format!("set_aside_{index}"),
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
            fs,
        );
        assert!(!h.journal.is_degraded());
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::LockDeadline);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(
            h.fs.all_paths()
                .iter()
                .any(|path| { path.ends_with("session-1.json.corrupt-20240229T123456Z") })
        );
    }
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
    assert_eq!(
        loser_pool.quit_restore().restoration,
        crate::quit::Restoration::Unavailable
    );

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
    pool2.refresh_discovery_and_reconcile(Some(false), Some(DisplayState::On), true, Some(&live));
    pool2.wait_idle_for_test();

    assert!(fs.read_raw(&jdir.join("session-1.json")).is_none());
    assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(journal2.entries().is_empty());

    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn discovery_results_reach_the_registered_callback() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-discovery-callback-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(FakeJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
        monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
        ambiguous: Vec::new(),
    }));
    let journal = Arc::new(JournalWriter::open(
        gate.try_acquire().expect("gate free"),
        PathBuf::from("journal-discovery"),
        Some(1),
        fs,
        clock.clone(),
        &logger,
    ));
    let pool = MonitorWorkerPool::with_options(
        auth_console(1),
        journal,
        Arc::new(FakeDdcBackend::new()),
        discovery.clone(),
        clock,
        logger.clone(),
        DEFAULT_MAX_CONCURRENT_DDC,
        QUIRKS_TABLE,
        0,
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    pool.set_on_discovery(Arc::new(move |result| {
        sink.lock()
            .unwrap()
            .push(result.map(|(snapshot, details)| (snapshot.monitors.len(), details.len())));
    }));

    assert!(pool.refresh_discovery_only().is_ok());
    // The basic observation comes first; the details follow from the presentation worker.
    assert!(wait_until(|| seen.lock().unwrap().len() == 2));
    discovery.set_enumerate_error(Some(31));
    assert_eq!(pool.refresh_discovery_only(), Err(31));
    assert_eq!(*seen.lock().unwrap(), [Ok((1, 0)), Ok((1, 1)), Err(31)]);

    drop(pool);
    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

fn wait_until(condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    condition()
}

/// Details published so far, as `(monitor_name of the first monitor, resource id)`, plus a gate
/// that holds the first `describe` call until released.
struct BlockedDescribe {
    calls: Arc<AtomicUsize>,
    open: Arc<(Mutex<bool>, Condvar)>,
    published: Arc<Mutex<Vec<(String, usize)>>>,
}

fn details_named_after_interface(
    snapshot: &DiscoverySnapshot,
) -> Vec<crate::monitors::identity::MonitorDetails> {
    snapshot
        .monitors
        .iter()
        .map(|monitor| crate::monitors::identity::MonitorDetails {
            monitor_name: Some(monitor.resource_id.clone()),
            ..Default::default()
        })
        .collect()
}

impl BlockedDescribe {
    fn install(h: &Harness) -> Self {
        let this = Self {
            calls: Arc::new(AtomicUsize::new(0)),
            open: Arc::new((Mutex::new(false), Condvar::new())),
            published: Arc::new(Mutex::new(Vec::new())),
        };
        let (calls, open) = (this.calls.clone(), this.open.clone());
        h.discovery
            .set_describe_hook(Some(Arc::new(move |snapshot, sink| {
                // Only the first call blocks; later ones answer at once.
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    let (lock, cv) = &*open;
                    let mut released = lock.lock().unwrap();
                    while !*released {
                        released = cv.wait(released).unwrap();
                    }
                }
                sink.publish(details_named_after_interface(snapshot));
            })));
        let sink = this.published.clone();
        h.pool.set_on_discovery(Arc::new(move |result| {
            if let Ok((_, details)) = result {
                let name = details
                    .first()
                    .and_then(|d| d.monitor_name.clone())
                    .unwrap_or_default();
                sink.lock().unwrap().push((name, details.len()));
            }
        }));
        this
    }

    fn release(&self) {
        *self.open.0.lock().unwrap() = true;
        self.open.1.notify_all();
    }
}

#[test]
fn blocked_details_do_not_delay_discovery_or_shutdown() {
    let h = make_harness("blocked-details", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    let blocked = BlockedDescribe::install(&h);

    let started = Instant::now();
    assert!(h.pool.refresh_discovery_only().is_ok());
    assert!(wait_until(|| blocked.calls.load(Ordering::SeqCst) == 1));
    // The basic observation was published without details while describe is still blocked.
    assert_eq!(*blocked.published.lock().unwrap(), [(String::new(), 0)]);
    h.pool.shutdown_restore_bounded(500);
    assert!(started.elapsed() < Duration::from_secs(4));

    // Late details of a closed pool are never published.
    blocked.release();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(blocked.published.lock().unwrap().len(), 1);
    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn late_details_of_an_older_generation_never_overwrite_a_newer_one() {
    let h = make_harness("stale-details", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    let blocked = BlockedDescribe::install(&h);
    assert!(h.pool.refresh_discovery_only().is_ok());
    assert!(wait_until(|| blocked.calls.load(Ordering::SeqCst) == 1));

    // Unplug and replug under the same display name with another interface.
    h.discovery.set_snapshot(DiscoverySnapshot {
        monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_B)],
        ambiguous: Vec::new(),
    });
    assert!(h.pool.refresh_discovery_only().is_ok());
    blocked.release();
    assert!(wait_until(|| blocked
        .published
        .lock()
        .unwrap()
        .contains(&(MON_B.to_owned(), 1))));
    assert!(
        !blocked
            .published
            .lock()
            .unwrap()
            .iter()
            .any(|(name, _)| name == MON_A)
    );
    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn a_slow_source_adds_details_later_and_gives_way_to_a_new_observation() {
    let h = make_harness("stepped-details", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    let published = Arc::new(Mutex::new(Vec::new()));
    let names = published.clone();
    h.pool.set_on_discovery(Arc::new(move |result| {
        if let Ok((_, details)) = result
            && let Some(detail) = details.first()
        {
            names
                .lock()
                .unwrap()
                .push(detail.monitor_name.clone().unwrap_or_default());
        }
    }));
    let (reached, slow_source) = std::sync::mpsc::channel();
    let (gave_way, end_of_wait) = std::sync::mpsc::channel();
    let reads = AtomicUsize::new(0);
    h.discovery
        .set_describe_hook(Some(Arc::new(move |snapshot, sink| {
            let read = reads.fetch_add(1, Ordering::SeqCst);
            let named = |step: &str| {
                let mut details = details_named_after_interface(snapshot);
                details[0].monitor_name = Some(format!("{read} {step}"));
                details
            };
            sink.publish(named("fast"));
            if read == 0 {
                // A source that never answers: only a newer observation ends the wait.
                reached.send(()).unwrap();
                gave_way.send(wait_until(|| !sink.is_current())).unwrap();
            }
            sink.publish(named("slow"));
        })));
    assert!(h.pool.refresh_discovery_only().is_ok());
    slow_source.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(h.pool.refresh_discovery_only().is_ok());
    assert!(end_of_wait.recv_timeout(Duration::from_secs(10)).unwrap());
    let seen = || published.lock().unwrap().clone();
    assert!(wait_until(|| seen().contains(&"1 slow".to_owned())));
    let seen = seen();
    assert!(seen.contains(&"0 fast".to_owned()));
    assert_eq!(seen[seen.len() - 2..], ["1 fast", "1 slow"]);
    // What the stale read found too late is never published.
    assert!(!seen.contains(&"0 slow".to_owned()));
    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn a_discovery_failure_supersedes_pending_details() {
    let h = make_harness("failed-details", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    let blocked = BlockedDescribe::install(&h);
    assert!(h.pool.refresh_discovery_only().is_ok());
    assert!(wait_until(|| blocked.calls.load(Ordering::SeqCst) == 1));
    h.discovery.set_enumerate_error(Some(31));
    assert_eq!(h.pool.refresh_discovery_only(), Err(31));
    blocked.release();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(*blocked.published.lock().unwrap(), [(String::new(), 0)]);
    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn a_refresh_storm_coalesces_to_one_pending_details_request() {
    let h = make_harness("storm-details", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    let blocked = BlockedDescribe::install(&h);
    assert!(h.pool.refresh_discovery_only().is_ok());
    assert!(wait_until(|| blocked.calls.load(Ordering::SeqCst) == 1));
    for _ in 0..100 {
        assert!(h.pool.refresh_discovery_only().is_ok());
    }
    blocked.release();
    // One request in flight plus one coalesced latest request, never one per refresh.
    assert!(wait_until(|| blocked.published.lock().unwrap().len() == 102));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(blocked.calls.load(Ordering::SeqCst), 2);
    let enriched = blocked
        .published
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, len)| *len == 1)
        .count();
    assert_eq!(enriched, 1);
    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn transient_journal_degradation_recovers_and_restores_on_next_return() {
    let h = make_harness(
        "transient_degraded_recover",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    // Intent succeeds; all 4 outcome save attempts fail -> degraded.
    h.fs.queue_write_failures(&[false, true, true, true, true]);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();

    assert!(h.journal.is_degraded());
    assert!(h.pool.is_slot_degraded(MON_A));
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    assert_eq!(h.journal.entries().len(), 1);
    assert_eq!(h.journal.entries()[0].phase, EntryPhase::Intent);

    // Next return re-saves, clears degradation, and restores the monitor.
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();

    assert!(!h.journal.is_degraded());
    assert!(!h.pool.is_slot_degraded(MON_A));
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());

    h.logger.flush();
    let log_contents = std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log");
    assert!(log_contents.contains(r#""event":"journal_degraded_reconciled""#));

    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn persistent_save_failure_sends_zero_restore_writes_on_return() {
    let h = make_harness(
        "persistent_save_failure_blocks",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.fs.queue_write_failures(&[false, true, true, true, true]);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();

    assert!(h.journal.is_degraded());
    assert!(h.pool.is_slot_degraded(MON_A));
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    let writes_before = h.ddc.write_count();

    // Keep saving failing across the return event.
    h.fs.set_fail_all_writes(true);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();

    assert!(h.journal.is_degraded());
    assert!(h.pool.is_slot_degraded(MON_A));
    assert_eq!(h.ddc.write_count(), writes_before);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));

    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn unreadable_journal_at_startup_stays_permanently_blocked_on_return() {
    let fs = FakeJournalFs::new();
    fs.set_fail_reads(true);
    let h = make_harness_with_fs(
        "startup_unreadable_permanent",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
        fs,
    );
    assert!(h.journal.is_degraded());

    // Even after filesystem reads recover, permanent startup degradation never clears.
    h.fs.set_fail_reads(false);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();

    assert!(h.journal.is_degraded());
    assert!(!h.journal.try_reconcile_degraded(&h.logger));
    assert_eq!(h.ddc.write_count(), 0);

    let log_dir = h.log_dir.clone();
    drop(h);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn issue571_return_during_the_outcome_backoff_turns_the_monitor_on() {
    let h = make_harness(
        "issue571_return_in_backoff",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.fs.queue_write_failures(&[false, true, true, true, true]);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.ddc.current_vcp_0xd6(MON_A) != Some(5) {
        assert!(Instant::now() < deadline, "the Off was never written");
        std::thread::sleep(Duration::from_millis(1));
    }

    // The outcome is being saved again and again; the journal is not degraded yet.
    assert!(!h.journal.is_degraded());
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(!h.journal.is_degraded());
    assert!(!h.pool.is_slot_degraded(MON_A));
    assert!(h.journal.entries().is_empty());
}

#[test]
fn issue571_one_more_refused_save_at_the_return_does_not_leave_the_monitor_dark() {
    let h = make_harness(
        "issue571_reconcile_retries",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.fs.queue_write_failures(&[false, true, true, true, true]);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    assert!(h.journal.is_degraded());

    h.fs.queue_write_failures(&[true, false]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
}

#[test]
fn issue571_a_late_failure_mark_does_not_outlive_the_repaired_journal() {
    let h = make_harness(
        "issue571_late_mark",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();

    // The coordinator repaired the journal between the worker's failed save and its mark.
    assert!(!h.journal.is_degraded());
    crate::workers::worker::mark_slot_degraded(&h.pool.shared, &MonitorWorkerPool::key(MON_A));
    assert!(!h.pool.is_slot_degraded(MON_A));
}

/// B is off and recorded; A was just turned off and its outcome is refused for about a second.
fn off_with_one_outcome_being_retried(name: &str) -> Harness {
    let h = make_harness(
        name,
        &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_B);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(5));
    opt_in(&h.pool, MON_A);
    h.fs.queue_write_failures(&[false, true, true, true, true]);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    let deadline = Instant::now() + Duration::from_secs(5);
    // A's own outcome takes the refusals: B's restore must not use them up.
    while !h.fs.ops().iter().any(|op| op.starts_with("write_fail")) {
        assert!(Instant::now() < deadline, "the outcome was never refused");
        std::thread::sleep(Duration::from_millis(1));
    }
    h
}

#[test]
fn issue571_one_refused_outcome_never_leaves_another_monitor_dark_at_the_return() {
    // The two workers race for the journal, so one run alone proves little.
    let runs: Vec<_> = (0..8)
        .map(|run| {
            std::thread::spawn(move || {
                let h = off_with_one_outcome_being_retried(&format!("issue571_two_monitors_{run}"));
                h.pool.request_restore_owned(false);
                h.pool.wait_idle_for_test();
                assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
                assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));
            })
        })
        .collect();
    for run in runs {
        run.join().expect("both monitors on");
    }
}

#[test]
fn issue571_quit_during_the_outcome_backoff_turns_every_monitor_on() {
    let h = off_with_one_outcome_being_retried("issue571_quit_two_monitors");
    let outcome = h.pool.quit_restore_with_budget(8_000);
    assert_eq!(outcome.restoration, crate::quit::Restoration::Complete);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert_eq!(h.ddc.current_vcp_0xd6(MON_B), Some(1));
}

#[test]
fn issue571_one_refused_restore_intent_does_not_leave_the_monitor_dark() {
    let h = make_harness(
        "issue571_restore_intent_retries",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    h.fs.queue_write_failures(&[true]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
}
