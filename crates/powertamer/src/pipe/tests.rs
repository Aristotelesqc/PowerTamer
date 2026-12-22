use super::*;
use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::sync::oneshot;

#[derive(Deserialize)]
struct Fixture {
    #[serde(default)]
    scenarios: Scenarios,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
pub(super) struct Step {
    client: String,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Operation {
    Open { open: bool },
    Close { close: bool },
    Eof { eof: bool },
    Send { send: Value },
    Expect { expect: BTreeMap<String, Value> },
    Raw { raw: RawFrame },
}

#[derive(Deserialize)]
struct RawFrame {
    length: Option<u32>,
    #[serde(default)]
    bytes: Vec<u8>,
    repeat: Option<u8>,
}

pub(super) const TEST_DEADLINE: Duration = Duration::from_secs(5);

fn with_mock<F, T>(scenarios: Scenarios, check: F)
where
    F: FnOnce(String) -> T,
    T: Future<Output = ()>,
{
    with_pipe(
        |name, session| async move { serve(&name, session, MockStore::new(scenarios)).await },
        check,
    );
}

pub(super) fn with_pipe<S, Service, F, T>(start: S, check: F)
where
    S: FnOnce(String, Option<u32>) -> Service,
    Service: Future<Output = io::Result<()>> + Send + 'static,
    F: FnOnce(String) -> T,
    T: Future<Output = ()>,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let session = windows_pipe::session_id();
        let id = windows_pipe::new_instance_id().unwrap();
        let name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
        let server = tokio::spawn(start(name.clone(), session));
        tokio::task::yield_now().await;
        if server.is_finished() {
            panic!("fixture pipe failed to start: {:?}", server.await);
        }
        check(name).await;
        server.abort();
        let _ = server.await;
    });
}

pub(super) async fn read(peer: &mut NamedPipeClient) -> Result<Value, FrameError> {
    timeout(TEST_DEADLINE, receive(peer))
        .await
        .expect("fixture timed out reading a frame")
}

pub(super) async fn steps(name: String, steps: Vec<Step>) {
    let mut peers = BTreeMap::new();
    let mut subscriptions = BTreeMap::<String, Value>::new();
    for (index, step) in steps.into_iter().enumerate() {
        let client = step.client;
        match step.operation {
            Operation::Open { open } => {
                assert!(open);
                let peer = windows_pipe::open(&name).expect("open fixture pipe");
                assert!(peers.insert(client, peer).is_none());
            }
            Operation::Close { close } => {
                assert!(close);
                assert!(peers.remove(&client).is_some());
                subscriptions.remove(&client);
            }
            Operation::Eof { eof } => {
                assert!(eof);
                let mut peer = peers.remove(&client).unwrap();
                let result = read(&mut peer).await;
                assert!(
                    matches!(result, Err(FrameError::Io(ref error)) if is_disconnected(error) || matches!(
                        error.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                    )),
                    "step {}: expected closed pipe, got {result:?}",
                    index + 1
                );
            }
            Operation::Send { send: mut frame } => {
                if frame
                    .pointer("/params/subscription_id")
                    .and_then(Value::as_str)
                    == Some("$subscription")
                {
                    frame["params"]["subscription_id"] = subscriptions[&client].clone();
                }
                timeout(TEST_DEADLINE, send(peers.get_mut(&client).unwrap(), &frame))
                    .await
                    .unwrap()
                    .unwrap();
            }
            Operation::Expect { expect } => {
                let frame = read(peers.get_mut(&client).unwrap())
                    .await
                    .unwrap_or_else(|error| {
                        panic!("step {}: expected {expect:?}, got {error:?}", index + 1)
                    });
                for (path, expected) in expect {
                    assert_eq!(
                        frame.pointer(&path),
                        Some(&expected),
                        "step {}: {path}, frame = {frame}",
                        index + 1
                    );
                }
                if let Some(subscription) = frame.pointer("/result/subscription_id") {
                    subscriptions.insert(client, subscription.clone());
                }
            }
            Operation::Raw { raw } => {
                let len = raw.length.unwrap_or(raw.bytes.len() as u32);
                let mut frame = len.to_le_bytes().to_vec();
                if let Some(byte) = raw.repeat {
                    frame.resize(4 + len as usize, byte);
                } else {
                    frame.extend(raw.bytes);
                }
                timeout(
                    TEST_DEADLINE,
                    peers.get_mut(&client).unwrap().write_all(&frame),
                )
                .await
                .unwrap()
                .unwrap();
            }
        }
    }
}

fn fixture(key: &str) {
    let Fixture {
        scenarios,
        steps: script,
    } = load_fixture(key);
    with_mock(scenarios, |name| {
        steps(name, expect_profile(script, MockProfile::Conformance))
    });
}

/// The shared fixtures run unchanged against the real server. A mock server also requires the
/// expected profile in `hello` (ADR 0022), so add it for the mock run only.
fn expect_profile(script: Vec<Step>, profile: MockProfile) -> Vec<Step> {
    script
        .into_iter()
        .map(|mut step| {
            if let Operation::Send { send } = &mut step.operation
                && send.get("type") == Some(&json!("hello"))
                && send.get("mock_profile").is_none()
            {
                send["mock_profile"] = json!(profile);
            }
            step
        })
        .collect()
}

fn load_fixture(key: &str) -> Fixture {
    let mut cases: BTreeMap<String, Fixture> =
        serde_json::from_str(include_str!("../../tests/fixtures/core-pipe.json")).unwrap();
    cases.remove(key).unwrap()
}

macro_rules! shared_fixtures {
    ($($name:ident),+ $(,)?) => {
        $(#[test] fn $name() {
            let key = stringify!($name);
            fixture(key);
            real::tests::run_fixture(load_fixture(key).steps);
        })+
    };
}

shared_fixtures!(
    section_read_write,
    atomic_validation,
    malformed_json,
    invalid_utf8,
    length_limits,
    version_mismatch,
    disconnect_reconnect,
    handshake_required,
    config_contract,
    telemetry_signals_refused,
);

#[test]
fn authorization() {
    fixture("authorization");
}

#[test]
fn mock_provenance() {
    fixture("mock_provenance");
}

#[test]
fn mock_pipe_coexists_with_real_namespace_and_rejects_a_duplicate_canonical_tag() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let session = Some(windows_pipe::session_id().unwrap());
        let id = windows_pipe::new_instance_id().unwrap();
        let raw_tag = id.replace('-', "");
        let tag = MockPipeTag::parse(&raw_tag).unwrap();
        let name = windows_pipe::mock_pipe_name(session, &tag).unwrap();
        let duplicate = MockPipeTag::parse(&raw_tag.to_ascii_uppercase()).unwrap();
        let duplicate_name = windows_pipe::mock_pipe_name(session, &duplicate).unwrap();
        assert_eq!(name, duplicate_name);

        // Keep the real-namespace fixture off the resident core's canonical name.
        let real_name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
        let _real_listener = windows_pipe::listen(&real_name, true).unwrap();
        let server =
            tokio::spawn(
                async move { serve(&name, session, MockStore::new(Scenarios::new())).await },
            );
        tokio::task::yield_now().await;
        assert_eq!(
            windows_pipe::listen(&duplicate_name, true)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        let mut client = windows_pipe::open(&duplicate_name).unwrap();
        let hello = Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "conformance".into(),
            client_version: "0.1.0".into(),
            client_instance_id: id,
            mock_profile: Some(MockProfile::Conformance),
        };
        send(&mut client, &hello).await.unwrap();
        let welcome: Welcome = serde_json::from_value(read(&mut client).await.unwrap()).unwrap();
        assert_eq!(welcome.mode, Mode::Mock);
        assert_eq!(welcome.session_id, session);
        server.abort();
    });
}

#[cfg(powertamer_mock)]
#[test]
fn mock_startup_requires_a_windows_session() {
    assert!(matches!(
        run_mock(
            Scenarios::new(),
            MockPipeTag::default(),
            MockProfile::default(),
            None
        ),
        Err(MockPipeError::MissingSession)
    ));
}

#[test]
fn first_instance_remains_exclusive_with_eight_clients_and_reconnect() {
    with_mock(Scenarios::new(), |name| async move {
        assert!(windows_pipe::listen(&name, true).is_err());
        let hello = Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "conformance".into(),
            client_version: "0.1.0".into(),
            client_instance_id: windows_pipe::new_instance_id().unwrap(),
            mock_profile: Some(MockProfile::Conformance),
        };
        let mut clients = Vec::new();
        for _ in 0..MAX_CONCURRENT_CLIENTS {
            let mut client = windows_pipe::open(&name).unwrap();
            send(&mut client, &hello).await.unwrap();
            assert_eq!(read(&mut client).await.unwrap()["type"], "welcome");
            clients.push(client);
        }
        assert!(windows_pipe::open(&name).is_err());
        assert!(windows_pipe::listen(&name, true).is_err());
        let mut closed = clients.pop().unwrap();
        closed.write_all(&0u32.to_le_bytes()).await.unwrap();
        assert!(matches!(read(&mut closed).await, Err(FrameError::Io(_))));
        assert!(windows_pipe::listen(&name, true).is_err());
        let mut replacement = windows_pipe::open(&name).unwrap();
        send(&mut replacement, &hello).await.unwrap();
        assert_eq!(read(&mut replacement).await.unwrap()["type"], "welcome");
    });
}

#[test]
fn failed_slot_is_replaced_while_healthy_clients_keep_their_connections() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let session = windows_pipe::session_id();
        let id = windows_pipe::new_instance_id().unwrap();
        let name = format!("{}.Test.{id}", windows_pipe::pipe_name(session));
        let mock_name = name.clone();
        let (fail, fault) = oneshot::channel();
        let (injected, failed) = oneshot::channel();
        let server = tokio::spawn(async move {
            let state = Arc::new(Mutex::new(Server::new(MockStore::new(Scenarios::new()))));
            let mut fault = Some((fault, injected));
            supervise(&mock_name, |mut slot| {
                let state = state.clone();
                let fault = fault.take();
                async move {
                    if let Some((fault, injected)) = fault {
                        assert!(matches!(
                            race(fault, slot.serve_clients(session, &state, None)).await,
                            First::Left(Ok(()))
                        ));
                        let _ = injected.send(());
                        (slot, io::ErrorKind::Other.into())
                    } else {
                        run_slot(slot, session, state).await
                    }
                }
            })
            .await
        });
        tokio::task::yield_now().await;

        let hello = Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "conformance".into(),
            client_version: "0.1.0".into(),
            client_instance_id: id,
            mock_profile: Some(MockProfile::Conformance),
        };
        let request = |id: &str, method: &str, params| Request {
            envelope: RequestType::Request,
            id: id.into(),
            correlation_id: id.into(),
            method: method.into(),
            params,
        };
        let subscribe = request("sub", "events.subscribe", json!({"topics":["section.changed"]}));
        let mut clients = Vec::new();
        for _ in 0..MAX_CONCURRENT_CLIENTS {
            let mut client = windows_pipe::open(&name).unwrap();
            send(&mut client, &hello).await.unwrap();
            assert_eq!(read(&mut client).await.unwrap()["type"], "welcome");
            send(&mut client, &subscribe).await.unwrap();
            assert_eq!(read(&mut client).await.unwrap()["ok"], true);
            clients.push(client);
        }
        fail.send(()).unwrap();
        timeout(TEST_DEADLINE, failed).await.unwrap().unwrap();

        let get = request("get", "section.get", json!({"section":"general"}));
        let mut healthy = Vec::new();
        for mut client in clients {
            if send(&mut client, &get).await.is_ok()
                && let Ok(response) = read(&mut client).await
            {
                assert_eq!(response["id"], "get");
                assert_eq!(response["result"]["revision"], 1);
                healthy.push(client);
            }
        }
        assert_eq!(healthy.len(), MAX_CONCURRENT_CLIENTS - 1);
        assert!(windows_pipe::listen(&name, true).is_err());

        let mut replacement = timeout(TEST_DEADLINE, async {
            loop {
                if let Ok(pipe) = windows_pipe::open(&name) {
                    break pipe;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        send(&mut replacement, &hello).await.unwrap();
        assert_eq!(read(&mut replacement).await.unwrap()["type"], "welcome");
        let patch = request(
            "patch",
            "section.patch",
            json!({"section":"general", "expected_revision":1, "patches":{"locale":{"op":"override", "value":"fr-CA"}}}),
        );
        send(&mut replacement, &patch).await.unwrap();
        assert_eq!(read(&mut replacement).await.unwrap()["result"]["revision"], 2);
        for mut client in healthy {
            let event = read(&mut client).await.unwrap();
            assert_eq!(event["topic"], "section.changed");
            assert_eq!(event["payload"]["revision"], 2);
        }
        server.abort();
    });
}

#[test]
fn permanent_listener_failure_exhausts_the_recovery_budget() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let name = format!(
            "{}.Test.{}",
            windows_pipe::pipe_name(windows_pipe::session_id()),
            windows_pipe::new_instance_id().unwrap()
        );
        let mut starts = 0;
        let error = timeout(
            TEST_DEADLINE,
            supervise(&name, |slot| {
                starts += 1;
                async move { (slot, io::ErrorKind::PermissionDenied.into()) }
            }),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(starts > MAX_CONCURRENT_CLIENTS);
        assert!(starts <= MAX_CONCURRENT_CLIENTS * (1 + SLOT_RETRY_DELAYS.len()));
    });
}

#[test]
fn state_event_queue_coalesces_latest_revision_in_sequence_order() {
    let link = Link::new();
    link.output.lock().unwrap().subscription = Some(Subscription {
        subscription_id: "1".into(),
        topics: vec![Topic::SectionChanged],
        accepted_interval_ms: None,
        signals: Vec::new(),
    });
    let snapshot = MockStore::new(Scenarios::new())
        .get(GetParams {
            section: "tiers".into(),
        })
        .unwrap();
    for seq in 1..=(EVENT_CAPACITY as u64 + 1) {
        link.notify_changed(Arc::new(Event {
            envelope: EventType::Event,
            schema_version: VERSION,
            seq,
            ts: String::new(),
            mono_ms: seq,
            correlation_id: None,
            origin: Origin::Mock,
            source: Source::MockCore,
            topic: Topic::SectionChanged,
            payload: SectionChanged {
                section: Section::Tiers,
                revision: seq,
                coalesced: false,
                snapshot: snapshot.clone(),
            },
        }));
    }
    let output = link.output.lock().unwrap();
    assert_eq!(output.events.len(), EVENT_CAPACITY);
    assert_eq!(output.events.front().unwrap().seq, 2);
    let latest = output.events.back().unwrap();
    assert_eq!(latest.seq, EVENT_CAPACITY as u64 + 1);
    assert!(latest.payload.coalesced);
}

#[test]
fn stalled_terminal_error_disconnects_without_holding_the_instance() {
    with_mock(Scenarios::new(), |name| async move {
        let mut stalled = Vec::new();
        for _ in 0..MAX_CONCURRENT_CLIENTS {
            let mut client = windows_pipe::open(&name).unwrap();
            // Valid length and UTF-8 but malformed JSON. Never read the reply.
            client.write_all(&[1, 0, 0, 0, b'{']).await.unwrap();
            stalled.push(client);
        }
        tokio::time::sleep(CONTROL_TIMEOUT + Duration::from_millis(250)).await;
        let mut next = windows_pipe::open(&name).unwrap();
        let hello = Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "conformance".into(),
            client_version: "0.1.0".into(),
            client_instance_id: windows_pipe::new_instance_id().unwrap(),
            mock_profile: Some(MockProfile::Conformance),
        };
        send(&mut next, &hello).await.unwrap();
        assert_eq!(read(&mut next).await.unwrap()["type"], "welcome");
    });
}

#[test]
fn request_queue_rejects_overflow_and_cancel_removes_a_waiting_request() {
    let link = Link::new();
    let request = |id: usize, method: &str, params: Value| Request {
        envelope: RequestType::Request,
        id: id.to_string(),
        correlation_id: id.to_string(),
        method: method.into(),
        params,
    };
    for id in 0..=REQUEST_CAPACITY {
        link.enqueue(request(id, "section.get", json!({"section":"general"})));
    }
    assert_eq!(link.input.lock().unwrap().len(), REQUEST_CAPACITY);
    cancel(
        &link,
        request(33, "request.cancel", json!({"target_id":"2"})),
    );
    let queue = link.input.lock().unwrap();
    assert_eq!(queue.len(), REQUEST_CAPACITY - 1);
    assert!(!queue.iter().any(|queued| queued.request.id == "2"));
    let mut output = link.output.lock().unwrap();
    let overflow = output.responses.pop_front().unwrap();
    assert_eq!(overflow.id.as_deref(), Some("32"));
    assert_eq!(overflow.error.unwrap().error_code, ErrorCode::QueueFull);
    let target = output.responses.pop_front().unwrap();
    assert_eq!(target.id.as_deref(), Some("2"));
    assert_eq!(target.error.unwrap().error_code, ErrorCode::Cancelled);
    let acknowledgement = output.responses.pop_front().unwrap();
    assert_eq!(acknowledgement.result, Some(json!({"cancelled":true})));
}

async fn hello_with(profile: Option<MockProfile>, client: &mut NamedPipeClient) {
    let hello = Hello {
        kind: HelloType::Hello,
        protocol_version: VERSION,
        supported_versions: vec![VERSION],
        client_name: "conformance".into(),
        client_version: "0.1.0".into(),
        client_instance_id: windows_pipe::new_instance_id().unwrap(),
        mock_profile: profile,
    };
    send(client, &hello).await.unwrap();
}

fn with_profile<F, T>(profile: MockProfile, check: F)
where
    F: FnOnce(String) -> T,
    T: Future<Output = ()>,
{
    with_pipe(
        move |name, session| async move {
            serve(
                &name,
                session,
                MockStore::new(Scenarios::new()).with_profile(profile),
            )
            .await
        },
        check,
    );
}

#[test]
fn mock_welcome_reports_the_fixed_launch_profile() {
    for profile in [MockProfile::Conformance, MockProfile::Exploratory] {
        with_profile(profile, |name| async move {
            let mut client = windows_pipe::open(&name).unwrap();
            hello_with(Some(profile), &mut client).await;
            let welcome: Welcome =
                serde_json::from_value(read(&mut client).await.unwrap()).unwrap();
            assert_eq!(welcome.mode, Mode::Mock);
            assert_eq!(welcome.mock_profile, Some(profile));
        });
    }
}

#[test]
fn mock_server_rejects_missing_and_mismatched_profiles_and_closes() {
    for (server, client) in [
        (MockProfile::Exploratory, None),
        (MockProfile::Exploratory, Some(MockProfile::Conformance)),
        (MockProfile::Conformance, None),
        (MockProfile::Conformance, Some(MockProfile::Exploratory)),
    ] {
        with_profile(server, |name| async move {
            let mut peer = windows_pipe::open(&name).unwrap();
            hello_with(client, &mut peer).await;
            let response = read(&mut peer).await.unwrap();
            assert_eq!(response["envelope"], "response");
            assert_eq!(response["ok"], false);
            assert_eq!(response["error"]["error_code"], "version_mismatch");
            assert!(
                response.get("type").is_none(),
                "no welcome after a rejection"
            );
            // No request is served and the connection is closed.
            assert!(matches!(read(&mut peer).await, Err(FrameError::Io(_))));
        });
    }
}
