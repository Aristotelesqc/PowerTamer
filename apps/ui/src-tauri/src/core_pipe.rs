//! Tauri bridge for either core mode. All pipe I/O runs on the async runtime.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Mutex;

use powertamer_contracts::windows_pipe::{self, First, Peer, PipeTarget, race, receive, send};
use powertamer_contracts::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

type Result<T> = std::result::Result<T, RpcError>;

pub(crate) struct Bridge {
    jobs: mpsc::Sender<Job>,
    epoch: watch::Receiver<Option<String>>,
}

struct Job {
    method: Method,
    params: Value,
    reply: oneshot::Sender<Result<Value>>,
}

enum Method {
    List,
    Get,
    Patch(WriteEvidence),
    Action(WriteEvidence),
}

struct WriteEvidence {
    epoch: String,
    section: Section,
    revision: u64,
}

impl Method {
    fn name(&self) -> &'static str {
        match self {
            Self::List => "section.list",
            Self::Get => "section.get",
            Self::Patch(_) => "section.patch",
            Self::Action(_) => "section.action",
        }
    }

    /// The write evidence of a method that changes core state.
    fn write(&self) -> Option<&WriteEvidence> {
        match self {
            Self::Patch(evidence) | Self::Action(evidence) => Some(evidence),
            _ => None,
        }
    }
}

impl Bridge {
    pub(crate) fn start(app: AppHandle, target: PipeTarget) -> Self {
        let (bridge, jobs, epoch) = Self::channel();
        let exit = app.clone();
        tauri::async_runtime::spawn(async move {
            worker(
                jobs,
                epoch,
                || async {
                    let connected = connect(&target).await;
                    // ADR 0038 §3: a UI started while an install drains exits at once, so its
                    // shared `update.lock` does not stop the install.
                    if let Err(error) = &connected
                        && refused_for_update(error)
                    {
                        exit.exit(0);
                    }
                    connected
                },
                move |name, value| {
                    let _ = app.emit_to("main", name, value);
                },
            )
            .await;
        });
        bridge
    }

    /// The current connection generation: set once a connection is verified and resynced,
    /// cleared on disconnect.
    #[cfg(powertamer_mock)]
    pub(crate) fn epoch(&self) -> watch::Receiver<Option<String>> {
        self.epoch.clone()
    }

    fn channel() -> (Self, mpsc::Receiver<Job>, watch::Sender<Option<String>>) {
        let (sender, jobs) = mpsc::channel(REQUEST_CAPACITY);
        let (epoch, current) = watch::channel(None);
        (
            Self {
                jobs: sender,
                epoch: current,
            },
            jobs,
            epoch,
        )
    }

    async fn call(&self, method: Method, params: impl Serialize) -> Result<Value> {
        let expected_epoch = method.write().map(|evidence| evidence.epoch.clone());
        let mut epoch = self.epoch.clone();
        if let Some(expected) = &expected_epoch
            && epoch.borrow().as_ref() != Some(expected)
        {
            return Err(write_interrupted("not_dispatched"));
        }
        let params =
            serde_json::to_value(params).map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
        let (reply, mut result) = oneshot::channel();
        self.jobs
            .try_send(Job {
                method,
                params,
                reply,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => RpcError::new(ErrorCode::QueueFull),
                mpsc::error::TrySendError::Closed(_) => disconnected(),
            })?;
        if let Some(expected) = &expected_epoch {
            // The worker settles any in-flight write before invalidating the epoch.
            // Poll the reply first so only jobs still queued get this outcome.
            match race(
                &mut result,
                epoch.wait_for(|current| current.as_ref() != Some(expected)),
            )
            .await
            {
                First::Left(result) => result.map_err(|_| disconnected())?,
                First::Right(_) => result
                    .try_recv()
                    .unwrap_or_else(|_| Err(write_interrupted("not_dispatched"))),
            }
        } else {
            result.await.map_err(|_| disconnected())?
        }
    }

    async fn patch(&self, params: PatchInput) -> Result<Value> {
        let evidence = WriteEvidence {
            epoch: params.connection_epoch.clone(),
            section: params.section,
            revision: params.expected_revision,
        };
        self.call(Method::Patch(evidence), params).await
    }
}

#[tauri::command]
pub(crate) async fn section_list(bridge: State<'_, Bridge>, params: ListParams) -> Result<Value> {
    bridge.call(Method::List, params).await
}

#[tauri::command]
pub(crate) async fn section_get(bridge: State<'_, Bridge>, params: GetParams) -> Result<Value> {
    bridge.call(Method::Get, params).await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PatchInput {
    #[serde(skip_serializing)]
    connection_epoch: String,
    section: Section,
    expected_revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile_id: Option<String>,
    patches: BTreeMap<String, Patch>,
}

#[tauri::command]
pub(crate) async fn section_patch(bridge: State<'_, Bridge>, params: PatchInput) -> Result<Value> {
    bridge.patch(params).await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActionInput {
    #[serde(skip_serializing)]
    connection_epoch: String,
    section: Section,
    action_id: String,
    expected_revision: u64,
    params: Value,
}

/// Runs a section action that is not a plain setting write (for example `lighting.refresh`).
#[tauri::command]
pub(crate) async fn section_action(
    bridge: State<'_, Bridge>,
    params: ActionInput,
) -> Result<Value> {
    let evidence = WriteEvidence {
        epoch: params.connection_epoch.clone(),
        section: params.section,
        revision: params.expected_revision,
    };
    bridge.call(Method::Action(evidence), params).await
}

async fn worker<S, F>(
    mut jobs: mpsc::Receiver<Job>,
    epoch: watch::Sender<Option<String>>,
    mut open: impl FnMut() -> F,
    emit: impl Fn(&str, Value) + Sync,
) where
    S: AsyncRead + AsyncWrite + Unpin,
    F: Future<Output = Result<(S, String)>>,
{
    while let Some(first_job) = next_connect_job(&mut jobs).await {
        match open().await {
            Ok((pipe, id)) => serve_connection(pipe, id, &mut jobs, first_job, &epoch, &emit).await,
            Err(error) => {
                let _ = first_job.reply.send(Err(error));
            }
        }
    }
}

async fn next_connect_job(jobs: &mut mpsc::Receiver<Job>) -> Option<Job> {
    while let Some(job) = jobs.recv().await {
        if job.reply.is_closed() {
            continue;
        }
        // A patch may have been admitted just before disconnect. Require a read
        // and new evidence before sending writes on a new connection.
        if job.method.write().is_some() {
            let _ = job.reply.send(Err(write_interrupted("not_dispatched")));
            continue;
        }
        return Some(job);
    }
    None
}

async fn serve_connection(
    mut pipe: impl AsyncRead + AsyncWrite + Unpin,
    id: String,
    jobs: &mut mpsc::Receiver<Job>,
    first_job: Job,
    epoch: &watch::Sender<Option<String>>,
    emit: &(impl Fn(&str, Value) + Sync),
) {
    let evidence = ConnectionEvidence {
        id,
        revisions: Mutex::default(),
    };
    let mut buffered = Vec::new();
    let resync = async {
        let mut sections = read_baseline(&mut pipe, &evidence.id, &mut buffered).await?;
        let baseline = evidence.stamp_list(&mut sections)?;
        Ok((sections, baseline))
    };
    let (sections, baseline) = match resync.await {
        Ok(resync) => resync,
        Err(error) => {
            let _ = first_job.reply.send(Err(error));
            return;
        }
    };
    epoch.send_replace(Some(evidence.id.clone()));
    emit("sections-resynced", sections);
    for event in buffered {
        evidence.forward_change(&baseline, event, emit);
    }

    let (mut reader, mut writer) = tokio::io::split(pipe);
    let (send_response, mut responses) = mpsc::channel(1);
    let read = pump(&mut reader, send_response, &baseline, &evidence, emit);
    let mut in_flight = None;
    let calls = async {
        let mut next = Some(first_job);
        let mut sequence = 2;
        while let Some(job) = next {
            if !job.reply.is_closed() {
                if let Some(write) = job.method.write()
                    && let Err(error) = evidence.check(write)
                {
                    let _ = job.reply.send(Err(error));
                    next = jobs.recv().await;
                    continue;
                }
                sequence += 1;
                let request = make_request(
                    format!("{}-{sequence}", evidence.id),
                    job.method.name(),
                    job.params,
                );
                in_flight = Some((job.reply, job.method.write().is_some()));
                let result = timeout(CONTROL_TIMEOUT, async {
                    send(&mut writer, &request)
                        .await
                        .map_err(|_| disconnected())?;
                    let response = responses.recv().await.ok_or_else(disconnected)?;
                    response_matches(&response, &request)?;
                    match response.into_result() {
                        Ok(mut result) => {
                            match job.method {
                                Method::List => {
                                    evidence.stamp_list(&mut result)?;
                                }
                                _ => evidence.stamp_snapshot(&mut result)?,
                            }
                            Ok(Ok(result))
                        }
                        Err(error) if error.error_code == ErrorCode::InvalidFrame => Err(error),
                        Err(error) => Ok(Err(error)),
                    }
                })
                .await
                .unwrap_or_else(|_| Err(RpcError::new(ErrorCode::Timeout)));
                match result {
                    Ok(result) => {
                        let (reply, _) = in_flight.take().unwrap();
                        let _ = reply.send(result);
                    }
                    Err(error) => return error,
                }
            }
            next = jobs.recv().await;
        }
        disconnected()
    };
    let error = match race(read, calls).await {
        First::Left(()) => disconnected(),
        First::Right(error) => error,
    };
    if let Some((reply, write)) = in_flight {
        let _ = reply.send(Err(if write {
            write_interrupted("uncertain")
        } else {
            error
        }));
    }
    epoch.send_replace(None);
    emit("sections-resynced", Value::Null);
}

/// The core refused this UI at its handshake because an install is draining (ADR 0038 §3).
fn refused_for_update(error: &RpcError) -> bool {
    error.error_code == ErrorCode::ActionUnavailable
        && error
            .details
            .as_ref()
            .and_then(|details| details.get("unavailable_reason"))
            .and_then(Value::as_str)
            == Some("update_in_progress")
}

async fn connect(target: &PipeTarget) -> Result<(NamedPipeClient, String)> {
    let session = windows_pipe::session_id();
    let name = windows_pipe::resolve_pipe_name(target, session).map_err(|_| disconnected())?;
    let expected_image = std::env::current_exe()
        .map_err(|_| disconnected())?
        .with_file_name("powertamer.exe");
    let mut pipe = windows_pipe::open(&name).map_err(|_| disconnected())?;
    windows_pipe::verify_peer(
        &pipe,
        Peer::Server {
            expected_image: &expected_image,
        },
    )
    .map_err(|_| RpcError::new(ErrorCode::UnauthorizedWriter))?;
    let id =
        windows_pipe::new_instance_id().map_err(|_| RpcError::new(ErrorCode::InternalError))?;
    handshake(
        &mut pipe,
        &id,
        session,
        target.expected_mode(),
        target.expected_profile(),
    )
    .await?;
    Ok((pipe, id))
}

async fn handshake(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    id: &str,
    session: Option<u32>,
    expected_mode: Mode,
    expected_profile: Option<MockProfile>,
) -> Result<()> {
    let hello = Hello {
        kind: HelloType::Hello,
        protocol_version: VERSION,
        supported_versions: vec![VERSION],
        client_name: "powertamer-ui".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
        client_instance_id: id.to_owned(),
        mock_profile: expected_profile,
    };
    let message = timeout(CONTROL_TIMEOUT, async {
        send(pipe, &hello).await.map_err(|_| disconnected())?;
        receive(pipe).await.map_err(|_| disconnected())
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
        || welcome.mode != expected_mode
        || !welcome_profile_matches(&welcome, expected_profile)
    {
        return Err(RpcError::new(ErrorCode::VersionMismatch));
    }
    Ok(())
}

async fn read_baseline(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    id: &str,
    buffered: &mut Vec<(Event<SectionChanged>, Value)>,
) -> Result<Value> {
    // Subscribe before the read to cover concurrent writes during resync.
    // Hold any intervening events until the new snapshot establishes revisions.
    let subscribe = make_request(
        format!("{id}-1"),
        "events.subscribe",
        json!({"topics":["section.changed"]}),
    );
    let _: Subscription = decode(exchange(pipe, &subscribe, buffered).await?)?;
    let read = make_request(
        format!("{id}-2"),
        "section.list",
        json!({"include_reserved": true}),
    );
    exchange(pipe, &read, buffered).await
}

async fn exchange(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request: &Request,
    buffered: &mut Vec<(Event<SectionChanged>, Value)>,
) -> Result<Value> {
    timeout(CONTROL_TIMEOUT, async {
        send(stream, request).await.map_err(|_| disconnected())?;
        loop {
            let frame = receive(stream).await.map_err(|_| disconnected())?;
            if is_event(&frame) {
                if buffered.len() == EVENT_CAPACITY {
                    return Err(RpcError::new(ErrorCode::SlowClient));
                }
                buffered.push((decode_change(frame.clone())?, frame));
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
    reader: &mut (impl AsyncRead + Unpin),
    responses: mpsc::Sender<Response>,
    baseline: &BTreeMap<Section, u64>,
    evidence: &ConnectionEvidence,
    emit: &impl Fn(&str, Value),
) {
    while let Ok(frame) = receive(reader).await {
        if is_event(&frame) {
            let Ok(event) = decode_change(frame.clone()) else {
                return;
            };
            evidence.forward_change(baseline, (event, frame), emit);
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

struct ConnectionEvidence {
    id: String,
    revisions: Mutex<BTreeMap<Section, u64>>,
}

impl ConnectionEvidence {
    fn check(&self, write: &WriteEvidence) -> Result<()> {
        if self.id != write.epoch {
            return Err(write_interrupted("not_dispatched"));
        }
        let current = self.revisions.lock().unwrap().get(&write.section).copied();
        match current {
            Some(revision) if revision == write.revision => Ok(()),
            Some(revision) => Err(RpcError::with_details(
                ErrorCode::RevisionConflict,
                json!({"expected_revision": write.revision, "current_revision": revision}),
            )),
            None => Err(write_interrupted("not_dispatched")),
        }
    }

    fn stamp_list(&self, list: &mut Value) -> Result<BTreeMap<Section, u64>> {
        let mut revisions = BTreeMap::new();
        let sections = list
            .get_mut("sections")
            .and_then(Value::as_array_mut)
            .ok_or_else(invalid_frame)?;
        for frame in sections {
            let snapshot: SectionSnapshot = decode(frame.clone())?;
            self.stamp(&snapshot, frame);
            revisions.insert(snapshot.section, snapshot.revision);
        }
        Ok(revisions)
    }

    fn stamp_snapshot(&self, frame: &mut Value) -> Result<()> {
        let snapshot = decode(frame.clone())?;
        self.stamp(&snapshot, frame);
        Ok(())
    }

    fn stamp(&self, snapshot: &SectionSnapshot, frame: &mut Value) {
        self.revisions
            .lock()
            .unwrap()
            .entry(snapshot.section)
            .and_modify(|revision| *revision = (*revision).max(snapshot.revision))
            .or_insert(snapshot.revision);
        frame["connection_epoch"] = json!(self.id);
    }

    fn forward_change(
        &self,
        baseline: &BTreeMap<Section, u64>,
        (event, mut frame): (Event<SectionChanged>, Value),
        emit: &impl Fn(&str, Value),
    ) {
        let change = &event.payload;
        if baseline
            .get(&change.section)
            .is_none_or(|&revision| revision < change.revision)
        {
            self.stamp(&change.snapshot, &mut frame["payload"]["snapshot"]);
            emit("section-changed", frame);
        }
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

fn write_interrupted(outcome: &str) -> RpcError {
    RpcError::with_details(
        ErrorCode::Degraded,
        json!({"unavailable_reason":"pipe_unavailable", "write_outcome": outcome}),
    )
}
