//! A single online command. Only the caller may decide whether to use the offline channel.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::time::Duration;

use powertamer_contracts::windows_pipe::{self as pipe, Peer, PipeTarget, receive, send};
use powertamer_contracts::{
    FrameError, Hello, HelloType, MAX_FRAME_BYTES, Request, RequestType, VERSION, Welcome,
    welcome_profile_matches,
};
use serde_json::Value;
use tokio::runtime::Builder;
use tokio::time::{Instant, timeout_at};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Offline,
    Peer,
    /// Same session and user, `powertamer.exe`, in a different folder than expected.
    PeerOtherFolder,
    Version,
    Timeout(&'static str),
    LostAfterExit,
    /// The connection ended after an action was sent, so nobody knows whether it ran.
    Unanswered,
    /// The job of this program does not let a core outlive it.
    JobNoBreakaway,
    Failed,
}

/// What to ask of a core that answers.
pub struct Call {
    /// Without one, only the handshake.
    pub request: Option<(&'static str, Value)>,
    /// The request ends the core.
    pub quit: bool,
    pub no_wait: bool,
}

fn pin_server(client: &impl AsRawHandle, peer: Peer<'_>) -> Result<OwnedHandle, Error> {
    let pid = pipe::peer_process_id(client, peer).map_err(|_| Error::Failed)?;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    // SAFETY: pid came from the connected pipe. Request wait access only, never termination.
    let raw = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return Err(Error::Failed);
    }
    // SAFETY: OpenProcess returned a new, owned process handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn wait(process: &OwnedHandle, until: Instant, stage: &'static str) -> Result<(), Error> {
    let left = until.saturating_duration_since(Instant::now());
    let milliseconds = left.as_millis().min(u128::from(u32::MAX - 1)) as u32;
    // SAFETY: This process handle has SYNCHRONIZE access and remains live throughout the wait.
    match unsafe { WaitForSingleObject(process.as_raw_handle(), milliseconds) } {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => Err(Error::Timeout(stage)),
        _ => Err(Error::Failed),
    }
}

pub(crate) fn request(id: String, method: &str, params: &Value) -> Request {
    Request {
        envelope: RequestType::Request,
        correlation_id: id.clone(),
        id,
        method: method.into(),
        params: params.clone(),
    }
}

pub(crate) fn identity(name: &str) -> String {
    format!(
        "{}@{}",
        super::version(name),
        option_env!("POWERTAMER_COMMIT_SHA").unwrap_or("")
    )
}

pub fn run(
    core: &Path,
    target: &PipeTarget,
    call: &Call,
    timeout: Duration,
) -> Result<(Value, Value), Error> {
    let until = Instant::now() + timeout;
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::Failed)?;
    let (raw, process, answer) = runtime.block_on(async {
        let session = pipe::session_id().ok_or(Error::Failed)?;
        let name = pipe::resolve_pipe_name(target, Some(session)).map_err(|_| Error::Failed)?;
        let mut client =
            pipe::open(&name).map_err(|e| match e.raw_os_error().map(|n| n as u32) {
                Some(ERROR_FILE_NOT_FOUND | ERROR_PIPE_BUSY) => Error::Offline,
                Some(ERROR_ACCESS_DENIED) => Error::Peer,
                _ => Error::Failed,
            })?;
        let peer = Peer::Server {
            expected_image: core,
        };
        // Pin before verifying the image and before any command can cause the server to exit.
        let process = call.quit.then(|| pin_server(&client, peer)).transpose()?;
        pipe::verify_peer_detailed(&client, peer).map_err(|err| match err {
            pipe::PeerError::OtherFolder(_) => Error::PeerOtherFolder,
            pipe::PeerError::Other(_) => Error::Peer,
        })?;

        let hello = Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "pwrtmr".into(),
            client_version: identity("pwrtmr"),
            client_instance_id: pipe::new_instance_id().map_err(|_| Error::Failed)?,
            mock_profile: target.expected_profile(),
        };
        // Each phase of the other commands has its own two-second bound inside the overall command budget.
        let deadline = || {
            if process.is_some() {
                until
            } else {
                until.min(Instant::now() + Duration::from_secs(2))
            }
        };
        let elapsed = |stage| {
            if process.is_some() {
                Error::Timeout(stage)
            } else {
                Error::Offline
            }
        };
        let raw = timeout_at(deadline(), async {
            send(&mut client, &hello).await?;
            receive(&mut client).await
        })
        .await
        .map_err(|_| elapsed("connecting"))?
        .map_err(|e| match e {
            FrameError::Io(_) => Error::Offline,
            _ => Error::Failed,
        })?;
        let welcome: Welcome = serde_json::from_value(raw.clone()).map_err(|_| Error::Version)?;
        if welcome.protocol_version != VERSION
            || !welcome.supported_versions.contains(&VERSION)
            || welcome.core_version != identity("powertamer")
            || welcome.capabilities.max_frame_bytes != MAX_FRAME_BYTES
            || welcome.session_id != Some(session)
            || welcome.mode != target.expected_mode()
            || !welcome_profile_matches(&welcome, target.expected_profile())
        {
            return Err(Error::Version);
        }

        let Some((method, params)) = &call.request else {
            return Ok((raw, None, Some(Value::Null)));
        };
        let command = request(hello.client_instance_id, method, params);
        // Only a read may be asked again elsewhere, so an action gets the whole budget.
        let acts = *method == "section.action" && !call.quit;
        let answer = timeout_at(if acts { until } else { deadline() }, async {
            send(&mut client, &command).await?;
            receive(&mut client).await
        })
        .await
        .map_err(|_| {
            if acts {
                Error::Timeout("answering")
            } else {
                elapsed("restoring")
            }
        })?;
        // Never retry a mutation once sent. Drop the pipe before waiting for server shutdown.
        drop(client);
        let frame = match answer {
            Ok(frame) => frame,
            Err(FrameError::Io(_)) if acts => return Err(Error::Unanswered),
            Err(FrameError::Io(_)) => {
                return Ok((raw, process, None));
            }
            Err(_) => return Err(Error::Failed),
        };
        // Keep unknown error codes intact so the CLI can map them conservatively (ADR 0035 §8).
        let ok = frame["ok"].as_bool().ok_or(Error::Failed)?;
        if frame["envelope"] != "response"
            || frame["id"] != command.id
            || frame["correlation_id"] != command.correlation_id
            || !frame[if ok { "result" } else { "error" }].is_object()
        {
            return Err(Error::Failed);
        }
        Ok((raw, process.filter(|_| ok && !call.no_wait), Some(frame)))
    })?;
    // Release the IOCP driver and any pending pipe reads before blocking on
    // process exit. A server can be waiting for its client to disconnect.
    drop(runtime);
    if let Some(server) = process {
        wait(
            &server,
            until,
            if answer.is_some() {
                "exiting"
            } else {
                "restoring"
            },
        )?;
    } else if answer.is_none() {
        return Err(Error::Offline);
    }
    answer.map(|frame| (raw, frame)).ok_or(Error::LostAfterExit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use powertamer_contracts::{MockPipeTag, MockProfile, WelcomeCapabilities, WelcomeType};
    use serde_json::json;

    fn target(tag: &str) -> PipeTarget {
        PipeTarget::Mock(MockPipeTag::parse(tag).unwrap(), MockProfile::Exploratory)
    }

    // The disposable child owns only a unique mock pipe. The client must still pass
    // the normal basename, canonical image, session, profile and build checks.
    async fn serve(case: &str, tag: &str) {
        let session = pipe::session_id();
        let target = target(tag);
        let name = pipe::resolve_pipe_name(&target, session).unwrap();
        let mut server = pipe::listen(&name, true).unwrap();
        println!("fixture-ready");
        server.connect().await.unwrap();
        if case == "other-folder" {
            // Foreign-folder core must never receive Hello from the client.
            assert!(matches!(receive(&mut server).await, Err(FrameError::Io(_))));
            return;
        }
        let hello = receive(&mut server).await.unwrap();
        assert_eq!(hello["client_name"], "pwrtmr");
        assert_eq!(hello["client_version"], identity("pwrtmr"));
        let mut core_version = identity("powertamer");
        if case == "mismatch" {
            core_version = core_version.replace(
                &format!(", {})", env!("POWERTAMER_BUILD_CHANNEL")),
                ", other)",
            );
        }
        let welcome = Welcome {
            kind: WelcomeType::Welcome,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            core_version,
            mode: target.expected_mode(),
            session_id: session,
            capabilities: WelcomeCapabilities {
                max_frame_bytes: MAX_FRAME_BYTES,
                sections: vec![],
                supports_leases: false,
                supports_telemetry: false,
                telemetry_signals: Vec::new(),
                simulated: true,
            },
            mock_profile: target.expected_profile(),
        };
        send(&mut server, &welcome).await.unwrap();
        let incoming = receive(&mut server).await;
        if matches!(case, "mismatch" | "version") {
            assert!(matches!(incoming, Err(FrameError::Io(_))));
            return;
        }
        let command: Request = serde_json::from_value(incoming.unwrap()).unwrap();
        let (method, params) = question(case).unwrap();
        assert_eq!(
            (command.method.as_str(), &command.params),
            (method, &params)
        );
        if matches!(case, "lost" | "action-lost") {
            return;
        }
        send(&mut server, &command.response(Ok(json!({"received":true}))))
            .await
            .unwrap();
        // Wait for the client to consume the reply before letting Windows close this pipe.
        assert!(matches!(receive(&mut server).await, Err(FrameError::Io(_))));
        if matches!(case, "timeout" | "no-wait") {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    fn question(case: &str) -> Option<(&'static str, Value)> {
        match case {
            "version" => None,
            "status" => Some(("section.get", json!({"section":"status"}))),
            "action" | "action-lost" => Some((
                "section.action",
                json!({"section":"general","action_id":"updates.check_now","params":{}}),
            )),
            _ => Some((
                "section.action",
                json!({"section":"status","action_id":"core.quit","params":{"require_clean":true,"installer_stop":true}}),
            )),
        }
    }

    #[test]
    fn isolated_session() {
        use std::io::{BufRead, BufReader, Read};
        use std::process::{Command, Stdio};
        let image = std::env::current_exe().unwrap();
        if image.file_name().unwrap() == "powertamer.exe" {
            let case = std::env::var("PWRTMR_TEST_CASE").unwrap();
            let tag = std::env::var("PWRTMR_TEST_TAG").unwrap();
            Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    tokio::time::timeout(Duration::from_secs(10), serve(&case, &tag))
                        .await
                        .unwrap();
                });
            return;
        }
        let folder = std::env::temp_dir().join(pipe::new_instance_id().unwrap());
        std::fs::create_dir(&folder).unwrap();
        let renamed = folder.join("powertamer.exe");
        std::fs::copy(image, &renamed).unwrap();
        for case in [
            "version",
            "status",
            "action",
            "action-lost",
            "mismatch",
            "quit",
            "lost",
            "timeout",
            "no-wait",
        ] {
            let tag = pipe::new_instance_id().unwrap().replace('-', "");
            let mut child = Command::new(&renamed)
                .args([
                    "--exact",
                    "transport::tests::isolated_session",
                    "--nocapture",
                ])
                .env("PWRTMR_TEST_CASE", case)
                .env("PWRTMR_TEST_TAG", &tag)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut output = BufReader::new(child.stdout.take().unwrap());
            assert!(
                output
                    .by_ref()
                    .lines()
                    .any(|line| line.unwrap().contains("fixture-ready"))
            );
            let reply = run(
                &renamed,
                &target(&tag),
                &Call {
                    request: question(case),
                    quit: !matches!(case, "version" | "status" | "action" | "action-lost"),
                    no_wait: case == "no-wait",
                },
                Duration::from_secs(if case == "timeout" { 1 } else { 5 }),
            );
            let exited = child.try_wait().unwrap().is_some();
            assert!(child.wait().unwrap().success(), "{case}");
            match case {
                "mismatch" => assert_eq!(reply, Err(Error::Version)),
                "version" => assert!(reply.unwrap().1.is_null()),
                "lost" => assert_eq!(reply, Err(Error::LostAfterExit)),
                "action-lost" => assert_eq!(reply, Err(Error::Unanswered)),
                "timeout" => assert_eq!(reply, Err(Error::Timeout("exiting"))),
                _ => assert_eq!(reply.unwrap().1["result"]["received"], true),
            }
            if matches!(case, "quit" | "lost" | "no-wait") {
                assert_eq!(exited, case != "no-wait", "{case}")
            }
        }
        std::fs::remove_file(renamed).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn distinguishes_other_folder_core_from_other_peer_failures() {
        use std::io::{BufRead, BufReader, Read};
        use std::process::{Command, Stdio};
        let image = std::env::current_exe().unwrap();
        let dir_a = std::env::temp_dir().join(pipe::new_instance_id().unwrap());
        let dir_b = std::env::temp_dir().join(pipe::new_instance_id().unwrap());
        std::fs::create_dir(&dir_a).unwrap();
        std::fs::create_dir(&dir_b).unwrap();
        let core_a = dir_a.join("powertamer.exe");
        let core_b = dir_b.join("powertamer.exe");
        std::fs::copy(&image, &core_a).unwrap();
        std::fs::copy(&image, &core_b).unwrap();

        let tag = pipe::new_instance_id().unwrap().replace('-', "");
        let mut child = Command::new(&core_a)
            .args([
                "--exact",
                "transport::tests::isolated_session",
                "--nocapture",
            ])
            .env("PWRTMR_TEST_CASE", "other-folder")
            .env("PWRTMR_TEST_TAG", &tag)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        assert!(
            output
                .by_ref()
                .lines()
                .any(|line| line.unwrap().contains("fixture-ready"))
        );
        // Connecting when expecting `core_b` sees same-user, same-session `powertamer.exe` in
        // another folder and returns `PeerOtherFolder` without sending Hello.
        let reply = run(
            &core_b,
            &target(&tag),
            &Call {
                request: None,
                quit: false,
                no_wait: false,
            },
            Duration::from_secs(5),
        );
        assert_eq!(reply, Err(Error::PeerOtherFolder));
        assert!(child.wait().unwrap().success());
        let _ = std::fs::remove_dir_all(dir_a);
        let _ = std::fs::remove_dir_all(dir_b);
    }
}
