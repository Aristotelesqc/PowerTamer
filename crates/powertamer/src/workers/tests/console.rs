//! Losing the console and holding it again (#523, ADR 0004 §2, ADR 0005 §1).
use super::shutdown::BlockingJournalFs;
use super::tray::recovery_test_record;
use super::*;

/// Another session holds the console.
const LOST: SessionAuth = SessionAuth {
    own_session_id: Some(1),
    active_console_session_id: Some(2),
    remote_or_disconnected: true,
    foreign_console_unreadable: false,
};

/// Windows gives no answer, as while a session is attached or detached.
const UNKNOWN: SessionAuth = SessionAuth {
    own_session_id: Some(1),
    active_console_session_id: None,
    remote_or_disconnected: false,
    foreign_console_unreadable: true,
};

fn one_monitor(name: &str) -> Harness {
    let h = make_harness(name, &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    opt_in(&h.pool, MON_A);
    h
}

/// Turns the managed monitors off at the lock deadline.
fn lock_off(h: &Harness) {
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.pool.wait_idle_for_test();
}

fn off_and_restored(h: &Harness) {
    lock_off(h);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert!(h.journal.entries().is_empty());
}

fn writes_to(h: &Harness, resource_id: &str) -> usize {
    h.ddc
        .calls()
        .iter()
        .filter(|call| call.kind == "set" && resource_ids_equal(&call.resource_id, resource_id))
        .count()
}

#[test]
fn protection_returns_with_the_console_for_a_monitor_already_handled_in_this_run() {
    let h = one_monitor("console_back");
    off_and_restored(&h);
    h.pool.update_auth(LOST);
    lock_off(&h);
    assert_eq!(writes_to(&h, MON_A), 2);
    assert!(h.pool.tray_status().readonly);

    h.pool.update_auth(auth_console(1));
    assert!(!h.pool.tray_status().readonly);
    assert_eq!(writes_to(&h, MON_A), 2);
    lock_off(&h);
    assert_eq!(writes_to(&h, MON_A), 3);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    assert!(restore_log(&h).contains(r#""event":"console_yield_lifted""#));
}

#[test]
fn a_relinquished_record_keeps_only_its_own_monitor_blocked() {
    let h = make_harness(
        "console_two_monitors",
        &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_B);
    off_and_restored(&h);
    h.pool.set_instance_settings(
        MON_B,
        MonitorInstanceSettings {
            opted_in: false,
            wake_at_lock_screen: true,
        },
    );
    opt_in(&h.pool, MON_A);
    lock_off(&h);
    opt_in(&h.pool, MON_B);

    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    let (a, b) = (writes_to(&h, MON_A), writes_to(&h, MON_B));
    h.pool.request_restore_owned(false);
    lock_off(&h);

    let entries = h.journal.entries();
    let a_record = entries
        .iter()
        .find(|entry| resource_ids_equal(&entry.resource_id, MON_A));
    assert_eq!(a_record.unwrap().phase, EntryPhase::Relinquished);
    assert_eq!(writes_to(&h, MON_A), a);
    assert_eq!(writes_to(&h, MON_B), b + 1);
    assert!(h.pool.tray_status().readonly);
}

#[test]
fn an_off_that_ends_after_the_return_stays_blocked_while_it_runs_and_by_its_record() {
    let h = one_monitor("console_late_off");
    h.ddc.block_writes_for(MON_A);
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.ddc.wait_until_write_entered(MON_A);
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    assert!(h.pool.tray_status().readonly);
    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();

    assert_eq!(h.journal.entries()[0].phase, EntryPhase::Relinquished);
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 1);
    assert_eq!(h.journal.entries().len(), 1);
}

#[test]
fn an_outcome_saved_after_the_loss_does_not_revive_the_record() {
    let h = one_monitor("console_outcome_after_loss");
    lock_off(&h);
    let outcome = h.journal.entries().remove(0);
    assert!(outcome.phase.authorizes_automatic_restore());

    // The worker chose this outcome before the loss and saves it after.
    h.pool.update_auth(LOST);
    h.journal.persist_outcome(outcome, &h.logger).unwrap();
    assert_eq!(h.journal.entries()[0].phase, EntryPhase::Relinquished);

    h.pool.update_auth(auth_console(1));
    h.pool.request_restore_owned(false);
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 1);
    assert_eq!(h.journal.entries().len(), 1);
}

#[test]
fn an_off_that_succeeded_keeps_its_record_even_if_the_monitor_still_reads_on() {
    let h = one_monitor("console_late_off_reads_on");
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            read_result_override: Some(Ok(VCP_POWER_ON)),
            ..FakeMonitorBehavior::default()
        },
    );
    h.ddc.block_writes_for(MON_A);
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.ddc.wait_until_write_entered(MON_A);
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();

    assert_eq!(h.journal.entries()[0].phase, EntryPhase::Relinquished);
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 1);
}

#[test]
fn an_off_that_failed_with_the_monitor_on_leaves_no_record_and_no_block() {
    let h = one_monitor("console_late_failed_off");
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            write_error: Some(DdcError::DeviceNotFound),
            ..FakeMonitorBehavior::default()
        },
    );
    h.ddc.block_writes_for(MON_A);
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.ddc.wait_until_write_entered(MON_A);
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();

    // The worker lifts the block itself: the console was back before it ended.
    assert!(h.journal.entries().is_empty());
    assert!(!h.pool.tray_status().readonly);
    h.ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
    lock_off(&h);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
}

#[test]
fn an_off_refused_before_its_first_command_leaves_no_record() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-console_never_sent-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(BlockingJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let journal = Arc::new(JournalWriter::open(
        gate.try_acquire().expect("acquire gate"),
        PathBuf::from("journal"),
        Some(1),
        fs.clone(),
        clock.clone(),
        &logger,
    ));
    let ddc = Arc::new(FakeDdcBackend::new());
    ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
    let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
        monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
        ambiguous: Vec::new(),
    }));
    let pool = MonitorWorkerPool::with_options(
        auth_console(1),
        journal.clone(),
        ddc.clone(),
        discovery,
        clock.clone(),
        logger.clone(),
        1,
        QUIRKS_TABLE,
        0,
    );
    let _ = pool.refresh_discovery_only();
    opt_in(&pool, MON_A);

    // Hold the only permit from the moment the intent is being saved, so that the console is lost
    // between the saved intent and the command.
    fs.arm_stall();
    pool.request_off_managed(OffTrigger::LockDeadline);
    fs.wait_entered();
    let permit = pool.shared.semaphore.acquire(&*clock, None);
    fs.release_all();
    let deadline = Instant::now() + Duration::from_secs(5);
    while journal.entries().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    pool.update_auth(LOST);
    assert_eq!(journal.entries()[0].phase, EntryPhase::Relinquished);
    drop(permit);
    pool.wait_idle_for_test();

    assert_eq!(ddc.write_count(), 0);
    assert!(journal.entries().is_empty());
    pool.update_auth(auth_console(1));
    assert!(!pool.tray_status().readonly);
    pool.request_off_managed(OffTrigger::LockDeadline);
    pool.wait_idle_for_test();
    assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(5));

    drop(pool);
    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn an_unverified_restore_can_be_resolved_after_the_return() {
    let h = one_monitor("console_unverified");
    // Read-back never works, so only the monitor's return can resolve the record.
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            read_result_override: Some(Err(DdcError::DeviceNotFound)),
            ..FakeMonitorBehavior::default()
        },
    );
    let mut record = recovery_test_record(&h, MON_A, EntryPhase::RestoreUnverified);
    record.missing_since_utc = Some(record.updated_at_utc.clone());
    h.journal
        .persist_outcomes(std::slice::from_ref(&record), &h.logger)
        .unwrap();
    // Gives the monitor a slot, as any reconciliation does.
    h.pool
        .refresh_discovery_and_reconcile(Some(true), Some(DisplayState::On), false, None);
    h.pool.wait_idle_for_test();
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));

    // Not lifted by a write: the record itself still refuses a new Off.
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 0);
    assert_eq!(h.journal.entries().len(), 1);

    h.discovery
        .set_connection_targets(vec![connector_target(r"\\.\DISPLAY1", MON_A)]);
    h.pool.on_display_change(Some(false), DisplayState::On);
    h.pool.wait_idle_for_test();
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.ddc.write_count(), 0);
    lock_off(&h);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
}

#[test]
fn an_unknown_console_keeps_the_block_until_a_verified_answer() {
    let h = one_monitor("console_unknown");
    off_and_restored(&h);
    h.pool.update_auth(LOST);
    h.pool.update_auth(UNKNOWN);
    lock_off(&h);
    h.pool.recheck_lost_console(|| UNKNOWN);
    lock_off(&h);
    h.pool.recheck_lost_console(|| LOST);
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 2);
    assert!(h.pool.console_lost());

    h.pool.recheck_lost_console(|| auth_console(1));
    assert!(!h.pool.console_lost());
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 3);
}

#[test]
fn a_recheck_never_sets_a_block() {
    let h = one_monitor("console_recheck");
    // Holding the console: nobody is asked.
    h.pool
        .recheck_lost_console(|| panic!("asked while this session holds the console"));

    // Lost, with a record that no yield has marked: another answer than "ours" leaves it alone.
    h.pool.update_auth(LOST);
    let owned = recovery_test_record(&h, MON_A, EntryPhase::Applied);
    h.journal
        .persist_outcomes(std::slice::from_ref(&owned), &h.logger)
        .unwrap();
    for auth in [UNKNOWN, LOST] {
        h.pool.recheck_lost_console(|| auth);
        assert_eq!(h.journal.entries(), std::slice::from_ref(&owned));
    }
}

#[test]
fn other_blocks_survive_the_return() {
    // Another cause for the yield.
    let h = one_monitor("console_other_cause");
    h.pool
        .yield_ownership_resource(MON_A, YieldCause::UserAction, false);
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 0);

    // A stream lease.
    let h = one_monitor("console_lease");
    off_and_restored(&h);
    h.pool.set_display_yield(true);
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 2);
    h.pool.set_display_yield(false);
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 3);

    // A worker that Windows refused to start.
    let h = one_monitor("console_degraded_slot");
    h.pool
        .shared
        .fail_worker_spawn
        .store(true, Ordering::SeqCst);
    lock_off(&h);
    assert!(h.pool.is_slot_degraded(MON_A));
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    let state = h.pool.shared.state.lock().unwrap();
    assert!(state.slots.values().all(|slot| slot.yielded.is_some()));
    drop(state);

    // A journal that could not save the loss.
    let h = one_monitor("console_degraded");
    lock_off(&h);
    h.fs.set_fail_all_writes(true);
    h.pool.update_auth(LOST);
    h.pool.update_auth(auth_console(1));
    assert!(h.journal.is_degraded());
    assert!(h.pool.tray_status().readonly);
    lock_off(&h);
    assert_eq!(h.ddc.write_count(), 1);
}
