use super::*;
use std::future::poll_fn;
use std::pin::Pin;
use std::task::Poll;
use tokio::io::duplex;

fn snapshot(revision: u64) -> Value {
    json!({
        "section": "general", "revision": revision,
        "capability": {"scope":"session", "write_role":"authorized_writer"},
        "observed_context": {},
        "effective_tier_and_control": {
            "effective_tier":"active", "control_mode":"automatic", "tiers_enabled":false,
            "passive_yielded":false, "cause_code":"fixture", "remote_stream_leases":[]
        },
        "desired_settings": {"profile_id":"baseline", "revision":revision, "values":{}},
        "verified_applied_settings": [], "actions": []
    })
}

fn patch(snapshot: &Value, enabled: bool) -> PatchInput {
    decode(json!({
        "connection_epoch": snapshot["connection_epoch"],
        "expected_revision": snapshot["revision"],
        "section": "general", "patches": {"tray_icon_enabled":{"op":"override", "value":enabled}}
    }))
    .unwrap()
}

async fn request(core: &mut (impl AsyncRead + Unpin), method: &str) -> Request {
    let request: Request = decode(receive(core).await.unwrap()).unwrap();
    assert_eq!(request.method, method);
    request
}

async fn baseline(core: &mut (impl AsyncRead + AsyncWrite + Unpin)) {
    let subscribe = request(core, "events.subscribe").await;
    send(
        core,
        &subscribe.response(Ok(
            json!({"subscription_id":"1", "topics":["section.changed"]}),
        )),
    )
    .await
    .unwrap();
    let list = request(core, "section.list").await;
    assert_eq!(list.params["include_reserved"], true);
    send(core, &list.response(Ok(json!({"sections":[snapshot(1)]}))))
        .await
        .unwrap();
}

async fn list(core: &mut (impl AsyncRead + AsyncWrite + Unpin)) {
    let list = request(core, "section.list").await;
    assert!(list.params.get("include_reserved").is_none());
    send(core, &list.response(Ok(json!({"sections":[snapshot(1)]}))))
        .await
        .unwrap();
}

fn assert_interrupted(result: Result<Value>, outcome: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.error_code, ErrorCode::Degraded);
    assert_eq!(error.details.unwrap()["write_outcome"], outcome);
}

async fn enqueue(mut call: Pin<&mut impl Future>) {
    assert!(
        poll_fn(|cx| Poll::Ready(call.as_mut().poll(cx)))
            .await
            .is_pending()
    );
}

fn welcome(mode: Option<&str>, session: Option<u32>) -> Value {
    let mut frame = json!({
        "type": "welcome", "protocol_version": VERSION, "supported_versions": [VERSION],
        "core_version": "0.1.0", "session_id": session,
        "capabilities": {
            "max_frame_bytes": MAX_FRAME_BYTES, "sections": ["general"],
            "supports_leases": false, "supports_telemetry": false
        }
    });
    if let Some(mode) = mode {
        frame["mode"] = json!(mode);
        if mode == "mock" {
            // Mock servers report their launch profile; the default launch is conformance.
            frame["mock_profile"] = json!("conformance");
        }
    }
    frame
}

async fn greet(core: &mut (impl AsyncRead + AsyncWrite + Unpin), frame: &Value) {
    let _: Hello = decode(receive(core).await.unwrap()).unwrap();
    send(core, frame).await.unwrap();
}

#[test]
fn named_pipe_handshake_requires_a_matching_mode_for_each_target() {
    tauri::async_runtime::block_on(async {
        let session = Some(windows_pipe::session_id().unwrap());
        for (target, matching, mismatched) in [
            (PipeTarget::Real, "real", "mock"),
            (
                PipeTarget::Mock(MockPipeTag::default(), MockProfile::Conformance),
                "mock",
                "real",
            ),
        ] {
            for (mode, expected_error) in [
                (Some(matching), None),
                (Some(mismatched), Some(ErrorCode::VersionMismatch)),
                (None, Some(ErrorCode::InvalidFrame)),
                (Some("unknown"), Some(ErrorCode::InvalidFrame)),
            ] {
                timeout(CONTROL_TIMEOUT * 2, async {
                    let name = format!(
                        "{}.Test.{}",
                        windows_pipe::resolve_pipe_name(&target, session).unwrap(),
                        windows_pipe::new_instance_id().unwrap()
                    );
                    let mut core = windows_pipe::listen(&name, true).unwrap();
                    let frame = welcome(mode, session);
                    let server = tokio::spawn(async move {
                        core.connect().await.unwrap();
                        greet(&mut core, &frame).await;
                        if expected_error.is_none() {
                            baseline(&mut core).await;
                            list(&mut core).await;
                        }
                        assert!(matches!(receive(&mut core).await, Err(FrameError::Io(_))));
                    });
                    let (bridge, jobs, epoch) = Bridge::channel();
                    let expected_mode = target.expected_mode();
                    let expected_profile = target.expected_profile();
                    let task = tokio::spawn(worker(
                        jobs,
                        epoch,
                        move || {
                            let name = name.clone();
                            async move {
                                let mut pipe = windows_pipe::open(&name).unwrap();
                                handshake(
                                    &mut pipe,
                                    "initial",
                                    session,
                                    expected_mode,
                                    expected_profile,
                                )
                                .await?;
                                Ok((pipe, "initial".into()))
                            }
                        },
                        |_, _| {},
                    ));
                    if let Some(code) = expected_error {
                        let error = bridge.call(Method::List, json!({})).await.unwrap_err();
                        assert_eq!(error.error_code, code);
                        assert!(bridge.epoch.borrow().is_none());
                        let mut guessed = snapshot(1);
                        guessed["connection_epoch"] = json!("initial");
                        assert_interrupted(
                            bridge.patch(patch(&guessed, true)).await,
                            "not_dispatched",
                        );
                    } else {
                        let list = bridge.call(Method::List, json!({})).await.unwrap();
                        assert_eq!(list["sections"][0]["connection_epoch"], "initial");
                    }
                    drop(bridge);
                    task.await.unwrap();
                    server.await.unwrap();
                })
                .await
                .unwrap();
            }
        }
    });
}

#[test]
fn handshake_sends_and_requires_the_exact_profile_of_the_launch_target() {
    tauri::async_runtime::block_on(async {
        use MockProfile::{Conformance, Exploratory};
        let cases = [
            (Some(Exploratory), "mock", Some("exploratory"), true),
            (Some(Conformance), "mock", Some("conformance"), true),
            (Some(Exploratory), "mock", Some("conformance"), false),
            (Some(Conformance), "mock", Some("exploratory"), false),
            // A pre-profile server omits the field.
            (Some(Exploratory), "mock", None, false),
            (Some(Conformance), "mock", None, false),
            // A real target accepts no profile.
            (None, "real", None, true),
            (None, "real", Some("conformance"), false),
        ];
        for (expected, mode, reported, accepted) in cases {
            let (mut pipe, mut core) = duplex(4096);
            let mut frame = welcome(Some(mode), Some(42));
            match reported {
                Some(profile) => frame["mock_profile"] = json!(profile),
                None => {
                    frame.as_object_mut().unwrap().remove("mock_profile");
                }
            }
            let server = tokio::spawn(async move {
                let hello: Hello = decode(receive(&mut core).await.unwrap()).unwrap();
                send(&mut core, &frame).await.unwrap();
                hello
            });
            let expected_mode = if expected.is_some() {
                Mode::Mock
            } else {
                Mode::Real
            };
            let result = handshake(&mut pipe, "id", Some(42), expected_mode, expected).await;
            // The client declares exactly the profile it launched for.
            assert_eq!(server.await.unwrap().mock_profile, expected);
            match (accepted, result) {
                (true, Ok(())) => {}
                (false, Err(error)) => assert_eq!(error.error_code, ErrorCode::VersionMismatch),
                (accepted, result) => {
                    panic!("{expected:?} {mode} {reported:?}: accepted={accepted}, got {result:?}")
                }
            }
        }
    });
}

#[test]
fn a_handshake_refused_for_an_install_is_recognized_so_the_ui_exits() {
    tauri::async_runtime::block_on(async {
        let (mut pipe, mut core) = duplex(4096);
        let server = tokio::spawn(async move {
            let _: Hello = decode(receive(&mut core).await.unwrap()).unwrap();
            // The frame the core sends (crates/powertamer/src/pipe.rs, `link`).
            let refusal = Response::new(
                None,
                None,
                Err(RpcError::with_details(
                    ErrorCode::ActionUnavailable,
                    json!({"unavailable_reason": "update_in_progress"}),
                )),
            );
            send(&mut core, &refusal).await.unwrap();
        });
        let error = handshake(&mut pipe, "id", Some(42), Mode::Real, None)
            .await
            .unwrap_err();
        server.await.unwrap();
        // ADR 0038 §3: the UI started during an install exits instead of retrying.
        assert!(refused_for_update(&error));
        let other = RpcError::with_details(
            ErrorCode::ActionUnavailable,
            json!({"unavailable_reason": "quit_in_progress"}),
        );
        assert!(!refused_for_update(&other));
        assert!(!refused_for_update(&RpcError::new(
            ErrorCode::VersionMismatch
        )));
    });
}

#[test]
fn reconnect_with_equal_revisions_requires_fresh_evidence_and_never_replays() {
    for mode in [Mode::Real, Mode::Mock] {
        check_reconnect(mode);
    }
}

fn check_reconnect(mode: Mode) {
    let (matching, mismatched, origin, source) = match mode {
        Mode::Real => ("real", "mock", "real", "core"),
        Mode::Mock => ("mock", "real", "mock", "mock_core"),
    };
    tauri::async_runtime::block_on(async {
        timeout(CONTROL_TIMEOUT * 5, async {
            let (old_pipe, mut old_core) = duplex(4096);
            let (wrong_pipe, mut wrong_core) = duplex(4096);
            let (missing_pipe, mut missing_core) = duplex(4096);
            let (invalid_pipe, mut invalid_core) = duplex(4096);
            let (new_pipe, mut new_core) = duplex(4096);
            let mut connections = [
                (old_pipe, "old"),
                (wrong_pipe, "wrong"),
                (missing_pipe, "missing"),
                (invalid_pipe, "invalid"),
                (new_pipe, "new"),
            ]
            .into_iter();
            let expected_profile = (mode == Mode::Mock).then_some(MockProfile::Conformance);
            let (bridge, jobs, epoch) = Bridge::channel();
            let (events, mut notices) = mpsc::unbounded_channel();
            let worker = tokio::spawn(worker(
                jobs,
                epoch,
                move || {
                    let (mut pipe, id) = connections.next().unwrap();
                    async move {
                        handshake(&mut pipe, id, Some(42), mode, expected_profile).await?;
                        Ok((pipe, id.into()))
                    }
                },
                move |event, payload| {
                    events.send((event.to_owned(), payload)).unwrap();
                },
            ));

            let mut initial = std::pin::pin!(bridge.call(Method::List, json!({})));
            enqueue(initial.as_mut()).await;
            greet(&mut old_core, &welcome(Some(matching), Some(42))).await;
            baseline(&mut old_core).await;
            let (notice, old_resync) = notices.recv().await.unwrap();
            assert_eq!(notice, "sections-resynced");
            assert_eq!(old_resync["sections"][0]["connection_epoch"], "old");
            list(&mut old_core).await;
            let old = initial.await.unwrap()["sections"][0].clone();

            let mut in_flight = std::pin::pin!(bridge.patch(patch(&old, true)));
            enqueue(in_flight.as_mut()).await;
            let write = request(&mut old_core, "section.patch").await;
            assert_eq!(write.params["expected_revision"], 1);
            assert!(write.params.get("connection_epoch").is_none());

            // A read ahead of the queued patches can start the next connection.
            let mut wrong = std::pin::pin!(bridge.call(Method::List, json!({})));
            enqueue(wrong.as_mut()).await;
            let mut queued = std::pin::pin!(bridge.patch(patch(&old, false)));
            enqueue(queued.as_mut()).await;
            let mut queued_unpolled = std::pin::pin!(bridge.patch(patch(&old, false)));
            enqueue(queued_unpolled.as_mut()).await;
            drop(old_core);

            assert_interrupted(in_flight.await, "uncertain");
            assert_interrupted(queued.await, "not_dispatched");
            assert_eq!(
                notices.recv().await.unwrap(),
                ("sections-resynced".into(), Value::Null)
            );
            greet(&mut wrong_core, &welcome(Some(mismatched), Some(42))).await;
            assert_eq!(
                wrong.await.unwrap_err().error_code,
                ErrorCode::VersionMismatch
            );
            assert!(matches!(
                receive(&mut wrong_core).await,
                Err(FrameError::Io(_))
            ));
            for (core, mode) in [
                (&mut missing_core, None),
                (&mut invalid_core, Some("unknown")),
            ] {
                let mut read = std::pin::pin!(bridge.call(Method::List, json!({})));
                enqueue(read.as_mut()).await;
                greet(core, &welcome(mode, Some(42))).await;
                assert_eq!(read.await.unwrap_err().error_code, ErrorCode::InvalidFrame);
                assert!(matches!(receive(core).await, Err(FrameError::Io(_))));
                assert!(bridge.epoch.borrow().is_none());
                assert_interrupted(bridge.patch(patch(&old, true)).await, "not_dispatched");
            }

            let mut reread = std::pin::pin!(bridge.call(Method::List, json!({})));
            enqueue(reread.as_mut()).await;
            greet(&mut new_core, &welcome(Some(matching), Some(42))).await;
            assert!(bridge.epoch.borrow().is_none());
            baseline(&mut new_core).await;
            let (notice, new_resync) = notices.recv().await.unwrap();
            assert_eq!(notice, "sections-resynced");
            assert_eq!(new_resync["sections"][0]["connection_epoch"], "new");
            list(&mut new_core).await;
            let new = reread.await.unwrap()["sections"][0].clone();
            assert_eq!(old["revision"], new["revision"]);
            assert_interrupted(bridge.patch(patch(&old, false)).await, "not_dispatched");

            // The worker also fences jobs whose callers have yet to observe
            // the disconnect. The next frame must be this read, not a patch.
            let mut get = std::pin::pin!(bridge.call(Method::Get, json!({"section":"general"})));
            enqueue(get.as_mut()).await;
            let read = request(&mut new_core, "section.get").await;
            send(&mut new_core, &read.response(Ok(snapshot(1))))
                .await
                .unwrap();
            assert_eq!(get.await.unwrap()["connection_epoch"], "new");
            assert_interrupted(queued_unpolled.await, "not_dispatched");

            send(
                &mut new_core,
                &json!({
                    "envelope":"event", "schema_version":VERSION, "topic":"section.changed",
                    "seq":1, "ts":"", "mono_ms":0, "origin":origin, "source":source,
                    "payload": {"section":"general", "revision":2, "snapshot":snapshot(2)}
                }),
            )
            .await
            .unwrap();
            let (notice, event) = notices.recv().await.unwrap();
            assert_eq!(notice, "section-changed");
            let changed = &event["payload"]["snapshot"];
            assert_eq!(changed["connection_epoch"], "new");
            let stale = bridge.patch(patch(&new, false)).await.unwrap_err();
            assert_eq!(stale.error_code, ErrorCode::RevisionConflict);
            assert_eq!(stale.details.unwrap()["current_revision"], 2);

            let mut confirmed = std::pin::pin!(bridge.patch(patch(changed, true)));
            enqueue(confirmed.as_mut()).await;
            let write = request(&mut new_core, "section.patch").await;
            assert_eq!(write.params["expected_revision"], 2);
            assert_eq!(write.params["patches"]["tray_icon_enabled"]["value"], true);
            send(&mut new_core, &write.response(Ok(snapshot(3))))
                .await
                .unwrap();
            let confirmed = confirmed.await.unwrap();
            assert_eq!(confirmed["revision"], 3);
            assert_eq!(confirmed["connection_epoch"], "new");
            worker.abort();
        })
        .await
        .unwrap();
    });
}
