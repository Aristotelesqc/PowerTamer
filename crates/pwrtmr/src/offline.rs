//! A missing session pipe is ambiguous. Only the matching core's read-only
//! singleton query can distinguish an absent core from one that is starting.
use crate::{
    launch,
    output::{self, Output},
    transport::Error,
};
use powertamer_contracts::{ErrorCode, Request, RequestType, Response, windows_pipe};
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

fn decode(id: &str, code: u32, bytes: &[u8]) -> Result<bool, Output> {
    let invalid = || output::failure("invalid_frame", &Value::Null);
    let reply: Response = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let matching_ids =
        reply.id.as_deref() == Some(id) && reply.correlation_id.as_deref() == Some(id);
    if !matching_ids && !is_pre_parse_error(&reply) {
        return Err(invalid());
    }
    match reply.into_result() {
        Ok(result) if code == 0 => result["running"].as_bool().ok_or_else(invalid),
        Ok(_) => Err(invalid()),
        Err(error) => {
            let frame = json!({"ok":false,"error":error});
            let out = output::response(frame, false);
            Err(if u32::from(out.0) == code {
                out
            } else {
                invalid()
            })
        }
    }
}

pub fn status(core: &Path, budget: Duration) -> Result<bool, Output> {
    let failed = || output::failure("os_error", &Value::Null);
    let id = windows_pipe::new_instance_id().map_err(|_| failed())?;
    let request = Request {
        envelope: RequestType::Request,
        id: id.clone(),
        correlation_id: id.clone(),
        method: "core.status".into(),
        params: json!({}),
    };
    let bytes = serde_json::to_vec(&request).map_err(|_| failed())?;
    let (code, reply) = launch::exchange(core, &bytes, budget).map_err(|e| match e {
        Error::Timeout(stage) => Output(12, json!({"status":"timeout","details":{"stage":stage}})),
        _ => failed(),
    })?;
    decode(&id, code, &reply)
}

pub fn dispatch(
    quit: bool,
    timeout: Duration,
    mut pipe: impl FnMut(Duration) -> Result<(Value, Value), Error>,
    probe: impl FnOnce(Duration) -> Result<bool, Output>,
) -> Output {
    let until = Instant::now() + timeout;
    let remaining = || until.saturating_duration_since(Instant::now());
    let mut probe = Some(probe);
    loop {
        if remaining().is_zero() {
            return connect_timeout();
        }
        match pipe(remaining()) {
            Err(Error::Offline) => {}
            Err(error) => return super::transport_error(error),
            Ok((_, frame)) => return output::response(frame, quit),
        }
        if let Some(check) = probe.take() {
            if remaining().is_zero() {
                return connect_timeout();
            }
            let running = match check(remaining()) {
                Ok(running) => running,
                Err(out) => return out,
            };
            if !quit {
                return Output(
                    0,
                    json!({"status":"ok","result":{"running":running,"source":"saved"}}),
                );
            }
            if !running {
                return Output(0, json!({"status":"not_running"}));
            }
        }
        std::thread::sleep(remaining().min(Duration::from_millis(250)));
    }
}

fn connect_timeout() -> Output {
    Output(
        12,
        json!({"status":"timeout","details":{"stage":"connecting"}}),
    )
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
            panic!("{}", error.render(true));
        }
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
        assert_eq!(decode("a", 0, &bytes).ok(), Some(false));
        assert!(decode("a", 5, &bytes).is_err());
        assert!(decode("b", 0, &bytes).is_err());
        frame["result"] = json!({});
        assert_eq!(
            decode("a", 0, &serde_json::to_vec(&frame).unwrap())
                .unwrap_err()
                .0,
            1
        );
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
        assert_eq!(decoded.render(false), "status=timeout reason=timeout");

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
    fn absent_is_success_only_after_probe_and_a_sent_quit_is_never_retried() {
        let offline = |_| Err(Error::Offline);
        let budget = Duration::from_secs(2);
        let absent = dispatch(true, budget, offline, |_| Ok(false));
        assert_eq!(absent.render(false), "status=not_running");
        assert_eq!(absent.0, 0);
        let held = dispatch(false, budget, offline, |_| Ok(true));
        assert_eq!(held.render(false), "status=ok running=true source=saved");
        let mut calls = 0;
        let stopped = dispatch(
            true,
            budget,
            |_| {
                calls += 1;
                if calls == 1 {
                    Err(Error::Offline)
                } else {
                    Err(Error::Timeout("restoring"))
                }
            },
            |_| Ok(true),
        );
        assert_eq!(calls, 2);
        assert_eq!(stopped.render(false), "status=timeout stage=restoring");
    }
}
