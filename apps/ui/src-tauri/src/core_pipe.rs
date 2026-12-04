//! Tauri bridge for either core mode. All pipe I/O runs on the async runtime.

use std::collections::BTreeMap;

use powertamer_contracts::windows_pipe::{self, Peer, race, receive, send};
use powertamer_contracts::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

type Result<T> = std::result::Result<T, RpcError>;

pub(crate) struct Bridge(mpsc::Sender<Job>);

struct Job {
    method: &'static str,
    params: Value,
    reply: oneshot::Sender<Result<Value>>,
}

impl Bridge {
    pub(crate) fn start(app: AppHandle) -> Self {
        let (sender, jobs) = mpsc::channel(REQUEST_CAPACITY);
        tauri::async_runtime::spawn(worker(app, jobs));
        Self(sender)
    }

    async fn call<R: DeserializeOwned>(
        &self,
        method: &'static str,
        params: impl Serialize,
    ) -> Result<R> {
        let params =
            serde_json::to_value(params).map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
        let (reply, result) = oneshot::channel();
        self.0
            .try_send(Job {
                method,
                params,
                reply,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => RpcError::new(ErrorCode::QueueFull),
                mpsc::error::TrySendError::Closed(_) => disconnected(),
            })?;
        decode(result.await.map_err(|_| disconnected())??)
    }
}

#[tauri::command]
pub(crate) async fn section_list(
    bridge: State<'_, Bridge>,
    params: ListParams,
) -> Result<SectionList> {
    bridge.call("section.list", params).await
}

#[tauri::command]
pub(crate) async fn section_get(
    bridge: State<'_, Bridge>,
    params: GetParams,
) -> Result<SectionSnapshot> {
    bridge.call("section.get", params).await
}

#[tauri::command]
pub(crate) async fn section_patch(
    bridge: State<'_, Bridge>,
    params: PatchParams,
) -> Result<SectionSnapshot> {
    bridge.call("section.patch", params).await
}

async fn worker(app: AppHandle, mut jobs: mpsc::Receiver<Job>) {
    while let Some(first_job) = next_connect_job(&mut jobs).await {
        serve_connection(&app, &mut jobs, first_job).await;
    }
}

async fn next_connect_job(jobs: &mut mpsc::Receiver<Job>) -> Option<Job> {
    while let Some(job) = jobs.recv().await {
        if job.reply.is_closed() {
            continue;
        }
        // A revision from the old connection can also exist on a restarted core.
        // Require a fresh read before accepting more writes.
        if job.method == "section.patch" {
            let _ = job.reply.send(Err(disconnected()));
            continue;
        }
        return Some(job);
    }
    None
}

async fn serve_connection(app: &AppHandle, jobs: &mut mpsc::Receiver<Job>, first_job: Job) {
    let connected = match connect(app).await {
        Ok(connection) => connection,
        Err(error) => {
            let _ = first_job.reply.send(Err(error));
            return;
        }
    };
    let (mut reader, mut writer) = tokio::io::split(connected.pipe);
    let (send_response, mut responses) = mpsc::channel(1);
    let read = pump(app, &mut reader, send_response, &connected.baseline);
    let client_id = connected.client_id;
    let calls = async {
        let mut next = Some(first_job);
        let mut sequence = 2;
        while let Some(job) = next {
            if !job.reply.is_closed() {
                sequence += 1;
                let request =
                    make_request(format!("{client_id}-{sequence}"), job.method, job.params);
                let result = timeout(CONTROL_TIMEOUT, async {
                    send(&mut writer, &request)
                        .await
                        .map_err(|_| disconnected())?;
                    let response = responses.recv().await.ok_or_else(disconnected)?;
                    response_matches(&response, &request)?;
                    Ok::<_, RpcError>(response.into_result())
                })
                .await
                .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Timeout)));
                match result {
                    Ok(result) => {
                        let _ = job.reply.send(result);
                    }
                    Err(error) => {
                        let _ = job.reply.send(Err(error));
                        return;
                    }
                }
            }
            next = jobs.recv().await;
        }
    };
    race(read, calls).await;
    let _ = app.emit_to("main", "sections-resynced", None::<SectionList>);
}

struct Connection {
    pipe: tokio::net::windows::named_pipe::NamedPipeClient,
    client_id: String,
    baseline: BTreeMap<Section, u64>,
}

async fn connect(app: &AppHandle) -> Result<Connection> {
    let session = windows_pipe::session_id();
    let pipe = windows_pipe::open(&windows_pipe::pipe_name(session)).map_err(|_| disconnected())?;
    windows_pipe::verify_peer(&pipe, Peer::Server)
        .map_err(|_| RpcError::new(ErrorCode::UnauthorizedWriter))?;
    let id =
        windows_pipe::new_instance_id().map_err(|_| RpcError::new(ErrorCode::InternalError))?;
    let mut pipe = pipe;
    let hello = Hello {
        kind: HelloType::Hello,
        protocol_version: VERSION,
        supported_versions: vec![VERSION],
        client_name: "powertamer-ui".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
        client_instance_id: id.clone(),
    };
    let message = timeout(CONTROL_TIMEOUT, async {
        send(&mut pipe, &hello).await.map_err(|_| disconnected())?;
        receive(&mut pipe).await.map_err(|_| disconnected())
    })
    .await
    .map_err(|_| RpcError::new(ErrorCode::Timeout))??;
    if message.get("envelope").and_then(Value::as_str) == Some("response") {
        return Err(decode::<Response>(message)?
            .error
            .unwrap_or_else(invalid_frame));
    }
    let welcome: Welcome = decode(message)?;
    if welcome.protocol_version != VERSION
        || !welcome.supported_versions.contains(&VERSION)
        || welcome.capabilities.max_frame_bytes != MAX_FRAME_BYTES
        || welcome.session_id != session
    {
        return Err(RpcError::new(ErrorCode::VersionMismatch));
    }

    // Subscribe before the read to cover concurrent writes during resync.
    // Hold any intervening events until the new snapshot establishes revisions.
    let subscribe = make_request(
        format!("{id}-1"),
        "events.subscribe",
        json!({"topics":["section.changed"]}),
    );
    let mut buffered = Vec::new();
    let _: Subscription = decode(exchange(&mut pipe, &subscribe, &mut buffered).await?)?;
    let read = make_request(
        format!("{id}-2"),
        "section.list",
        json!({"include_reserved": true}),
    );
    let sections: SectionList = decode(exchange(&mut pipe, &read, &mut buffered).await?)?;
    let baseline = sections
        .sections
        .iter()
        .map(|snapshot| (snapshot.section, snapshot.revision))
        .collect();
    let _ = app.emit_to("main", "sections-resynced", &sections);
    for event in buffered {
        forward_change(app, &baseline, &event);
    }
    Ok(Connection {
        pipe,
        client_id: id,
        baseline,
    })
}

async fn exchange(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request: &Request,
    buffered: &mut Vec<Event<SectionChanged>>,
) -> Result<Value> {
    timeout(CONTROL_TIMEOUT, async {
        send(stream, request).await.map_err(|_| disconnected())?;
        loop {
            let frame = receive(stream).await.map_err(|_| disconnected())?;
            if is_event(&frame) {
                if buffered.len() == EVENT_CAPACITY {
                    return Err(RpcError::new(ErrorCode::SlowClient));
                }
                buffered.push(decode_change(frame)?);
            } else {
                let response = decode::<Response>(frame)?;
                response_matches(&response, request)?;
                return response.into_result();
            }
        }
    })
    .await
    .map_err(|_| RpcError::new(ErrorCode::Timeout))?
}

async fn pump(
    app: &AppHandle,
    reader: &mut (impl AsyncRead + Unpin),
    responses: mpsc::Sender<Response>,
    baseline: &BTreeMap<Section, u64>,
) {
    while let Ok(frame) = receive(reader).await {
        if is_event(&frame) {
            let Ok(event) = decode_change(frame) else {
                return;
            };
            forward_change(app, baseline, &event);
        } else if let Ok(response) = decode::<Response>(frame) {
            if responses.try_send(response).is_err() {
                return;
            }
            tokio::task::yield_now().await;
        } else {
            return;
        }
    }
}

fn forward_change(
    app: &AppHandle,
    baseline: &BTreeMap<Section, u64>,
    event: &Event<SectionChanged>,
) {
    let change = &event.payload;
    if baseline
        .get(&change.section)
        .is_none_or(|&revision| revision < change.revision)
    {
        let _ = app.emit_to("main", "section-changed", event);
    }
}

fn make_request(id: String, method: &str, params: Value) -> Request {
    Request {
        envelope: RequestType::Request,
        correlation_id: id.clone(),
        id,
        method: method.into(),
        params,
    }
}

fn response_matches(response: &Response, request: &Request) -> Result<()> {
    if response.id.as_ref() == Some(&request.id)
        && response.correlation_id.as_ref() == Some(&request.correlation_id)
    {
        Ok(())
    } else {
        Err(invalid_frame())
    }
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|_| invalid_frame())
}

fn decode_change(value: Value) -> Result<Event<SectionChanged>> {
    let event: Event<SectionChanged> = decode(value)?;
    let change = &event.payload;
    if event.topic != Topic::SectionChanged
        || event.schema_version != VERSION
        || change.section != change.snapshot.section
        || change.revision != change.snapshot.revision
    {
        return Err(invalid_frame());
    }
    Ok(event)
}

fn is_event(frame: &Value) -> bool {
    frame.get("envelope").and_then(Value::as_str) == Some("event")
}

fn invalid_frame() -> RpcError {
    RpcError::new(ErrorCode::InvalidFrame)
}

fn disconnected() -> RpcError {
    RpcError::with_details(
        ErrorCode::Degraded,
        json!({"unavailable_reason":"pipe_unavailable"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_rejects_a_queued_patch_until_a_read() {
        tauri::async_runtime::block_on(async {
            let (sender, mut jobs) = mpsc::channel(2);
            let (patch_reply, patch_result) = oneshot::channel();
            let (read_reply, _read_result) = oneshot::channel();
            for (method, reply) in [("section.patch", patch_reply), ("section.list", read_reply)] {
                assert!(
                    sender
                        .try_send(Job {
                            method,
                            params: Value::Null,
                            reply
                        })
                        .is_ok()
                );
            }
            let first = next_connect_job(&mut jobs).await.unwrap();
            assert_eq!(first.method, "section.list");
            let error = patch_result.await.unwrap().unwrap_err();
            assert_eq!(
                error.details.unwrap()["unavailable_reason"],
                "pipe_unavailable"
            );
        });
    }
}
