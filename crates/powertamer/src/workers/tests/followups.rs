use super::*;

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
        let badge =
            || crate::tray::TrayState::from_core(h.pool.tray_status(), false, false, true).badge;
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
