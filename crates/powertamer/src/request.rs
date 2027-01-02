//! Single bounded query over redirected standard handles (ADR 0035 §3).
use crate::section_settings::{actions, section_from_name, unavailable};
use crate::updater::detached_source::{ExclusiveSwapLease, SwapLockError};
use crate::updater::lock::{LockError, UpdateLease, UpdateLock};
use crate::updater::virtualization::{self, IndeterminateReason, VirtualizationStatus};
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
        (ErrorCode::Timeout, _) => 12,
        _ => 1,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DispatchLock {
    Shared,
    ExclusiveSwap,
}

fn lock_mode_for(method: &str) -> Option<DispatchLock> {
    match method {
        "core.status"
        | "core.close_window"
        | "section.get"
        | "section.action"
        | "updates.source_install_precheck" => Some(DispatchLock::Shared),
        "updates.source_install_swap" => Some(DispatchLock::ExclusiveSwap),
        _ => None,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Request dispatch dependencies are injected for lock-order unit tests"
)]
fn answer(
    bytes: &[u8],
    build: Option<&str>,
    virt_probe: impl FnOnce() -> VirtualizationStatus,
    acquire_shared: impl FnOnce() -> Result<UpdateLease, LockError>,
    acquire_swap_locks: impl FnOnce() -> Result<ExclusiveSwapLease, SwapLockError>,
    saved: impl FnOnce(&Value) -> Result<Value, RpcError>,
    running: impl FnOnce() -> Result<bool, u32>,
    close_window: impl FnOnce() -> Result<Value, RpcError>,
    precheck: impl FnOnce(&Value) -> Result<Value, RpcError>,
    swap: impl FnOnce(&Value, ExclusiveSwapLease) -> Result<Value, RpcError>,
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
    if build != Some(identity().as_str()) {
        return error(13, ErrorCode::VersionMismatch);
    }
    let Some(mode) = lock_mode_for(request.method.as_str()) else {
        return error(13, ErrorCode::UnknownMethod);
    };
    if matches!(
        request.method.as_str(),
        "updates.source_install_precheck" | "updates.source_install_swap"
    ) {
        let virt = virt_probe();
        if let Some(reason) = virt.refusal_reason() {
            return (
                5,
                request.response(Err(crate::updater::detached_source::unavailable(
                    reason,
                    virt.detail_code(),
                ))),
            );
        }
    }
    let result = match mode {
        DispatchLock::Shared => {
            let _lease = match acquire_shared() {
                Ok(lease) => lease,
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
            };
            match request.method.as_str() {
                "core.status" | "core.close_window" if request.params != json!({}) => {
                    Err(RpcError::new(ErrorCode::InvalidParams))
                }
                "core.close_window" => close_window(),
                "core.status" => running()
                    .map(|running| json!({"running":running,"source":"saved"}))
                    .map_err(|_| RpcError::new(ErrorCode::InternalError)),
                "section.get" => saved(&request.params),
                "section.action" => refuse_action(&request.params, running),
                "updates.source_install_precheck" => precheck(&request.params),
                _ => return error(13, ErrorCode::UnknownMethod),
            }
        }
        DispatchLock::ExclusiveSwap => {
            let locks = match acquire_swap_locks() {
                Ok(locks) => locks,
                Err(err) => {
                    let (code, rpc_err) = err.into_rpc_error();
                    return (code, request.response(Err(rpc_err)));
                }
            };
            swap(&request.params, locks)
        }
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
    let data_dir = crate::paths::default_data_dir().ok();
    let bytes = bounded_io(CONTROL_TIMEOUT, move || read_input(File::from(input)));
    let (code, response) = match bytes {
        Ok(bytes) => answer(
            &bytes,
            build,
            || match data_dir.as_deref() {
                Some(dir) => virtualization::probe_own_folders(dir),
                None => VirtualizationStatus::Indeterminate(IndeterminateReason::FolderUnknown),
            },
            || match data_dir.as_deref() {
                Some(dir) => UpdateLock::open(dir).acquire_shared(),
                None => Err(LockError::Io { code: 0 }),
            },
            || match data_dir.as_deref() {
                Some(dir) => crate::updater::detached_source::acquire_swap_locks(dir),
                None => Err(SwapLockError::Io { code: 0 }),
            },
            saved,
            crate::singleton::is_running,
            crate::updater::readiness::close_window,
            |params| match data_dir.as_deref() {
                Some(dir) => crate::updater::detached_source::handle_precheck(dir, params),
                None => Err(crate::updater::detached_source::unavailable(
                    "not_installed",
                    None,
                )),
            },
            |params, locks| match data_dir.as_deref() {
                Some(dir) => crate::updater::detached_source::handle_swap(dir, params, locks),
                None => Err(crate::updater::detached_source::unavailable(
                    "not_installed",
                    None,
                )),
            },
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

    fn fake_shared() -> Result<UpdateLease, LockError> {
        UpdateLock::new(Box::new(FakeConfigLock::new())).acquire_shared()
    }

    fn temp_swap_dir(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("pt-req-swap-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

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
        for state in [Ok(true), Ok(false), Err(5)] {
            let (code, reply) = answer(
                query().as_bytes(),
                Some(&identity()),
                || panic!("unexpected virt probe"),
                fake_shared,
                || panic!("unexpected exclusive swap lock"),
                |_| panic!("unexpected read"),
                || state,
                || panic!("unexpected close_window"),
                |_| panic!("unexpected precheck"),
                |_, _| panic!("unexpected swap"),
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
        let get = |params: Value| {
            let query = json!({"envelope":"request","id":"1","correlation_id":"2","method":"section.get","params":params});
            let dir = std::env::temp_dir().join("powertamer-no-such-folder");
            answer(
                query.to_string().as_bytes(),
                Some(&identity()),
                || panic!("unexpected virt probe"),
                fake_shared,
                || panic!("unexpected exclusive swap lock"),
                |params| crate::pipe::real::saved_section(dir, params),
                || panic!("unexpected singleton probe"),
                || panic!("unexpected close_window"),
                |_| panic!("unexpected precheck"),
                |_, _| panic!("unexpected swap"),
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
        for (action, running, code, reason) in [
            ("updates.check_now", false, 10, "requires_core"),
            ("updates.check_now", true, 10, "core_not_answering"),
            ("updates.nothing", true, 11, "unknown_action"),
        ] {
            let query = json!({"envelope":"request","id":"1","correlation_id":"2","method":"section.action","params":{"section":"general","action_id":action,"params":{}}});
            let (exit, reply) = answer(
                query.to_string().as_bytes(),
                Some(&identity()),
                || panic!("unexpected virt probe"),
                fake_shared,
                || panic!("unexpected exclusive swap lock"),
                |_| panic!("unexpected read"),
                || Ok(running),
                || panic!("unexpected close_window"),
                |_| panic!("unexpected precheck"),
                |_, _| panic!("unexpected swap"),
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
        let check = |s: &str, build: &str, held: bool| {
            answer(
                s.as_bytes(),
                Some(build),
                || panic!("unexpected virt probe"),
                || {
                    if held {
                        Err(LockError::Held)
                    } else {
                        fake_shared()
                    }
                },
                || panic!("unexpected exclusive swap lock"),
                |_| panic!("unexpected read"),
                || panic!("unexpected singleton probe"),
                || panic!("unexpected close_window"),
                |_| panic!("unexpected precheck"),
                |_, _| panic!("unexpected swap"),
            )
            .0
        };
        let id = identity();
        assert_eq!(check(&query(), &id, true), 5);
        assert_eq!(check(&query(), "other", false), 13);
        assert_eq!(check(&query(), "other", true), 13);
        assert_eq!(
            check(&query().replace("core.status", "core.quit"), &id, false),
            13
        );
        assert_eq!(
            check(&query().replace("{}", r#"{"extra":true}"#), &id, false),
            11
        );
        assert_eq!(check(&query().repeat(2), &id, false), 1);
        assert_eq!(check(&" ".repeat(MAX_FRAME_BYTES + 1), &id, false), 1);
    }

    #[test]
    fn source_install_precheck_takes_only_shared_lock_and_swap_takes_only_exclusive_locks() {
        let id = identity();
        let precheck_req = json!({
            "envelope": "request",
            "id": "p1",
            "correlation_id": "c1",
            "method": "updates.source_install_precheck",
            "params": {}
        })
        .to_string();
        let mut shared_taken = false;
        let (code, reply) = answer(
            precheck_req.as_bytes(),
            Some(&id),
            || VirtualizationStatus::NotVirtualized,
            || {
                shared_taken = true;
                fake_shared()
            },
            || panic!("precheck must never take exclusive swap locks"),
            |_| panic!("unexpected read"),
            || panic!("unexpected singleton probe"),
            || panic!("unexpected close_window"),
            |_| Ok(json!({"source_install_version": 1})),
            |_, _| panic!("unexpected swap"),
        );
        assert!(shared_taken);
        assert_eq!(code, 0);
        assert_eq!(reply.result.unwrap()["source_install_version"], 1);

        let swap_req = json!({
            "envelope": "request",
            "id": "s1",
            "correlation_id": "c2",
            "method": "updates.source_install_swap",
            "params": {}
        })
        .to_string();
        let dir = temp_swap_dir("dispatch");
        let mut swap_taken = false;
        let (code, reply) = answer(
            swap_req.as_bytes(),
            Some(&id),
            || VirtualizationStatus::NotVirtualized,
            || panic!("swap must never take shared lock first"),
            || {
                swap_taken = true;
                crate::updater::detached_source::acquire_swap_locks(&dir)
            },
            |_| panic!("unexpected read"),
            || panic!("unexpected singleton probe"),
            || panic!("unexpected close_window"),
            |_| panic!("unexpected precheck"),
            |_, _locks| Ok(json!({"status": "handed_off"})),
        );
        assert!(swap_taken);
        assert_eq!(code, 0);
        assert_eq!(reply.result.unwrap()["status"], "handed_off");
        let _ = std::fs::remove_dir_all(&dir);

        for (lock_err, expected_reason) in [
            (SwapLockError::StagingHeld, "staging_locked"),
            (SwapLockError::UpdateHeld, "update_in_progress"),
        ] {
            let (code, reply) = answer(
                swap_req.as_bytes(),
                Some(&id),
                || VirtualizationStatus::NotVirtualized,
                || panic!("swap must never take shared lock first"),
                || Err(lock_err),
                |_| panic!("unexpected read"),
                || panic!("unexpected singleton probe"),
                || panic!("unexpected close_window"),
                |_| panic!("unexpected precheck"),
                |_, _| panic!("unexpected swap"),
            );
            assert_eq!(code, 5);
            assert_eq!(
                reply.error.unwrap().details.unwrap()["unavailable_reason"],
                expected_reason
            );
        }
    }

    #[test]
    fn source_install_methods_refuse_on_virtualized_or_indeterminate_before_acquiring_locks() {
        let id = identity();
        for method in [
            "updates.source_install_precheck",
            "updates.source_install_swap",
        ] {
            for (status, expected_reason, expected_detail) in [
                (
                    VirtualizationStatus::Virtualized {
                        roaming: true,
                        local: false,
                    },
                    "appdata_virtualized",
                    None,
                ),
                (
                    VirtualizationStatus::Indeterminate(IndeterminateReason::RootMismatch),
                    "virtualization_probe_failed",
                    Some("root_mismatch"),
                ),
            ] {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let data_dir = std::env::temp_dir()
                    .join(format!("pt-req-virt-refuse-{}-{nanos}", std::process::id()));
                assert!(!data_dir.exists());
                let req = json!({
                    "envelope": "request",
                    "id": "v1",
                    "correlation_id": "cv1",
                    "method": method,
                    "params": {}
                })
                .to_string();
                let (code, reply) = answer(
                    req.as_bytes(),
                    Some(&id),
                    || status,
                    || panic!("shared lock must not be acquired when virtualization probe fails"),
                    || panic!("swap locks must not be acquired when virtualization probe fails"),
                    |_| panic!("unexpected read"),
                    || panic!("unexpected singleton probe"),
                    || panic!("unexpected close_window"),
                    |_| panic!("unexpected precheck"),
                    |_, _| panic!("unexpected swap"),
                );
                assert_eq!(code, 5, "{method}");
                let err = reply.error.unwrap();
                assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
                let details = err.details.unwrap();
                assert_eq!(details["unavailable_reason"], expected_reason);
                assert_eq!(
                    details.get("detail").and_then(Value::as_str),
                    expected_detail
                );
                assert!(!data_dir.join("updates").exists());
                assert!(!data_dir.join("updates").join("staging.lock").exists());
                assert!(!data_dir.join("updates").join("update.lock").exists());
                assert!(!data_dir.exists());
            }
        }
    }

    #[test]
    fn core_close_window_checks_params_lock_and_maps_exit_codes() {
        let id = identity();
        let req = |params: Value| {
            json!({
                "envelope": "request",
                "id": "cw1",
                "correlation_id": "ccw1",
                "method": "core.close_window",
                "params": params
            })
            .to_string()
        };

        // Non-empty params rejected with exit 11 before invoking close_window.
        let (code, _) = answer(
            req(json!({"pid": 123})).as_bytes(),
            Some(&id),
            || panic!("unexpected virt probe"),
            fake_shared,
            || panic!("unexpected exclusive swap lock"),
            |_| panic!("unexpected read"),
            || panic!("unexpected singleton probe"),
            || panic!("unexpected close_window"),
            |_| panic!("unexpected precheck"),
            |_, _| panic!("unexpected swap"),
        );
        assert_eq!(code, 11);

        // Held update.lock returns exit 5.
        let (code, reply) = answer(
            req(json!({})).as_bytes(),
            Some(&id),
            || panic!("unexpected virt probe"),
            || Err(LockError::Held),
            || panic!("unexpected exclusive swap lock"),
            |_| panic!("unexpected read"),
            || panic!("unexpected singleton probe"),
            || panic!("unexpected close_window"),
            |_| panic!("unexpected precheck"),
            |_, _| panic!("unexpected swap"),
        );
        assert_eq!(code, 5);
        assert_eq!(
            reply.error.unwrap().details.unwrap()["unavailable_reason"],
            "update_in_progress"
        );

        // Expected outcomes map cleanly to 0, 5 and 12.
        for (outcome, expected_code) in [
            (Ok(json!({"closed": true})), 0),
            (
                Err(crate::updater::detached_source::unavailable(
                    "core_outside_install_folder",
                    None,
                )),
                5,
            ),
            (
                Err(RpcError::with_details(
                    ErrorCode::Timeout,
                    json!({"stage": "exiting"}),
                )),
                12,
            ),
        ] {
            let (code, _) = answer(
                req(json!({})).as_bytes(),
                Some(&id),
                || panic!("unexpected virt probe"),
                fake_shared,
                || panic!("unexpected exclusive swap lock"),
                |_| panic!("unexpected read"),
                || panic!("unexpected singleton probe"),
                || outcome,
                |_| panic!("unexpected precheck"),
                |_, _| panic!("unexpected swap"),
            );
            assert_eq!(code, expected_code);
        }
    }
}
