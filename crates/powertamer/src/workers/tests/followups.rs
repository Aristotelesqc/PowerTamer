use super::*;

fn advance_followup(pool: &MonitorWorkerPool, delay_ms: u32) {
    assert_eq!(pool.next_restore_followup_delay(), Some(delay_ms));
    pool.shared.clock.sleep_ms(u64::from(delay_ms));
    pool.run_due_restore_followups();
    pool.wait_idle_for_test();
}

#[test]
fn terminal_check_is_retained_while_busy_and_bounded_if_the_worker_stalls() {
    for end in ["completion", "generation_change", "stall"] {
        let h = restore_fallback_harness(&format!("terminal_{end}"));
        let notifications = Arc::new(AtomicUsize::new(0));
        let callback_count = notifications.clone();
        h.pool.set_on_followups_changed(Arc::new(move || {
            callback_count.fetch_add(1, Ordering::SeqCst);
        }));
        h.discovery.set_outputs(vec![]);
        h.pool.request_restore_with_followups(false);
        h.pool.wait_idle_for_test();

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
        h.ddc.block_writes_for(MON_A);
        h.pool.shared.clock.sleep_ms(2_000);
        h.pool.run_due_restore_followups();
        h.ddc.wait_until_write_entered(MON_A);
        h.discovery.set_outputs(vec![]);

        h.pool.shared.clock.sleep_ms(3_000);
        h.pool.run_due_restore_followups();
        h.pool.shared.clock.sleep_ms(10_000);
        h.pool.run_due_restore_followups();
        let grace = super::super::TERMINAL_CHECK_GRACE_MS as u32;
        assert_eq!(h.pool.next_restore_followup_delay(), Some(grace));
        let rearm_count = notifications.load(Ordering::SeqCst);
        let generation =
            h.pool.shared.state.lock().unwrap().slots[&MonitorWorkerPool::key(MON_A)].generation;
        for _ in 0..4 {
            h.pool.request_restore_with_followups(false);
            h.pool.run_due_restore_followups();
            assert_eq!(h.pool.next_restore_followup_delay(), Some(grace));
        }
        assert_eq!(notifications.load(Ordering::SeqCst), rearm_count);
        assert_eq!(
            h.pool.shared.state.lock().unwrap().slots[&MonitorWorkerPool::key(MON_A)].generation,
            generation
        );
        match end {
            "generation_change" => h.pool.cancel_queued_writes(),
            "stall" => {
                h.pool.shared.clock.sleep_ms(u64::from(grace));
                h.pool.run_due_restore_followups();
                assert_eq!(h.pool.next_restore_followup_delay(), None);
                assert_eq!(
                    h.pool.tray_status().notices[0].kind,
                    crate::tray::MonitorAlertKind::Unknown
                );
            }
            _ => {}
        }
        h.ddc.release_writes_for(MON_A);
        h.pool.wait_idle_for_test();
        assert_eq!(h.pool.next_restore_followup_delay(), None);
        assert_eq!(h.ddc.write_count(), 2);
        assert_eq!(
            h.pool.tray_status().alerts.len(),
            usize::from(end == "completion")
        );
        assert_eq!(
            restore_log(&h).matches("terminal_check_timed_out").count(),
            usize::from(end == "stall")
        );
    }
}

#[test]
fn terminal_spawn_failure_reports_unknown_and_consumes_the_obligation() {
    let h = restore_fallback_harness("terminal_spawn_failure");
    h.discovery.set_outputs(vec![]);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    advance_followup(&h.pool, 2_000);
    advance_followup(&h.pool, 3_000);
    h.pool
        .shared
        .fail_worker_spawn
        .store(true, Ordering::SeqCst);
    advance_followup(&h.pool, 10_000);
    assert!(h.pool.is_slot_degraded(MON_A));
    assert_eq!(h.pool.next_restore_followup_delay(), None);
    assert!(h.pool.tray_status().alerts.is_empty());
    assert_eq!(
        h.pool.tray_status().notices[0].kind,
        crate::tray::MonitorAlertKind::Unknown
    );
    assert_eq!(h.ddc.write_count(), 1);
    assert!(restore_log(&h).contains(r#""outcome":"unknown","reason":"worker_spawn_failed""#));
}

#[test]
fn late_timer_dispatch_runs_the_terminal_offset_without_replaying_expired_offsets() {
    let h = restore_fallback_harness("terminal_late_timer");
    h.discovery.set_outputs(vec![]);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    h.pool.shared.clock.sleep_ms(15_000);
    h.pool.run_due_restore_followups();
    h.pool.wait_idle_for_test();
    assert_eq!(h.pool.next_restore_followup_delay(), None);
    assert_eq!(h.pool.tray_status().alerts.len(), 1);
    assert_eq!(h.ddc.write_count(), 1);
    assert_eq!(
        restore_log(&h)
            .matches(r#""event":"ddc_restore_missing_snapshot""#)
            .count(),
        4
    );
}

#[test]
fn stalled_initial_restore_reports_unknown_without_starting_more_writes() {
    let h = restore_fallback_harness("initial_restore_stall");
    h.ddc.block_writes_for(MON_A);
    h.pool.request_restore_with_followups(false);
    h.ddc.wait_until_write_entered(MON_A);
    let budget = super::super::INITIAL_RESTORE_BUDGET_MS;
    assert_eq!(h.pool.next_restore_followup_delay(), Some(budget as u32));
    h.pool.shared.clock.sleep_ms(budget);
    h.pool.run_due_restore_followups();
    assert_eq!(h.pool.next_restore_followup_delay(), None);
    assert_eq!(
        h.pool.tray_status().notices[0].kind,
        crate::tray::MonitorAlertKind::Unknown
    );
    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.write_count(), 2);
    assert_eq!(h.pool.next_restore_followup_delay(), None);
    assert!(h.pool.tray_status().alerts.is_empty());
    assert!(restore_log(&h).contains("initial_restore_timed_out"));
}

#[test]
fn unverified_monitor_disappears_and_returns_without_another_ddc_write() {
    use crate::tray::{
        Badge, MonitorAlertKind, Presentation, Refresh, TrayState, tests::FakeShell,
    };

    let h = restore_fallback_harness("unverified_dropout");
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            read_result_override: Some(Err(DdcError::DeviceNotFound)),
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    let record = h.journal.entries().remove(0);
    assert_eq!(record.phase, EntryPhase::RestoreUnverified);
    assert!(record.missing_since_utc.is_none());

    let presenter = Presentation::default();
    let shell = FakeShell::default();
    let tray = || TrayState::from_core(h.pool.tray_status(), false, false, true);
    assert_eq!(tray().badge, Badge::None);
    h.discovery.set_outputs(vec![]);
    advance_followup(&h.pool, 2_000);
    let missing = h.journal.entries().remove(0);
    assert_eq!(missing.record_id, record.record_id);
    assert_eq!(missing.phase, EntryPhase::RestoreUnverified);
    assert!(missing.missing_since_utc.is_some());
    advance_followup(&h.pool, 3_000);
    assert!(h.pool.tray_status().alerts.is_empty());
    advance_followup(&h.pool, 10_000);
    assert_eq!(h.pool.tray_status().alerts[0].kind, MonitorAlertKind::Lost);
    assert_eq!(tray().badge, Badge::Error);
    presenter.refresh(&shell, &h.logger, tray(), Refresh::StateChanged);
    assert_eq!(shell.balloon_ids.borrow().len(), 1);

    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
    h.discovery
        .set_connection_targets(vec![connector_target(r"\\.\DISPLAY1", MON_A)]);
    h.pool.on_display_change(Some(false), DisplayState::On);
    h.pool.wait_idle_for_test();
    presenter.refresh(&shell, &h.logger, tray(), Refresh::StateChanged);
    assert_eq!(shell.calls.borrow().last(), Some(&"hide"));
    assert_eq!(tray().badge, Badge::None);
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.ddc.write_count(), 2);
}

#[test]
fn terminal_discovery_failure_and_ambiguity_report_unknown_with_or_without_absence() {
    for had_absence in [false, true] {
        for ambiguous in [false, true] {
            let h =
                restore_fallback_harness(&format!("terminal_unknown_{had_absence}_{ambiguous}"));
            h.ddc.set_monitor(
                MON_A,
                FakeMonitorBehavior {
                    read_result_override: Some(Err(DdcError::DeviceNotFound)),
                    ..FakeMonitorBehavior::default()
                },
            );
            h.pool.request_restore_with_followups(false);
            h.pool.wait_idle_for_test();
            if had_absence {
                h.discovery.set_outputs(vec![]);
            }
            advance_followup(&h.pool, 2_000);
            advance_followup(&h.pool, 3_000);
            let before = h.journal.entries();
            assert_eq!(before[0].missing_since_utc.is_some(), had_absence);
            let reason = if ambiguous {
                h.discovery
                    .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 2, MON_A, 1)]);
                "ambiguous_identity"
            } else {
                h.discovery
                    .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
                h.discovery.set_enumerate_error(Some(31));
                "discovery_failed"
            };
            advance_followup(&h.pool, 10_000);
            assert_eq!(h.pool.next_restore_followup_delay(), None);
            let status = h.pool.tray_status();
            assert!(status.alerts.is_empty());
            assert_eq!(
                status.notices[0].kind,
                crate::tray::MonitorAlertKind::Unknown
            );
            assert_eq!(h.journal.entries(), before);
            assert_eq!(h.ddc.write_count(), 2);
            let log = restore_log(&h);
            let evidence = log
                .lines()
                .find(|line| line.contains(r#""outcome":"unknown""#))
                .unwrap();
            assert!(evidence.contains(&format!(r#""reason":"{reason}""#)));
            assert_eq!(evidence.contains("missing_since_utc"), had_absence);
        }
    }
}

#[test]
fn invalid_followup_index_does_not_log_or_panic() {
    use super::super::{
        FollowupAuthorization, RestoreFollowup, RestoreIntent, WorkerCommand, WorkerIntent,
    };

    let h = restore_fallback_harness("invalid_followup_index");
    let cmd = WorkerCommand {
        generation: 1,
        intent: WorkerIntent::Restore(RestoreIntent {
            return_only: false,
            followup: RestoreFollowup::Timed(
                FollowupAuthorization {
                    epoch: 0,
                    observation_generation: 0,
                    at_lock_screen: false,
                },
                usize::MAX,
            ),
        }),
        max_attempts: 1,
        deadline_ms: None,
    };
    super::super::worker::log_followup_read(&h.pool.shared, MON_A, &cmd, &Ok(1));
    assert!(!restore_log(&h).contains("ddc_restore_followup_read"));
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
    assert_eq!(notifications.load(Ordering::SeqCst), 2);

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
                .contains_key(&record_id)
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
                    read_result_override: Some(Err(DdcError::DeviceNotFound)),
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
    h.pool
        .observe_restore_context(Some(true), Some(DisplayState::On), false, false);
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
fn restore_unverified_keeps_off_suspended_and_names_the_reason() {
    let h = restore_fallback_harness("unverified_blocks_off");
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            read_result_override: Some(Err(DdcError::DeviceNotFound)),
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    let record = h.journal.entries().remove(0);
    assert_eq!(record.phase, EntryPhase::RestoreUnverified);
    let writes = h.ddc.write_count();

    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), writes, "no new Off write");
    assert_eq!(h.journal.entries(), vec![record], "the record stays");
    let log = restore_log(&h);
    assert!(
        log.lines()
            .any(|line| line.contains("ddc_off_skipped") && line.contains("restore_unverified")),
        "{log}"
    );
}

#[cfg(windows)]
#[test]
fn every_restore_command_ends_with_a_tray_status_refresh() {
    let h = restore_fallback_harness("restore_refreshes_tray");
    let refreshes = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = std::sync::Arc::clone(&refreshes);
    h.pool
        .set_on_tray_status_changed(std::sync::Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            read_result_override: Some(Err(DdcError::DeviceNotFound)),
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    assert!(refreshes.load(Ordering::SeqCst) > 0);
}

#[cfg(windows)]
#[test]
fn partial_retirement_refreshes_tray_and_keeps_the_remaining_loss() {
    use crate::tray::MonitorAlertKind;

    let h = restore_fallback_harness("partial_retirement_refreshes_tray");
    let first = h.journal.entries().remove(0);
    let second = JournalEntry {
        record_id: "unverified-restore".to_owned(),
        operation: Operation::Restore,
        phase: EntryPhase::RestoreUnverified,
        confidence: Confidence::Presumed,
        observed_state: None,
        ..first
    };
    h.journal.persist_outcome(second, &h.logger).unwrap();

    h.discovery.set_outputs(vec![]);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    for delay in [2_000, 3_000, 10_000] {
        advance_followup(&h.pool, delay);
    }
    let alerts = h.pool.tray_status().alerts;
    assert_eq!(alerts.len(), 2);
    assert!(
        alerts
            .iter()
            .all(|alert| alert.kind == MonitorAlertKind::Lost)
    );
    let second = h.journal.entries().remove(1);

    let refreshes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&refreshes);
    h.pool.set_on_tray_status_changed(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    // Connector read-back can retire the authorizing record. The original interface is
    // still missing, so the unverified record has no exact read-back to resolve it.
    expose_off_candidate(&h);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    assert!(restore_log(&h).contains(r#""outcome":"verified_fallback_transition""#));
    assert!(refreshes.load(Ordering::SeqCst) > 0);
    let alerts = h.pool.tray_status().alerts;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].kind, MonitorAlertKind::Lost);
    assert_eq!(alerts[0].record_id, second.record_id);
    assert_eq!(h.journal.entries(), [second]);
}

#[test]
fn off_reports_a_later_unverified_record_at_enqueue_and_in_the_worker() {
    use super::super::{NORMAL_DDC_MAX_ATTEMPTS, WorkerCommand, WorkerIntent, worker::worker_loop};
    use crate::monitors::quirks::lookup_quirk_in;

    let h = restore_fallback_harness("off_unverified_reason");
    let first = h.journal.entries().remove(0);
    let second = JournalEntry {
        record_id: "unverified-restore".to_owned(),
        resource_id: MON_A.to_ascii_lowercase(),
        operation: Operation::Restore,
        phase: EntryPhase::RestoreUnverified,
        confidence: Confidence::Presumed,
        observed_state: None,
        ..first.clone()
    };
    h.journal
        .persist_outcome(second.clone(), &h.logger)
        .unwrap();
    let trigger = OffTrigger::LockDeadline;
    h.pool.request_off_managed(trigger);
    h.pool.wait_idle_for_test();

    // Simulate an Off admitted before the RestoreUnverified record was persisted but run after it.
    let key = MonitorWorkerPool::key(MON_A);
    {
        let mut state = h.pool.shared.state.lock().unwrap();
        let slot = state.slots.get_mut(&key).unwrap();
        slot.pending = Some(WorkerCommand {
            generation: slot.generation,
            intent: WorkerIntent::Off {
                trigger,
                quirk: *lookup_quirk_in(QUIRKS_TABLE, "AUS2700").unwrap(),
            },
            max_attempts: NORMAL_DDC_MAX_ATTEMPTS,
            deadline_ms: None,
        });
    }
    worker_loop(&h.pool.shared, &key, MON_A);

    assert_eq!(h.ddc.write_count(), 1, "only the original Off write");
    assert_eq!(h.journal.entries(), [first, second]);
    let log = restore_log(&h);
    let skips: Vec<_> = log
        .lines()
        .filter(|line| line.contains(r#""event":"ddc_off_skipped""#))
        .collect();
    assert_eq!(skips.len(), 2, "{log}");
    assert!(
        skips
            .iter()
            .all(|line| line.contains(r#""reason":"restore_unverified""#)),
        "{skips:#?}"
    );
}
