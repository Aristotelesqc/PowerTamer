//! A single online command. Only the caller may decide whether to use the offline channel.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::time::Duration;

use powertamer_contracts::windows_pipe::{self as pipe, Peer, PipeTarget, receive, send};
use powertamer_contracts::{
    FrameError, Hello, HelloType, MAX_FRAME_BYTES, Request, RequestType, VERSION, Welcome,
    welcome_profile_matches,
};
use serde_json::{Value, json};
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
    Version,
    Timeout(&'static str),
    LostAfterExit,
    Failed,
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

fn request(id: String, quit: Option<Value>) -> Request {
    let (method, params) = match quit {
        Some(params) => (
            "section.action",
            json!({"section":"status","action_id":"core.quit","params":params}),
        ),
        None => ("section.get", json!({"section":"status"})),
    };
    Request {
        envelope: RequestType::Request,
        correlation_id: id.clone(),
        id,
        method: method.into(),
        params,
    }
}

fn identity(name: &str) -> String {
    format!(
        "{}@{}",
        super::version(name),
        option_env!("POWERTAMER_COMMIT_SHA").unwrap_or("")
    )
}

pub fn run(
    core: &Path,
    target: &PipeTarget,
    quit: Option<Value>,
    no_wait: bool,
    version_only: bool,
    timeout: Duration,
) -> Result<(Value, Value), Error> {
    let until = Instant::now() + timeout;
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::Failed)?;
    runtime.block_on(async {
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
        let process = quit
            .as_ref()
            .map(|_| pin_server(&client, peer))
            .transpose()?;
        pipe::verify_peer(&client, peer).map_err(|_| Error::Peer)?;

        let hello = Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "pwrtmr".into(),
            client_version: identity("pwrtmr"),
            client_instance_id: pipe::new_instance_id().map_err(|_| Error::Failed)?,
            mock_profile: target.expected_profile(),
        };
        // Each status phase has its own two-second bound inside the overall command budget.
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

        if version_only {
            return Ok((raw, Value::Null));
        }
        let command = request(hello.client_instance_id, quit);
        let answer = timeout_at(deadline(), async {
            send(&mut client, &command).await?;
            receive(&mut client).await
        })
        .await
        .map_err(|_| elapsed("restoring"))?;
        // Never retry a mutation once sent. Drop the pipe before waiting for server shutdown.
        drop(client);
        let frame = match answer {
            Ok(frame) => frame,
            Err(FrameError::Io(_)) => {
                let server = process.as_ref().ok_or(Error::Offline)?;
                wait(server, until, "restoring")?;
                return Err(Error::LostAfterExit);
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
        if ok
            && !no_wait
            && let Some(server) = process
        {
            wait(&server, until, "exiting")?;
        }
        Ok((raw, frame))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use powertamer_contracts::{MockPipeTag, MockProfile, WelcomeCapabilities, WelcomeType};

    #[test]
    fn isolated_status_and_quit_check_the_build_before_sending() {
        // Exercise the real basename and canonical image checks, without relaxing either
        // for tests or launching the installed core. Only the renamed test process listens.
        let image = std::env::current_exe().unwrap();
        if image.file_name().unwrap() != "powertamer.exe" {
            let folder = std::env::temp_dir().join(pipe::new_instance_id().unwrap());
            std::fs::create_dir(&folder).unwrap();
            let renamed = folder.join("powertamer.exe");
            std::fs::copy(image, &renamed).unwrap();
            let status = std::process::Command::new(&renamed)
                .args([
                    "--exact",
                    "transport::tests::isolated_status_and_quit_check_the_build_before_sending",
                ])
                .status();
            std::fs::remove_file(renamed).unwrap();
            std::fs::remove_dir(folder).unwrap();
            assert!(status.unwrap().success());
            return;
        }
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        for (quit, mismatch, version_only) in [
            (false, false, true),
            (false, false, false),
            (true, false, false),
            (true, true, false),
        ] {
            let tag = pipe::new_instance_id().unwrap().replace('-', "");
            let target =
                PipeTarget::Mock(MockPipeTag::parse(&tag).unwrap(), MockProfile::Exploratory);
            let session = pipe::session_id();
            let name = pipe::resolve_pipe_name(&target, session).unwrap();
            let (mut server, client) = runtime.block_on(async {
                let server = pipe::listen(&name, true).unwrap();
                let client = std::thread::spawn({
                    let target = target.clone();
                    move || {
                        run(
                            &std::env::current_exe().unwrap(),
                            &target,
                            quit.then(|| json!({"require_clean":true,"installer_stop":true})),
                            true,
                            version_only,
                            Duration::from_secs(5),
                        )
                    }
                });
                (server, client)
            });
            runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(6), async {
                    server.connect().await.unwrap();
                    let hello = receive(&mut server).await.unwrap();
                    assert_eq!(hello["client_name"], "pwrtmr");
                    assert_eq!(hello["client_version"], identity("pwrtmr"));
                    let welcome = Welcome {
                        kind: WelcomeType::Welcome,
                        protocol_version: VERSION,
                        supported_versions: vec![VERSION],
                        core_version: if mismatch {
                            identity("powertamer").replace(
                                &format!(", {})", env!("POWERTAMER_BUILD_CHANNEL")),
                                ", other)",
                            )
                        } else {
                            identity("powertamer")
                        },
                        mode: target.expected_mode(),
                        session_id: session,
                        capabilities: WelcomeCapabilities {
                            max_frame_bytes: MAX_FRAME_BYTES,
                            sections: vec![],
                            supports_leases: false,
                            supports_telemetry: false,
                            simulated: true,
                        },
                        mock_profile: target.expected_profile(),
                    };
                    send(&mut server, &welcome).await.unwrap();
                    let incoming = receive(&mut server).await;
                    if mismatch || version_only {
                        assert!(matches!(incoming, Err(FrameError::Io(_))));
                        return;
                    }
                    let command: Request = serde_json::from_value(incoming.unwrap()).unwrap();
                    if quit {
                        assert_eq!(command.method, "section.action");
                        assert_eq!(
                            command.params,
                            json!({"section":"status","action_id":"core.quit",
                            "params":{"require_clean":true,"installer_stop":true}})
                        );
                    } else {
                        assert_eq!(command.method, "section.get");
                        assert_eq!(command.params, json!({"section":"status"}));
                    }
                    send(&mut server, &command.response(Ok(json!({"received":true}))))
                        .await
                        .unwrap();
                })
                .await
                .unwrap();
            });
            let result = client.join().unwrap();
            if mismatch {
                assert_eq!(result, Err(Error::Version));
            } else if version_only {
                assert!(result.unwrap().1.is_null())
            } else {
                assert_eq!(result.unwrap().1["result"]["received"], true);
            }
        }
    }
}
