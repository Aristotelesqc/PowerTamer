//! A missing session pipe is ambiguous. Only the matching `powertamer.exe` can tell an absent core
//! from one that is starting, and read the saved settings.
use crate::{
    launch,
    output::{self, Output},
    transport::{self, Error},
};
use powertamer_contracts::{ErrorCode, Response, windows_pipe};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn is_pre_parse_error(reply: &Response) -> bool {
    !reply.ok
        && reply.id.is_none()
        && reply.correlation_id.is_none()
        && reply.error.as_ref().is_some_and(|err| {
            matches!(
                err.error_code,
                ErrorCode::Timeout
                    | ErrorCode::InvalidFrame
                    | ErrorCode::InvalidUtf8
                    | ErrorCode::InvalidJson
                    | ErrorCode::InvalidParams
            )
        })
}

fn decode(id: &str, code: u32, bytes: &[u8]) -> Result<Value, Output> {
    let invalid = || output::failure("invalid_frame", &Value::Null);
    let reply: Response = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let matching_ids =
        reply.id.as_deref() == Some(id) && reply.correlation_id.as_deref() == Some(id);
    if !matching_ids && !is_pre_parse_error(&reply) {
        return Err(invalid());
    }
    match reply.into_result() {
        Ok(result) if code == 0 => Ok(result),
        Ok(_) => Err(invalid()),
        Err(error) => {
            let out = output::error(&json!(error));
            Err(if u32::from(out.0) == code {
                out
            } else {
                invalid()
            })
        }
    }
}

/// Whether a core runs in this session.
pub fn status(core: &Path, budget: Duration) -> Result<bool, Output> {
    running(&ask(core, "core.status", &json!({}), budget)?)
}

fn running(result: &Value) -> Result<bool, Output> {
    result["running"]
        .as_bool()
        .ok_or_else(|| output::failure("invalid_frame", &Value::Null))
}

/// Asks `powertamer.exe` once, without a running core (ADR 0035 §3).
pub fn ask(core: &Path, method: &str, params: &Value, budget: Duration) -> Result<Value, Output> {
    let failed = || output::failure("os_error", &Value::Null);
    let id = windows_pipe::new_instance_id().map_err(|_| failed())?;
    let request = transport::request(id.clone(), method, params);
    let bytes = serde_json::to_vec(&request).map_err(|_| failed())?;
    let (code, reply) = launch::exchange(core, &bytes, budget).map_err(|e| match e {
        Error::Timeout(stage) => Output(12, json!({"status":"timeout","details":{"stage":stage}})),
        _ => failed(),
    })?;
    decode(&id, code, &reply)
}

/// Gives back the answer of the core. The first time that no core answers, `offline` gives the result
/// of the command, or nothing when a core should answer soon. `expired` is the result when none does.
pub fn dispatch(
    timeout: Duration,
    mut pipe: impl FnMut(Duration) -> Result<(Value, Value), Error>,
    offline: impl FnOnce(Duration) -> Option<Output>,
    expired: Output,
) -> Result<Value, Output> {
    let until = Instant::now() + timeout;
    let remaining = || until.saturating_duration_since(Instant::now());
    let mut offline = Some(offline);
    loop {
        if remaining().is_zero() {
            return Err(expired);
        }
        match pipe(remaining()) {
            Err(Error::Offline) => {}
            Err(error) => return Err(super::transport_error(error)),
            Ok((_, frame)) => return Ok(frame),
        }
        if remaining().is_zero() {
            return Err(expired);
        }
        if let Some(offline) = offline.take()
            && let Some(output) = offline(remaining())
        {
            return Err(output);
        }
        std::thread::sleep(remaining().min(Duration::from_millis(250)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Use a matching workspace build, never a PATH lookup or the installed process.
    #[test]
    #[ignore = "requires a matching powertamer.exe from cargo build --release"]
    fn standalone_release_round_trip() {
        let core = std::path::PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap())
            .join("release/powertamer.exe");
        assert!(core.is_absolute());
        let timeout = Duration::from_secs(5);
        if let Err(error) = status(&core, timeout) {
            panic!("{}", error.render(true, false));
        }
        // The core is not started here. The installer test does that, with the installed programs.
        let saved = ask(
            &core,
            "section.get",
            &json!({"section":"keepAwake"}),
            timeout,
        );
        match saved {
            Ok(result) => assert_eq!(result["source"], "saved"),
            Err(error) => panic!("{}", error.render(true, false)),
        }
        let params = json!({"section":"general","action_id":"updates.check_now","params":{}});
        let refused = ask(&core, "section.action", &params, timeout).unwrap_err();
        assert_eq!(refused.0, 10);
        assert_eq!(refused.1["reason"], "requires_core");
        // The build folder is not an install, so the pre-check stops at its first question. To get
        // there, it has passed the real probe of the data folders (ADR 0047 §5).
        let params = json!({
            "package_path": "C:\\no-such-package",
            "expected_commit": "1".repeat(40),
            "expected_source_digest": "2".repeat(64),
            "expected_package_digest": "3".repeat(64),
            "expected_installed_version": "0.1.0",
            "expected_installed_commit": "4".repeat(40),
        });
        let precheck = "updates.source_install_precheck";
        let refused = ask(&core, precheck, &params, timeout).unwrap_err();
        assert_eq!(refused.0, 5);
        assert_eq!(refused.1["reason"], "not_installed");
        let input=json!({"envelope":"request","method":"test.unsupported","id":"a","correlation_id":"a","params":{}}).to_string();
        let (code, bytes) = launch::exchange(&core, input.as_bytes(), timeout).unwrap();
        assert_eq!(code, 13);
        let reply: Response = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            reply.error.unwrap().error_code,
            powertamer_contracts::ErrorCode::UnknownMethod
        );
    }

    #[test]
    fn only_an_authenticated_matching_success_proves_absence() {
        let mut frame = json!({"envelope":"response","id":"a","correlation_id":"a","ok":true,"result":{"running":false}});
        let bytes = serde_json::to_vec(&frame).unwrap();
        let answer = decode("a", 0, &bytes).ok().unwrap();
        assert_eq!(running(&answer).ok(), Some(false));
        assert!(decode("a", 5, &bytes).is_err());
        assert!(decode("b", 0, &bytes).is_err());
        frame["result"] = json!({});
        let bytes = serde_json::to_vec(&frame).unwrap();
        let answer = decode("a", 0, &bytes).ok().unwrap();
        assert_eq!(running(&answer).unwrap_err().0, 1);
    }

    #[test]
    fn decodes_pre_parse_errors_without_ids_when_exit_code_matches() {
        let timeout = json!({
            "envelope": "response",
            "id": null,
            "correlation_id": null,
            "ok": false,
            "error": { "error_code": "timeout" }
        });
        let timeout_bytes = serde_json::to_vec(&timeout).unwrap();
        let decoded = decode("a", 12, &timeout_bytes).unwrap_err();
        assert_eq!(decoded.0, 12);
        assert_eq!(
            decoded.render(false, false),
            "status=timeout reason=timeout"
        );

        // Mismatched exit code, non-pre-parse errors, and ok:true with null ids stay rejected.
        assert_eq!(decode("a", 1, &timeout_bytes).unwrap_err().0, 1);
        let not_pre_parse = json!({
            "envelope": "response",
            "id": null,
            "correlation_id": null,
            "ok": false,
            "error": { "error_code": "unknown_method" }
        });
        assert_eq!(
            decode("a", 13, &serde_json::to_vec(&not_pre_parse).unwrap())
                .unwrap_err()
                .0,
            1
        );
        let ok_null = json!({
            "envelope": "response",
            "id": null,
            "correlation_id": null,
            "ok": true,
            "result": { "running": false }
        });
        assert_eq!(
            decode("a", 0, &serde_json::to_vec(&ok_null).unwrap())
                .unwrap_err()
                .0,
            1
        );
    }
    #[test]
    fn the_first_silence_decides_and_a_sent_request_is_never_repeated() {
        let budget = Duration::from_secs(2);
        let expired = || output::failure("core_not_answering", &Value::Null);
        let absent = dispatch(
            budget,
            |_| Err(Error::Offline),
            |_| Some(Output(0, json!({"status":"not_running"}))),
            expired(),
        );
        assert_eq!(
            absent.unwrap_err().render(false, false),
            "status=not_running"
        );

        let mut calls = 0;
        let mut questions = 0;
        let stopped = dispatch(
            budget,
            |_| {
                calls += 1;
                match calls {
                    1 | 2 => Err(Error::Offline),
                    _ => Err(Error::Timeout("restoring")),
                }
            },
            |_| {
                questions += 1;
                None
            },
            expired(),
        );
        assert_eq!((calls, questions), (3, 1));
        assert_eq!(
            stopped.unwrap_err().render(false, false),
            "status=timeout stage=restoring"
        );

        let silent = dispatch(
            Duration::from_millis(100),
            |_| Err(Error::Offline),
            |_| None,
            expired(),
        );
        assert_eq!(silent.unwrap_err().0, 10);
    }
}
