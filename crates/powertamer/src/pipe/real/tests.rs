use super::*;
use crate::clock::test_support::FakeClock;
use crate::gate::{ConfigLock, ConfigLockLease, GateError, win32::Win32ConfigLock};
use crate::keep_awake::{SettingsFile, SystemExecutionState};
use crate::pipe::tests::{Step, TEST_DEADLINE, read, steps, with_pipe};
use std::path::PathBuf;
use std::sync::mpsc;
use tokio::net::windows::named_pipe::NamedPipeClient;

struct TempConfig(PathBuf);

impl TempConfig {
    fn new() -> Self {
        let id = windows_pipe::new_instance_id().unwrap();
        let path = std::env::temp_dir().join(format!("powertamer-section-test-{id}"));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn config(&self) -> Config {
        let lock = Win32ConfigLock::new(crate::paths::monitors_config_lock_path(&self.0));
        let lease = lock.try_acquire_shared().unwrap();
        Config::new(self.0.clone(), lease.into())
    }
}

impl Drop for TempConfig {
    fn drop(&mut self) {
        // Only this unique fixture directory and its files were created by the test.
        for file in std::fs::read_dir(&self.0).unwrap().flatten() {
            let _ = std::fs::remove_file(file.path());
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

fn test_server(config: Option<Config>, observations: &Observations) -> SharedServer<RealStore> {
    let mut server = Server::new(RealStore::new(config, observations, None));
    server.clock = Box::new(FakeClock::new(0));
    Arc::new(Mutex::new(server))
}

pub(in crate::pipe) fn run_fixture(script: Vec<Step>) {
    let dir = TempConfig::new();
    let initial = Observations::default();
    let server = test_server(Some(dir.config()), &initial);
    let (_publish, observations) = watch::channel(initial);
    let (_competitors, competitors) = watch::channel(None);
    with_pipe(
        |name, session| async move {
            serve_resident(
                &name,
                session,
                server,
                observations,
                competitors,
                Arc::new(Notify::new()),
            )
            .await
        },
        |name| steps(name, script),
    );
}

async fn connect(name: &str) -> NamedPipeClient {
    let mut client = windows_pipe::open(name).unwrap();
    send(
        &mut client,
        &Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "conformance".into(),
            client_version: "0.1.0".into(),
            client_instance_id: windows_pipe::new_instance_id().unwrap(),
        },
    )
    .await
    .unwrap();
    let welcome = read(&mut client).await.unwrap();
    assert_eq!(welcome["type"], "welcome");
    assert_eq!(welcome["mode"], "real");
    assert!(welcome["capabilities"].get("simulated").is_none());
    client
}

fn request(id: &str, method: &str, params: Value) -> Request {
    Request {
        envelope: RequestType::Request,
        id: id.into(),
        correlation_id: id.into(),
        method: method.into(),
        params,
    }
}

async fn call(client: &mut NamedPipeClient, id: &str, method: &str, params: Value) -> Value {
    send(client, &request(id, method, params)).await.unwrap();
    let response = read(client).await.unwrap();
    assert_eq!(response["id"], id);
    response
}

struct SlowLock {
    start: Mutex<Option<oneshot::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
    real: Win32ConfigLock,
}

impl ConfigLock for SlowLock {
    fn try_acquire_shared(&self) -> Result<Box<dyn ConfigLockLease>, GateError> {
        self.real.try_acquire_shared()
    }

    fn try_acquire_exclusive(&self) -> Result<Box<dyn ConfigLockLease>, GateError> {
        if let Some(start) = self.start.lock().unwrap().take() {
            start.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(TEST_DEADLINE)
                .unwrap();
        }
        self.real.try_acquire_exclusive()
    }
}

#[test]
fn slow_write_leaves_another_clients_reads_and_events_live() {
    let dir = TempConfig::new();
    let mut config = dir.config();
    let (start, started) = oneshot::channel();
    let (release, released) = mpsc::channel();
    config.replace_live_lock(Box::new(SlowLock {
        start: Mutex::new(Some(start)),
        release: Mutex::new(released),
        real: Win32ConfigLock::new(dir.0.join("general.lock")),
    }));
    let initial = Observations::default();
    let server = test_server(Some(config), &initial);
    let (publish, observations) = watch::channel(initial);
    let (_competitors, competitors) = watch::channel(None);
    let tray_saved = Arc::new(Notify::new());
    with_pipe(
        |name, session| async move {
            serve_resident(
                &name,
                session,
                server,
                observations,
                competitors,
                tray_saved,
            )
            .await
        },
        |name| async move {
            let mut writer = connect(&name).await;
            let mut reader = connect(&name).await;
            let mut watcher = connect(&name).await;
            assert_eq!(
                call(
                    &mut watcher,
                    "sub",
                    "events.subscribe",
                    json!({"topics":["section.changed"]})
                )
                .await["ok"],
                true
            );
            let patch = json!({"section":"general", "expected_revision":1,
                "patches":{"locale":{"op":"override", "value":"fr-CA"}}});
            send(
                &mut writer,
                &request("slow", "section.patch", patch.clone()),
            )
            .await
            .unwrap();
            timeout(TEST_DEADLINE, started).await.unwrap().unwrap();

            let response = call(
                &mut reader,
                "get",
                "section.get",
                json!({"section":"general"}),
            )
            .await;
            assert_eq!(response["result"]["revision"], 1);
            assert_eq!(
                response.pointer("/result/desired_settings/values/locale/value"),
                Some(&json!("system"))
            );
            assert_eq!(
                call(&mut reader, "bounded", "section.patch", patch).await["error"]["error_code"],
                "queue_full"
            );

            publish.send_modify(|observations| {
                observations.record(Observation::SessionLock { session_id: 1 });
                observations.record(Observation::DisplayState(DisplayState::Off));
                observations.record(Observation::PowerSource(PowerSource::Dc));
                observations.record(Observation::UserPresence(UserPresence::Absent));
            });
            let event = read(&mut watcher).await.unwrap();
            assert_eq!(event["origin"], "real");
            assert_eq!(event["source"], "core");
            assert_eq!(event["ts"], "1970-01-01T00:00:00.000Z");
            assert_eq!(event["payload"]["section"], "status");
            let status = &event["payload"]["snapshot"];
            assert_eq!(status["observed_context"]["display_state"], "off");
            assert_eq!(status["observed_context"]["power_source"], "dc");
            assert_eq!(status["observed_context"]["session_locked"], true);
            assert_eq!(status["observed_context"]["presence"], "absent");
            assert_eq!(
                status["effective_tier_and_control"]["effective_tier"],
                "unavailable"
            );
            assert_eq!(
                status["effective_tier_and_control"]["cause_code"],
                "tier_engine_unimplemented"
            );
            assert_eq!(status["verified_applied_settings"], json!([]));
            assert_eq!(
                read(&mut watcher).await.unwrap()["payload"]["section"],
                "tiers"
            );

            // The admitted write must publish even if its original connection disappears.
            drop(writer);
            release.send(()).unwrap();
            let event = read(&mut watcher).await.unwrap();
            assert_eq!(event["payload"]["section"], "general");
            assert_eq!(event["payload"]["revision"], 2);
            assert_eq!(event["correlation_id"], "slow");
            let response = call(
                &mut reader,
                "committed",
                "section.get",
                json!({"section":"general"}),
            )
            .await;
            assert_eq!(
                response.pointer("/result/desired_settings/values/locale/value"),
                Some(&json!("fr-CA"))
            );
        },
    );
    let restarted = RealStore::new(Some(dir.config()), &Observations::default(), None);
    let general = restarted.snapshot(Section::General);
    assert_eq!(general.revision, 1);
    assert_eq!(general.desired_settings.values["locale"].value, "fr-CA");
    assert_eq!(
        general.desired_settings.values["locale"].source_profile_id,
        "baseline"
    );
}

#[test]
fn tray_save_and_competitor_evidence_arrive_without_changing_the_request() {
    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    let initial = Observations {
        keep_awake_active: Some(false),
        ..Observations::default()
    };
    let server = test_server(Some(dir.config()), &initial);
    let (_observations, observations) = watch::channel(initial);
    let (publish, competitors) = watch::channel(None);
    let tray_saved = Arc::new(Notify::new());
    let notify = tray_saved.clone();
    with_pipe(
        |name, session| async move {
            serve_resident(
                &name,
                session,
                server,
                observations,
                competitors,
                tray_saved,
            )
            .await
        },
        |name| async move {
            let mut client = connect(&name).await;
            assert_eq!(
                call(
                    &mut client,
                    "sub",
                    "events.subscribe",
                    json!({"topics":["section.changed"]})
                )
                .await["ok"],
                true
            );
            let before = call(
                &mut client,
                "read",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_eq!(
                before["result"]["observed_context"]["competing_keep_awake"],
                Value::Null
            );

            let fake = ObservedContext::read(
                SystemExecutionState::UnknownWhileOursActive,
                || Some(vec!["PowerToys.Awake.exe".into()]),
                |file| {
                    (file == SettingsFile::PowerToysAwake).then(|| {
                        r#"{"name":"Awake","version":"1.0","properties":{"mode":1}}"#.into()
                    })
                },
            );
            publish.send_replace(Some(fake));
            let event = read(&mut client).await.unwrap();
            let tools = event
                .pointer("/payload/snapshot/observed_context/competing_keep_awake")
                .unwrap()
                .as_array()
                .unwrap();
            let awake = tools
                .iter()
                .find(|tool| tool["tool_id"] == "powertoys_awake")
                .unwrap();
            assert_eq!(awake["process"]["value"], true);
            assert_eq!(awake["detection_source"], "process_and_config");
            assert_eq!(awake["active"], Value::Null);

            let tray_lock = Win32ConfigLock::new(path.with_extension("lock"));
            assert!(crate::keep_awake::config::toggle_live(&path, &tray_lock).unwrap());
            notify.notify_one();
            let event = read(&mut client).await.unwrap();
            assert_eq!(event["payload"]["revision"], 3);
            assert_eq!(
                event.pointer("/payload/snapshot/desired_settings/values/enabled/value"),
                Some(&json!(true))
            );
            assert_eq!(
                event.pointer("/payload/snapshot/observed_context/active"),
                Some(&json!(false))
            );
        },
    );
}

#[test]
fn persisted_preferences_preserve_legacy_keep_awake_and_reject_unknown_config() {
    let dir = TempConfig::new();
    let config = dir.config();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    crate::keep_awake::config::save(&path, true).unwrap();
    assert_eq!(config.load(Section::KeepAwake).unwrap()["enabled"], true);
    {
        let _lease = config.lock_live(Section::KeepAwake).unwrap();
        config.save(Section::KeepAwake, Values::new()).unwrap();
    }
    assert_eq!(
        crate::keep_awake::config::load_preference(&path).unwrap(),
        None
    );
    assert!(!crate::keep_awake::config::load(&path).unwrap());

    let tiers = dir.0.join("tiers.json");
    let unknown = r#"{"schema_version":2,"settings":{}}"#;
    std::fs::write(&tiers, unknown).unwrap();
    let mut store = RealStore::new(Some(config), &Observations::default(), None);
    let snapshot = store.snapshot(Section::Tiers);
    assert_eq!(
        snapshot.capability.unavailable_reason.as_deref(),
        Some("config_unreadable")
    );
    assert_eq!(
        snapshot.desired_settings.values["enabled"].value,
        Value::Null
    );
    let result = store.patch(PatchParams {
        section: "tiers".into(),
        expected_revision: Some(snapshot.revision),
        profile_id: None,
        patches: BTreeMap::from([("enabled".into(), Patch::Override { value: json!(true) })]),
    });
    assert!(matches!(result, Err(error) if error.error_code == ErrorCode::ActionUnavailable));
    assert_eq!(std::fs::read_to_string(tiers).unwrap(), unknown);
}

#[test]
fn a_revision_checked_patch_detects_another_sessions_config_edit() {
    let dir = TempConfig::new();
    let server = test_server(Some(dir.config()), &Observations::default());
    let other = dir.config();
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let before = call(
                &mut client,
                "get",
                "section.get",
                json!({"section":"general"}),
            )
            .await;
            assert_eq!(before["result"]["revision"], 1);
            {
                let _lease = other.lock_live(Section::General).unwrap();
                other
                    .save(
                        Section::General,
                        Values::from([("locale".into(), json!("fr-CA"))]),
                    )
                    .unwrap();
            }
            let patch = |expected_revision| {
                json!({"section":"general", "expected_revision":expected_revision,
                "patches":{"tray_icon_enabled":{"op":"override", "value":false}}})
            };
            let error = call(&mut client, "stale", "section.patch", patch(1)).await;
            assert_eq!(error["error"]["error_code"], "revision_conflict");
            assert_eq!(error["error"]["details"]["current_revision"], 2);
            let saved = call(&mut client, "retry", "section.patch", patch(2)).await;
            assert_eq!(saved["result"]["revision"], 3);
            assert_eq!(
                saved.pointer("/result/desired_settings/values/locale/value"),
                Some(&json!("fr-CA"))
            );
            assert_eq!(
                saved.pointer("/result/desired_settings/values/locale/source_revision"),
                Some(&json!(2))
            );
            assert_eq!(
                other.load(Section::General).unwrap(),
                Values::from([
                    ("locale".into(), json!("fr-CA")),
                    ("tray_icon_enabled".into(), json!(false)),
                ])
            );
        },
    );
}
