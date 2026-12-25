//! Isolated mock launcher for the real tray menu (ADR 0018, ADR 0022, ADR 0028).

use crate::build_info;
use crate::log::{FieldValue, Logger};
use crate::mock_gate::{LaunchPermit, LaunchesClosed, MockGate};
use crate::ui_launcher::{
    allow_foreground_for_child, sibling_ui_args, sibling_ui_exe, try_focus_existing_window,
    ui_instance_exists, window_is_open,
};
use crate::updater::lock::{LockError, UpdateLease};
use crate::updater::startup::acquire_installed_shared;
use powertamer_contracts::windows_pipe::{self, Peer, PipeTarget};
use powertamer_contracts::{
    CONTROL_TIMEOUT, Hello, HelloType, MAX_FRAME_BYTES, MockPipeTag, MockProfile, Mode, Response,
    VERSION, Welcome, WelcomeType, welcome_profile_matches,
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS,
};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const BUSY_RETRY_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_POLL_INTERVAL: Duration = Duration::from_millis(50);

static LAUNCH_CLAIMS: OnceLock<LaunchClaims> = OnceLock::new();
static GATE: MockGate = MockGate::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LaunchOutcome {
    breakaway_limited: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LaunchFailure {
    Timeout(&'static str),
    Unverified(&'static str),
    Failed(&'static str),
    /// An install is about to replace, or is replacing, the files the mock would run from.
    Updating,
}

impl LaunchFailure {
    const fn reason(self) -> &'static str {
        match self {
            Self::Timeout(reason) | Self::Unverified(reason) | Self::Failed(reason) => reason,
            Self::Updating => "update_in_progress",
        }
    }

    const fn notice_key(self) -> &'static str {
        match self {
            Self::Timeout(_) => "tray-mock-status-launch-timeout",
            Self::Unverified(_) => "tray-mock-status-launch-unverified",
            Self::Failed(_) => "tray-mock-status-launch-failed",
            Self::Updating => "tray-mock-status-launch-updating",
        }
    }
}

struct LaunchClaims {
    active: Mutex<BTreeSet<(u32, &'static str)>>,
}

impl LaunchClaims {
    fn new() -> Self {
        Self {
            active: Mutex::new(BTreeSet::new()),
        }
    }

    fn try_acquire(&self, session: u32, tag: &'static str) -> Option<ClaimGuard<'_>> {
        let mut active = self.active.lock().ok()?;
        if !active.insert((session, tag)) {
            return None;
        }
        Some(ClaimGuard {
            claims: self,
            key: (session, tag),
        })
    }
}

struct ClaimGuard<'a> {
    claims: &'a LaunchClaims,
    key: (u32, &'static str),
}

impl Drop for ClaimGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.claims.active.lock() {
            active.remove(&self.key);
        }
    }
}

/// Returns whether developer-mode mock launchers are active on this build (ADR 0027 §1, ADR 0028 §2).
pub(crate) fn effective_developer_mode(channel: &str, saved: Option<bool>) -> bool {
    match channel {
        "dev" => true,
        "local" | "pr" => saved.unwrap_or(true),
        _ => false,
    }
}

const fn canonical_tag_str(profile: MockProfile) -> &'static str {
    match profile {
        MockProfile::Conformance => "dev-conformance",
        MockProfile::Exploratory => "dev-exploratory",
    }
}

fn canonical_tag(profile: MockProfile) -> MockPipeTag {
    MockPipeTag::parse(canonical_tag_str(profile)).expect("canonical mock tag is valid")
}

fn sibling_core_args(tag: &MockPipeTag, profile: MockProfile) -> [String; 4] {
    [
        "--mock".to_owned(),
        format!("--mock-pipe={}", tag.as_str()),
        format!("--mock-profile={}", profile.as_str()),
        "--tray".to_owned(),
    ]
}

fn sibling_core_exe(current_exe: &Path) -> PathBuf {
    current_exe.with_file_name("powertamer.exe")
}

/// Launches or focuses an isolated mock core+UI pair on a worker thread (ADR 0028 §§4–5).
pub(crate) fn launch_mock_in_background(
    profile: MockProfile,
    logger: Arc<Logger>,
    on_complete: impl FnOnce(Option<&'static str>) + Clone + Send + 'static,
) {
    if !effective_developer_mode(build_info::channel(), None) {
        return;
    }
    let worker_logger = Arc::clone(&logger);
    let worker_complete = on_complete.clone();
    if let Err(err) = std::thread::Builder::new()
        .name("powertamer-mock-launcher".into())
        .spawn(move || {
            if let Some(notice) = launch_mock_sync(profile, &worker_logger) {
                worker_complete(notice);
            }
        })
    {
        logger.warn(
            "mock_launch_failed",
            &[
                ("profile", FieldValue::Str(profile.as_str())),
                ("reason", FieldValue::Str("worker_spawn")),
                (
                    "os_code",
                    FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(0))),
                ),
            ],
        );
        on_complete(Some("tray-mock-status-launch-failed"));
    }
}

/// Refuses mock launches until the returned guard is dropped. Returns `None` while an installed
/// mock core or window is starting or running (ADR 0038 §3).
pub(crate) fn close_launches() -> Option<LaunchesClosed> {
    GATE.close(installed_mock_running)
}

/// Whether a mock core of this folder serves a canonical pipe, or one of its windows is open. It
/// finds the mocks this core has no handle on: those an earlier core left open, and a window that
/// a mock reopened from its own tray icon. A worktree or Preview Manager mock with the same tag is
/// another executable and does not count (ADR 0038 §2).
fn installed_mock_running() -> bool {
    let (Some(session), Ok(current_exe)) = (windows_pipe::session_id(), std::env::current_exe())
    else {
        return false;
    };
    let core_exe = sibling_core_exe(&current_exe);
    let ui_exe = sibling_ui_exe(&current_exe);
    [MockProfile::Conformance, MockProfile::Exploratory]
        .into_iter()
        .any(|profile| {
            let target = PipeTarget::Mock(canonical_tag(profile), profile);
            window_is_open(&target, &ui_exe)
                || windows_pipe::resolve_pipe_name(&target, Some(session))
                    .is_ok_and(|pipe_name| serves_pipe(&core_exe, &pipe_name))
        })
}

/// Whether `core_exe` serves `pipe_name`. A pipe that stays busy counts, since its owner cannot
/// be read; any other failure leaves the decision to `update.lock`, which an installed mock holds.
fn serves_pipe(core_exe: &Path, pipe_name: &str) -> bool {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    let _context = runtime.enter();
    let busy_deadline = Instant::now() + BUSY_RETRY_TIMEOUT;
    loop {
        match windows_pipe::open(pipe_name) {
            Ok(pipe) => {
                let peer = Peer::Server {
                    expected_image: core_exe,
                };
                return windows_pipe::verify_peer(&pipe, peer).is_ok();
            }
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                if Instant::now() >= busy_deadline {
                    return true;
                }
                std::thread::sleep(PROBE_POLL_INTERVAL);
            }
            Err(_) => return false,
        }
    }
}

fn launch_mock_sync(profile: MockProfile, logger: &Logger) -> Option<Option<&'static str>> {
    let Some(session) = windows_pipe::session_id() else {
        logger.warn(
            "mock_launch_failed",
            &[
                ("profile", FieldValue::Str(profile.as_str())),
                ("reason", FieldValue::Str("missing_session")),
            ],
        );
        return Some(Some(LaunchFailure::Failed("missing_session").notice_key()));
    };
    let tag_key = canonical_tag_str(profile);
    let Some(_claim) = LAUNCH_CLAIMS
        .get_or_init(LaunchClaims::new)
        .try_acquire(session, tag_key)
    else {
        logger.info(
            "mock_launch_busy",
            &[
                ("profile", FieldValue::Str(profile.as_str())),
                ("tag", FieldValue::Str(tag_key)),
            ],
        );
        return None;
    };

    let Ok(current_exe) = std::env::current_exe() else {
        logger.warn(
            "mock_launch_failed",
            &[
                ("profile", FieldValue::Str(profile.as_str())),
                ("reason", FieldValue::Str("current_exe")),
            ],
        );
        return Some(Some(LaunchFailure::Failed("current_exe").notice_key()));
    };
    let core_exe = sibling_core_exe(&current_exe);
    let ui_exe = sibling_ui_exe(&current_exe);
    if !core_exe.is_file() || !ui_exe.is_file() {
        logger.warn(
            "mock_launch_failed",
            &[
                ("profile", FieldValue::Str(profile.as_str())),
                ("reason", FieldValue::Str("missing_sibling_exe")),
            ],
        );
        return Some(Some(
            LaunchFailure::Failed("missing_sibling_exe").notice_key(),
        ));
    }

    // Before the lease: an install closes the gate, then drops the core's own lease.
    // A refused launch does not touch the lock, which that install then needs for itself.
    let permit = GATE.begin_launch();
    let acquired = if permit.is_some() {
        acquire_installed_shared()
    } else {
        Ok(None)
    };
    if let Err(LockError::Io { code }) = &acquired {
        logger.warn(
            "mock_update_lock_failed",
            &[
                ("profile", FieldValue::Str(profile.as_str())),
                ("os_code", FieldValue::I64(i64::from(*code))),
            ],
        );
    }
    let result = admitted(permit, acquired).and_then(|(permit, lease)| {
        let outcome = run_launch_protocol(session, profile, &core_exe, &ui_exe, &permit, logger);
        // Held until the mock core and its window hold their own (ADR 0028 §4). The core's lease
        // does not cover this: an install drops it, and this thread does not stop for one.
        drop(lease);
        outcome
    });
    Some(match result {
        Ok(outcome) => {
            logger.info(
                "mock_launch_ready",
                &[
                    ("profile", FieldValue::Str(profile.as_str())),
                    ("tag", FieldValue::Str(tag_key)),
                    (
                        "breakaway_limited",
                        FieldValue::Bool(outcome.breakaway_limited),
                    ),
                ],
            );
            outcome
                .breakaway_limited
                .then_some("tray-mock-status-breakaway-limited")
        }
        Err(failure) => {
            logger.warn(
                "mock_launch_failed",
                &[
                    ("profile", FieldValue::Str(profile.as_str())),
                    ("tag", FieldValue::Str(tag_key)),
                    ("reason", FieldValue::Str(failure.reason())),
                ],
            );
            Some(failure.notice_key())
        }
    })
}

/// Refuses the launch while this core installs an update, or when the install lock cannot be
/// shared (ADR 0028 §4).
fn admitted(
    permit: Option<LaunchPermit>,
    acquired: Result<Option<UpdateLease>, LockError>,
) -> Result<(LaunchPermit, Option<UpdateLease>), LaunchFailure> {
    let permit = permit.ok_or(LaunchFailure::Updating)?;
    match acquired {
        Ok(lease) => Ok((permit, lease)),
        Err(LockError::Held) => Err(LaunchFailure::Updating),
        Err(LockError::Io { .. }) => Err(LaunchFailure::Failed("update_lock")),
    }
}

fn run_launch_protocol(
    session: u32,
    profile: MockProfile,
    core_exe: &Path,
    ui_exe: &Path,
    permit: &LaunchPermit,
    logger: &Logger,
) -> Result<LaunchOutcome, LaunchFailure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| LaunchFailure::Failed("runtime_init"))?;
    runtime.block_on(async move {
        let tag = canonical_tag(profile);
        let target = PipeTarget::Mock(tag.clone(), profile);
        let pipe_name = windows_pipe::resolve_pipe_name(&target, Some(session))
            .map_err(|_| LaunchFailure::Failed("missing_session"))?;

        let mut breakaway_limited = false;
        let existing_verified =
            match probe_and_verify_existing(&pipe_name, core_exe, session, profile).await? {
                ProbeResult::Verified => true,
                ProbeResult::Absent => {
                    let core_args = sibling_core_args(&tag, profile);
                    let (mut child, core_limited) =
                        spawn_detached_with_breakaway(core_exe, &core_args, logger, "mock_core")
                            .map_err(|_| LaunchFailure::Failed("core_spawn"))?;
                    breakaway_limited |= core_limited;
                    let ready =
                        wait_for_verified_mock(&mut child, &pipe_name, core_exe, session, profile)
                            .await;
                    // A core that failed to answer in time still runs from this folder.
                    permit.track(child);
                    ready?;
                    false
                }
            };

        if existing_verified && try_focus_existing_window(&target, ui_exe) {
            return Ok(LaunchOutcome { breakaway_limited });
        }

        let ui_args = sibling_ui_args(&tag, profile);
        let (mut ui_child, ui_limited) =
            spawn_detached_with_breakaway(ui_exe, &ui_args, logger, "mock_ui")
                .map_err(|_| LaunchFailure::Failed("ui_spawn"))?;
        allow_foreground_for_child(&ui_child);
        breakaway_limited |= ui_limited;
        wait_for_started_ui(&mut ui_child, || ui_instance_exists(&target)).await;
        // A window that finds another one open, or an install under way, ends with success.
        let exited_early = matches!(ui_child.try_wait(), Ok(Some(status)) if !status.success());
        permit.track(ui_child);
        if exited_early {
            return Err(LaunchFailure::Failed("ui_exited_early"));
        }
        Ok(LaunchOutcome { breakaway_limited })
    })
}

/// Waits until the new window has taken its own `update.lock` lease, which it does before it
/// creates its instance mutex, or until it ends. A slow start is not a failure: the window still
/// refuses to open if an install has begun by then (ADR 0038 §2).
async fn wait_for_started_ui(child: &mut Child, started: impl Fn() -> bool) {
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    while !started() && matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        sleep(PROBE_POLL_INTERVAL).await;
    }
}

enum ProbeResult {
    Verified,
    Absent,
}

async fn probe_and_verify_existing(
    pipe_name: &str,
    core_exe: &Path,
    session: u32,
    profile: MockProfile,
) -> Result<ProbeResult, LaunchFailure> {
    let busy_deadline = Instant::now() + BUSY_RETRY_TIMEOUT;
    loop {
        match windows_pipe::open(pipe_name) {
            Ok(mut pipe) => {
                verify_mock_peer_and_handshake(&mut pipe, core_exe, session, profile).await?;
                return Ok(ProbeResult::Verified);
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(ProbeResult::Absent);
            }
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                if Instant::now() >= busy_deadline {
                    return Err(LaunchFailure::Timeout("pipe_busy"));
                }
                sleep(PROBE_POLL_INTERVAL).await;
            }
            Err(_) => return Err(LaunchFailure::Unverified("pipe_probe_failed")),
        }
    }
}

async fn wait_for_verified_mock(
    child: &mut Child,
    pipe_name: &str,
    core_exe: &Path,
    session: u32,
    profile: MockProfile,
) -> Result<(), LaunchFailure> {
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    loop {
        if let Ok(Some(_status)) = child.try_wait() {
            return Err(LaunchFailure::Failed("core_exited_early"));
        }
        match windows_pipe::open(pipe_name) {
            Ok(mut pipe) => {
                return verify_mock_peer_and_handshake(&mut pipe, core_exe, session, profile).await;
            }
            Err(err)
                if err.kind() == io::ErrorKind::NotFound
                    || err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) =>
            {
                if Instant::now() >= deadline {
                    return Err(LaunchFailure::Timeout("startup_timeout"));
                }
                sleep(PROBE_POLL_INTERVAL).await;
            }
            Err(_) => return Err(LaunchFailure::Unverified("pipe_open_failed")),
        }
    }
}

async fn verify_mock_peer_and_handshake(
    pipe: &mut tokio::net::windows::named_pipe::NamedPipeClient,
    core_exe: &Path,
    session: u32,
    profile: MockProfile,
) -> Result<(), LaunchFailure> {
    windows_pipe::verify_peer(
        pipe,
        Peer::Server {
            expected_image: core_exe,
        },
    )
    .map_err(|_| LaunchFailure::Unverified("peer_verification"))?;
    let client_instance_id =
        windows_pipe::new_instance_id().map_err(|_| LaunchFailure::Failed("instance_id"))?;
    let hello = Hello {
        kind: HelloType::Hello,
        protocol_version: VERSION,
        supported_versions: vec![VERSION],
        client_name: "powertamer-core-launcher".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
        client_instance_id,
        mock_profile: Some(profile),
    };
    let frame = timeout(CONTROL_TIMEOUT, async {
        windows_pipe::send(pipe, &hello)
            .await
            .map_err(|_| LaunchFailure::Unverified("handshake_send"))?;
        windows_pipe::receive(pipe)
            .await
            .map_err(|_| LaunchFailure::Unverified("handshake_receive"))
    })
    .await
    .map_err(|_| LaunchFailure::Timeout("handshake_timeout"))??;
    if frame.get("envelope").and_then(Value::as_str) == Some("response") {
        let _ = serde_json::from_value::<Response>(frame);
        return Err(LaunchFailure::Unverified("hello_rejected"));
    }
    let welcome: Welcome =
        serde_json::from_value(frame).map_err(|_| LaunchFailure::Unverified("invalid_welcome"))?;
    if !validate_welcome(&welcome, session, profile) {
        return Err(LaunchFailure::Unverified("welcome_mismatch"));
    }
    Ok(())
}

fn validate_welcome(welcome: &Welcome, session: u32, expected_profile: MockProfile) -> bool {
    matches!(welcome.kind, WelcomeType::Welcome)
        && welcome.protocol_version == VERSION
        && welcome.supported_versions.contains(&VERSION)
        && welcome.capabilities.max_frame_bytes == MAX_FRAME_BYTES
        && welcome.session_id == Some(session)
        && welcome.mode == Mode::Mock
        && welcome.capabilities.simulated
        && welcome_profile_matches(welcome, Some(expected_profile))
}

fn spawn_detached_with_breakaway(
    exe: &Path,
    args: &[String],
    logger: &Logger,
    role: &'static str,
) -> io::Result<(Child, bool)> {
    let result =
        spawn_with_fallback(|flags| Command::new(exe).args(args).creation_flags(flags).spawn())?;
    if result.1 {
        logger.warn(
            "mock_breakaway_unavailable",
            &[("role", FieldValue::Str(role))],
        );
    }
    Ok(result)
}

fn spawn_with_fallback<T>(mut attempt: impl FnMut(u32) -> io::Result<T>) -> io::Result<(T, bool)> {
    let base_flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    match attempt(base_flags | CREATE_BREAKAWAY_FROM_JOB) {
        Ok(child) => Ok((child, false)),
        Err(err) if err.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {
            attempt(base_flags).map(|child| (child, true))
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use powertamer_contracts::{Section, WelcomeCapabilities};

    #[test]
    fn canonical_tags_and_sibling_args_match_adr_0028() {
        let conf = canonical_tag(MockProfile::Conformance);
        let expl = canonical_tag(MockProfile::Exploratory);
        assert_eq!(conf.as_str(), "dev-conformance");
        assert_eq!(expl.as_str(), "dev-exploratory");
        assert_eq!(
            sibling_core_args(&conf, MockProfile::Conformance),
            [
                "--mock",
                "--mock-pipe=dev-conformance",
                "--mock-profile=conformance",
                "--tray",
            ]
        );
        assert_eq!(
            sibling_ui_args(&expl, MockProfile::Exploratory),
            ["--mock-pipe=dev-exploratory", "--mock-profile=exploratory"]
        );
    }

    #[test]
    fn developer_mode_defaults_on_for_dev_and_stays_off_on_stable() {
        assert!(effective_developer_mode("dev", None));
        assert!(effective_developer_mode("dev", Some(false)));
        assert!(effective_developer_mode("local", None));
        assert!(!effective_developer_mode("local", Some(false)));
        assert!(effective_developer_mode("pr", Some(true)));
        assert!(!effective_developer_mode("stable", Some(true)));
        assert!(!effective_developer_mode("stable", None));
    }

    #[test]
    fn launch_claims_serialize_by_session_and_tag_and_release_on_drop() {
        let claims = LaunchClaims::new();
        let first = claims.try_acquire(7, "dev-conformance");
        assert!(first.is_some());
        assert!(claims.try_acquire(7, "dev-conformance").is_none());
        let second_profile = claims.try_acquire(7, "dev-exploratory");
        assert!(second_profile.is_some());
        let other_session = claims.try_acquire(8, "dev-conformance");
        assert!(other_session.is_some());

        drop(first);
        assert!(claims.try_acquire(7, "dev-conformance").is_some());
    }

    #[test]
    fn welcome_validation_enforces_mode_session_and_profile() {
        let valid = Welcome {
            kind: WelcomeType::Welcome,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            core_version: "0.1.0-dev".into(),
            mode: Mode::Mock,
            session_id: Some(42),
            capabilities: WelcomeCapabilities {
                max_frame_bytes: MAX_FRAME_BYTES,
                sections: vec![Section::General],
                supports_leases: false,
                supports_telemetry: false,
                telemetry_signals: Vec::new(),
                simulated: true,
            },
            mock_profile: Some(MockProfile::Exploratory),
        };
        assert!(validate_welcome(&valid, 42, MockProfile::Exploratory));
        assert!(!validate_welcome(&valid, 43, MockProfile::Exploratory));
        assert!(!validate_welcome(&valid, 42, MockProfile::Conformance));

        let mut real_mode = valid.clone();
        real_mode.mode = Mode::Real;
        assert!(!validate_welcome(&real_mode, 42, MockProfile::Exploratory));

        let mut not_simulated = valid.clone();
        not_simulated.capabilities.simulated = false;
        assert!(!validate_welcome(
            &not_simulated,
            42,
            MockProfile::Exploratory
        ));

        let mut wrong_version = valid;
        wrong_version.protocol_version = VERSION + 1;
        assert!(!validate_welcome(
            &wrong_version,
            42,
            MockProfile::Exploratory
        ));
    }

    #[test]
    fn an_install_in_progress_refuses_the_launch_with_its_own_message() {
        let gate: &'static MockGate = Box::leak(Box::default());
        assert!(admitted(gate.begin_launch(), Ok(None)).is_ok());
        let closed = gate.close(|| false).unwrap();
        assert_eq!(
            admitted(gate.begin_launch(), Ok(None)).err(),
            Some(LaunchFailure::Updating)
        );
        drop(closed);
        let updating = admitted(gate.begin_launch(), Err(LockError::Held))
            .err()
            .unwrap();
        assert_eq!(updating, LaunchFailure::Updating);
        assert_eq!(updating.reason(), "update_in_progress");
        assert_eq!(updating.notice_key(), "tray-mock-status-launch-updating");
        let broken = admitted(gate.begin_launch(), Err(LockError::Io { code: 5 }))
            .err()
            .unwrap();
        assert_eq!(broken, LaunchFailure::Failed("update_lock"));
    }

    /// Serves a pipe from a copy of this test program named `powertamer.exe`, as an installed
    /// mock core does.
    #[test]
    fn only_a_mock_core_from_this_folder_counts_as_installed() {
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;

        const PIPE: &str = "POWERTAMER_TEST_MOCK_GATE_PIPE";
        let image = std::env::current_exe().unwrap();
        if image.file_name().unwrap() == "powertamer.exe" {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _context = runtime.enter();
            let _server = windows_pipe::listen(&std::env::var(PIPE).unwrap(), true).unwrap();
            println!("fixture-ready");
            std::thread::sleep(Duration::from_secs(30));
            return;
        }

        let id = windows_pipe::new_instance_id().unwrap();
        let folder = std::env::temp_dir().join(&id);
        let elsewhere = folder.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let installed = folder.join("powertamer.exe");
        let other = elsewhere.join("powertamer.exe");
        std::fs::copy(&image, &installed).unwrap();
        std::fs::copy(&image, &other).unwrap();
        for (serving, expected) in [(&installed, true), (&other, false)] {
            let name = format!(r"\\.\pipe\PowerTamer.Test.mock-gate.{id}.{expected}");
            assert!(!serves_pipe(&installed, &name));
            let mut child = Command::new(serving)
                .args([
                    "--exact",
                    "mock_launcher::tests::only_a_mock_core_from_this_folder_counts_as_installed",
                    "--nocapture",
                ])
                .env(PIPE, &name)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let ready = BufReader::new(child.stdout.take().unwrap())
                .lines()
                .any(|line| line.unwrap().contains("fixture-ready"));
            let served = serves_pipe(&installed, &name);
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(ready);
            assert_eq!(served, expected);
        }
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_launcher_waits_for_the_window_to_start_or_end() {
        use std::cell::Cell;
        use std::process::Stdio;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let spawn = |program: &str, args: &[&str]| {
            Command::new(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        };

        let polls = Cell::new(0);
        let mut running = spawn("ping", &["-n", "30", "127.0.0.1"]);
        runtime.block_on(wait_for_started_ui(&mut running, || {
            polls.set(polls.get() + 1);
            polls.get() == 3
        }));
        assert_eq!(polls.get(), 3);
        assert!(matches!(running.try_wait(), Ok(None)));
        running.kill().unwrap();
        running.wait().unwrap();

        let mut ended = spawn("cmd", &["/C", "exit 0"]);
        runtime.block_on(wait_for_started_ui(&mut ended, || false));
        assert!(matches!(ended.try_wait(), Ok(Some(_))));
    }

    #[test]
    fn breakaway_fallback_only_triggers_on_access_denied() {
        let mut seen_flags = Vec::new();
        let (value, limited) = spawn_with_fallback(|flags| {
            seen_flags.push(flags);
            if flags & CREATE_BREAKAWAY_FROM_JOB != 0 {
                Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED as i32))
            } else {
                Ok("spawned")
            }
        })
        .unwrap();
        assert_eq!(value, "spawned");
        assert!(limited);
        assert_eq!(
            seen_flags,
            [
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB,
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
            ]
        );

        let err = spawn_with_fallback::<()>(|_flags| {
            Err(io::Error::new(io::ErrorKind::NotFound, "missing"))
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}
