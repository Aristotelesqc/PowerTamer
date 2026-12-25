//! Single bounded query over redirected standard handles (ADR 0035 §3).
use crate::section_settings::{actions, section_from_name, unavailable};
use crate::updater::lock::{LockError, UpdateLease, UpdateLock};
use powertamer_contracts::{ActionParams, ErrorCode, MAX_FRAME_BYTES, Request, Response, RpcError};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    process::ExitCode,
};

pub(crate) fn identity() -> String {
    format!(
        "{}@{}",
        crate::build_info::version_line(),
        option_env!("POWERTAMER_COMMIT_SHA").unwrap_or("")
    )
}

fn read_input(input: impl Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input
        .take(MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `section.get` from the files. Asks no core, so a stuck one does not hide its settings.
fn saved(params: &Value) -> Result<Value, RpcError> {
    let dir = crate::paths::resolve_config_dir(None)
        .map_err(|_| RpcError::new(ErrorCode::InternalError))?;
    crate::pipe::real::saved_section(dir, params)
}

/// Why an action cannot run here. The ones that only write saved settings will not need a core
/// (ADR 0035 §3, #343).
fn refuse_action(
    params: &Value,
    running: impl FnOnce() -> Result<bool, u32>,
) -> Result<Value, RpcError> {
    let params: ActionParams = serde_json::from_value(params.clone())
        .map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
    let known = actions(section_from_name(&params.section)?, None);
    if !known
        .iter()
        .any(|action| action.action_id == params.action_id)
    {
        return Err(unavailable("unknown_action"));
    }
    Err(match running() {
        Ok(true) => unavailable("core_not_answering"),
        Ok(false) => unavailable("requires_core"),
        Err(_) => RpcError::new(ErrorCode::InternalError),
    })
}

/// The exit code of an error, the same as `pwrtmr` gives it (ADR 0035 §8).
fn exit_code(error: &RpcError) -> u8 {
    let reason = error
        .details
        .as_ref()
        .and_then(|details| details["unavailable_reason"].as_str());
    match (error.error_code, reason) {
        (ErrorCode::UnknownSection | ErrorCode::InvalidParams, _)
        | (ErrorCode::ActionUnavailable, Some("unknown_action")) => 11,
        (ErrorCode::ActionUnavailable, Some("requires_core" | "core_not_answering")) => 10,
        (ErrorCode::ActionUnavailable, _) => 5,
        _ => 1,
    }
}

fn answer(
    bytes: &[u8],
    build: Option<&str>,
    lease: Result<&UpdateLease, LockError>,
    saved: impl FnOnce(&Value) -> Result<Value, RpcError>,
    running: impl FnOnce() -> Result<bool, u32>,
) -> (u8, Response) {
    let reject = |error| (1, Response::new(None, None, Err(RpcError::new(error))));
    if bytes.len() > MAX_FRAME_BYTES {
        return reject(ErrorCode::InvalidFrame);
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return reject(ErrorCode::InvalidUtf8);
    };
    let request: Request = match serde_json::from_str(text) {
        Ok(r) => r,
        Err(e) if e.is_data() => {
            return (
                11,
                Response::new(None, None, Err(RpcError::new(ErrorCode::InvalidParams))),
            );
        }
        Err(_) => return reject(ErrorCode::InvalidJson),
    };
    if [&request.id, &request.correlation_id]
        .iter()
        .any(|id| id.is_empty() || id.len() > 128 || id.chars().any(char::is_control))
    {
        return (
            11,
            Response::new(None, None, Err(RpcError::new(ErrorCode::InvalidParams))),
        );
    }
    let error = |code, reason| (code, request.response(Err(RpcError::new(reason))));
    match lease {
        Err(LockError::Held) => {
            return (
                5,
                request.response(Err(RpcError::with_details(
                    ErrorCode::ActionUnavailable,
                    json!({"unavailable_reason":"update_in_progress"}),
                ))),
            );
        }
        Err(LockError::Io { .. }) => return error(1, ErrorCode::InternalError),
        Ok(_) => {}
    }
    if build != Some(identity().as_str()) {
        return error(13, ErrorCode::VersionMismatch);
    }
    let result = match request.method.as_str() {
        "core.status" if request.params != json!({}) => {
            Err(RpcError::new(ErrorCode::InvalidParams))
        }
        "core.status" => running()
            .map(|running| json!({"running":running,"source":"saved"}))
            .map_err(|_| RpcError::new(ErrorCode::InternalError)),
        "section.get" => saved(&request.params),
        "section.action" => refuse_action(&request.params, running),
        _ => return error(13, ErrorCode::UnknownMethod),
    };
    (
        result.as_ref().err().map_or(0, exit_code),
        request.response(result),
    )
}

// A manually invoked --request can inherit a pipe that never reaches EOF or
// never accepts output. Keep the lock on the main thread. A blocked worker owns
// only its private standard handle and cannot perform any operation after timeout.
fn bounded_io<T: Send + 'static>(
    timeout: std::time::Duration,
    job: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, u8> {
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(job());
        })
        .map_err(|_| 1u8)?;
    match rx.recv_timeout(timeout) {
        Ok(Ok(value)) => Ok(value),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(12),
        _ => Err(1),
    }
}

fn serve() -> Result<u8, u8> {
    use powertamer_contracts::CONTROL_TIMEOUT;
    use std::fs::File;
    use std::os::windows::io::AsHandle;
    let lease = crate::paths::default_data_dir()
        .map_err(|_| LockError::Io { code: 0 })
        .and_then(|dir| UpdateLock::open(&dir).acquire_shared());
    let mut args = std::env::args_os().skip(2);
    let flag = args.next();
    let build = args.next();
    let build = if flag.as_deref() == Some(std::ffi::OsStr::new("--client-build"))
        && args.next().is_none()
    {
        build.as_deref().and_then(|s| s.to_str())
    } else {
        None
    };
    let input = std::io::stdin()
        .as_handle()
        .try_clone_to_owned()
        .map_err(|_| 1u8)?;
    let mut out = File::from(
        std::io::stdout()
            .as_handle()
            .try_clone_to_owned()
            .map_err(|_| 1u8)?,
    );
    let bytes = bounded_io(CONTROL_TIMEOUT, move || read_input(File::from(input)));
    let (code, response) = match bytes {
        Ok(bytes) => answer(
            &bytes,
            build,
            lease.as_ref().map_err(|err| *err),
            saved,
            crate::singleton::is_running,
        ),
        Err(12) => (
            12,
            Response::new(None, None, Err(RpcError::new(ErrorCode::Timeout))),
        ),
        Err(_) => (
            1,
            Response::new(None, None, Err(RpcError::new(ErrorCode::InvalidFrame))),
        ),
    };
    bounded_io(CONTROL_TIMEOUT, move || {
        serde_json::to_writer(&mut out, &response)?;
        out.flush()
    })?;
    Ok(code)
}

pub(crate) fn run() -> ExitCode {
    ExitCode::from(serve().unwrap_or_else(|code| code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::test_support::FakeConfigLock;
    #[test]
    fn a_writer_holding_stdin_open_cannot_block_the_update_lease() {
        let (reader, writer) = std::io::pipe().unwrap();
        let result = bounded_io(std::time::Duration::from_millis(50), move || {
            read_input(reader)
        });
        assert_eq!(result, Err(12));
        drop(writer);
    }
    fn query() -> String {
        json!({"envelope":"request","id":"1","correlation_id":"2","method":"core.status","params":{}}).to_string()
    }

    #[test]
    fn observes_only_this_session_and_propagates_ambiguity() {
        let lease = UpdateLock::new(Box::new(FakeConfigLock::new()))
            .acquire_shared()
            .unwrap();
        for state in [Ok(true), Ok(false), Err(5)] {
            let (code, reply) = answer(
                query().as_bytes(),
                Some(&identity()),
                Ok(&lease),
                |_| panic!("unexpected read"),
                || state,
            );
            assert_eq!(reply.id.as_deref(), Some("1"));
            assert_eq!(reply.correlation_id.as_deref(), Some("2"));
            match state {
                Ok(value) => {
                    assert_eq!(code, 0);
                    assert_eq!(reply.result.unwrap()["running"], value);
                }
                Err(_) => {
                    assert_eq!(code, 1);
                    assert!(!reply.ok);
                }
            }
        }
    }

    #[test]
    fn reads_saved_settings_without_asking_for_a_core() {
        let lease = UpdateLock::new(Box::new(FakeConfigLock::new()))
            .acquire_shared()
            .unwrap();
        let get = |params: Value| {
            let query = json!({"envelope":"request","id":"1","correlation_id":"2","method":"section.get","params":params});
            let dir = std::env::temp_dir().join("powertamer-no-such-folder");
            answer(
                query.to_string().as_bytes(),
                Some(&identity()),
                Ok(&lease),
                |params| crate::pipe::real::saved_section(dir, params),
                || panic!("unexpected singleton probe"),
            )
        };
        let (code, reply) = get(json!({"section":"keepAwake"}));
        let result = reply.result.unwrap();
        assert_eq!(code, 0);
        assert_eq!(result["source"], "saved");
        assert_eq!(result["observed_context"], json!({}));
        assert_eq!(
            result["desired_settings"]["values"]["enabled"]["value"],
            false
        );
        assert_eq!(result["actions"][0]["unavailable_reason"], "requires_core");
        assert_eq!(get(json!({"section":"nothing"})).0, 11);
        assert_eq!(get(json!({})).0, 11);
    }

    #[test]
    fn an_action_says_whether_a_core_runs() {
        let lease = UpdateLock::new(Box::new(FakeConfigLock::new()))
            .acquire_shared()
            .unwrap();
        for (action, running, code, reason) in [
            ("updates.check_now", false, 10, "requires_core"),
            ("updates.check_now", true, 10, "core_not_answering"),
            ("updates.nothing", true, 11, "unknown_action"),
        ] {
            let query = json!({"envelope":"request","id":"1","correlation_id":"2","method":"section.action","params":{"section":"general","action_id":action,"params":{}}});
            let (exit, reply) = answer(
                query.to_string().as_bytes(),
                Some(&identity()),
                Ok(&lease),
                |_| panic!("unexpected read"),
                || Ok(running),
            );
            assert_eq!(exit, code, "{action}");
            assert_eq!(
                reply.error.unwrap().details.unwrap()["unavailable_reason"],
                reason
            );
        }
    }

    #[test]
    fn refuses_before_observing_on_bad_build_lock_or_request() {
        let lease = UpdateLock::new(Box::new(FakeConfigLock::new()))
            .acquire_shared()
            .unwrap();
        let check = |s: &str, build: &str, lock| {
            answer(
                s.as_bytes(),
                Some(build),
                lock,
                |_| panic!("unexpected read"),
                || panic!("unexpected singleton probe"),
            )
            .0
        };
        let id = identity();
        assert_eq!(check(&query(), &id, Err(LockError::Held)), 5);
        assert_eq!(check(&query(), "other", Ok(&lease)), 13);
        assert_eq!(
            check(
                &query().replace("core.status", "core.quit"),
                &id,
                Ok(&lease)
            ),
            13
        );
        assert_eq!(
            check(&query().replace("{}", r#"{"extra":true}"#), &id, Ok(&lease)),
            11
        );
        assert_eq!(check(&query().repeat(2), &id, Ok(&lease)), 1);
        assert_eq!(check(&" ".repeat(MAX_FRAME_BYTES + 1), &id, Ok(&lease)), 1);
    }
}
