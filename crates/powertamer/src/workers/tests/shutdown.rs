use super::*;

#[test]
fn case_20_shutdown_deadline_with_blocked_worker_returns_bounded_and_keeps_durable_record() {
    let h = make_harness("case20", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    assert_eq!(h.journal.entries().len(), 1);

    // Block restore SetVCPFeature so shutdown hits its deadline.
    h.ddc.block_writes_for(MON_A);
    let t0 = Instant::now();
    h.pool.shutdown_restore_bounded(60);
    let elapsed = t0.elapsed();

    assert!(elapsed < Duration::from_millis(500));
    // Unresolved record survives durably on disk!
    let on_disk =
        h.fs.read_raw(&PathBuf::from("journal").join("session-1.json"))
            .expect("journal file");
    let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
    assert_eq!(parsed.entries.len(), 1);

    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();
}

#[test]
fn shutdown_never_writes_while_display_yielded() {
    let h = make_harness("shutdown_yield", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();

    let writes_before = h.ddc.write_count();
    h.pool.set_display_yield(true);
    h.pool.shutdown_restore_bounded(100);
    assert_eq!(h.ddc.write_count(), writes_before);
    assert_eq!(h.journal.entries().len(), 1);
}

#[test]
fn issue572_nothing_is_queued_once_the_coordinator_is_abandoned_at_exit() {
    let h = make_harness(
        "issue572_abandoned_admission",
        &[(r"\\.\DISPLAY1", MON_A), (r"\\.\DISPLAY2", MON_B)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    opt_in(&h.pool, MON_B);
    let writes = h.ddc.write_count();
    let records = h.journal.entries();
    assert_eq!(records.len(), 1);

    // What a job can still run when its blocked Windows call returns after the exit gave up on it.
    // Each call is given time to act: a later Off would cancel a queued restore and hide it.
    h.pool.abandon_coordinator();
    h.pool.request_restore_with_followups(false);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    h.pool.on_display_change(Some(false), DisplayState::On);
    h.pool.wait_idle_for_test();
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), writes);
    assert_eq!(h.journal.entries(), records);
}

pub(super) struct BlockingJournalFs {
    inner: FakeJournalFs,
    stall_writes: std::sync::atomic::AtomicBool,
    entered: Mutex<bool>,
    cv: Condvar,
    released: std::sync::atomic::AtomicBool,
}

impl BlockingJournalFs {
    pub(super) fn new() -> Self {
        Self {
            inner: FakeJournalFs::new(),
            stall_writes: std::sync::atomic::AtomicBool::new(false),
            entered: Mutex::new(false),
            cv: Condvar::new(),
            released: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub(super) fn arm_stall(&self) {
        self.stall_writes.store(true, Ordering::SeqCst);
    }

    pub(super) fn wait_entered(&self) {
        let mut g = self.entered.lock().unwrap_or_else(|p| p.into_inner());
        while !*g {
            g = self.cv.wait(g).unwrap_or_else(|p| p.into_inner());
        }
    }

    pub(super) fn release_all(&self) {
        self.released.store(true, Ordering::SeqCst);
        self.stall_writes.store(false, Ordering::SeqCst);
        self.cv.notify_all();
    }
}

impl crate::journal::store::JournalFs for BlockingJournalFs {
    fn ensure_dir(&self, dir: &std::path::Path) -> std::io::Result<()> {
        self.inner.ensure_dir(dir)
    }

    fn read_to_string(&self, path: &std::path::Path) -> std::io::Result<Option<String>> {
        self.inner.read_to_string(path)
    }

    fn list_session_files(
        &self,
        dir: &std::path::Path,
    ) -> std::io::Result<Vec<crate::journal::store::SessionFileEntry>> {
        self.inner.list_session_files(dir)
    }

    fn list_set_aside_files(
        &self,
        dir: &std::path::Path,
    ) -> std::io::Result<Vec<crate::journal::store::SetAsideFile>> {
        self.inner.list_set_aside_files(dir)
    }

    fn write_atomic_replace(
        &self,
        target: &std::path::Path,
        tmp: &std::path::Path,
        contents: &[u8],
    ) -> std::io::Result<()> {
        if self.stall_writes.load(Ordering::SeqCst) {
            let mut g = self.entered.lock().unwrap_or_else(|p| p.into_inner());
            *g = true;
            self.cv.notify_all();
            while !self.released.load(Ordering::SeqCst) {
                g = self.cv.wait(g).unwrap_or_else(|p| p.into_inner());
            }
        }
        self.inner.write_atomic_replace(target, tmp, contents)
    }

    fn quarantine_file(&self, src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
        self.inner.quarantine_file(src, dst)
    }

    fn remove_file_if_exists(&self, path: &std::path::Path) -> std::io::Result<()> {
        self.inner.remove_file_if_exists(path)
    }
}

#[test]
fn issue36_shutdown_bounded_with_stalled_journal_returns_promptly_and_keeps_record() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-issue36_stalled_journal-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(BlockingJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let lease = gate.try_acquire().expect("acquire gate");
    let jdir = PathBuf::from("journal");
    let journal = Arc::new(JournalWriter::open(
        lease,
        jdir.clone(),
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
        ddc,
        discovery,
        clock,
        logger.clone(),
        DEFAULT_MAX_CONCURRENT_DDC,
        QUIRKS_TABLE,
        0,
    );
    let _ = pool.refresh_discovery_only();
    opt_in(&pool, MON_A);
    pool.request_off_managed(OffTrigger::DisplayOff);
    pool.wait_idle_for_test();
    assert_eq!(journal.entries().len(), 1);

    // Stall io_lock inside a background journal write so restore's persist_intents blocks.
    fs.arm_stall();
    let bg_journal = Arc::clone(&journal);
    let bg_logger = Arc::clone(&logger);
    let bg_entry = JournalEntry {
        record_id: "rec-unrelated-bg".to_string(),
        resource_id: MON_B.to_string(),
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
    let bg_handle = std::thread::spawn(move || {
        let _ = bg_journal.persist_intent(bg_entry, &bg_logger);
    });
    fs.wait_entered();

    let t0 = Instant::now();
    pool.shutdown_restore_bounded(150);
    let elapsed = t0.elapsed();
    assert!(elapsed < Duration::from_millis(750), "elapsed: {elapsed:?}");

    // Unresolved Off record for MON_A survived intact on disk.
    let on_disk = fs
        .inner
        .read_raw(&jdir.join("session-1.json"))
        .expect("on disk");
    let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
    assert!(
        parsed
            .entries
            .iter()
            .any(|e| e.resource_id.eq_ignore_ascii_case(MON_A))
    );

    fs.release_all();
    bg_handle.join().expect("join bg writer");
    pool.wait_idle_for_test();
    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn issue36_shutdown_bounded_with_blocked_ddc_and_exhausted_semaphore_spawns_no_duplicate_workers() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-issue36_exhausted_sem-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(FakeJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let lease = gate.try_acquire().expect("acquire gate");
    let jdir = PathBuf::from("journal");
    let journal = Arc::new(JournalWriter::open(
        lease,
        jdir.clone(),
        Some(1),
        fs.clone(),
        clock.clone(),
        &logger,
    ));
    let ddc = Arc::new(FakeDdcBackend::new());
    ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
    ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
    let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
        monitors: vec![
            FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
            FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
        ],
        ambiguous: Vec::new(),
    }));

    // Concurrency limit = 1 so blocking MON_A exhausts the global DDC semaphore.
    let pool = MonitorWorkerPool::with_options(
        auth_console(1),
        journal.clone(),
        ddc.clone(),
        discovery,
        clock,
        logger.clone(),
        1,
        QUIRKS_TABLE,
        0,
    );
    let _ = pool.refresh_discovery_only();
    pool.set_instance_settings(
        MON_A,
        MonitorInstanceSettings {
            opted_in: true,
            wake_at_lock_screen: true,
        },
    );
    pool.set_instance_settings(
        MON_B,
        MonitorInstanceSettings {
            opted_in: true,
            wake_at_lock_screen: false,
        },
    );
    pool.request_off_managed(OffTrigger::DisplayOff);
    pool.wait_idle_for_test();
    assert_eq!(journal.entries().len(), 2);

    // Hold the sole semaphore permit inside MON_A's restore worker; MON_B remains idle.
    ddc.block_writes_for(MON_A);
    pool.request_restore_owned(true);
    ddc.wait_until_write_entered(MON_A);
    assert!(pool.is_worker_running(MON_A));
    assert!(!pool.is_worker_running(MON_B));

    let t0 = Instant::now();
    pool.shutdown_restore_bounded(150);
    let elapsed = t0.elapsed();
    assert!(elapsed < Duration::from_millis(750), "elapsed: {elapsed:?}");

    assert_eq!(ddc.max_concurrent_observed(), 1);
    let on_disk = fs.read_raw(&jdir.join("session-1.json")).expect("on disk");
    let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
    assert_eq!(parsed.entries.len(), 2);

    ddc.release_writes_for(MON_A);
    pool.wait_idle_for_test();
    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn issue36_shutdown_bounded_does_not_deadlock_when_logger_or_state_lock_is_contended() {
    use std::sync::Barrier;

    // 1. Contended logger lock: shutdown uses try_info / try_warn and returns immediately.
    let h1 = make_harness(
        "issue36_contended_log",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h1.pool, MON_A);
    h1.pool.request_off_managed(OffTrigger::DisplayOff);
    h1.pool.wait_idle_for_test();
    h1.pool.set_display_yield(true);

    {
        let _held_log = h1.logger.lock_for_test();
        let t0 = Instant::now();
        h1.pool.shutdown_restore_bounded(150);
        assert!(t0.elapsed() < Duration::from_millis(300));
    }

    // 2. Held pool state lock: lock_state_until bounds wait by budget_ms without deadlocking.
    let h2 = Arc::new(make_harness(
        "issue36_contended_state",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    ));
    let entered = Arc::new(Barrier::new(2));
    let h2_bg = Arc::clone(&h2);
    let entered_bg = Arc::clone(&entered);
    let holder = std::thread::spawn(move || {
        let _guard = h2_bg
            .pool
            .shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        entered_bg.wait();
        std::thread::sleep(Duration::from_millis(250));
    });

    entered.wait();
    let t0 = Instant::now();
    h2.pool.shutdown_restore_bounded(150);
    let elapsed = t0.elapsed();
    assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");
    holder.join().expect("join state holder");
}

#[test]
fn pr92_inflight_off_completing_inside_shutdown_budget_chains_authorized_restore() {
    let h = make_harness(
        "pr92_late_off_inside",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);

    h.ddc.block_writes_for(MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.ddc.wait_until_write_entered(MON_A);
    assert!(h.pool.is_worker_running(MON_A));

    let ddc_bg = Arc::clone(&h.ddc);
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        ddc_bg.release_writes_for(MON_A);
    });

    let t0 = Instant::now();
    h.pool.shutdown_restore_bounded(1_500);
    let elapsed = t0.elapsed();
    releaser.join().expect("join releaser");

    assert!(
        elapsed < Duration::from_millis(1_000),
        "elapsed: {elapsed:?}"
    );
    // Single serialized worker executed Off (5) then chained Restore (1) with no duplicate worker.
    assert_eq!(h.ddc.max_concurrent_observed(), 1);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());
    let sets: Vec<Option<u32>> = h
        .ddc
        .calls()
        .into_iter()
        .filter(|c| c.kind == "set")
        .map(|c| c.value)
        .collect();
    assert_eq!(sets, vec![Some(5), Some(1)]);
}

#[test]
fn pr92_inflight_off_completing_outside_shutdown_budget_skips_post_deadline_restore() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-pr92_late_off_outside-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(FakeJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let lease = gate.try_acquire().expect("acquire gate");
    let jdir = PathBuf::from("journal");
    let journal = Arc::new(JournalWriter::open(
        lease,
        jdir.clone(),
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
        DEFAULT_MAX_CONCURRENT_DDC,
        QUIRKS_TABLE,
        0,
    );
    let _ = pool.refresh_discovery_only();
    opt_in(&pool, MON_A);

    ddc.block_writes_for(MON_A);
    pool.request_off_managed(OffTrigger::DisplayOff);
    ddc.wait_until_write_entered(MON_A);

    let t0 = Instant::now();
    pool.shutdown_restore_bounded(100);
    let elapsed = t0.elapsed();
    assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");

    // Advance clock past the 100 ms shutdown deadline before releasing the blocked Off call.
    clock.advance_ms(150);
    ddc.release_writes_for(MON_A);
    pool.wait_idle_for_test();

    // Only the already-in-flight Off (5) ran; zero post-deadline SetVCPFeature restore calls.
    let sets: Vec<Option<u32>> = ddc
        .calls()
        .into_iter()
        .filter(|c| c.kind == "set")
        .map(|c| c.value)
        .collect();
    assert_eq!(sets, vec![Some(5)]);
    assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(5));

    let on_disk = fs.read_raw(&jdir.join("session-1.json")).expect("on disk");
    let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(parsed.entries[0].operation, Operation::Off);

    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn pr92_worker_stalled_in_persist_intent_for_off_returns_bounded_without_duplicate_worker() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-pr92_stalled_off_intent-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(BlockingJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let lease = gate.try_acquire().expect("acquire gate");
    let jdir = PathBuf::from("journal");
    let journal = Arc::new(JournalWriter::open(
        lease,
        jdir.clone(),
        Some(1),
        fs.clone(),
        clock.clone(),
        &logger,
    ));
    let ddc = Arc::new(FakeDdcBackend::new());
    ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
    ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
    let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
        monitors: vec![
            FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
            FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
        ],
        ambiguous: Vec::new(),
    }));
    let pool = MonitorWorkerPool::with_options(
        auth_console(1),
        journal.clone(),
        ddc.clone(),
        discovery,
        clock.clone(),
        logger.clone(),
        DEFAULT_MAX_CONCURRENT_DDC,
        QUIRKS_TABLE,
        0,
    );
    let _ = pool.refresh_discovery_only();

    // Seed MON_B as already owned-off, then start Off on MON_A whose persist_intent stalls.
    opt_in(&pool, MON_B);
    pool.request_off_managed(OffTrigger::DisplayOff);
    pool.wait_idle_for_test();
    assert_eq!(journal.entries().len(), 1);
    let writes_after_mon_b = ddc.write_count();

    opt_in(&pool, MON_A);
    fs.arm_stall();
    pool.request_off_managed(OffTrigger::DisplayOff);
    fs.wait_entered();
    assert!(pool.is_worker_running(MON_A));

    let t0 = Instant::now();
    pool.shutdown_restore_bounded(100);
    let elapsed = t0.elapsed();
    assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");
    // Only MON_A (still stalled in Off persist_intent) + MON_B (blocked on io_lock for Restore)
    // — zero duplicate worker spawned for MON_A.
    assert_eq!(pool.shared.active_workers.load(Ordering::SeqCst), 2);

    // MON_B's durable record survived intact on disk while stalled.
    let on_disk = fs
        .inner
        .read_raw(&jdir.join("session-1.json"))
        .expect("on disk");
    let parsed = crate::journal::codec::parse_journal(&on_disk).expect("valid json");
    assert!(
        parsed
            .entries
            .iter()
            .any(|e| e.resource_id.eq_ignore_ascii_case(MON_B))
    );

    // Advance clock past budget, release journal stall, and confirm MON_A never touched hardware.
    clock.advance_ms(200);
    fs.release_all();
    pool.wait_idle_for_test();
    assert_eq!(ddc.write_count(), writes_after_mon_b);

    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn pr92_quit_restore_with_budget_when_io_lock_stalled_returns_promptly_and_preserves_journal() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-pr92_quit_stalled-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(BlockingJournalFs::new());
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let lease = gate.try_acquire().expect("acquire gate");
    let jdir = PathBuf::from("journal");
    let journal = Arc::new(JournalWriter::open(
        lease,
        jdir.clone(),
        Some(1),
        fs.clone(),
        clock.clone(),
        &logger,
    ));
    let ddc = Arc::new(FakeDdcBackend::new());
    ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
    ddc.set_monitor(MON_B, FakeMonitorBehavior::default());
    let discovery = Arc::new(FakeDiscovery::new(DiscoverySnapshot {
        monitors: vec![
            FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A),
            FakeDiscovery::make_monitor(r"\\.\DISPLAY2", MON_B),
        ],
        ambiguous: Vec::new(),
    }));
    let pool = MonitorWorkerPool::with_options(
        auth_console(1),
        journal.clone(),
        ddc,
        discovery,
        clock,
        logger.clone(),
        DEFAULT_MAX_CONCURRENT_DDC,
        QUIRKS_TABLE,
        0,
    );
    let _ = pool.refresh_discovery_only();
    opt_in(&pool, MON_A);
    pool.request_off_managed(OffTrigger::DisplayOff);
    pool.wait_idle_for_test();
    assert_eq!(journal.entries().len(), 1);

    // Hold io_lock inside a stalled worker persisting Off intent for MON_B.
    opt_in(&pool, MON_B);
    fs.arm_stall();
    pool.request_off_managed(OffTrigger::DisplayOff);
    fs.wait_entered();

    let t0 = Instant::now();
    let outcome = pool.quit_restore_with_budget(100);
    assert_eq!(outcome.restoration, crate::quit::Restoration::Incomplete);
    assert!(outcome.workers_in_flight > 0);
    let elapsed = t0.elapsed();
    assert!(elapsed < Duration::from_millis(500), "elapsed: {elapsed:?}");

    // Skipped close_clean; session-1.json is preserved on disk.
    let on_disk = fs
        .inner
        .read_raw(&jdir.join("session-1.json"))
        .expect("journal preserved");
    assert!(
        crate::journal::codec::parse_journal(&on_disk)
            .expect("valid json")
            .entries
            .iter()
            .any(|e| e.resource_id.eq_ignore_ascii_case(MON_A))
    );

    fs.release_all();
    pool.wait_idle_for_test();
    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn issue571_quit_with_a_degraded_journal_never_waits_for_the_disk_past_its_budget() {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-issue571_quit_stalled-{}",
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
    let pool = Arc::new(MonitorWorkerPool::with_options(
        auth_console(1),
        journal.clone(),
        ddc.clone(),
        discovery,
        clock,
        logger.clone(),
        DEFAULT_MAX_CONCURRENT_DDC,
        QUIRKS_TABLE,
        0,
    ));
    let _ = pool.refresh_discovery_only();
    opt_in(&pool, MON_A);
    fs.inner
        .queue_write_failures(&[false, true, true, true, true]);
    pool.request_off_managed(OffTrigger::DisplayOff);
    pool.wait_idle_for_test();
    assert!(journal.is_degraded());

    fs.arm_stall();
    let (done, returned) = std::sync::mpsc::channel();
    let quitting = Arc::clone(&pool);
    std::thread::spawn(move || {
        let _ = done.send(quitting.quit_restore_with_budget(100));
    });
    let outcome = returned.recv_timeout(Duration::from_secs(3));
    fs.release_all();
    let outcome = outcome.expect("Quit waited for the disk past its budget");
    assert_eq!(outcome.restoration, crate::quit::Restoration::Incomplete);
    assert_eq!(ddc.write_count(), 1);

    // The user stays (Quit refused) and the disk answers again: Quit then restores in its budget.
    pool.resume_after_quit_refusal();
    let outcome = pool.quit_restore_with_budget(5_000);
    assert_eq!(outcome.restoration, crate::quit::Restoration::Complete);
    assert_eq!(ddc.current_vcp_0xd6(MON_A), Some(1));

    drop(logger);
    let _ = std::fs::remove_dir_all(&log_dir);
}

#[test]
fn pr92_wait_all_workers_until_ignores_held_state_and_shutdown_does_zero_blocking_logger_io() {
    // 1. Permanently held state mutex during wait_all_workers_until: returns right at deadline.
    let h = make_harness(
        "pr92_wait_state_held",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    h.ddc.block_writes_for(MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.ddc.wait_until_write_entered(MON_A);

    {
        let _held_state = h
            .pool
            .shared
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let t0 = Instant::now();
        let quiesced = h
            .pool
            .wait_all_workers_until(Instant::now() + Duration::from_millis(80));
        let elapsed = t0.elapsed();
        assert!(!quiesced);
        assert!(
            elapsed >= Duration::from_millis(60) && elapsed < Duration::from_millis(400),
            "elapsed: {elapsed:?}"
        );
    }

    h.ddc.release_writes_for(MON_A);
    h.pool.wait_idle_for_test();

    // 2. Contended logger lock during shutdown_restore_bounded performs zero blocking I/O and
    //    zero logger calls (zero contended drops).
    let h2 = make_harness(
        "pr92_zero_log_io",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h2.pool, MON_A);
    h2.pool.request_off_managed(OffTrigger::DisplayOff);
    h2.pool.wait_idle_for_test();
    h2.pool.set_display_yield(true);

    {
        let _held_log = h2.logger.lock_for_test();
        let t0 = Instant::now();
        h2.pool.shutdown_restore_bounded(150);
        assert!(t0.elapsed() < Duration::from_millis(100));
    }
    assert_eq!(h2.logger.dropped_lines(), 0);
}

#[test]
fn explicit_quit_reports_owned_restore_and_respects_unverified_evidence() {
    use crate::quit::{Requirement, Restoration};
    for unverified in [false, true] {
        let h = make_harness(
            if unverified {
                "quit_unverified"
            } else {
                "quit_verified"
            },
            &[(r"\\.\DISPLAY1", MON_A)],
            QUIRKS_TABLE,
        );
        opt_in(&h.pool, MON_A);
        h.pool.request_off_managed(OffTrigger::DisplayOff);
        h.pool.wait_idle_for_test();
        assert_eq!(h.journal.entries().len(), 1);
        if unverified {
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
        }
        let outcome = h.pool.quit_restore().with_ui(true);
        assert_eq!(outcome.workers_in_flight, 0);
        assert_eq!(outcome.permits(Requirement::Clean), !unverified);
        assert_eq!(outcome.unresolved_records, usize::from(unverified));
        assert_eq!(
            outcome.restoration,
            if unverified {
                Restoration::RestoredUnverified
            } else {
                Restoration::Complete
            }
        );
    }
}

#[test]
fn explicit_quit_never_reports_an_unreadable_journal_as_empty() {
    use crate::quit::Restoration;
    let h = make_harness("quit_empty", &[], QUIRKS_TABLE);
    assert_eq!(h.pool.quit_restore().restoration, Restoration::NoneOwned);
    h.journal.mark_degraded();
    assert_eq!(h.pool.quit_restore().restoration, Restoration::Incomplete);
}

#[test]
fn quit_restore_fences_off_writes_keeps_journal_until_commit_and_resumes_on_refusal() {
    let h = make_harness("quit_fence", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    assert!(
        h.fs.read_raw(&PathBuf::from("journal").join("session-1.json"))
            .is_some()
    );

    // Queue a pending Off directly and verify quit_restore_with_budget cancels it and sets quitting.
    h.pool.quit_restore_with_budget(2_000);
    assert!(h.journal.entries().is_empty());
    // Journal file must still exist until commit_quit_cleanup() is called after decide().
    assert!(
        h.fs.read_raw(&PathBuf::from("journal").join("session-1.json"))
            .is_some(),
        "journal must not be deleted before quit decision commits"
    );

    // While quitting, new Off requests are fenced out and perform no DDC writes.
    let writes_before = h.ddc.write_count();
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.write_count(), writes_before);

    // Refusal re-enables Off writes and followups.
    h.pool.resume_after_quit_refusal();
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    assert!(h.ddc.write_count() > writes_before);

    // After a committed quit with quiesced workers, commit_quit_cleanup removes the clean file.
    h.pool.quit_restore_with_budget(2_000);
    h.pool.commit_quit_cleanup();
    assert!(
        h.fs.read_raw(&PathBuf::from("journal").join("session-1.json"))
            .is_none()
    );
}

struct ReadGate {
    mu: Mutex<(bool, bool)>,
    cv: Condvar,
}

impl ReadGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            mu: Mutex::new((false, false)),
            cv: Condvar::new(),
        })
    }

    fn hook(self: &Arc<Self>) -> Box<dyn FnOnce() + Send> {
        let gate = Arc::clone(self);
        Box::new(move || {
            let mut g = gate.mu.lock().unwrap_or_else(|p| p.into_inner());
            g.0 = true;
            gate.cv.notify_all();
            while !g.1 {
                g = gate.cv.wait(g).unwrap_or_else(|p| p.into_inner());
            }
        })
    }

    fn wait_entered(&self) {
        let mut g = self.mu.lock().unwrap_or_else(|p| p.into_inner());
        while !g.0 {
            g = self.cv.wait(g).unwrap_or_else(|p| p.into_inner());
        }
    }

    fn release(&self) {
        let mut g = self.mu.lock().unwrap_or_else(|p| p.into_inner());
        g.1 = true;
        self.cv.notify_all();
    }
}

#[test]
fn issue570_display_on_during_off_preparation_keeps_monitor_on_with_no_followups() {
    let h = make_harness(
        "issue570_display_on_prep",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);

    let gate = ReadGate::new();
    h.ddc.before_next_read(gate.hook());
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    gate.wait_entered();
    assert!(h.journal.entries().is_empty());

    h.pool.request_restore_with_followups(false);
    gate.release();
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), 0);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.pool.next_restore_followup_delay(), None);
}

#[test]
fn issue570_superseded_lock_off_arms_the_lock_timer_again() {
    let h = make_harness(
        "issue570_lock_timer",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    let callbacks = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&callbacks);
    h.pool.set_on_restore_succeeded(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));

    let gate = ReadGate::new();
    h.ddc.before_next_read(gate.hook());
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    gate.wait_entered();

    // The mouse moves at the lock screen before the Off has a journal record.
    h.pool.request_restore_with_followups(true);
    assert_eq!(callbacks.load(Ordering::SeqCst), 1);
    assert!(h.pool.has_managed_monitor_to_turn_off());
    gate.release();
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.write_count(), 0);

    // The next lock deadline turns the monitor off as usual.
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));

    // A restore with nothing to supersede reports only its own success.
    h.pool.request_restore_owned(true);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert_eq!(callbacks.load(Ordering::SeqCst), 2);
}

#[test]
fn issue570_restore_whose_off_left_no_record_arms_the_lock_timer_again() {
    let h = make_harness(
        "issue570_lock_timer_no_record",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);
    let callbacks = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&callbacks);
    h.pool.set_on_restore_succeeded(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));

    // The Off had saved its intent when the user came back, then dropped it before its command.
    h.pool
        .enqueue_restore(MON_A, crate::workers::RestoreIntent::default());
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.write_count(), 0);
    assert_eq!(callbacks.load(Ordering::SeqCst), 1);
}

#[test]
fn issue570_lock_screen_wake_with_wake_disabled_keeps_off_in_preparation() {
    let h = make_harness(
        "issue570_lock_wake_off",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    h.pool.set_instance_settings(
        MON_A,
        MonitorInstanceSettings {
            opted_in: true,
            wake_at_lock_screen: false,
        },
    );

    let gate = ReadGate::new();
    h.ddc.before_next_read(gate.hook());
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    gate.wait_entered();
    assert!(h.journal.entries().is_empty());

    h.pool.request_restore_with_followups(true);
    gate.release();
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    assert_eq!(h.journal.entries().len(), 1);
    let sets: Vec<Option<u32>> = h
        .ddc
        .calls()
        .into_iter()
        .filter(|c| c.kind == "set")
        .map(|c| c.value)
        .collect();
    assert_eq!(sets, vec![Some(5)]);
}

#[test]
fn issue570_quit_during_off_preparation_inside_budget_cancels_off() {
    use crate::quit::Restoration;

    let h = make_harness(
        "issue570_quit_prep_inside",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);

    let gate = ReadGate::new();
    h.ddc.before_next_read(gate.hook());
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    gate.wait_entered();
    assert!(h.journal.entries().is_empty());

    let gate_bg = Arc::clone(&gate);
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        gate_bg.release();
    });

    let outcome = h.pool.quit_restore_with_budget(5_000);
    releaser.join().expect("join releaser");

    assert_eq!(outcome.restoration, Restoration::NoneOwned);
    assert_eq!(outcome.workers_in_flight, 0);
    assert_eq!(outcome.unresolved_records, 0);
    assert_eq!(h.ddc.write_count(), 0);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());
}

#[test]
fn issue570_quit_during_off_preparation_after_short_budget_cancels_off() {
    use crate::quit::Restoration;

    let h = make_harness(
        "issue570_quit_prep_short",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);

    let gate = ReadGate::new();
    h.ddc.before_next_read(gate.hook());
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    gate.wait_entered();
    assert!(h.journal.entries().is_empty());

    let outcome = h.pool.quit_restore_with_budget(100);
    assert_eq!(outcome.restoration, Restoration::Incomplete);
    assert_eq!(outcome.workers_in_flight, 1);

    gate.release();
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), 0);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());
}

#[test]
fn issue570_refused_quit_does_not_replay_superseded_off() {
    use crate::quit::Restoration;

    let h = make_harness(
        "issue570_refused_quit",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h.pool, MON_A);

    let gate = ReadGate::new();
    h.ddc.before_next_read(gate.hook());
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    gate.wait_entered();

    let outcome = h.pool.quit_restore_with_budget(100);
    assert_eq!(outcome.restoration, Restoration::Incomplete);
    h.pool.resume_after_quit_refusal();

    gate.release();
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), 0);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());
}

#[test]
fn issue570_return_and_quit_while_off_in_flight_converge_to_on() {
    use crate::quit::Restoration;

    // 1. User returns (request_restore_with_followups) while Off is blocked inside set_vcp.
    let h1 = make_harness(
        "issue570_return_inflight",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h1.pool, MON_A);

    h1.ddc.block_writes_for(MON_A);
    h1.pool.request_off_managed(OffTrigger::DisplayOff);
    h1.ddc.wait_until_write_entered(MON_A);
    assert!(h1.pool.is_worker_running(MON_A));

    h1.pool.request_restore_with_followups(false);
    h1.ddc.release_writes_for(MON_A);
    h1.pool.wait_idle_for_test();

    assert_eq!(h1.ddc.max_concurrent_observed(), 1);
    assert_eq!(h1.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h1.journal.entries().is_empty());
    let sets1: Vec<Option<u32>> = h1
        .ddc
        .calls()
        .into_iter()
        .filter(|c| c.kind == "set")
        .map(|c| c.value)
        .collect();
    assert_eq!(sets1, vec![Some(5), Some(1)]);

    // 2. Quit (quit_restore_with_budget) while Off is blocked inside set_vcp.
    let h2 = make_harness(
        "issue570_quit_inflight",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    opt_in(&h2.pool, MON_A);

    h2.ddc.block_writes_for(MON_A);
    h2.pool.request_off_managed(OffTrigger::DisplayOff);
    h2.ddc.wait_until_write_entered(MON_A);
    assert!(h2.pool.is_worker_running(MON_A));

    let ddc_bg = Arc::clone(&h2.ddc);
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        ddc_bg.release_writes_for(MON_A);
    });

    let outcome = h2.pool.quit_restore_with_budget(5_000);
    releaser.join().expect("join releaser");

    assert_eq!(outcome.restoration, Restoration::Complete);
    assert_eq!(outcome.workers_in_flight, 0);
    assert_eq!(outcome.unresolved_records, 0);
    assert_eq!(h2.ddc.max_concurrent_observed(), 1);
    assert_eq!(h2.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h2.journal.entries().is_empty());
    let sets2: Vec<Option<u32>> = h2
        .ddc
        .calls()
        .into_iter()
        .filter(|c| c.kind == "set")
        .map(|c| c.value)
        .collect();
    assert_eq!(sets2, vec![Some(5), Some(1)]);
}
