use super::*;
use crate::clock::test_support::FakeClock;
use crate::gate::{ConfigLock, ConfigLockLease, GateError, win32::Win32ConfigLock};
use crate::keep_awake::{KeepAwake, PowerRequests, SettingsFile, SystemExecutionState};
use crate::pipe::tests::{Step, TEST_DEADLINE, read, steps, with_pipe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::sync::mpsc as async_mpsc;

struct TestApply<F>(F);

impl<F: Fn(bool) -> ApplyOutcome + Send + Sync> SectionWindow for TestApply<F> {
    fn available(&self) -> bool {
        true
    }

    fn apply(&self, enabled: bool) -> ApplyOutcome {
        (self.0)(enabled)
    }

    fn locale_changed(&self, _: LocalePreference) {}
}

async fn serve_resident(
    name: &str,
    session: Option<u32>,
    server: SharedServer<RealStore>,
    competitors: watch::Receiver<Option<ObservedContext>>,
    tray_updates: async_mpsc::UnboundedReceiver<TraySave>,
) -> io::Result<()> {
    let listener = windows_pipe::listen(name, true)?;
    super::serve_resident(
        name,
        session,
        listener,
        server,
        competitors,
        tray_updates,
        Arc::default(),
        None,
    )
    .await
}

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
            if file.file_type().is_ok_and(|kind| kind.is_dir()) {
                let _ = std::fs::remove_dir(file.path());
            } else {
                let _ = std::fs::remove_file(file.path());
            }
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[derive(Default)]
struct FakePower {
    held: AtomicBool,
    fail_set: AtomicBool,
}

impl PowerRequests for Arc<FakePower> {
    type Handle = ();

    fn create(&mut self, _reason: &str) -> Result<(), u32> {
        Ok(())
    }

    fn set_system_required(&mut self, _handle: &()) -> Result<(), u32> {
        if self.fail_set.load(Ordering::SeqCst) {
            return Err(5);
        }
        self.held.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn clear_system_required(&mut self, _handle: &()) -> Result<(), u32> {
        self.held.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn close(&mut self, _handle: &()) -> Result<(), u32> {
        Ok(())
    }
}

struct LiveRequest {
    power: Arc<FakePower>,
    apply: Window,
    observations: watch::Sender<Observations>,
}

impl LiveRequest {
    fn new() -> Self {
        let power = Arc::new(FakePower::default());
        let request = Mutex::new(KeepAwake::new(power.clone(), String::new(), None));
        let (observations, _) = watch::channel(Observations {
            keep_awake: KeepAwakeObservation {
                active: Some(false),
                session_enabled: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        let publish = observations.clone();
        let apply = Arc::new(TestApply(move |enabled| {
            let mut request = request.lock().unwrap();
            let mut failure = None;
            request.set_enabled(enabled, |error| {
                failure.get_or_insert(error);
            });
            publish.send_modify(|observations| {
                observations.keep_awake.active = Some(request.active());
                observations.keep_awake.session_enabled = Some(enabled);
                observations.keep_awake.failure = failure;
                observations.keep_awake.write_generation += 1;
            });
            ApplyOutcome::Completed(failure.map_or(Ok(()), Err))
        }));
        Self {
            power,
            apply,
            observations,
        }
    }

    fn store(&self, config: Arc<Config>) -> RealStore {
        RealStore::new(
            Some(config),
            self.observations.subscribe(),
            None,
            self.apply.clone(),
        )
    }

    fn toggle_tray(&self, config: &Config, updates: &async_mpsc::UnboundedSender<TraySave>) {
        let _ = self.try_toggle_tray(config, updates).unwrap();
    }

    fn try_toggle_tray(
        &self,
        config: &Config,
        updates: &async_mpsc::UnboundedSender<TraySave>,
    ) -> io::Result<config::KeepAwakeSave> {
        let permit = config.try_write().unwrap();
        let enabled = !self
            .observations
            .borrow()
            .keep_awake
            .session_enabled
            .unwrap();
        let saved = config.set_keep_awake(enabled)?;
        assert_eq!(
            self.apply.apply(saved.enabled),
            ApplyOutcome::Completed(Ok(()))
        );
        updates
            .send(TraySave {
                enabled: saved.enabled,
                permit,
            })
            .unwrap();
        Ok(saved)
    }
}

fn test_server(store: RealStore) -> SharedServer<RealStore> {
    let mut server = Server::new(store);
    server.clock = Box::new(FakeClock::new(0));
    Arc::new(Mutex::new(server))
}

pub(in crate::pipe) fn run_fixture(script: Vec<Step>) {
    let dir = TempConfig::new();
    let live = LiveRequest::new();
    let server = test_server(live.store(Arc::new(dir.config())));
    let (_competitors, competitors) = watch::channel(None);
    let (_tray_saved, tray_updates) = async_mpsc::unbounded_channel();
    with_pipe(
        |name, session| async move {
            serve_resident(&name, session, server, competitors, tray_updates).await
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
            mock_profile: None,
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

fn keep_awake_patch(enabled: bool, revision: u64) -> Value {
    json!({"section":"keepAwake", "expected_revision":revision,
        "patches":{"enabled":{"op":"override", "value":enabled}}})
}

fn assert_keep_awake(snapshot: &Value, enabled: bool, active: bool) {
    assert_eq!(snapshot["section"], "keepAwake");
    assert_eq!(
        snapshot["desired_settings"]["values"]["enabled"]["value"],
        enabled
    );
    assert_eq!(snapshot["observed_context"]["active"], active);
}

#[test]
fn keep_awake_patch_applies_and_reports_a_failed_live_request() {
    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let live = LiveRequest::new();
    let server = test_server(live.store(config.clone()));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            for (revision, enabled) in [(1, true), (2, false)] {
                let result = call(
                    &mut client,
                    "patch",
                    "section.patch",
                    keep_awake_patch(enabled, revision),
                )
                .await;
                assert_eq!(result["ok"], true);
                assert_eq!(result["result"]["revision"], revision + 1);
                assert_keep_awake(&result["result"], enabled, enabled);
                assert_eq!(
                    result["result"]["observed_context"]["apply_error"],
                    Value::Null
                );
                assert_eq!(live.power.held.load(Ordering::SeqCst), enabled);
                assert_eq!(config.load(Section::KeepAwake).unwrap()["enabled"], enabled);
            }

            let stale = call(
                &mut client,
                "stale",
                "section.patch",
                keep_awake_patch(true, 2),
            )
            .await;
            assert_eq!(stale["error"]["error_code"], "revision_conflict");
            assert_eq!(stale["error"]["details"]["current_revision"], 3);

            let mut watcher = connect(&name).await;
            call(
                &mut watcher,
                "sub",
                "events.subscribe",
                json!({"topics":["section.changed"]}),
            )
            .await;
            live.power.fail_set.store(true, Ordering::SeqCst);
            let failed = call(
                &mut client,
                "fail",
                "section.patch",
                keep_awake_patch(true, 3),
            )
            .await;
            assert_eq!(failed["error"]["error_code"], "degraded");
            assert_eq!(
                failed["error"]["details"],
                json!({
                    "reason":"power_set_request_failed", "os_error":5, "preference_saved":true,
                    "active":false, "write_outcome":"persisted_apply_failed"
                })
            );
            let event = read(&mut watcher).await.unwrap();
            assert_eq!(event["correlation_id"], "fail");
            let snapshot = &event["payload"]["snapshot"];
            assert_keep_awake(snapshot, true, false);
            assert_eq!(
                snapshot["observed_context"]["apply_error"],
                "power_set_request_failed"
            );
            assert!(!live.power.held.load(Ordering::SeqCst));
            assert_eq!(config.load(Section::KeepAwake).unwrap()["enabled"], true);

            live.power.fail_set.store(false, Ordering::SeqCst);
            let recovered = call(
                &mut client,
                "retry",
                "section.patch",
                keep_awake_patch(true, 4),
            )
            .await;
            assert_keep_awake(&recovered["result"], true, true);
            assert_eq!(
                recovered["result"]["observed_context"]["apply_error"],
                Value::Null
            );
        },
    );
}

#[test]
fn timed_out_apply_releases_the_config_lane_and_publishes_its_late_observation() {
    struct StalledApply {
        live: Window,
        first: AtomicBool,
        busy: AtomicBool,
    }

    impl SectionWindow for StalledApply {
        fn available(&self) -> bool {
            !self.busy.load(Ordering::SeqCst)
        }

        fn apply(&self, enabled: bool) -> ApplyOutcome {
            if self.first.swap(false, Ordering::SeqCst) {
                self.busy.store(true, Ordering::SeqCst);
                ApplyOutcome::Uncertain("keep_awake_apply_timeout")
            } else {
                self.live.apply(enabled)
            }
        }

        fn locale_changed(&self, preference: LocalePreference) {
            self.live.locale_changed(preference);
        }
    }

    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let live = LiveRequest::new();
    let stalled = Arc::new(StalledApply {
        live: live.apply.clone(),
        first: AtomicBool::new(true),
        busy: AtomicBool::new(false),
    });
    let server = test_server(RealStore::new(
        Some(config.clone()),
        live.observations.subscribe(),
        None,
        stalled.clone(),
    ));
    let (_publish, competitors) = watch::channel(None);
    let (_tray_saved, tray_updates) = async_mpsc::unbounded_channel();
    with_pipe(
        |name, session| async move {
            serve_resident(&name, session, server, competitors, tray_updates).await
        },
        |name| async move {
            let mut writer = connect(&name).await;
            let mut reader = connect(&name).await;
            let timed_out = call(
                &mut writer,
                "first",
                "section.patch",
                keep_awake_patch(true, 1),
            )
            .await;
            assert_eq!(
                timed_out["error"]["details"]["reason"],
                "keep_awake_apply_timeout"
            );
            assert_eq!(timed_out["error"]["details"]["write_outcome"], "uncertain");
            assert_eq!(timed_out["error"]["details"]["preference_saved"], true);
            let read_back = call(
                &mut reader,
                "read",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_eq!(
                read_back["result"]["observed_context"]["apply_pending"],
                true
            );
            assert_eq!(
                read_back["result"]["observed_context"]["active"],
                Value::Null
            );
            assert_eq!(
                read_back["result"]["desired_settings"]["values"]["enabled"]["value"],
                true
            );
            let blocked = call(
                &mut reader,
                "blocked",
                "section.patch",
                keep_awake_patch(false, 2),
            )
            .await;
            assert_eq!(blocked["error"]["error_code"], "queue_full");
            assert_eq!(config.load(Section::KeepAwake).unwrap()["enabled"], true);

            let general = call(
                &mut reader,
                "general",
                "section.patch",
                json!({
                    "section":"general", "expected_revision":1,
                    "patches":{"locale":{"op":"override","value":"fr-CA"}},
                }),
            )
            .await;
            assert_eq!(general["ok"], true);
            call(
                &mut reader,
                "watch",
                "events.subscribe",
                json!({"topics":["section.changed"]}),
            )
            .await;
            assert_eq!(live.apply.apply(true), ApplyOutcome::Completed(Ok(())));
            stalled.busy.store(false, Ordering::SeqCst);
            let event = read(&mut reader).await.unwrap();
            let snapshot = &event["payload"]["snapshot"];
            assert_keep_awake(snapshot, true, true);
            assert_eq!(snapshot["observed_context"]["apply_pending"], false);
            let retry = call(
                &mut writer,
                "retry",
                "section.patch",
                keep_awake_patch(false, 3),
            )
            .await;
            assert_keep_awake(&retry["result"], false, false);
        },
    );
}

#[test]
fn reason_and_apply_errors_change_observations_while_the_request_stays_active() {
    let live = LiveRequest::new();
    assert_eq!(live.apply.apply(true), ApplyOutcome::Completed(Ok(())));
    let dir = TempConfig::new();
    let mut store = live.store(Arc::new(dir.config()));
    let mut latest = live.observations.borrow().clone();
    let failure = PowerFailure {
        code: "power_set_request_failed",
        error_code: 5,
    };
    latest.keep_awake.reason_failure = Some(failure);
    assert_eq!(store.observe(latest.clone()), [Section::KeepAwake]);
    let broken = store.snapshot(Section::KeepAwake).observed_context;
    assert_eq!(broken["active"], true);
    assert_eq!(broken["apply_error"], Value::Null);
    assert_eq!(broken["reason_error"], failure.code);
    latest.keep_awake.failure = Some(failure);
    assert_eq!(store.observe(latest.clone()), [Section::KeepAwake]);
    assert_eq!(
        store.snapshot(Section::KeepAwake).observed_context["apply_error"],
        failure.code
    );
    latest.keep_awake.failure = None;
    latest.keep_awake.reason_failure = None;
    assert_eq!(store.observe(latest), [Section::KeepAwake]);
    let recovered = store.snapshot(Section::KeepAwake).observed_context;
    assert_eq!(recovered["active"], true);
    assert_eq!(recovered["apply_error"], Value::Null);
    assert_eq!(recovered["reason_error"], Value::Null);
}

#[test]
fn tray_and_pipe_writes_converge_in_both_orders() {
    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let live = LiveRequest::new();
    let server = test_server(live.store(config.clone()));
    let (_publish, competitors) = watch::channel(None);
    let (tray_saved, tray_updates) = async_mpsc::unbounded_channel();
    with_pipe(
        |name, session| async move {
            serve_resident(&name, session, server, competitors, tray_updates).await
        },
        |name| async move {
            let mut writer = connect(&name).await;
            let mut watcher = connect(&name).await;
            call(
                &mut watcher,
                "sub",
                "events.subscribe",
                json!({"topics":["section.changed"]}),
            )
            .await;
            for (tray_first, revision) in [(true, 1), (false, 3)] {
                if tray_first {
                    live.toggle_tray(&config, &tray_saved);
                } else {
                    let response = call(
                        &mut writer,
                        "enable",
                        "section.patch",
                        keep_awake_patch(true, revision),
                    )
                    .await;
                    assert_keep_awake(&response["result"], true, true);
                }
                let event = read(&mut watcher).await.unwrap();
                assert_eq!(event["payload"]["revision"], revision + 1);
                assert_keep_awake(&event["payload"]["snapshot"], true, true);
                assert!(live.power.held.load(Ordering::SeqCst));
                assert_eq!(config.load(Section::KeepAwake).unwrap()["enabled"], true);

                if tray_first {
                    let response = call(
                        &mut writer,
                        "disable",
                        "section.patch",
                        keep_awake_patch(false, revision + 1),
                    )
                    .await;
                    assert_keep_awake(&response["result"], false, false);
                } else {
                    live.toggle_tray(&config, &tray_saved);
                }
                let event = read(&mut watcher).await.unwrap();
                assert_eq!(event["payload"]["revision"], revision + 2);
                assert_keep_awake(&event["payload"]["snapshot"], false, false);
                assert!(!live.power.held.load(Ordering::SeqCst));
                assert_eq!(config.load(Section::KeepAwake).unwrap()["enabled"], false);
            }
        },
    );
}

#[test]
fn tiers_preference_projects_to_status_and_all_other_sections() {
    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let live = LiveRequest::new();
    let server = test_server(live.store(config.clone()));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let mut watcher = connect(&name).await;
            call(
                &mut watcher,
                "sub",
                "events.subscribe",
                json!({"topics":["section.changed"]}),
            )
            .await;
            for (revision, enabled) in [(1, true), (2, false)] {
                let result = call(&mut client, "enabled", "section.action", json!({
                    "section":"tiers", "expected_revision":revision, "action_id":"tiers.set_enabled",
                    "params":{"enabled":enabled}
                })).await;
                assert_eq!(
                    result["result"]["effective_tier_and_control"]["tiers_enabled"],
                    enabled
                );
                let mut sections = std::collections::BTreeSet::new();
                for _ in 0..Section::ACTIVE.len() + Section::RESERVED.len() {
                    let event = read(&mut watcher).await.unwrap();
                    assert_eq!(event["correlation_id"], "enabled");
                    assert_eq!(event["payload"]["revision"], revision + 1);
                    let control = &event["payload"]["snapshot"]["effective_tier_and_control"];
                    assert_eq!(control["tiers_enabled"], enabled);
                    assert_eq!(control["effective_tier"], "unavailable");
                    assert_eq!(control["control_mode"], "unavailable");
                    assert_eq!(control["cause_code"], "tier_engine_unimplemented");
                    sections.insert(
                        section_from_name(event["payload"]["section"].as_str().unwrap()).unwrap(),
                    );
                }
                assert!(sections.contains(&Section::Status));
                let list = call(
                    &mut client,
                    "list",
                    "section.list",
                    json!({"include_reserved":true}),
                )
                .await;
                for snapshot in list["result"]["sections"].as_array().unwrap() {
                    assert_eq!(
                        snapshot["effective_tier_and_control"]["tiers_enabled"],
                        enabled
                    );
                }
                assert_eq!(
                    live.store(config.clone())
                        .snapshot(Section::Status)
                        .effective_tier_and_control
                        .tiers_enabled,
                    enabled
                );
            }
        },
    );
}

#[test]
fn a_failed_config_write_leaves_the_live_request_and_revision_untouched() {
    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    crate::keep_awake::config::save(&path, false).unwrap();
    std::fs::create_dir(crate::journal::store::temp_path_for(&path)).unwrap();
    let live = LiveRequest::new();
    let server = test_server(live.store(Arc::new(dir.config())));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let error = call(
                &mut client,
                "write",
                "section.patch",
                keep_awake_patch(true, 1),
            )
            .await;
            assert_eq!(error["error"]["error_code"], "degraded");
            assert_eq!(error["error"]["details"]["reason"], "config_io_failed");
            assert_eq!(error["error"]["details"]["write_outcome"], "not_persisted");
            assert_eq!(error["error"]["details"]["preference_saved"], false);
            let after = call(
                &mut client,
                "read",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_keep_awake(&after["result"], false, false);
            assert_eq!(after["result"]["revision"], 1);
            assert!(!live.power.held.load(Ordering::SeqCst));
            assert!(!crate::keep_awake::config::load(&path).unwrap());
        },
    );
}

#[test]
fn config_lock_or_unreadable_input_rejects_the_write_on_the_same_connection() {
    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    let live = LiveRequest::new();
    let config = Arc::new(dir.config());
    let server = test_server(live.store(config.clone()));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let lease = config.lock_live(Section::KeepAwake).unwrap();
            let blocked = call(
                &mut client,
                "locked",
                "section.patch",
                keep_awake_patch(true, 1),
            )
            .await;
            assert_eq!(blocked["error"]["details"]["reason"], "config_locked");
            assert_eq!(
                blocked["error"]["details"]["write_outcome"],
                "not_persisted"
            );
            assert!(!path.exists());
            drop(lease);

            std::fs::write(&path, "invalid").unwrap();
            let invalid = call(
                &mut client,
                "invalid",
                "section.patch",
                keep_awake_patch(true, 1),
            )
            .await;
            assert_eq!(invalid["error"]["details"]["reason"], "config_unreadable");
            assert_eq!(
                invalid["error"]["details"]["write_outcome"],
                "not_persisted"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "invalid");
            let snapshot = call(
                &mut client,
                "read",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_eq!(snapshot["result"]["revision"], 1);
            assert_keep_awake(&snapshot["result"], false, false);
        },
    );
}

#[test]
fn failed_replacement_with_old_preference_leaves_pipe_and_tray_live_state_unchanged() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    crate::keep_awake::config::save(&path, false).unwrap();
    let original = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .unwrap();
    let live = LiveRequest::new();
    let config = Arc::new(dir.config());
    let server = test_server(live.store(config.clone()));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let failed = call(
                &mut client,
                "replace",
                "section.patch",
                keep_awake_patch(true, 1),
            )
            .await;
            assert_eq!(failed["error"]["details"]["reason"], "config_io_failed");
            assert_eq!(failed["error"]["details"]["write_outcome"], "uncertain");
            assert!(failed["error"]["details"].get("preference_saved").is_none());
            let read_back = call(
                &mut client,
                "read-back",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_keep_awake(&read_back["result"], false, false);
            assert_eq!(read_back["result"]["revision"], 1);
            assert!(!live.power.held.load(Ordering::SeqCst));
            let (updates, mut tray_changes) = async_mpsc::unbounded_channel();
            assert!(live.try_toggle_tray(&config, &updates).is_err());
            assert!(matches!(
                tray_changes.try_recv(),
                Err(async_mpsc::error::TryRecvError::Empty)
            ));
            assert!(!live.power.held.load(Ordering::SeqCst));
            assert!(!crate::keep_awake::config::load(&path).unwrap());
            drop(original);
        },
    );
}

#[test]
fn replacement_error_with_saved_preference_applies_and_publishes_for_pipe_and_tray() {
    for through_tray in [false, true] {
        let dir = TempConfig::new();
        let path = crate::paths::keep_awake_config_path(&dir.0);
        crate::keep_awake::config::save(&path, false).unwrap();
        let mut config = dir.config();
        config.replace_for_test(|path| {
            crate::keep_awake::config::save(path, true).unwrap();
            Err(io::ErrorKind::PermissionDenied.into())
        });
        let config = Arc::new(config);
        let live = LiveRequest::new();
        let server = test_server(live.store(config.clone()));
        let (_publish, competitors) = watch::channel(None);
        let (updates, tray_changes) = async_mpsc::unbounded_channel();
        with_pipe(
            |name, session| async move {
                serve_resident(&name, session, server, competitors, tray_changes).await
            },
            |name| async move {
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
                if through_tray {
                    let saved = live.try_toggle_tray(&config, &updates).unwrap();
                    assert!(saved.enabled);
                    assert_eq!(
                        saved.recovered_error.unwrap().kind(),
                        io::ErrorKind::PermissionDenied
                    );
                } else {
                    let mut client = connect(&name).await;
                    let saved = call(
                        &mut client,
                        "patch",
                        "section.patch",
                        keep_awake_patch(true, 1),
                    )
                    .await;
                    assert_eq!(saved["ok"], true);
                    assert_keep_awake(&saved["result"], true, true);
                }
                loop {
                    let event = read(&mut watcher).await.unwrap();
                    let snapshot = &event["payload"]["snapshot"];
                    // The runtime observation may be published ahead of the tray save.
                    if snapshot["desired_settings"]["values"]["enabled"]["value"] == true {
                        assert_keep_awake(snapshot, true, true);
                        break;
                    }
                }
                assert!(live.power.held.load(Ordering::SeqCst));
                assert!(crate::keep_awake::config::load(&path).unwrap());
            },
        );
    }
}

struct SlowLock {
    start: Mutex<Option<oneshot::Sender<()>>>,
    release: Mutex<mpsc::Receiver<()>>,
    real: Win32ConfigLock,
}

#[test]
fn verify_listener_serves_no_clients_before_commit() {
    let dir = TempConfig::new();
    let logger = Arc::new(Logger::open(&dir.0).unwrap());
    let session = windows_pipe::session_id();
    let id = windows_pipe::new_instance_id().unwrap();
    let name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
    let (activate, pending) = tokio::sync::oneshot::channel();
    let pipe = Pipe::start_named(
        (name.clone(), session),
        None,
        watch::channel(Observations::default()).1,
        watch::channel(None).1,
        None,
        Arc::new(TestApply(|_| unreachable!())),
        Some(pending),
        None,
        None,
        logger,
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut handshake = Box::pin(connect(&name));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut handshake)
                .await
                .is_err()
        );
        assert!(activate.send(None).is_ok());
        let _client = tokio::time::timeout(TEST_DEADLINE, handshake)
            .await
            .unwrap();
    });
    pipe.stop(false);
}

#[test]
fn start_named_reports_the_bind_result_before_returning() {
    let dir = TempConfig::new();
    let logger = Arc::new(Logger::open(&dir.0).unwrap());
    let session = windows_pipe::session_id();
    let id = windows_pipe::new_instance_id().unwrap();
    let name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
    let client_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .unwrap();
    let _entered = client_runtime.enter();
    assert!(matches!(
        windows_pipe::open(&name),
        Err(error) if error.kind() == io::ErrorKind::NotFound
    ));
    let start = || {
        Pipe::start_named(
            (name.clone(), session),
            None,
            watch::channel(Observations::default()).1,
            watch::channel(None).1,
            None,
            Arc::new(TestApply(|_| unreachable!())),
            None,
            None,
            None,
            logger.clone(),
        )
    };
    let pipe = start().unwrap();
    assert!(windows_pipe::open(&name).is_ok());
    assert!(matches!(start(), Err(error) if error.kind() == io::ErrorKind::PermissionDenied));
    pipe.stop(false);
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
fn ordinary_stop_bounds_the_drain_and_fences_a_write_before_replacement() {
    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    let resident_lock = Win32ConfigLock::new(crate::paths::monitors_config_lock_path(&dir.0));
    let mut config = dir.config();
    let (start, started) = oneshot::channel();
    let (release, released) = mpsc::channel();
    config.replace_live_lock(Box::new(SlowLock {
        start: Mutex::new(Some(start)),
        release: Mutex::new(released),
        real: Win32ConfigLock::new(path.with_extension("lock")),
    }));
    let (_publish, observations) = watch::channel(Observations::default());
    let (_competitors, competitors) = watch::channel(None);
    let session = windows_pipe::session_id();
    let id = windows_pipe::new_instance_id().unwrap();
    let name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
    let logger = Arc::new(Logger::open(&dir.0).unwrap());
    let applied = Arc::new(AtomicBool::default());
    let pipe = Pipe::start_named(
        (name.clone(), session),
        Some(Arc::new(config)),
        observations,
        competitors,
        None,
        Arc::new(TestApply({
            let applied = applied.clone();
            move |_| {
                applied.store(true, Ordering::SeqCst);
                ApplyOutcome::Completed(Ok(()))
            }
        })),
        None,
        None,
        None,
        logger,
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut client = connect(&name).await;
        send(
            &mut client,
            &request("write", "section.patch", keep_awake_patch(true, 1)),
        )
        .await
        .unwrap();
        timeout(TEST_DEADLINE, started).await.unwrap().unwrap();

        let (stopped, stop_done) = oneshot::channel();
        let stop_thread = std::thread::spawn(move || {
            pipe.stop(false);
            let _ = stopped.send(());
        });
        timeout(TEST_DEADLINE / 2, stop_done)
            .await
            .unwrap()
            .unwrap();
        stop_thread.join().unwrap();
        assert!(read(&mut client).await.is_err());
        assert!(matches!(
            resident_lock.try_acquire_exclusive(),
            Err(GateError::AlreadyHeld)
        ));
        assert!(!path.exists());
    });
    release.send(()).unwrap();
    runtime.block_on(async {
        timeout(TEST_DEADLINE, async {
            while resident_lock.try_acquire_exclusive().is_err() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    });
    assert!(!applied.load(Ordering::SeqCst));
    assert!(!path.exists());
    let stale = crate::journal::store::temp_path_for(&path);
    assert!(stale.exists());
    assert_eq!(
        crate::keep_awake::config::load_preference(&path).unwrap(),
        None
    );
    dir.config().set_keep_awake(false).unwrap();
    assert!(!stale.exists());
    assert_eq!(
        crate::keep_awake::config::load_preference(&path).unwrap(),
        Some(false)
    );
}

#[test]
fn ordinary_stop_disconnects_clients_and_drains_a_write_past_replacement() {
    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    let session = windows_pipe::session_id();
    let id = windows_pipe::new_instance_id().unwrap();
    let name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
    let (start, started) = oneshot::channel();
    let start = Mutex::new(Some(start));
    let (release, released) = mpsc::channel();
    let released = Mutex::new(released);
    let logger = Arc::new(Logger::open(&dir.0).unwrap());
    let pipe = Pipe::start_named(
        (name.clone(), session),
        Some(Arc::new(dir.config())),
        watch::channel(Observations::default()).1,
        watch::channel(None).1,
        None,
        Arc::new(TestApply(move |_| {
            start.lock().unwrap().take().unwrap().send(()).unwrap();
            released
                .lock()
                .unwrap()
                .recv_timeout(TEST_DEADLINE)
                .unwrap();
            ApplyOutcome::Completed(Ok(()))
        })),
        None,
        None,
        None,
        logger,
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut client = connect(&name).await;
        send(
            &mut client,
            &request("write", "section.patch", keep_awake_patch(true, 1)),
        )
        .await
        .unwrap();
        timeout(TEST_DEADLINE, started).await.unwrap().unwrap();
        assert!(crate::keep_awake::config::load(&path).unwrap());
        let (stopped, mut stop_done) = oneshot::channel();
        let stop_thread = std::thread::spawn(move || {
            pipe.stop(false);
            stopped.send(()).unwrap();
        });
        assert!(read(&mut client).await.is_err());
        assert!(matches!(
            stop_done.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        release.send(()).unwrap();
        timeout(TEST_DEADLINE, stop_done).await.unwrap().unwrap();
        stop_thread.join().unwrap();
        assert!(crate::keep_awake::config::load(&path).unwrap());
    });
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
    let live = LiveRequest::new();
    let server = test_server(live.store(Arc::new(config)));
    let publish = live.observations;
    let (_competitors, competitors) = watch::channel(None);
    let (_tray_saved, tray_updates) = async_mpsc::unbounded_channel();
    with_pipe(
        |name, session| async move {
            serve_resident(&name, session, server, competitors, tray_updates).await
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
    let restarted = LiveRequest::new().store(Arc::new(dir.config()));
    let general = restarted.snapshot(Section::General);
    assert_eq!(general.revision, 1);
    assert_eq!(general.desired_settings.values["locale"].value, "fr-CA");
    assert_eq!(
        general.desired_settings.values["locale"].source_profile_id,
        "baseline"
    );
}

#[test]
fn competitor_comparison_ignores_refresh_churn_but_tracks_sampling_state_and_data() {
    let previous = json!({
        "tool_id":"powertoys_awake", "detection_source":"process_and_config", "active":null,
        "process":{"value":true,"freshness":"observed","observed_at_utc_ms":10},
        "setting":{"value":{"mode":1},"freshness":"observed","observed_at_utc_ms":10}
    });
    let mut refreshed = previous.clone();
    refreshed["process"]["observed_at_utc_ms"] = json!(20);
    refreshed["setting"]["observed_at_utc_ms"] = json!(20);
    assert!(same_competitor_fields(&previous, &refreshed));
    // A refresh first republishes the retained evidence as stale, then the new sample.
    let mut stale = refreshed.clone();
    stale["process"]["freshness"] = json!("stale");
    stale["setting"]["freshness"] = json!("stale");
    assert!(same_competitor_fields(&previous, &stale));
    assert!(same_competitor_fields(&stale, &refreshed));
    let mut pending = refreshed.clone();
    pending["setting"]["freshness"] = json!("pending");
    pending["setting"]["observed_at_utc_ms"] = json!(null);
    assert!(!same_competitor_fields(&previous, &pending));
    let mut unavailable = refreshed.clone();
    unavailable["process"]["freshness"] = json!("unavailable");
    assert!(!same_competitor_fields(&previous, &unavailable));
    refreshed["process"]["value"] = json!(false);
    assert!(!same_competitor_fields(&previous, &refreshed));
}

#[test]
fn tray_save_and_competitor_evidence_are_published() {
    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let live = LiveRequest::new();
    let server = test_server(live.store(config.clone()));
    let (publish, competitors) = watch::channel(None);
    let (tray_saved, tray_updates) = async_mpsc::unbounded_channel();
    with_pipe(
        |name, session| async move {
            serve_resident(&name, session, server, competitors, tray_updates).await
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

            live.toggle_tray(&config, &tray_saved);
            let event = read(&mut client).await.unwrap();
            assert_eq!(event["payload"]["revision"], 3);
            assert_eq!(
                event.pointer("/payload/snapshot/desired_settings/values/enabled/value"),
                Some(&json!(true))
            );
            assert_eq!(
                event.pointer("/payload/snapshot/observed_context/active"),
                Some(&json!(true))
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
        config
            .save(Section::KeepAwake, Values::new(), || Ok(()))
            .unwrap();
    }
    assert_eq!(
        crate::keep_awake::config::load_preference(&path).unwrap(),
        None
    );
    assert!(!crate::keep_awake::config::load(&path).unwrap());

    let tiers = dir.0.join("tiers.json");
    let unknown = r#"{"schema_version":2,"settings":{}}"#;
    std::fs::write(&tiers, unknown).unwrap();
    let mut store = LiveRequest::new().store(Arc::new(config));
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
fn keep_awake_preserves_same_version_extensions_and_refuses_newer_documents() {
    use crate::keep_awake::config as preference;

    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    let extension = r#""extension" : {"ratio":1.00000000000000001, "nested":{"enabled":true}}"#;
    let legacy = format!(r#"{{"schema_version":1,"enabled":true,{extension}}}"#);
    std::fs::write(&path, legacy).unwrap();
    let config = dir.config();
    assert!(preference::load(&path).unwrap());
    {
        let _lease = config.lock_live(Section::KeepAwake).unwrap();
        config
            .save(Section::KeepAwake, Values::new(), || Ok(()))
            .unwrap();
    }
    assert_eq!(preference::load_preference(&path).unwrap(), None);
    assert!(std::fs::read_to_string(&path).unwrap().contains(extension));
    config.set_keep_awake(true).unwrap();
    assert_eq!(preference::load_preference(&path).unwrap(), Some(true));
    assert!(std::fs::read_to_string(&path).unwrap().contains(extension));
    assert_eq!(
        preference::backup_before_edit(&path).unwrap_or_else(|_| panic!("valid document")),
        None
    );
    preference::save(&path, false).unwrap();
    assert!(!preference::load(&path).unwrap());
    assert!(std::fs::read_to_string(&path).unwrap().contains(extension));

    let future = r#"{"schema_version":2,"enabled":true,"extension":{"schema":2}}"#;
    std::fs::write(&path, future).unwrap();
    assert_eq!(
        config.set_keep_awake(false).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(matches!(
        preference::backup_before_edit(&path),
        Err(preference::PrepareEditError::UnsupportedVersion)
    ));
    assert_eq!(
        preference::save(&path, false).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), future);
}

#[test]
fn legacy_tray_visibility_does_not_hide_the_tray_or_block_locale_saves() {
    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let path = dir.0.join("general.json");
    std::fs::write(
        &path,
        r#"{"schema_version":1,"settings":{"locale":"en-US","tray_icon_enabled":false}}"#,
    )
    .unwrap();
    let server = test_server(LiveRequest::new().store(config.clone()));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let before = call(
                &mut client,
                "read",
                "section.get",
                json!({"section":"general"}),
            )
            .await;
            assert_eq!(
                before["result"]["desired_settings"]["values"]["tray_icon_enabled"]["value"],
                true
            );
            assert_eq!(
                before["result"]["desired_settings"]["values"]["locale"]["value"],
                "en-US"
            );
            let saved = call(&mut client, "locale", "section.action", json!({
                "section":"general", "action_id":"general.set_locale", "params":{"locale":"fr-CA"}
            })).await;
            assert_eq!(saved["ok"], true);
            let document: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            assert_eq!(document["settings"], json!({"locale":"fr-CA"}));
        },
    );
}

#[test]
fn general_locale_patches_publish_the_saved_choice_and_notify_the_window() {
    struct LocaleUpdates(mpsc::Sender<LocalePreference>);

    impl SectionWindow for LocaleUpdates {
        fn available(&self) -> bool {
            unreachable!()
        }

        fn apply(&self, _: bool) -> ApplyOutcome {
            unreachable!()
        }

        fn locale_changed(&self, preference: LocalePreference) {
            self.0.send(preference).unwrap();
        }
    }

    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let (notify, updates) = mpsc::channel();
    let server = test_server(RealStore::new(
        Some(config.clone()),
        watch::channel(Observations::default()).1,
        None,
        Arc::new(LocaleUpdates(notify)),
    ));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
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
            for (revision, saved, effective) in [(2, "fr", "fr"), (3, "system", "en")] {
                let result = call(
                    &mut client,
                    "locale",
                    "section.patch",
                    json!({
                        "section":"general", "expected_revision":revision - 1,
                        "patches":{"locale":{"op":"override", "value":saved}}
                    }),
                )
                .await;
                assert_eq!(result["ok"], true);
                let snapshot = &result["result"];
                assert_eq!(snapshot["revision"], revision);
                assert_eq!(snapshot["observed_context"]["locale_scope"], "all_surfaces");
                assert_eq!(
                    snapshot["observed_context"]["updates"],
                    crate::section_settings::running_updates_context()
                );
                assert_eq!(
                    snapshot["desired_settings"]["values"]["locale"]["value"],
                    saved
                );
                let event = read(&mut watcher).await.unwrap();
                assert_eq!(&event["payload"]["snapshot"], snapshot);
                assert_eq!(
                    updates
                        .try_recv()
                        .unwrap()
                        .effective(|| Some("en-US".into())),
                    effective
                );
                assert_eq!(config.load(Section::General).unwrap()["locale"], saved);
            }
        },
    );
}

#[test]
fn a_revision_checked_patch_detects_another_sessions_config_edit() {
    let dir = TempConfig::new();
    let server = test_server(LiveRequest::new().store(Arc::new(dir.config())));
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
                        || Ok(()),
                    )
                    .unwrap();
            }
            let patch = |expected_revision| {
                json!({"section":"general", "expected_revision":expected_revision,
                "patches":{"locale":{"op":"override", "value":"en-US"}}})
            };
            let error = call(&mut client, "stale", "section.patch", patch(1)).await;
            assert_eq!(error["error"]["error_code"], "revision_conflict");
            assert_eq!(error["error"]["details"]["current_revision"], 2);
            let saved = call(&mut client, "retry", "section.patch", patch(2)).await;
            assert_eq!(saved["result"]["revision"], 3);
            assert_eq!(
                saved.pointer("/result/desired_settings/values/locale/value"),
                Some(&json!("en-US"))
            );
            assert_eq!(
                saved.pointer("/result/desired_settings/values/locale/source_revision"),
                Some(&json!(3))
            );
            assert_eq!(
                other.load(Section::General).unwrap(),
                Values::from([("locale".into(), json!("en-US"))])
            );
        },
    );
}

#[test]
fn an_external_edit_refreshes_shared_intent_without_retargeting_the_local_request() {
    let dir = TempConfig::new();
    let path = crate::paths::keep_awake_config_path(&dir.0);
    crate::keep_awake::config::save(&path, false).unwrap();
    let config = Arc::new(dir.config());
    assert_eq!(config.startup_keep_awake().unwrap(), Some(false));

    // Another session changes the shared file between local initialization and pipe bind.
    let other = dir.config();
    other.set_keep_awake(true).unwrap();
    let live = LiveRequest::new();
    let server = test_server(live.store(config.clone()));
    let (_publish, competitors) = watch::channel(None);
    let (tray_saved, tray_updates) = async_mpsc::unbounded_channel();
    with_pipe(
        |name, session| async move {
            serve_resident(&name, session, server, competitors, tray_updates).await
        },
        |name| async move {
            let mut client = connect(&name).await;
            let initial = call(
                &mut client,
                "initial",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_keep_awake(&initial["result"], false, false);
            let conflict = call(
                &mut client,
                "conflict",
                "section.patch",
                keep_awake_patch(false, 1),
            )
            .await;
            assert_eq!(conflict["error"]["error_code"], "revision_conflict");
            let shared = call(
                &mut client,
                "shared",
                "section.get",
                json!({"section":"keepAwake"}),
            )
            .await;
            assert_keep_awake(&shared["result"], true, false);
            assert_eq!(
                shared["result"]["observed_context"]["session_enabled"],
                false
            );

            call(
                &mut client,
                "watch",
                "events.subscribe",
                json!({"topics":["section.changed"]}),
            )
            .await;
            live.toggle_tray(&config, &tray_saved);
            let event = read(&mut client).await.unwrap();
            let snapshot = &event["payload"]["snapshot"];
            assert_keep_awake(snapshot, true, true);
            assert_eq!(snapshot["observed_context"]["session_enabled"], true);
            assert!(crate::keep_awake::config::load(&path).unwrap());
        },
    );
}

#[test]
fn monitors_publish_discovery_and_save_the_layout_scale() {
    use crate::monitors::facts::{Known, MonitorFacts, Source, Status};
    use crate::monitors::identity::{
        AmbiguousDisplay, DiscoveredMonitor, DisplayMode, MonitorDetails, PhysicalSize,
    };
    let live = LiveRequest::new();
    let dir = TempConfig::new();
    let mut store = live.store(Arc::new(dir.config()));
    let pending = store.snapshot(Section::Monitors);
    assert_eq!(pending.capability.unavailable_reason, None);
    assert_eq!(pending.observed_context["discovery"], "pending");
    assert_eq!(pending.observed_context["monitors"], Value::Null);
    assert_eq!(
        pending.desired_settings.values["layout_scale"].value,
        "physical"
    );
    assert_eq!(
        pending.desired_settings.values["layout_anchor"].value,
        "start"
    );
    // Only the layout settings are writable; the monitor actions are not implemented yet.
    for action in &pending.actions {
        let expected = (!matches!(
            action.action_id.as_str(),
            "monitors.set_layout_scale" | "monitors.set_layout_anchor"
        ))
        .then_some("module_unimplemented");
        assert_eq!(
            action.unavailable_reason.as_deref(),
            expected,
            "{}",
            action.action_id
        );
    }
    let scale = |value: &str| {
        BTreeMap::from([(
            "layout_scale".to_string(),
            Patch::Override {
                value: json!(value),
            },
        )])
    };
    let mut overrides = crate::section_settings::Overrides::new();
    let invalid = crate::section_settings::apply_patch(
        Section::Monitors,
        scale("huge"),
        None,
        2,
        &mut overrides,
    );
    assert!(matches!(invalid, Err(error) if error.error_code == ErrorCode::OutOfBounds));
    crate::section_settings::apply_patch(
        Section::Monitors,
        scale("windows"),
        None,
        2,
        &mut overrides,
    )
    .unwrap();
    assert_eq!(
        crate::section_settings::resolve(Section::Monitors, 2, &overrides, None).values["layout_scale"]
            .value,
        "windows"
    );
    let anchor = |value: &str| {
        BTreeMap::from([(
            "layout_anchor".to_string(),
            Patch::Override {
                value: json!(value),
            },
        )])
    };
    let invalid = crate::section_settings::apply_patch(
        Section::Monitors,
        anchor("middle"),
        None,
        3,
        &mut overrides,
    );
    assert!(matches!(invalid, Err(error) if error.error_code == ErrorCode::OutOfBounds));
    crate::section_settings::apply_patch(Section::Monitors, anchor("end"), None, 3, &mut overrides)
        .unwrap();
    assert_eq!(
        crate::section_settings::resolve(Section::Monitors, 3, &overrides, None).values["layout_anchor"]
            .value,
        "end"
    );
    // The section accepts the write; persistence is the shared config path of writable sections.
    assert!(
        store
            .patch(PatchParams {
                section: "monitors".into(),
                expected_revision: Some(pending.revision),
                profile_id: None,
                patches: scale("windows"),
            })
            .is_ok()
    );

    let mut latest = live.observations.borrow().clone();
    latest.monitors = Some(MonitorsObservation::Observed(
        DiscoverySnapshot {
            monitors: vec![DiscoveredMonitor {
                display_name: r"\\.\DISPLAY1".into(),
                resource_id:
                    r"\\?\DISPLAY#SIM0001#5&10000000&0&UID1#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
                        .into(),
                edid_model_id: Some("SIM0001".into()),
                state_flags: 1,
                physical_monitor_count: 1,
            }],
            ambiguous: vec![AmbiguousDisplay {
                display_name: r"\\.\DISPLAY2".into(),
                physical_monitor_count: 2,
                interface_ids: Vec::new(),
                reason: "clone_or_multi_monitor",
            }],
        },
        vec![MonitorDetails {
            monitor_name: Some("Example 27".into()),
            adapter_name: None,
            desktop_mode: Some(DisplayMode {
                x: -2560,
                y: 0,
                width: 2560,
                height: 1440,
                refresh_hz: Some(144),
                rotation: 90,
            }),
            facts: Some(MonitorFacts {
                physical_size: Some(Known {
                    value: PhysicalSize {
                        width: 597,
                        height: 336,
                    },
                    status: Status::Reported,
                    source: Source::Edid,
                }),
                ..MonitorFacts::default()
            }),
        }],
    ));
    // Only Monitors changes; Status and Tiers keep their revisions.
    assert_eq!(store.observe(latest.clone()), [Section::Monitors]);
    let observed = store.snapshot(Section::Monitors).observed_context;
    assert_eq!(observed["discovery"], "observed");
    assert_eq!(observed["discovery_error"], Value::Null);
    assert_eq!(observed["monitors"][0]["display_name"], r"\\.\DISPLAY1");
    assert_eq!(observed["monitors"][0]["edid_model_id"], "SIM0001");
    assert_eq!(observed["monitors"][0]["physical_monitor_count"], 1);
    assert_eq!(observed["monitors"][0]["monitor_name"], "Example 27");
    assert_eq!(observed["monitors"][0]["adapter_name"], Value::Null);
    assert_eq!(
        observed["monitors"][0]["desktop_mode"],
        json!({"x": -2560, "y": 0, "width": 2560, "height": 1440, "refresh_hz": 144, "rotation": 90})
    );
    assert_eq!(
        observed["monitors"][0]["physical_size_mm"],
        json!({"width": 597, "height": 336})
    );
    assert_eq!(
        observed["monitors"][0]["facts"]["physical_size_mm"],
        json!({"value": {"width": 597, "height": 336}, "status": "reported", "source": "edid"})
    );
    assert_eq!(
        observed["monitors"][0]["facts"]["luminance_nits"],
        json!({"value": null, "status": "absent", "source": null})
    );
    assert_eq!(
        observed["ambiguous_displays"][0]["reason"],
        "clone_or_multi_monitor"
    );
    assert!(store.observe(latest.clone()).is_empty());

    latest.monitors = Some(MonitorsObservation::Failed(31));
    assert_eq!(store.observe(latest), [Section::Monitors]);
    let failed = store.snapshot(Section::Monitors).observed_context;
    assert_eq!(failed["discovery"], "failed");
    assert_eq!(failed["discovery_error"], 31);
    assert_eq!(failed["monitors"], Value::Null);
}

#[test]
fn monitors_view_settings_coexist_with_the_monitor_opt_ins() {
    use crate::monitors::config::MonitorsConfig;
    use crate::monitors::policy::MonitorInstanceSettings;
    let dir = TempConfig::new();
    // Opt-ins saved by `--opt-in`, in the file the core reads under its shared `monitors.lock`.
    let opt_ins = crate::paths::monitors_config_path(&dir.0);
    let mut hardware = MonitorsConfig::default();
    hardware.set(
        "ID1",
        MonitorInstanceSettings {
            opted_in: true,
            wake_at_lock_screen: true,
        },
    );
    hardware.save(&opt_ins).unwrap();
    let saved_opt_ins = std::fs::read(&opt_ins).unwrap();
    let server = test_server(LiveRequest::new().store(Arc::new(dir.config())));
    let view = dir.config();
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let before = call(
                &mut client,
                "get",
                "section.get",
                json!({"section":"monitors"}),
            )
            .await;
            // The opt-in document is not the page's settings file, so the section stays readable.
            assert_eq!(
                before.pointer("/result/capability/unavailable_reason"),
                Some(&Value::Null)
            );
            let saved = call(
                &mut client,
                "patch",
                "section.patch",
                json!({"section":"monitors", "expected_revision":before["result"]["revision"],
                "patches":{"layout_scale":{"op":"override", "value":"windows"}}}),
            )
            .await;
            // The write lock is the page's own, so the core's shared lease does not refuse it.
            assert_eq!(
                saved.pointer("/result/desired_settings/values/layout_scale/value"),
                Some(&json!("windows")),
                "{saved}"
            );
            assert_eq!(
                view.load(Section::Monitors).unwrap(),
                Values::from([("layout_scale".into(), json!("windows"))])
            );
            assert_eq!(std::fs::read(&opt_ins).unwrap(), saved_opt_ins);
            assert_eq!(
                MonitorsConfig::load_strict(&opt_ins)
                    .unwrap()
                    .get("ID1")
                    .map(|settings| settings.opted_in),
                Some(true)
            );
            // A later opt-in edit leaves the page's settings alone.
            hardware.set(
                "ID2",
                MonitorInstanceSettings {
                    opted_in: true,
                    wake_at_lock_screen: false,
                },
            );
            hardware.save(&opt_ins).unwrap();
            assert_eq!(
                view.load(Section::Monitors).unwrap()["layout_scale"],
                "windows"
            );
            assert_eq!(MonitorsConfig::load_strict(&opt_ins).unwrap().len(), 2);
        },
    );
}

#[test]
fn basic_topology_stays_visible_without_details_and_keeps_known_details() {
    use crate::monitors::facts::{Known, MonitorFacts, Source, Status};
    use crate::monitors::identity::{DiscoveredMonitor, DiscoverySnapshot, MonitorDetails};
    fn known<T>(value: T) -> Option<Known<T>> {
        Some(Known {
            value,
            status: Status::Reported,
            source: Source::Ccd,
        })
    }
    let snapshot = DiscoverySnapshot {
        monitors: vec![DiscoveredMonitor {
            display_name: r"\\.\DISPLAY1".into(),
            resource_id: "ID1".into(),
            edid_model_id: None,
            state_flags: 1,
            physical_monitor_count: 1,
        }],
        ambiguous: Vec::new(),
    };
    let details = |facts| {
        vec![MonitorDetails {
            monitor_name: None,
            facts: Some(facts),
            ..Default::default()
        }]
    };
    let lasting = MonitorFacts {
        name: known("Example 27".into()),
        ..Default::default()
    };
    let known = MonitorsObservation::Observed(
        snapshot.clone(),
        details(MonitorFacts {
            hdr_supported: known(true),
            bits_per_color: known(10),
            ..lasting.clone()
        }),
    );

    // Basic observation of the same topology keeps the details, without what a display change can
    // alter; another topology drops them.
    let mut basic = MonitorsObservation::from_result(Ok((&snapshot, &[])));
    basic.keep_details_of(Some(&known));
    assert_eq!(
        basic,
        MonitorsObservation::Observed(snapshot.clone(), details(lasting))
    );
    // The fast sources do not take away what WMI said, until it answers again.
    let from_wmi = || MonitorFacts {
        name: Some(Known {
            value: "Example 27".into(),
            status: Status::Reported,
            source: Source::Wmi,
        }),
        ..Default::default()
    };
    let answered = MonitorsObservation::Observed(snapshot.clone(), details(from_wmi()));
    for (wmi_pending, kept) in [(true, from_wmi()), (false, MonitorFacts::default())] {
        let read = MonitorFacts {
            wmi_pending,
            ..Default::default()
        };
        let mut next = MonitorsObservation::Observed(snapshot.clone(), details(read));
        next.keep_details_of(Some(&answered));
        let kept = MonitorFacts {
            wmi_pending,
            ..kept
        };
        assert_eq!(
            next,
            MonitorsObservation::Observed(snapshot.clone(), details(kept))
        );
    }
    // The name of the facts stands in for the one the live connection did not give.
    assert_eq!(
        monitors_context(Some(&basic))["monitors"][0]["monitor_name"],
        "Example 27"
    );
    let mut other = snapshot.clone();
    other.monitors[0].resource_id = "ID2".into();
    let mut replugged = MonitorsObservation::from_result(Ok((&other, &[])));
    replugged.keep_details_of(Some(&known));
    assert_eq!(replugged, MonitorsObservation::Observed(other, Vec::new()));

    // Without details the monitor is still listed, with its optional facts null.
    let context = monitors_context(Some(&replugged));
    assert_eq!(context["monitors"][0]["resource_id"], "ID2");
    assert_eq!(context["monitors"][0]["monitor_name"], Value::Null);
    assert_eq!(context["monitors"][0]["facts"], Value::Null);
}

struct TestQuitWindow {
    coordinator: Arc<crate::quit::Coordinator>,
    posted: Arc<std::sync::Mutex<std::sync::mpsc::Sender<usize>>>,
}

impl TestQuitWindow {
    fn new(coordinator: Arc<crate::quit::Coordinator>) -> (Self, std::sync::mpsc::Receiver<usize>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (
            Self {
                coordinator,
                posted: Arc::new(std::sync::Mutex::new(tx)),
            },
            rx,
        )
    }
}

impl SectionWindow for TestQuitWindow {
    fn available(&self) -> bool {
        !self.coordinator.quitting()
    }

    fn apply(&self, _: bool) -> ApplyOutcome {
        ApplyOutcome::Completed(Ok(()))
    }

    fn locale_changed(&self, _: LocalePreference) {}

    fn quitting(&self) -> bool {
        self.coordinator.quitting()
    }

    fn quit_allowed(&self) -> Result<(), &'static str> {
        self.coordinator.pipe_quit_availability()
    }

    fn request_quit(
        &self,
        params: crate::quit::QuitParams,
    ) -> Result<crate::quit::PipeQuitTicket, crate::quit::QuitRefusal> {
        self.coordinator.request_pipe(params, |attempt| {
            self.posted.lock().unwrap().send(attempt).is_ok()
        })
    }
}

#[test]
fn core_quit_descriptor_and_invalid_requests() {
    use crate::quit::{Outcome, Restoration};

    let coordinator = Arc::new(crate::quit::Coordinator::default());
    let (window, attempts) = TestQuitWindow::new(Arc::clone(&coordinator));
    let dir = TempConfig::new();
    let store = RealStore::new(
        Some(Arc::new(dir.config())),
        watch::channel(Observations::default()).1,
        None,
        Arc::new(window),
    );
    let server = test_server(store);
    let coord_for_client = Arc::clone(&coordinator);
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut client = connect(&name).await;
            let status = call(
                &mut client,
                "st",
                "section.get",
                json!({"section":"status"}),
            )
            .await;
            assert_eq!(status["ok"], true);
            assert_eq!(status["result"]["actions"][0]["action_id"], "core.quit");
            assert_eq!(status["result"]["actions"][0]["allowed"], true);
            assert_eq!(
                status["result"]["actions"][0]["unavailable_reason"],
                Value::Null
            );

            // Private updater level, unknown fields, and bad types fail with invalid_params.
            for bad in [
                json!({"require_swap_safe": true}),
                json!({"unknown": true}),
                json!({"require_clean": "yes"}),
                json!({"installer_stop": 1}),
            ] {
                let resp = call(
                    &mut client,
                    "bad",
                    "section.action",
                    json!({"section":"status", "action_id":"core.quit", "params": bad}),
                )
                .await;
                assert_eq!(resp["ok"], false);
                assert_eq!(resp["error"]["error_code"], "invalid_params");
            }

            // Stale expected_revision is rejected; wrong section is rejected.
            let stale = call(
                &mut client,
                "stale",
                "section.action",
                json!({"section":"status", "action_id":"core.quit", "expected_revision": 99, "params":{}}),
            )
            .await;
            assert_eq!(stale["error"]["error_code"], "revision_conflict");
            let wrong_section = call(
                &mut client,
                "wrong",
                "section.action",
                json!({"section":"general", "action_id":"core.quit", "params":{}}),
            )
            .await;
            assert_eq!(wrong_section["error"]["error_code"], "action_unavailable");
            assert_eq!(
                wrong_section["error"]["details"]["unavailable_reason"],
                "unknown_action"
            );

            // Updater-owned stop (ADR 0038 §3): the Status descriptor stays allowed because a
            // user quit joins it, `require_clean` included; an installer stop is refused.
            let updater_coord = Arc::new(crate::quit::Coordinator::default());
            let _wait = updater_coord.request_updater(true, |_| true).unwrap();
            assert_eq!(updater_coord.pipe_quit_availability(), Ok(()));
            for require_clean in [false, true] {
                assert_eq!(
                    updater_coord
                        .request_pipe(
                            crate::quit::QuitParams {
                                require_clean,
                                installer_stop: true,
                            },
                            |_| panic!("must not post")
                        )
                        .err(),
                    Some(crate::quit::QuitRefusal::UpdateInProgress)
                );
            }
            assert!(
                updater_coord
                    .request_pipe(
                        crate::quit::QuitParams {
                            require_clean: true,
                            installer_stop: false,
                        },
                        |_| panic!("a join posts nothing")
                    )
                    .is_ok()
            );

            // Late core.quit in Phase::Finishing reports quit_in_progress.
            let _ticket = coord_for_client
                .request_pipe(crate::quit::QuitParams::default(), |_| true)
                .unwrap();
            assert!(coord_for_client.begin_run(1));
            let _decision = coord_for_client.decide(Outcome {
                restoration: Restoration::NoneOwned,
                unresolved_records: 0,
                workers_in_flight: 0,
                ui_exited: true,
            });
            let finishing_status = call(
                &mut client,
                "st2",
                "section.get",
                json!({"section":"status"}),
            )
            .await;
            assert_eq!(finishing_status["result"]["actions"][0]["allowed"], false);
            assert_eq!(
                finishing_status["result"]["actions"][0]["unavailable_reason"],
                "quit_in_progress"
            );
            let late = call(
                &mut client,
                "late",
                "section.action",
                json!({"section":"status", "action_id":"core.quit", "params":{}}),
            )
            .await;
            assert_eq!(late["error"]["error_code"], "action_unavailable");
            assert_eq!(
                late["error"]["details"]["unavailable_reason"],
                "quit_in_progress"
            );
            drop(attempts);
        },
    );
}

#[test]
fn core_quit_fences_mutations_and_survives_past_control_timeout() {
    use crate::quit::{Outcome, Restoration};

    let coordinator = Arc::new(crate::quit::Coordinator::default());
    let (window, attempts) = TestQuitWindow::new(Arc::clone(&coordinator));
    let dir = TempConfig::new();
    let store = RealStore::new(
        Some(Arc::new(dir.config())),
        watch::channel(Observations::default()).1,
        None,
        Arc::new(window),
    );
    let server = test_server(store);
    let coord_driver = Arc::clone(&coordinator);
    let driver = std::thread::spawn(move || {
        let attempt = attempts.recv().unwrap();
        assert!(coord_driver.begin_run(attempt));
        // Exceed CONTROL_TIMEOUT (2 s) to prove Reply::Quit waits outside it.
        std::thread::sleep(CONTROL_TIMEOUT + Duration::from_millis(250));
        let decision = coord_driver.decide(Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        });
        assert!(decision.exit);
        assert!(coord_driver.finish_and_flush(decision, crate::quit::QUIT_FLUSH_WAIT));
    });
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut quitter = connect(&name).await;
            let mut observer = connect(&name).await;
            send(
                &mut quitter,
                &json!({
                    "envelope":"request", "id":"q1", "correlation_id":"c-q1",
                    "method":"section.action",
                    "params":{"section":"status", "action_id":"core.quit", "expected_revision": 1, "params":{}}
                }),
            )
            .await
            .unwrap();

            // Wait until the coordinator enters Restoring.
            let wait_deadline = Instant::now() + Duration::from_secs(2);
            while !coordinator.quitting() && Instant::now() < wait_deadline {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(coordinator.quitting());

            // section.get still succeeds while quitting.
            let status = call(
                &mut observer,
                "s1",
                "section.get",
                json!({"section":"status"}),
            )
            .await;
            assert_eq!(status["ok"], true);
            assert_eq!(status["result"]["actions"][0]["allowed"], true);

            // Patches, actions, lighting actions, and lease.acquire are fenced with quit_in_progress.
            let patch = call(
                &mut observer,
                "p1",
                "section.patch",
                json!({"section":"general", "expected_revision":1, "patches":{"locale":{"op":"override","value":"fr"}}}),
            )
            .await;
            assert_eq!(patch["error"]["error_code"], "action_unavailable");
            assert_eq!(
                patch["error"]["details"]["unavailable_reason"],
                "quit_in_progress"
            );
            let keep = call(
                &mut observer,
                "a1",
                "section.action",
                json!({"section":"keepAwake", "action_id":"keepAwake.set_enabled", "params":{"enabled":true}}),
            )
            .await;
            assert_eq!(
                keep["error"]["details"]["unavailable_reason"],
                "quit_in_progress"
            );
            let lighting = call(
                &mut observer,
                "l1",
                "section.action",
                json!({"section":"lighting", "action_id":"lighting.refresh", "params":{}}),
            )
            .await;
            assert_eq!(
                lighting["error"]["details"]["unavailable_reason"],
                "quit_in_progress"
            );
            let lease = call(&mut observer, "le1", "lease.acquire", json!({})).await;
            assert_eq!(lease["error"]["error_code"], "action_unavailable");
            assert_eq!(
                lease["error"]["details"]["unavailable_reason"],
                "quit_in_progress"
            );

            // Quitter receives the complete outcome even after > CONTROL_TIMEOUT.
            let done = read(&mut quitter).await.unwrap();
            assert_eq!(done["ok"], true);
            assert_eq!(done["result"]["restoration"], "complete");
            assert_eq!(done["result"]["ui_exited"], true);
        },
    );
    driver.join().unwrap();
}

#[test]
fn core_quit_concurrent_mixed_join_and_refusal_retry() {
    use crate::quit::{Outcome, Restoration};

    // 1. Mixed join (clean + plain) on unclean outcome: clean gets restoration_not_clean
    //    without write_outcome; plain gets ok: true; both flushed before shutdown.
    let coordinator = Arc::new(crate::quit::Coordinator::default());
    let (window, attempts) = TestQuitWindow::new(Arc::clone(&coordinator));
    let dir = TempConfig::new();
    let store = RealStore::new(
        Some(Arc::new(dir.config())),
        watch::channel(Observations::default()).1,
        None,
        Arc::new(window),
    );
    let server = test_server(store);
    let coord_driver = Arc::clone(&coordinator);
    let driver = std::thread::spawn(move || {
        let attempt = attempts.recv().unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(coord_driver.begin_run(attempt));
        let decision = coord_driver.decide(Outcome {
            restoration: Restoration::Incomplete,
            unresolved_records: 2,
            workers_in_flight: 0,
            ui_exited: true,
        });
        assert!(decision.exit);
        assert!(coord_driver.finish_and_flush(decision, crate::quit::QUIT_FLUSH_WAIT));
    });
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut clean = connect(&name).await;
            let mut plain = connect(&name).await;
            send(
                &mut clean,
                &json!({
                    "envelope":"request", "id":"clean", "correlation_id":"c-clean",
                    "method":"section.action",
                    "params":{"section":"status", "action_id":"core.quit", "params":{"require_clean": true}}
                }),
            )
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            send(
                &mut plain,
                &json!({
                    "envelope":"request", "id":"plain", "correlation_id":"c-plain",
                    "method":"section.action",
                    "params":{"section":"status", "action_id":"core.quit", "params":{}}
                }),
            )
            .await
            .unwrap();
            let clean_reply = read(&mut clean).await.unwrap();
            let plain_reply = read(&mut plain).await.unwrap();
            assert_eq!(clean_reply["ok"], false);
            assert_eq!(clean_reply["error"]["error_code"], "action_unavailable");
            assert_eq!(
                clean_reply["error"]["details"]["unavailable_reason"],
                "restoration_not_clean"
            );
            assert_eq!(clean_reply["error"]["details"]["unresolved_records"], 2);
            assert!(clean_reply["error"].get("write_outcome").is_none());
            assert_eq!(plain_reply["ok"], true);
            assert_eq!(plain_reply["result"]["restoration"], "incomplete");
        },
    );
    driver.join().unwrap();

    // 2. Concurrent clean refusal keeps pipe open; subsequent patch and retry succeed.
    let coordinator = Arc::new(crate::quit::Coordinator::default());
    let (window, attempts) = TestQuitWindow::new(Arc::clone(&coordinator));
    let dir = TempConfig::new();
    let store = RealStore::new(
        Some(Arc::new(dir.config())),
        watch::channel(Observations::default()).1,
        None,
        Arc::new(window),
    );
    let server = test_server(store);
    let coord_driver = Arc::clone(&coordinator);
    let driver = std::thread::spawn(move || {
        // First attempt refused (ui_exited = false).
        let first = attempts.recv().unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(coord_driver.begin_run(first));
        let d1 = coord_driver.decide(Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: false,
        });
        assert!(!d1.exit);
        assert!(coord_driver.finish_and_flush(d1, Duration::ZERO));

        // Second attempt succeeds cleanly.
        let second = attempts.recv().unwrap();
        assert!(coord_driver.begin_run(second));
        let d2 = coord_driver.decide(Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        });
        assert!(d2.exit);
        assert!(coord_driver.finish_and_flush(d2, crate::quit::QUIT_FLUSH_WAIT));
    });
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut c1 = connect(&name).await;
            let mut c2 = connect(&name).await;
            for (c, id) in [(&mut c1, "r1"), (&mut c2, "r2")] {
                send(
                    c,
                    &json!({
                        "envelope":"request", "id": id, "correlation_id": id,
                        "method":"section.action",
                        "params":{"section":"status", "action_id":"core.quit", "params":{"require_clean": true}}
                    }),
                )
                .await
                .unwrap();
            }
            let r1 = read(&mut c1).await.unwrap();
            let r2 = read(&mut c2).await.unwrap();
            assert_eq!(
                r1["error"]["details"]["unavailable_reason"],
                "restoration_not_clean"
            );
            assert_eq!(
                r2["error"]["details"]["unavailable_reason"],
                "restoration_not_clean"
            );
            assert_eq!(r1["error"]["details"]["ui_exited"], false);

            // Pipe stays open and accepts writes again after refusal.
            let patch = call(
                &mut c1,
                "p2",
                "section.patch",
                json!({"section":"general", "expected_revision":1, "patches":{"locale":{"op":"override","value":"fr"}}}),
            )
            .await;
            assert_eq!(patch["ok"], true);

            let retry = call(
                &mut c1,
                "r3",
                "section.action",
                json!({"section":"status", "action_id":"core.quit", "params":{"require_clean": true}}),
            )
            .await;
            assert_eq!(retry["ok"], true);
            assert_eq!(retry["result"]["ui_exited"], true);
        },
    );
    driver.join().unwrap();
}

#[test]
fn core_quit_stalled_joined_client_does_not_lose_responsive_reply() {
    use crate::quit::{Outcome, Restoration};

    let coordinator = Arc::new(crate::quit::Coordinator::default());
    let (window, attempts) = TestQuitWindow::new(Arc::clone(&coordinator));
    let dir = TempConfig::new();
    let store = RealStore::new(
        Some(Arc::new(dir.config())),
        watch::channel(Observations::default()).1,
        None,
        Arc::new(window),
    );
    let server = test_server(store);
    let coord_driver = Arc::clone(&coordinator);
    let (elapsed_tx, elapsed_rx) = std::sync::mpsc::channel();
    let driver = std::thread::spawn(move || {
        let attempt = attempts.recv().unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(coord_driver.begin_run(attempt));
        let decision = coord_driver.decide(Outcome {
            restoration: Restoration::NoneOwned,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        });
        let start = Instant::now();
        let all_flushed = coord_driver.finish_and_flush(decision, crate::quit::QUIT_FLUSH_WAIT);
        let _ = elapsed_tx.send((all_flushed, start.elapsed()));
    });
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let mut stalled = connect(&name).await;
            let mut responsive = connect(&name).await;
            send(
                &mut stalled,
                &json!({
                    "envelope":"request", "id":"st", "correlation_id":"c-st",
                    "method":"section.action",
                    "params":{"section":"status", "action_id":"core.quit", "params":{}}
                }),
            )
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            send(
                &mut responsive,
                &json!({
                    "envelope":"request", "id":"ok", "correlation_id":"c-ok",
                    "method":"section.action",
                    "params":{"section":"status", "action_id":"core.quit", "params":{}}
                }),
            )
            .await
            .unwrap();
            let reply = read(&mut responsive).await.unwrap();
            assert_eq!(reply["ok"], true);
            assert_eq!(reply["result"]["restoration"], "none_owned");
            // Keep `stalled` open without reading until the driver completes.
            let (_all_flushed, elapsed) = elapsed_rx.recv().unwrap();
            assert!(elapsed < Duration::from_secs(2), "elapsed: {elapsed:?}");
            drop(stalled);
        },
    );
    driver.join().unwrap();
}

#[test]
fn update_mode_patch_still_authorizes_sibling_keys() {
    let dir = TempConfig::new();
    let live = LiveRequest::new();
    let mut store = live.store(Arc::new(dir.config()));
    let service = Service::for_test_idle(dir.0.clone());
    assert_eq!(service.reason("updates.set_mode"), None);
    store.updater = Some(service);

    let err = store
        .patch(PatchParams {
            section: "general".into(),
            expected_revision: None,
            profile_id: None,
            patches: BTreeMap::from([
                (
                    "update_mode".into(),
                    Patch::Override {
                        value: json!("manual"),
                    },
                ),
                (
                    "tray_icon_enabled".into(),
                    Patch::Override {
                        value: json!(false),
                    },
                ),
            ]),
        })
        .err()
        .expect("multi-key patch containing tray_icon_enabled must fail closed");
    assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
    assert_eq!(
        err.details,
        Some(json!({"unavailable_reason": TRAY_VISIBILITY_UNAVAILABLE}))
    );

    // Allowed sibling key with update_mode still succeeds.
    assert!(
        store
            .patch(PatchParams {
                section: "general".into(),
                expected_revision: None,
                profile_id: None,
                patches: BTreeMap::from([
                    (
                        "update_mode".into(),
                        Patch::Override {
                            value: json!("manual"),
                        },
                    ),
                    (
                        "locale".into(),
                        Patch::Override {
                            value: json!("fr-CA"),
                        },
                    ),
                ]),
            })
            .is_ok()
    );
}

#[test]
fn a_ui_started_while_an_install_drains_is_refused_at_its_handshake() {
    struct Draining(Window);

    impl SectionWindow for Draining {
        fn available(&self) -> bool {
            self.0.available()
        }

        fn apply(&self, enabled: bool) -> ApplyOutcome {
            self.0.apply(enabled)
        }

        fn locale_changed(&self, preference: LocalePreference) {
            self.0.locale_changed(preference);
        }

        fn updating_draining(&self) -> bool {
            true
        }
    }

    let dir = TempConfig::new();
    let config = Arc::new(dir.config());
    let live = LiveRequest::new();
    let server = test_server(RealStore::new(
        Some(config),
        live.observations.subscribe(),
        None,
        Arc::new(Draining(live.apply.clone())),
    ));
    with_pipe(
        |name, session| async move { serve_shared(&name, session, server).await },
        |name| async move {
            let hello = |client_name: &str| Hello {
                kind: HelloType::Hello,
                protocol_version: VERSION,
                supported_versions: vec![VERSION],
                client_name: client_name.into(),
                client_version: "0.1.0".into(),
                client_instance_id: windows_pipe::new_instance_id().unwrap(),
                mock_profile: None,
            };
            // ADR 0038 §3: the UI gets `update_in_progress` before any request and exits.
            let mut ui = windows_pipe::open(&name).unwrap();
            send(&mut ui, &hello("powertamer-ui")).await.unwrap();
            let refused = read(&mut ui).await.unwrap();
            assert_eq!(refused["envelope"], "response");
            assert_eq!(refused["error"]["error_code"], "action_unavailable");
            assert_eq!(
                refused["error"]["details"]["unavailable_reason"],
                "update_in_progress"
            );
            // Other clients still connect, so `pwrtmr` can report the install.
            let mut cli = windows_pipe::open(&name).unwrap();
            send(&mut cli, &hello("pwrtmr")).await.unwrap();
            assert_eq!(read(&mut cli).await.unwrap()["type"], "welcome");
        },
    );
}

#[test]
fn install_source_action_enforces_availability_revision_params_and_installed_identity() {
    let dir = TempConfig::new();
    let live = LiveRequest::new();
    let mut store = live.store(Arc::new(dir.config()));
    let service = Service::for_test_idle(dir.0.clone());
    assert_eq!(service.reason(SOURCE_INSTALL_ACTION), Some("not_installed"));
    store.updater = Some(service);

    let pkg = dir.0.join("pkg").to_string_lossy().into_owned();
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let digest = "a".repeat(64);
    let package_digest = "b".repeat(64);
    let err = store
        .action(ActionParams {
            section: "general".into(),
            action_id: SOURCE_INSTALL_ACTION.into(),
            expected_revision: Some(1),
            params: json!({
                "package_path": pkg,
                "expected_commit": commit,
                "expected_source_digest": digest,
                "expected_package_digest": package_digest,
                "expected_installed_version": "0.1.0-local",
                "expected_installed_commit": commit,
            }),
        })
        .err()
        .expect("not_installed must refuse updates.install_source");
    assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
    assert_eq!(
        err.details,
        Some(json!({"unavailable_reason": "not_installed"}))
    );
}
