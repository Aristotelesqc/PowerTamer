//! The session pipe hosts a mock or resident control backend.

use std::collections::VecDeque;
use std::future::{Future, pending};
use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use powertamer_contracts::windows_pipe::{self, First, Peer, race, receive, send};
use powertamer_contracts::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use windows_sys::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED};
use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;

use crate::clock::{Clock, SystemClock};
#[cfg(any(powertamer_mock, test))]
use crate::mock::{MockStore, Scenarios};

pub(crate) mod real;
#[cfg(test)]
mod tests;

#[cfg(powertamer_mock)]
#[derive(Debug)]
pub(crate) enum MockPipeError {
    MissingSession,
    Io(io::Error),
}

#[cfg(powertamer_mock)]
pub(crate) fn run(
    scenarios: Scenarios,
    tag: MockPipeTag,
    profile: MockProfile,
) -> Result<(), MockPipeError> {
    run_mock(scenarios, tag, profile, windows_pipe::session_id())
}

#[cfg(powertamer_mock)]
pub(crate) fn spawn_mock_for_tray(
    scenarios: Scenarios,
    tag: MockPipeTag,
    profile: MockProfile,
    on_publish: impl Fn() + Send + Sync + 'static,
) -> Result<(MockPipeHandle, MockPipeRunner), MockPipeError> {
    let session = windows_pipe::session_id();
    let name =
        windows_pipe::resolve_pipe_name(&windows_pipe::PipeTarget::Mock(tag, profile), session)
            .map_err(|_| MockPipeError::MissingSession)?;
    let store = MockStore::new(scenarios).with_profile(profile);
    let mut server_inner = Server::new(store);
    server_inner.on_publish = Some(Box::new(on_publish));
    let server = Arc::new(Mutex::new(server_inner));
    let handle = MockPipeHandle {
        server: Arc::clone(&server),
    };
    let shutdown = Arc::new(Notify::new());
    let thread_shutdown = Arc::clone(&shutdown);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), MockPipeError>>(1);
    let thread = std::thread::Builder::new()
        .name("powertamer-mock-pipe".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    let _ = ready_tx.send(Err(MockPipeError::Io(err)));
                    return;
                }
            };
            runtime.block_on(async move {
                let listener = match windows_pipe::listen(&name, true) {
                    Ok(listener) => {
                        let _ = ready_tx.send(Ok(()));
                        listener
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(MockPipeError::Io(err)));
                        return;
                    }
                };
                let task = tokio::spawn(async move {
                    let _ = supervise_bound(&name, listener, move |slot| {
                        run_slot(slot, session, server.clone())
                    })
                    .await;
                });
                thread_shutdown.notified().await;
                task.abort();
                let _ = task.await;
            });
        })
        .map_err(MockPipeError::Io)?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok((
            handle,
            MockPipeRunner {
                shutdown,
                thread: Some(thread),
            },
        )),
        Ok(Err(err)) => {
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            let _ = thread.join();
            Err(MockPipeError::Io(io::Error::other("mock pipe exited")))
        }
    }
}

#[cfg(powertamer_mock)]
pub(crate) struct MockPipeRunner {
    shutdown: Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(powertamer_mock)]
impl MockPipeRunner {
    pub(crate) fn stop(mut self) {
        self.shutdown.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(powertamer_mock)]
#[derive(Clone)]
pub(crate) struct MockPipeHandle {
    server: SharedServer<MockStore>,
}

#[cfg(powertamer_mock)]
impl MockPipeHandle {
    pub(crate) fn view(&self) -> crate::mock::MockTrayView {
        self.server.lock().unwrap().backend.tray_view()
    }

    pub(crate) fn set_keep_awake(&self, enabled: bool) -> Result<(), RpcError> {
        let mut server = self.server.lock().unwrap();
        let snapshot = server.backend.set_tray_keep_awake(enabled)?;
        server.publish(snapshot, None);
        Ok(())
    }

    pub(crate) fn set_locale(&self, locale: &str) -> Result<(), RpcError> {
        let mut server = self.server.lock().unwrap();
        let snapshot = server.backend.set_tray_locale(locale)?;
        server.publish(snapshot, None);
        Ok(())
    }

    pub(crate) fn apply_simulation(&self, paused: bool, manual_override: Option<Tier>) {
        let mut server = self.server.lock().unwrap();
        let snapshots = server
            .backend
            .apply_tray_simulation(paused, manual_override);
        for snapshot in snapshots {
            server.publish(snapshot, None);
        }
    }
}

#[cfg(powertamer_mock)]
fn run_mock(
    scenarios: Scenarios,
    tag: MockPipeTag,
    profile: MockProfile,
    session: Option<u32>,
) -> Result<(), MockPipeError> {
    let name =
        windows_pipe::resolve_pipe_name(&windows_pipe::PipeTarget::Mock(tag, profile), session)
            .map_err(|_| MockPipeError::MissingSession)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(MockPipeError::Io)?;
    runtime
        .block_on(serve(
            &name,
            session,
            MockStore::new(scenarios).with_profile(profile),
        ))
        .map_err(MockPipeError::Io)
}

#[cfg(any(powertamer_mock, test))]
async fn serve(name: &str, session: Option<u32>, backend: impl Sections) -> io::Result<()> {
    let server = Arc::new(Mutex::new(Server::new(backend)));
    serve_shared(name, session, server).await
}

#[cfg(any(powertamer_mock, test))]
async fn serve_shared(
    name: &str,
    session: Option<u32>,
    server: SharedServer<impl Sections>,
) -> io::Result<()> {
    supervise(name, |slot| run_slot(slot, session, server.clone())).await
}

const SLOT_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(20),
    Duration::from_millis(50),
    Duration::from_millis(100),
];

struct Slot {
    pipe: NamedPipeServer,
    replacement_attempts: usize,
}

impl Drop for Slot {
    fn drop(&mut self) {
        // Disconnect pending client I/O even if the runtime's driver outlives this task
        // while a dispatched blocking operation finishes during shutdown.
        let _ = disconnect(&self.pipe);
    }
}

#[cfg(any(powertamer_mock, test))]
async fn supervise<F>(name: &str, run: impl FnMut(Slot) -> F) -> io::Result<()>
where
    F: Future<Output = (Slot, io::Error)> + Send + 'static,
{
    supervise_bound(name, windows_pipe::listen(name, true)?, run).await
}

async fn supervise_bound<F>(
    name: &str,
    listener: NamedPipeServer,
    mut run: impl FnMut(Slot) -> F,
) -> io::Result<()>
where
    F: Future<Output = (Slot, io::Error)> + Send + 'static,
{
    let mut slots = JoinSet::new();
    slots.spawn(run(Slot {
        pipe: listener,
        replacement_attempts: 0,
    }));
    for _ in 1..MAX_CONCURRENT_CLIENTS {
        let slot = match windows_pipe::listen(name, false) {
            Ok(pipe) => Some(Slot {
                pipe,
                replacement_attempts: 0,
            }),
            Err(_) => replace_slot(name, 0).await,
        };
        if let Some(slot) = slot {
            slots.spawn(run(slot));
        }
    }
    loop {
        let (failed, error) = slots.join_next().await.expect("at least one listener")?;
        if slots.is_empty() {
            // Recreating the final failed handle would release name ownership.
            return Err(error);
        }
        // Other slots retain their handles, even if they have returned an error
        // that the supervisor has yet to collect. Free this instance's capacity.
        let attempts = failed.replacement_attempts;
        drop(failed);
        if let Some(slot) = replace_slot(name, attempts).await {
            slots.spawn(run(slot));
        }
    }
}

async fn replace_slot(name: &str, attempts: usize) -> Option<Slot> {
    for (index, &delay) in SLOT_RETRY_DELAYS.iter().enumerate().skip(attempts) {
        sleep(delay).await;
        if let Ok(pipe) = windows_pipe::listen(name, false) {
            return Some(Slot {
                pipe,
                replacement_attempts: index + 1,
            });
        }
    }
    None
}

pub(crate) type UiClients = Arc<Mutex<Vec<(u64, u32)>>>;

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

struct UiClientRegistration {
    id: u64,
    clients: UiClients,
}

impl Drop for UiClientRegistration {
    fn drop(&mut self) {
        self.clients
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|(id, _)| *id != self.id);
    }
}

enum LinkExit {
    Drop,
    Drain(Duration, Option<crate::quit::FlushGuard>),
}

#[cfg(any(powertamer_mock, test))]
async fn run_slot(
    slot: Slot,
    session: Option<u32>,
    server: SharedServer<impl Sections>,
) -> (Slot, io::Error) {
    run_slot_with_ui(slot, session, server, None).await
}

async fn run_slot_with_ui(
    mut slot: Slot,
    session: Option<u32>,
    server: SharedServer<impl Sections>,
    ui_clients: Option<UiClients>,
) -> (Slot, io::Error) {
    let error = slot
        .serve_clients(session, &server, ui_clients.as_ref())
        .await
        .expect_err("slot runs until an I/O error");
    (slot, error)
}

impl Slot {
    async fn serve_clients(
        &mut self,
        session: Option<u32>,
        server: &SharedServer<impl Sections>,
        ui_clients: Option<&UiClients>,
    ) -> io::Result<()> {
        let mut aborted_accepts = 0;
        loop {
            match self.pipe.connect().await {
                Ok(()) => {
                    let pipe = &mut self.pipe;
                    if windows_pipe::verify_peer(pipe, Peer::Client).is_ok() {
                        match link(pipe, session, server, ui_clients).await {
                            LinkExit::Drain(budget, _flush_guard) => {
                                drain_terminal_frame(pipe, budget).await?;
                            }
                            LinkExit::Drop => {
                                disconnect(pipe)?;
                            }
                        }
                    } else {
                        disconnect(pipe)?;
                    }
                    aborted_accepts = 0;
                    self.replacement_attempts = 0;
                }
                Err(error) if is_disconnected(&error) => {
                    let Some(&delay) = SLOT_RETRY_DELAYS.get(aborted_accepts) else {
                        return Err(error);
                    };
                    disconnect(&self.pipe)?;
                    aborted_accepts += 1;
                    sleep(delay).await;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

fn is_disconnected(error: &io::Error) -> bool {
    error.raw_os_error().is_some_and(|code| {
        matches!(
            code as u32,
            ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED
        )
    })
}

fn disconnect(pipe: &NamedPipeServer) -> io::Result<()> {
    pipe.disconnect().or_else(|error| {
        if is_disconnected(&error) {
            Ok(())
        } else {
            Err(error)
        }
    })
}

async fn drain_terminal_frame(pipe: &NamedPipeServer, budget: Duration) -> io::Result<()> {
    // DisconnectNamedPipe discards unread bytes. Let Windows wait for the
    // final frame to be read, on a worker and only for the remaining deadline.
    // SAFETY: The reference keeps the source handle live through duplication.
    let handle =
        unsafe { BorrowedHandle::borrow_raw(pipe.as_raw_handle()) }.try_clone_to_owned()?;
    let mut flush = tokio::task::spawn_blocking(move || {
        // SAFETY: The worker owns the live pipe handle for this call.
        unsafe { FlushFileBuffers(handle.as_raw_handle()) };
    });
    let flushed = timeout(budget, &mut flush).await;
    disconnect(pipe)?;
    match flushed {
        Ok(result) => result?,
        // A disconnected instance releases the flush. Rearm after the worker
        // stops using the old connection.
        Err(_) => flush.await?,
    }
    Ok(())
}

trait Sections: Send + Sized + 'static {
    const MODE: Mode;
    /// The fixed launch profile of a mock backend (ADR 0022). Real backends have none.
    fn mock_profile(&self) -> Option<MockProfile> {
        None
    }
    fn quitting(&self) -> bool {
        false
    }
    /// An install is draining (ADR 0038 §3 Phase 1 step 5).
    fn updating_draining(&self) -> bool {
        false
    }
    fn get(&self, params: GetParams) -> Result<SectionSnapshot, RpcError>;
    fn list(&self, params: ListParams) -> Result<SectionList, RpcError>;
    fn patch(&mut self, params: PatchParams) -> Result<Mutation<Self>, RpcError>;
    fn action(&mut self, params: ActionParams) -> Result<Mutation<Self>, RpcError>;
}

type PublishWrite<B> = Box<dyn FnOnce(&mut Server<B>, &Request) -> Result<Value, RpcError> + Send>;
type DeferredWrite<B> = Box<dyn FnOnce() -> PublishWrite<B> + Send>;

enum Mutation<B> {
    #[cfg(any(powertamer_mock, test))]
    Ready(Box<SectionSnapshot>),
    Deferred(DeferredWrite<B>),
    Quit(crate::quit::PipeQuitTicket),
}

enum Reply<B> {
    Ready(Value),
    Write(DeferredWrite<B>),
    Quit(crate::quit::PipeQuitTicket),
}

#[cfg(any(powertamer_mock, test))]
impl Sections for MockStore {
    const MODE: Mode = Mode::Mock;

    fn mock_profile(&self) -> Option<MockProfile> {
        Some(self.profile())
    }
    fn get(&self, params: GetParams) -> Result<SectionSnapshot, RpcError> {
        self.get(params)
    }
    fn list(&self, params: ListParams) -> Result<SectionList, RpcError> {
        self.list(params)
    }
    fn patch(&mut self, params: PatchParams) -> Result<Mutation<Self>, RpcError> {
        self.patch(params).map(Box::new).map(Mutation::Ready)
    }
    fn action(&mut self, params: ActionParams) -> Result<Mutation<Self>, RpcError> {
        self.action(params).map(Box::new).map(Mutation::Ready)
    }
}

type SharedServer<B> = Arc<Mutex<Server<B>>>;

struct Server<B> {
    backend: B,
    clock: Box<dyn Clock>,
    peers: Vec<Weak<Link>>,
    next_subscription: u64,
    seq: u64,
    #[cfg(powertamer_mock)]
    on_publish: Option<Box<dyn Fn() + Send + Sync>>,
}

struct Link {
    input: Mutex<VecDeque<QueuedRequest>>,
    input_ready: Notify,
    output: Mutex<Output>,
    output_ready: Notify,
}

struct QueuedRequest {
    request: Request,
    accepted: Instant,
}

#[derive(Default)]
struct Output {
    responses: VecDeque<Response>,
    events: VecDeque<Arc<Event<SectionChanged>>>,
    subscription: Option<Subscription>,
    final_response: Option<Response>,
    final_timeout: Option<Duration>,
    final_flush_guard: Option<crate::quit::FlushGuard>,
    closing: bool,
}

impl Link {
    fn new() -> Self {
        Self {
            input: Mutex::new(VecDeque::new()),
            input_ready: Notify::new(),
            output: Mutex::new(Output::default()),
            output_ready: Notify::new(),
        }
    }

    fn reply(&self, response: Response) {
        let mut output = self.output.lock().unwrap();
        if output.closing {
            return;
        }
        if output.responses.len() == REQUEST_CAPACITY {
            output.closing = true;
            output.final_response = Some(Response::new(
                None,
                None,
                Err(RpcError::new(ErrorCode::SlowClient)),
            ));
        } else {
            output.responses.push_back(response);
        }
        self.output_ready.notify_one();
    }

    fn finish(&self, response: Response) {
        let mut output = self.output.lock().unwrap();
        output.closing = true;
        output.final_response = Some(response);
        output.final_timeout = Some(CONTROL_TIMEOUT);
        output.final_flush_guard = None;
        output.subscription = None;
        output.responses.clear();
        output.events.clear();
        self.input.lock().unwrap().clear();
        self.output_ready.notify_one();
    }

    fn finish_quit(&self, response: Response, guard: Option<crate::quit::FlushGuard>) {
        let mut output = self.output.lock().unwrap();
        output.closing = true;
        output.final_response = Some(response);
        output.final_timeout = Some(crate::quit::QUIT_FLUSH_TIMEOUT);
        output.final_flush_guard = guard;
        output.subscription = None;
        output.responses.clear();
        output.events.clear();
        self.input.lock().unwrap().clear();
        self.output_ready.notify_one();
    }

    fn enqueue(&self, request: Request) {
        let mut input = self.input.lock().unwrap();
        if input.len() < REQUEST_CAPACITY {
            input.push_back(QueuedRequest {
                request,
                accepted: Instant::now(),
            });
            self.input_ready.notify_one();
        } else {
            drop(input);
            let error = rejected_request(&request, RpcError::new(ErrorCode::QueueFull));
            self.reply(request.response(Err(error)));
        }
    }

    fn notify_changed(&self, mut event: Arc<Event<SectionChanged>>) {
        let mut output = self.output.lock().unwrap();
        if !output
            .subscription
            .as_ref()
            .is_some_and(|sub| sub.topics.contains(&event.topic))
            || output.closing
        {
            return;
        }
        if output.events.len() == EVENT_CAPACITY {
            if let Some(previous) = output.events.iter().position(|queued| {
                queued.topic == event.topic && queued.payload.section == event.payload.section
            }) {
                output.events.remove(previous);
                Arc::make_mut(&mut event).payload.coalesced = true;
            } else {
                output.closing = true;
                output.final_response = Some(Response::new(
                    None,
                    None,
                    Err(RpcError::new(ErrorCode::SlowClient)),
                ));
                self.output_ready.notify_one();
                return;
            }
        }
        output.events.push_back(event);
        self.output_ready.notify_one();
    }
}

async fn link<B: Sections>(
    pipe: &mut NamedPipeServer,
    session: Option<u32>,
    server: &SharedServer<B>,
    ui_clients: Option<&UiClients>,
) -> LinkExit {
    let first = match timeout(CONTROL_TIMEOUT, receive(pipe)).await {
        Ok(Ok(value)) => value,
        Ok(Err(FrameError::Json)) => {
            return if matches!(
                timeout(CONTROL_TIMEOUT, send(pipe, &invalid_json())).await,
                Ok(Ok(()))
            ) {
                LinkExit::Drain(CONTROL_TIMEOUT, None)
            } else {
                LinkExit::Drop
            };
        }
        _ => return LinkExit::Drop,
    };
    let hello = match negotiate(&first) {
        Ok(hello) => hello,
        Err(response) => {
            return if matches!(
                timeout(CONTROL_TIMEOUT, send(pipe, &response)).await,
                Ok(Ok(()))
            ) {
                LinkExit::Drain(CONTROL_TIMEOUT, None)
            } else {
                LinkExit::Drop
            };
        }
    };
    // Fail closed before any request: a missing, unknown or mismatched mock profile is rejected
    // and the connection closes (ADR 0022 section 2).
    let mock_profile = server.lock().unwrap().backend.mock_profile();
    if let Err(response) = check_hello_profile(&hello, B::MODE, mock_profile) {
        return if matches!(
            timeout(CONTROL_TIMEOUT, send(pipe, &response)).await,
            Ok(Ok(()))
        ) {
            LinkExit::Drain(CONTROL_TIMEOUT, None)
        } else {
            LinkExit::Drop
        };
    }
    // Register a UI before reading the drain fence: the window sets the fence before it lists the
    // UIs to close, so a UI is either refused here or closed by the install (ADR 0038 §3).
    let _ui_registration = if hello.client_name == "powertamer-ui"
        && let Some(clients) = ui_clients
        && let Ok(pid) = windows_pipe::peer_process_id(pipe, Peer::Client)
    {
        let id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
        clients
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((id, pid));
        Some(UiClientRegistration {
            id,
            clients: Arc::clone(clients),
        })
    } else {
        None
    };
    // A `powertamer-ui.exe` started directly while an install drains would hold its shared
    // `update.lock`: refuse it before any request so it exits (ADR 0038 §3).
    if hello.client_name == "powertamer-ui" && server.lock().unwrap().backend.updating_draining() {
        let response = Response::new(
            None,
            None,
            Err(RpcError::with_details(
                ErrorCode::ActionUnavailable,
                json!({"unavailable_reason": "update_in_progress"}),
            )),
        );
        return if matches!(
            timeout(CONTROL_TIMEOUT, send(pipe, &response)).await,
            Ok(Ok(()))
        ) {
            LinkExit::Drain(CONTROL_TIMEOUT, None)
        } else {
            LinkExit::Drop
        };
    }
    let welcome = Welcome {
        kind: WelcomeType::Welcome,
        protocol_version: VERSION,
        supported_versions: vec![VERSION],
        core_version: if hello.client_name == "pwrtmr" {
            crate::request::identity()
        } else {
            env!("CARGO_PKG_VERSION").into()
        },
        mode: B::MODE,
        session_id: session,
        capabilities: WelcomeCapabilities {
            max_frame_bytes: MAX_FRAME_BYTES,
            sections: Section::ACTIVE.into(),
            supports_leases: false,
            supports_telemetry: false,
            telemetry_signals: Vec::new(),
            simulated: matches!(B::MODE, Mode::Mock),
        },
        mock_profile,
    };
    if !matches!(
        timeout(CONTROL_TIMEOUT, send(pipe, &welcome)).await,
        Ok(Ok(()))
    ) {
        return LinkExit::Drop;
    }
    let state = Arc::new(Link::new());
    {
        let mut server = server.lock().unwrap();
        server.peers.retain(|peer| peer.strong_count() != 0);
        server.peers.push(Arc::downgrade(&state));
    }
    let (mut reader, mut writer) = tokio::io::split(pipe);
    match race(
        outbound(&mut writer, &state),
        race(inbound(&mut reader, &state), dispatch(server, &state)),
    )
    .await
    {
        First::Left(exit) => exit,
        First::Right(_) => LinkExit::Drop,
    }
}

fn invalid_json() -> Response {
    Response::new(None, None, Err(RpcError::new(ErrorCode::InvalidJson)))
}

async fn inbound(reader: &mut (impl AsyncRead + Unpin), state: &Link) {
    loop {
        if state.output.lock().unwrap().closing {
            pending::<()>().await;
            return;
        }
        let frame = match receive(reader).await {
            Ok(frame) => frame,
            Err(FrameError::Json) => {
                state.finish(invalid_json());
                pending::<()>().await;
                return;
            }
            Err(_) => return,
        };
        let valid_ident = |value: &str| {
            !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
        };
        let parsed = serde_json::from_value::<Request>(frame.clone());
        match parsed {
            Ok(request) if valid_ident(&request.id) && valid_ident(&request.correlation_id) => {
                if request.method == "request.cancel" {
                    cancel(state, request);
                } else {
                    state.enqueue(request);
                }
            }
            _ => {
                // Echo only bounded identifiers when the envelope is malformed.
                let id = |key| {
                    frame
                        .get(key)
                        .and_then(Value::as_str)
                        .filter(|id| valid_ident(id))
                        .map(str::to_owned)
                };
                state.reply(Response::new(
                    id("id"),
                    id("correlation_id"),
                    Err(RpcError::new(ErrorCode::InvalidParams)),
                ));
            }
        }
        tokio::task::consume_budget().await;
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelParams {
    target_id: String,
}

fn cancel(state: &Link, request: Request) {
    let result = parse::<CancelParams>(&request.params).map(|params| {
        let removed = {
            let mut input = state.input.lock().unwrap();
            input
                .iter()
                .position(|queued| queued.request.id == params.target_id)
                .and_then(|index| input.remove(index))
        };
        if let Some(target) = &removed {
            let error = rejected_request(&target.request, RpcError::new(ErrorCode::Cancelled));
            state.reply(target.request.response(Err(error)));
        }
        json!({"cancelled": removed.is_some()})
    });
    state.reply(request.response(result));
}

fn rejected_request(request: &Request, error: RpcError) -> RpcError {
    if matches!(request.method.as_str(), "section.patch" | "section.action") {
        error.with_write_outcome(WriteOutcome::NotPersisted)
    } else {
        error
    }
}

fn lost_write_result() -> RpcError {
    RpcError::new(ErrorCode::InternalError).with_write_outcome(WriteOutcome::Uncertain)
}

async fn dispatch<B: Sections>(server: &SharedServer<B>, state: &Link) {
    loop {
        if state.output.lock().unwrap().closing {
            pending::<()>().await;
            return;
        }
        let next = state.input.lock().unwrap().pop_front();
        if let Some(queued) = next {
            let result = if queued.accepted.elapsed() >= CONTROL_TIMEOUT {
                Err(RpcError::new(ErrorCode::Timeout))
            } else {
                server.lock().unwrap().request(state, &queued.request)
            };
            let result = match result {
                Ok(Reply::Ready(value)) => Ok(value),
                Err(error) => Err(rejected_request(&queued.request, error)),
                Ok(Reply::Quit(mut ticket)) => {
                    // Wait outside the Server mutex and outside CONTROL_TIMEOUT so
                    // monitor recovery and UI exit can run up to their own bounds.
                    let completed = loop {
                        if let Some(done) = *ticket.receiver.borrow_and_update() {
                            break done;
                        }
                        if ticket.receiver.changed().await.is_err() {
                            return;
                        }
                    };
                    let outcome_result = if completed.outcome.permits(ticket.requirement) {
                        to_value(completed.outcome)
                    } else {
                        Err(RpcError::with_details(
                            ErrorCode::ActionUnavailable,
                            json!({
                                "unavailable_reason": "restoration_not_clean",
                                "restoration": completed.outcome.restoration,
                                "unresolved_records": completed.outcome.unresolved_records,
                                "workers_in_flight": completed.outcome.workers_in_flight,
                                "ui_exited": completed.outcome.ui_exited,
                            }),
                        ))
                    };
                    let response = queued.request.response(outcome_result);
                    if completed.exiting {
                        state.finish_quit(response, ticket.flush_guard.take());
                        pending::<()>().await;
                        return;
                    }
                    drop(ticket.flush_guard);
                    state.reply(response);
                    continue;
                }
                Ok(Reply::Write(write)) => {
                    // The write and its publication outlive this connection once admitted.
                    let server = Arc::clone(server);
                    let request = queued.request.clone();
                    let work = tokio::spawn(async move {
                        let publish = tokio::task::spawn_blocking(write)
                            .await
                            .map_err(|_| lost_write_result())?;
                        publish(&mut server.lock().unwrap(), &request)
                    });
                    match timeout(
                        CONTROL_TIMEOUT.saturating_sub(queued.accepted.elapsed()),
                        work,
                    )
                    .await
                    {
                        Ok(result) => result.unwrap_or_else(|_| Err(lost_write_result())),
                        // No definitive outcome yet. Closing lets the client resync.
                        Err(_) => return,
                    }
                }
            };
            state.reply(queued.request.response(result));
        } else {
            state.input_ready.notified().await;
        }
    }
}

enum Outbound {
    Final(Response, Duration, Option<crate::quit::FlushGuard>),
    Response(Response),
    Event(Arc<Event<SectionChanged>>),
}

async fn outbound(writer: &mut (impl AsyncWrite + Unpin), state: &Link) -> LinkExit {
    loop {
        let next = {
            let mut output = state.output.lock().unwrap();
            if let Some(response) = output.final_response.take() {
                let budget = output.final_timeout.take().unwrap_or(CONTROL_TIMEOUT);
                let guard = output.final_flush_guard.take();
                Some(Outbound::Final(response, budget, guard))
            } else if let Some(response) = output.responses.pop_front() {
                Some(Outbound::Response(response))
            } else {
                output.events.pop_front().map(Outbound::Event)
            }
        };
        let sent = match next {
            Some(Outbound::Final(response, budget, guard)) => {
                let deadline = Instant::now() + budget;
                return if matches!(timeout(budget, send(writer, &response)).await, Ok(Ok(()))) {
                    LinkExit::Drain(deadline.saturating_duration_since(Instant::now()), guard)
                } else {
                    LinkExit::Drop
                };
            }
            Some(Outbound::Response(response)) => {
                timeout(CONTROL_TIMEOUT, send(writer, &response)).await
            }
            Some(Outbound::Event(event)) => {
                timeout(CONTROL_TIMEOUT, send(writer, event.as_ref())).await
            }
            None => {
                state.output_ready.notified().await;
                continue;
            }
        };
        if !matches!(sent, Ok(Ok(()))) {
            return LinkExit::Drop;
        }
    }
}

fn parse<T: DeserializeOwned>(value: &Value) -> Result<T, RpcError> {
    serde_json::from_value(value.clone()).map_err(|_| RpcError::new(ErrorCode::InvalidParams))
}

fn to_value(value: impl serde::Serialize) -> Result<Value, RpcError> {
    serde_json::to_value(value).map_err(|_| RpcError::new(ErrorCode::InternalError))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnsubscribeParams {
    subscription_id: String,
}

impl<B: Sections> Server<B> {
    fn new(backend: B) -> Self {
        Self {
            backend,
            clock: Box::new(SystemClock::new()),
            peers: Vec::new(),
            next_subscription: 0,
            seq: 0,
            #[cfg(powertamer_mock)]
            on_publish: None,
        }
    }

    fn request(&mut self, link: &Link, request: &Request) -> Result<Reply<B>, RpcError> {
        let params = &request.params;
        match request.method.as_str() {
            "section.get" => to_value(self.backend.get(parse(params)?)?).map(Reply::Ready),
            "section.list" => to_value(self.backend.list(parse(params)?)?).map(Reply::Ready),
            "section.patch" => {
                let mutation = self.backend.patch(parse(params)?)?;
                self.mutation_reply(
                    #[cfg(any(powertamer_mock, test))]
                    request,
                    mutation,
                )
            }
            "section.action" => {
                let mutation = self.backend.action(parse(params)?)?;
                self.mutation_reply(
                    #[cfg(any(powertamer_mock, test))]
                    request,
                    mutation,
                )
            }
            "events.subscribe" => {
                // Telemetry signals are served from the real-core slice of #397 under ADR 0040;
                // until then a request that names them is refused, as before this field existed.
                // The raw key is checked so that `"signals": null` is refused too, before any
                // change to the connection's subscription.
                if params.get("signals").is_some() {
                    return Err(RpcError::new(ErrorCode::InvalidParams));
                }
                let params: SubscribeParams = parse(params)?;
                if params.topics.len() > 4
                    || params
                        .topics
                        .iter()
                        .enumerate()
                        .any(|(i, topic)| params.topics[..i].contains(topic))
                {
                    return Err(RpcError::new(ErrorCode::InvalidParams));
                }
                self.next_subscription += 1;
                let subscription = Subscription {
                    subscription_id: self.next_subscription.to_string(),
                    topics: params.topics,
                    accepted_interval_ms: None,
                    signals: Vec::new(),
                };
                let result = to_value(&subscription)?;
                let mut output = link.output.lock().unwrap();
                output.events.clear();
                output.subscription = Some(subscription);
                Ok(Reply::Ready(result))
            }
            "events.unsubscribe" => {
                let params: UnsubscribeParams = parse(params)?;
                let mut output = link.output.lock().unwrap();
                if output
                    .subscription
                    .as_ref()
                    .is_some_and(|sub| sub.subscription_id == params.subscription_id)
                {
                    output.subscription = None;
                    output.events.clear();
                }
                Ok(Reply::Ready(json!({})))
            }
            "lease.acquire" if self.backend.quitting() => Err(RpcError::with_details(
                ErrorCode::ActionUnavailable,
                json!({"unavailable_reason": "quit_in_progress"}),
            )),
            _ => Err(RpcError::new(ErrorCode::UnknownMethod)),
        }
    }

    fn mutation_reply(
        &mut self,
        #[cfg(any(powertamer_mock, test))] request: &Request,
        mutation: Mutation<B>,
    ) -> Result<Reply<B>, RpcError> {
        match mutation {
            #[cfg(any(powertamer_mock, test))]
            Mutation::Ready(snapshot) => self.changed(request, *snapshot).map(Reply::Ready),
            Mutation::Deferred(write) => Ok(Reply::Write(write)),
            Mutation::Quit(ticket) => Ok(Reply::Quit(ticket)),
        }
    }

    fn changed(&mut self, request: &Request, snapshot: SectionSnapshot) -> Result<Value, RpcError> {
        let result = to_value(&snapshot)?;
        self.publish(snapshot, Some(request.correlation_id.clone()));
        Ok(result)
    }

    fn publish(&mut self, snapshot: SectionSnapshot, correlation_id: Option<String>) {
        self.seq += 1;
        let (origin, source) = match B::MODE {
            Mode::Real => (Origin::Real, Source::Core),
            Mode::Mock => (Origin::Mock, Source::MockCore),
        };
        let event = Arc::new(Event {
            envelope: EventType::Event,
            schema_version: VERSION,
            seq: self.seq,
            ts: self.clock.now_utc_rfc3339(),
            mono_ms: self.clock.now_monotonic_ms(),
            correlation_id,
            origin,
            source,
            topic: Topic::SectionChanged,
            payload: SectionChanged {
                section: snapshot.section,
                revision: snapshot.revision,
                snapshot,
                coalesced: false,
            },
        });
        self.peers.retain(|peer| {
            let Some(peer) = peer.upgrade() else {
                return false;
            };
            peer.notify_changed(event.clone());
            true
        });
        #[cfg(powertamer_mock)]
        if let Some(callback) = &self.on_publish {
            callback();
        }
    }
}
