use super::*;
use std::future::{poll_fn, ready};
use std::pin::Pin;
use std::task::Poll;
use tokio::io::{DuplexStream, duplex};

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

async fn request(core: &mut DuplexStream, method: &str) -> Request {
    let request: Request = decode(receive(core).await.unwrap()).unwrap();
    assert_eq!(request.method, method);
    request
}

async fn baseline(core: &mut DuplexStream) {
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

async fn list(core: &mut DuplexStream) {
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

#[test]
fn reconnect_with_equal_revisions_requires_fresh_evidence_and_never_replays() {
    tauri::async_runtime::block_on(async {
        timeout(CONTROL_TIMEOUT * 5, async {
            let (old_pipe, mut old_core) = duplex(4096);
            let (new_pipe, mut new_core) = duplex(4096);
            let mut connections = [(old_pipe, "old".into()), (new_pipe, "new".into())].into_iter();
            let (bridge, jobs, epoch) = Bridge::channel();
            let (events, mut notices) = mpsc::unbounded_channel();
            let worker = tokio::spawn(worker(
                jobs,
                epoch,
                move || ready(Ok(connections.next().unwrap())),
                move |event, payload| {
                    events.send((event.to_owned(), payload)).unwrap();
                },
            ));

            let mut initial = std::pin::pin!(bridge.call(Method::List, json!({})));
            enqueue(initial.as_mut()).await;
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
            let mut reread = std::pin::pin!(bridge.call(Method::List, json!({})));
            enqueue(reread.as_mut()).await;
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
                    "seq":1, "ts":"", "mono_ms":0, "origin":"mock", "source":"mock_core",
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
