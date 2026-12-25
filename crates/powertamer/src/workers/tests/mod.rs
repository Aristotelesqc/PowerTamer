use super::reconcile::log_missing_restore_attempt;
use super::{DEFAULT_MAX_CONCURRENT_DDC, END_SESSION_BUDGET_MS, MonitorWorkerPool};
use crate::clock::test_support::FakeClock;
use crate::events::DisplayState;
use crate::gate::MutationGate;
use crate::gate::test_support::FakeGate;
use crate::journal::model::{
    Confidence, EntryPhase, JournalEntry, MutationKind, Operation, PolicyLayer, resource_hash,
};
use crate::journal::store::JournalWriter;
use crate::journal::store::test_support::FakeJournalFs;
use crate::log::Logger;
use crate::monitors::connection::{DisplayTarget, EdidSerial};
use crate::monitors::ddc::DdcError;
use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
use crate::monitors::discovery::test_support::FakeDiscovery;
use crate::monitors::identity::{DiscoverySnapshot, RawDisplayOutput, resource_ids_equal};
use crate::monitors::policy::{MonitorInstanceSettings, OffTrigger, SessionAuth, YieldCause};
use crate::monitors::quirks::{Capability, MonitorQuirk, ProtectivePolicy, QUIRKS_TABLE};
use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

mod connector;
mod console;
mod followups;
mod lifecycle;
mod shutdown;
mod tray;

const MON_A: &str =
    r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const MON_B: &str =
    r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

static TEST_SEMANTIC_QUIRKS: &[MonitorQuirk] = &[MonitorQuirk {
    edid_model_id: "SEM4005",
    evidence_label: "test",
    protective_policy: Some(ProtectivePolicy::OffBeforeWindowsTimeout),
    off_command: 5,
    wake_command: 1,
    acceptable_off_readback: &[4, 5],
    readback_while_off: Capability::Yes,
    settle_delay_ms: None,
    hpd_retained: Capability::Yes,
    ddc_wake_works: Capability::Yes,
    protective_lead_time_sec: Some(10),
    allow_dpms_upgrade_on_display_off: true,
    default_wake_at_lock_screen: true,
}];

struct Harness {
    pool: MonitorWorkerPool,
    journal: Arc<JournalWriter>,
    fs: Arc<FakeJournalFs>,
    ddc: Arc<FakeDdcBackend>,
    discovery: Arc<FakeDiscovery>,
    _gate: FakeGate,
    logger: Arc<Logger>,
    log_dir: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.log_dir);
    }
}

fn auth_console(sid: u32) -> SessionAuth {
    SessionAuth {
        own_session_id: Some(sid),
        active_console_session_id: Some(sid),
        remote_or_disconnected: false,
        foreign_console_unreadable: false,
    }
}

fn opt_in(pool: &MonitorWorkerPool, resource_id: &str) {
    pool.set_instance_settings(
        resource_id,
        MonitorInstanceSettings {
            opted_in: true,
            wake_at_lock_screen: true,
        },
    );
}

fn make_harness(name: &str, monitors: &[(&str, &str)], quirks: &'static [MonitorQuirk]) -> Harness {
    make_harness_with_fs(name, monitors, quirks, FakeJournalFs::new())
}

fn make_harness_with_fs(
    name: &str,
    monitors: &[(&str, &str)],
    quirks: &'static [MonitorQuirk],
    fs: FakeJournalFs,
) -> Harness {
    let log_dir = std::env::temp_dir().join(format!(
        "powertamer-workers-test-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&log_dir);
    let logger = Arc::new(Logger::open(&log_dir).expect("open test logger"));
    let fs = Arc::new(fs);
    let clock = Arc::new(FakeClock::new(1_709_210_096_789));
    let gate = FakeGate::new();
    let lease = gate.try_acquire().expect("acquire fake gate");
    let journal = Arc::new(JournalWriter::open(
        lease,
        PathBuf::from("journal"),
        Some(1),
        fs.clone(),
        clock.clone(),
        &logger,
    ));
    let ddc = Arc::new(FakeDdcBackend::new());
    let mut snap = DiscoverySnapshot::default();
    for &(disp, id) in monitors {
        snap.monitors.push(FakeDiscovery::make_monitor(disp, id));
        ddc.set_monitor(id, FakeMonitorBehavior::default());
    }
    let discovery = Arc::new(FakeDiscovery::new(snap));

    let pool = MonitorWorkerPool::with_options(
        auth_console(1),
        journal.clone(),
        ddc.clone(),
        discovery.clone(),
        clock,
        logger.clone(),
        DEFAULT_MAX_CONCURRENT_DDC,
        quirks,
        0,
    );
    pool.observe_restore_context(Some(false), Some(DisplayState::On), false, false);
    let _ = pool.refresh_discovery_only();

    Harness {
        pool,
        journal,
        fs,
        ddc,
        discovery,
        _gate: gate,
        logger,
        log_dir,
    }
}

const REAPPEARED: &str = r"DISPLAY#AUS2700#new_test_interface";
const OTHER_REAPPEARED: &str = r"DISPLAY#AUS2700#other_test_interface";
const TEST_ADAPTER: &str = r"\\?\adapter#test";
const TEST_MODEL: u32 = 0x1234_5678;

fn connector_target(display_name: &str, resource_id: &str) -> DisplayTarget {
    DisplayTarget {
        resource_id: resource_id.to_string(),
        display_name: display_name.to_string(),
        monitor_name: None,
        available: true,
        adapter_path: TEST_ADAPTER.to_string(),
        target_id: 17,
        output_technology: 10,
        edid_model: Some(TEST_MODEL),
        serial: EdidSerial {
            numeric: Some(0x1234_4321),
            text: Some("test-serial".to_string()),
        },
    }
}

fn restore_fallback_harness(name: &str) -> Harness {
    let h = make_harness(name, &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    h.ddc.set_connector_discovery((*h.discovery).clone());
    h.discovery.set_connection_targets(vec![connector_target(
        r"\\.\DISPLAY1",
        &MON_A.to_ascii_lowercase(),
    )]);
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    assert_eq!(h.journal.entries().len(), 1);
    assert_eq!(
        h.journal.entries()[0]
            .connection
            .as_ref()
            .unwrap()
            .target_id,
        17
    );
    h.discovery
        .set_connection_targets(vec![connector_target(r"\\.\DISPLAY2", REAPPEARED)]);
    h
}

fn raw_output(name: &str, count: u32, child: &str, flags: u32) -> RawDisplayOutput {
    RawDisplayOutput {
        display_name: name.to_string(),
        physical_monitor_count: count,
        devices: vec![crate::monitors::identity::RawMonitorDevice {
            device_interface_id: child.to_string(),
            state_flags: flags,
        }],
    }
}

fn restore_log(h: &Harness) -> String {
    h.logger.flush();
    std::fs::read_to_string(h.log_dir.join("core.log")).expect("read test log")
}

fn expose_off_candidate(h: &Harness) {
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc.set_monitor(
        REAPPEARED,
        FakeMonitorBehavior {
            vcp_0xd6: 5,
            ..FakeMonitorBehavior::default()
        },
    );
}
