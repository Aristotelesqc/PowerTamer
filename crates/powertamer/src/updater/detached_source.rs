//! Read-only pre-check and detached swap for `powertamer.exe --request` (ADR 0044 §4,
//! ADR 0035 §3, ADR 0046 §1, ADR 0047 §§1, 2, 5).
//!
//! `updates.source_install_precheck` runs under a shared `update.lock` lease, stops nothing,
//! copies nothing, and writes nothing to `updates\`. It reports whether the installed build
//! supports source installs, whether developer mode allows it, and whether the candidate package
//! and on-disk data schemas pass validation.
//!
//! `updates.source_install_swap` runs after a forced stop. It acquires `staging.lock`, then
//! `update.lock` exclusively without waiting (never taking a shared lease first), refuses if a
//! core still runs in this session, reconciles any leftover transaction record, repeats the full
//! pre-check plus `other_session_active` under the exclusive lock, stages an internal copy under
//! `updates\source\<package_digest>\`, prepares `update-tx.json` and the known-good supervisor
//! copy, and hands the inherited exclusive `update.lock` handle to the supervisor.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use powertamer_contracts::{ErrorCode, RpcError};
use serde_json::{Value, json};

use super::{
    handoff::{self, LockLost, SourceStageGuard},
    install::{self, PreparedInstall, SourcePrepareInputs, SpawnFailure, UnresolvedSupervisor},
    install_env::{self, HkcuUninstallRegistry, InstallEligibility, UninstallRegistry},
    lock::{LockError, StagingLease, UpdateLease, UpdateLock},
    manifest::UpdateError,
    schemas::DiskSchemas,
    service::SourceInstallParams,
    source_package::{self, ExpectedSourceIdentity, VerifiedSourcePackage},
    store::{self, StoredSourceInstallResult, updates_dir},
    tx::{self, Transaction, TxChannel, TxPhase},
    virtualization::{self, VirtualizationStatus},
};
use crate::{
    build_info,
    clock::{Clock, SystemClock},
};

/// Source-install protocol version advertised in `compatibility.json` and returned by
/// `updates.source_install_precheck`.
pub(crate) const SOURCE_INSTALL_VERSION: u32 = 1;

/// Exclusive `staging.lock` + exclusive `update.lock` acquired in ADR 0044 §4 order
/// (`staging.lock` first, then `update.lock`, both non-blocking).
pub(crate) struct ExclusiveSwapLease {
    // Field order matters: `exclusive_lock` drops before `_staging_lease` if both drop together.
    exclusive_lock: UpdateLease,
    _staging_lease: StagingLease,
}

/// Why [`acquire_swap_locks`] could not acquire the detached swap locks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwapLockError {
    StagingHeld,
    UpdateHeld,
    Io { code: u32 },
}

impl SwapLockError {
    pub(crate) fn into_rpc_error(self) -> (u8, RpcError) {
        match self {
            Self::StagingHeld => (5, unavailable("staging_locked", None)),
            Self::UpdateHeld => (5, unavailable("update_in_progress", None)),
            Self::Io { .. } => (1, RpcError::new(ErrorCode::InternalError)),
        }
    }
}

/// Acquires `staging.lock`, then `update.lock` exclusively without waiting and without ever
/// acquiring a shared `update.lock` lease first (ADR 0044 §4 step 1).
pub(crate) fn acquire_swap_locks(data_dir: &Path) -> Result<ExclusiveSwapLease, SwapLockError> {
    let lock = UpdateLock::open(data_dir);
    let staging_lease = lock
        .acquire_staging_raw(data_dir)
        .map_err(|err| match err {
            LockError::Held => SwapLockError::StagingHeld,
            LockError::Io { code } => SwapLockError::Io { code },
        })?;
    let exclusive_lock = lock.acquire_exclusive().map_err(|err| match err {
        LockError::Held => SwapLockError::UpdateHeld,
        LockError::Io { code } => SwapLockError::Io { code },
    })?;
    Ok(ExclusiveSwapLease {
        exclusive_lock,
        _staging_lease: staging_lease,
    })
}

pub(crate) fn unavailable(reason: &'static str, detail: Option<&str>) -> RpcError {
    let mut details = json!({ "unavailable_reason": reason });
    if let Some(detail) = detail {
        details["detail"] = json!(detail);
    }
    RpcError::with_details(ErrorCode::ActionUnavailable, details)
}

fn parse_params(params: &Value) -> Result<SourceInstallParams, RpcError> {
    let parsed: SourceInstallParams = serde_json::from_value(params.clone())
        .map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
    parsed
        .validate()
        .map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
    Ok(parsed)
}

struct BuildIdentity<'a> {
    channel: &'a str,
    saved_developer_mode: Option<bool>,
    running_semver: &'a str,
    running_label: &'a str,
    running_commit: Option<&'a str>,
    exe_path: &'a Path,
    data_dir: &'a Path,
}

struct PrecheckFailure {
    update_error: UpdateError,
    reason: &'static str,
    detail: Option<&'static str>,
    verified: Option<VerifiedSourcePackage>,
}

struct PrecheckSuccess {
    install_dir: PathBuf,
    verified: VerifiedSourcePackage,
}

fn run_precheck(
    params: &SourceInstallParams,
    env: &BuildIdentity<'_>,
    registry: &dyn UninstallRegistry,
    require_writable: bool,
    virt_probe: impl FnOnce() -> VirtualizationStatus,
) -> Result<PrecheckSuccess, Box<PrecheckFailure>> {
    // 1. Installed build check (without writing a probe file in read-only pre-check).
    let install_dir = match install_env::check_install_folder_with_probe(
        env.exe_path,
        env.data_dir,
        registry,
        require_writable,
    ) {
        InstallEligibility::Eligible(dir) => dir,
        InstallEligibility::Unavailable(reason) => {
            return Err(Box::new(PrecheckFailure {
                update_error: UpdateError::InProgress,
                reason,
                detail: None,
                verified: None,
            }));
        }
    };

    // 2. Running executable version and commit must match expected installed identity.
    if params.expected_installed_version != env.running_semver
        || env.running_commit != Some(params.expected_installed_commit.as_str())
    {
        return Err(Box::new(PrecheckFailure {
            update_error: UpdateError::ArchiveInvalid,
            reason: "installed_build_mismatch",
            detail: None,
            verified: None,
        }));
    }

    // 3. Fail-closed MSIX LocalCache virtualization self-probe (ADR 0047 §5).
    let virt = virt_probe();
    if let Some(reason) = virt.refusal_reason() {
        return Err(Box::new(PrecheckFailure {
            update_error: UpdateError::FileError,
            reason,
            detail: virt.detail_code(),
            verified: None,
        }));
    }

    // 4. Saved developer_mode gate (ADR 0044 §3, ADR 0027 §1).
    if !source_package::source_install_developer_mode(env.channel, env.saved_developer_mode) {
        return Err(Box::new(PrecheckFailure {
            update_error: UpdateError::InProgress,
            reason: "developer_mode_off",
            detail: None,
            verified: None,
        }));
    }

    // 5. Refuse package paths inside updates\source\ (ADR 0046 §1).
    let package_path = Path::new(&params.package_path);
    match tx::package_is_in_source_root(package_path, env.data_dir) {
        Ok(false) => {}
        Ok(true) => {
            return Err(Box::new(PrecheckFailure {
                update_error: UpdateError::ArchiveInvalid,
                reason: "invalid_package_path",
                detail: None,
                verified: None,
            }));
        }
        Err(_) => {
            return Err(Box::new(PrecheckFailure {
                update_error: UpdateError::FileError,
                reason: "invalid_package_path",
                detail: None,
                verified: None,
            }));
        }
    }

    // 6. Read-only package verification and identity binding checks.
    let verified = match source_package::inspect_source_package(package_path) {
        Ok(pkg) => pkg,
        Err(err) => {
            return Err(Box::new(PrecheckFailure {
                update_error: err.update_error(),
                reason: err.reason_code(),
                detail: None,
                verified: None,
            }));
        }
    };
    if verified.commit != params.expected_commit
        || verified.source_digest != params.expected_source_digest
    {
        return Err(Box::new(PrecheckFailure {
            update_error: UpdateError::ArchiveInvalid,
            reason: "identity_mismatch",
            detail: None,
            verified: Some(verified),
        }));
    }
    if verified.package_digest != params.expected_package_digest {
        return Err(Box::new(PrecheckFailure {
            update_error: UpdateError::ChecksumMismatch,
            reason: "expected_package_digest_mismatch",
            detail: None,
            verified: Some(verified),
        }));
    }

    // 7. Live disk schema versions against package schema_ceilings.
    let disk_schemas = match DiskSchemas::read(env.data_dir) {
        Ok(disk) => disk,
        Err(error) => {
            return Err(Box::new(PrecheckFailure {
                update_error: error,
                reason: "disk_schemas_unreadable",
                detail: None,
                verified: Some(verified),
            }));
        }
    };
    if let Err(err) = verified.check_schema_compatibility(&disk_schemas) {
        return Err(Box::new(PrecheckFailure {
            update_error: err.update_error(),
            reason: err.reason_code(),
            detail: None,
            verified: Some(verified),
        }));
    }

    Ok(PrecheckSuccess {
        install_dir,
        verified,
    })
}

fn precheck_with(
    params: &Value,
    env: &BuildIdentity<'_>,
    registry: &dyn UninstallRegistry,
    virt_probe: impl FnOnce() -> VirtualizationStatus,
) -> Result<Value, RpcError> {
    let parsed = parse_params(params)?;
    let ok = run_precheck(&parsed, env, registry, false, virt_probe)
        .map_err(|err| unavailable(err.reason, err.detail))?;
    Ok(json!({
        "source_install_version": SOURCE_INSTALL_VERSION,
        "developer_mode": true,
        "installed_version": env.running_semver,
        "installed_commit": env.running_commit,
        "package": {
            "version": ok.verified.version,
            "commit": ok.verified.commit,
            "source_digest": ok.verified.source_digest,
            "package_digest": ok.verified.package_digest,
            "commit_date": ok.verified.commit_date,
            "commit_subject": ok.verified.commit_subject,
        }
    }))
}

/// The request dispatcher already checked virtualization and took the shared lease.
/// Before building there is no package to verify and no approval to change the installation.
fn readiness_with(
    env: &BuildIdentity<'_>,
    registry: &dyn UninstallRegistry,
    inspect: impl FnOnce(&Path) -> Result<Value, RpcError>,
) -> Result<Value, RpcError> {
    let root = match install_env::check_install_folder_with_probe(
        env.exe_path,
        env.data_dir,
        registry,
        false,
    ) {
        InstallEligibility::Eligible(dir) => dir,
        InstallEligibility::Unavailable(reason) => return Err(unavailable(reason, None)),
    };
    let mut result = inspect(&root)?;
    result["source_install_version"] = json!(SOURCE_INSTALL_VERSION);
    result["installed_version"] = json!(env.running_semver);
    result["installed_commit"] = json!(env.running_commit);
    result["developer_mode"] = json!(source_package::source_install_developer_mode(
        env.channel,
        env.saved_developer_mode
    ));
    Ok(result)
}

/// Production entry point for `updates.source_install_precheck`.
pub(crate) fn handle_precheck(data_dir: &Path, params: &Value) -> Result<Value, RpcError> {
    let exe_path = std::env::current_exe().map_err(|_| unavailable("not_installed", None))?;
    let env = BuildIdentity {
        channel: build_info::channel(),
        saved_developer_mode: None,
        running_semver: build_info::semver(),
        running_label: build_info::label(),
        running_commit: build_info::commit_sha(),
        exe_path: &exe_path,
        data_dir,
    };
    if params == &json!({}) {
        return readiness_with(&env, &HkcuUninstallRegistry, super::readiness::snapshot);
    }
    precheck_with(params, &env, &HkcuUninstallRegistry, || {
        virtualization::probe_own_folders(data_dir)
    })
}

/// Writes `last_source_install` refusal into `updates\state.json` directly while the caller
/// already holds exclusive `staging.lock` and `update.lock` (never calls `begin_mutation`).
fn persist_refusal_under_lock(
    data_dir: &Path,
    expected: &ExpectedSourceIdentity,
    verified: Option<&VerifiedSourcePackage>,
    error: UpdateError,
    reason: &str,
) {
    let package = verified.map(|pkg| (pkg.version.as_str(), pkg.package_digest.as_str()));
    let result = StoredSourceInstallResult::refused(expected, package, error, Some(reason));
    store::save_source_result(data_dir, &result);
}

/// Resolves an unacknowledged detached supervisor using the same bounded `update.lock`
/// ownership proof as ADR 0038 §3. Keeps `supervisor` and `_staging_lease` alive throughout.
#[allow(
    clippy::too_many_arguments,
    reason = "Supervisor resolution dependencies are injected for deterministic tests"
)]
fn resolve_unacked_detached_supervisor(
    prepared: PreparedInstall,
    supervisor: UnresolvedSupervisor,
    _staging_lease: StagingLease,
    stage_guard: SourceStageGuard,
    data_dir: &Path,
    install_dir: &Path,
    expected: &ExpectedSourceIdentity,
    copied: &VerifiedSourcePackage,
    reacquire_budget: Duration,
    reacquire_exclusive: impl FnMut() -> Result<UpdateLease, LockError>,
    session_ending: impl Fn() -> bool + Copy,
) -> RpcError {
    drop(prepared.exclusive_lock);
    let reacquired_exclusive =
        match handoff::poll_lock(reacquire_budget, session_ending, reacquire_exclusive) {
            Ok(lease) => lease,
            Err(LockLost::SessionEnd) => {
                stage_guard.disarm();
                drop(supervisor);
                return unavailable("session_end", None);
            }
            Err(LockLost::Lock(_)) => {
                stage_guard.disarm();
                drop(supervisor);
                return unavailable("supervisor_unresolved", None);
            }
        };

    // No supervisor holds `update.lock`; inspect `update-tx.json` before cleaning anything.
    let resumable = match tx::load_tx(data_dir, install_dir) {
        Ok(None) => true,
        Ok(Some(rec)) => rec.phase == TxPhase::Staging,
        Err(_) => false,
    };
    if resumable && tx::recover_incomplete_tx(data_dir, install_dir).is_ok() {
        stage_guard.cleanup_now();
        persist_refusal_under_lock(
            data_dir,
            expected,
            Some(copied),
            UpdateError::FileError,
            "supervisor_spawn_failed",
        );
        drop(reacquired_exclusive);
        drop(supervisor);
        return unavailable("supervisor_spawn_failed", None);
    }

    stage_guard.disarm();
    drop(reacquired_exclusive);
    drop(supervisor);
    unavailable("journal_unreconciled", None)
}

#[allow(
    clippy::too_many_arguments,
    reason = "Swap dependencies are injected for deterministic tests"
)]
fn swap_with(
    params: &Value,
    locks: ExclusiveSwapLease,
    env: &BuildIdentity<'_>,
    registry: &dyn UninstallRegistry,
    running: impl FnOnce() -> Result<bool, u32>,
    other_session_check: impl Fn(&Path) -> bool,
    virt_probe: impl Fn() -> VirtualizationStatus,
    recover_interrupted: impl FnOnce(&Transaction, &UpdateLease, &Path) -> Result<(), &'static str>,
    spawn: impl FnOnce(&PreparedInstall, u32, bool) -> Result<(), SpawnFailure>,
    reacquire_exclusive: impl FnMut() -> Result<UpdateLease, LockError>,
    reacquire_budget: Duration,
    session_ending: impl Fn() -> bool + Copy,
    tx_id: &str,
) -> Result<Value, RpcError> {
    let ExclusiveSwapLease {
        exclusive_lock,
        _staging_lease,
    } = locks;

    // 1. Refuse if a core is still running in this session.
    match running() {
        Ok(true) => return Err(unavailable("core_still_running", None)),
        Ok(false) => {}
        Err(_) => return Err(RpcError::new(ErrorCode::InternalError)),
    }

    let parsed = parse_params(params)?;

    // Fail-closed MSIX LocalCache virtualization check before ANY filesystem, recovery, or
    // state-persistence side effect (ADR 0047 §5).
    let virt = virt_probe();
    if let Some(reason) = virt.refusal_reason() {
        return Err(unavailable(reason, virt.detail_code()));
    }

    let expected = parsed.expected_identity();
    let refuse = |error: UpdateError,
                  reason: &'static str,
                  detail: Option<&str>,
                  verified: Option<&VerifiedSourcePackage>| {
        persist_refusal_under_lock(env.data_dir, &expected, verified, error, reason);
        Err(unavailable(reason, detail))
    };

    // 2. Resolve install_dir and validate roots before reading update-tx.json.
    let install_dir = match install_env::check_install_folder_with_probe(
        env.exe_path,
        env.data_dir,
        registry,
        true,
    ) {
        InstallEligibility::Eligible(dir) => dir,
        // Not the installed build: the record of the installed one is not its to write.
        InstallEligibility::Unavailable("not_installed") => {
            return Err(unavailable("not_installed", None));
        }
        InstallEligibility::Unavailable(reason) => {
            return refuse(UpdateError::InProgress, reason, None, None);
        }
    };
    if tx::validate_roots(env.data_dir, &install_dir).is_err() {
        return refuse(UpdateError::FileError, "invalid_roots", None, None);
    }

    // 3. Inspect update-tx.json (ADR 0044 §4 step 2, ADR 0009 §3 step 6).
    let package_path = Path::new(&parsed.package_path);
    let tx_state = tx::load_tx(env.data_dir, &install_dir);
    match tx_state {
        Ok(None) => {
            // Protect caller's package before sweeping updates\source\ (ADR 0046 §1).
            match tx::package_is_in_source_root(package_path, env.data_dir) {
                Ok(false) => {}
                Ok(true) => {
                    return refuse(
                        UpdateError::ArchiveInvalid,
                        "invalid_package_path",
                        None,
                        None,
                    );
                }
                Err(_) => {
                    return refuse(UpdateError::FileError, "invalid_package_path", None, None);
                }
            }
            if tx::cleanup_all_source_stages(env.data_dir).is_err() {
                return refuse(UpdateError::FileError, "cleanup_failed", None, None);
            }
        }
        Ok(Some(record)) if matches!(record.phase, TxPhase::Staging | TxPhase::Committed) => {
            match tx::package_is_in_source_root(package_path, env.data_dir) {
                Ok(false) => {}
                Ok(true) => {
                    return refuse(
                        UpdateError::ArchiveInvalid,
                        "invalid_package_path",
                        None,
                        None,
                    );
                }
                Err(_) => {
                    return refuse(UpdateError::FileError, "invalid_package_path", None, None);
                }
            }
            if tx::recover_incomplete_tx(env.data_dir, &install_dir).is_err() {
                return refuse(UpdateError::FileError, "cleanup_failed", None, None);
            }
            if record.phase == TxPhase::Staging && record.channel == TxChannel::Local {
                install::update_state_after_source_swap_failure(
                    env.data_dir,
                    &record,
                    UpdateError::FileError,
                    Some("interrupted_before_swap"),
                );
            }
            if tx::cleanup_all_source_stages(env.data_dir).is_err() {
                return refuse(UpdateError::FileError, "cleanup_failed", None, None);
            }
        }
        Ok(Some(record)) => {
            // BackingUp / Swapping / Verifying / RollingBack: start recovery as at ordinary start
            // and refuse to overwrite the interrupted swap.
            return match recover_interrupted(&record, &exclusive_lock, &install_dir) {
                Ok(()) => Err(unavailable("interrupted_swap_recovery_started", None)),
                Err(reason) => Err(unavailable(reason, None)),
            };
        }
        Err(_) => {
            return refuse(UpdateError::FileError, "tx_unreadable", None, None);
        }
    }

    // 4. Repeat full pre-check plus other_session_active under the exclusive lock.
    let prechecked = match run_precheck(&parsed, env, registry, true, virt_probe) {
        Ok(ok) => ok,
        Err(err) => {
            return refuse(
                err.update_error,
                err.reason,
                err.detail,
                err.verified.as_ref(),
            );
        }
    };
    if other_session_check(&prechecked.install_dir) {
        return refuse(
            UpdateError::OtherSessionActive,
            "other_session_active",
            None,
            Some(&prechecked.verified),
        );
    }

    // 5. Copy verified package into updates\source\<package_digest>\.
    let internal_stage_dir =
        tx::source_stage_dir(env.data_dir, &prechecked.verified.package_digest);
    if tx::check_under_root(&updates_dir(env.data_dir), &internal_stage_dir).is_err() {
        return refuse(
            UpdateError::FileError,
            "invalid_roots",
            None,
            Some(&prechecked.verified),
        );
    }
    let copied = match source_package::copy_and_verify_source_package(
        package_path,
        &internal_stage_dir,
        &expected,
    ) {
        Ok(pkg) => pkg,
        Err(err) => {
            return refuse(
                err.update_error(),
                err.reason_code(),
                None,
                Some(&prechecked.verified),
            );
        }
    };
    let stage_guard = SourceStageGuard::new(internal_stage_dir.clone());
    if copied.package_digest != parsed.expected_package_digest {
        return refuse(
            UpdateError::ChecksumMismatch,
            "expected_package_digest_mismatch",
            None,
            Some(&copied),
        );
    }
    let disk_after_copy = match DiskSchemas::read(env.data_dir) {
        Ok(disk) => disk,
        Err(error) => {
            return refuse(error, "disk_schemas_unreadable", None, Some(&copied));
        }
    };
    if let Err(err) = copied.check_schema_compatibility(&disk_after_copy) {
        return refuse(err.update_error(), err.reason_code(), None, Some(&copied));
    }

    // 6. Prepare update-tx.json and copy known-good supervisor under exclusive lock.
    let prepared = match install::prepare_source_install_with_exclusive_lock(
        exclusive_lock,
        SourcePrepareInputs {
            gates: super::machine::GateInputs::CLEAR,
            current_exe: env.exe_path,
            install_dir: &prechecked.install_dir,
            data_dir: env.data_dir,
            from_channel: env.channel,
            from_version: env.running_semver,
            from_label: env.running_label,
            tx_id,
            internal_stage_dir: &internal_stage_dir,
            expected: &expected,
            expected_package_digest: &parsed.expected_package_digest,
        },
        &other_session_check,
    ) {
        Ok(prepared) => prepared,
        Err(err) => {
            if err.tx_written {
                let _ = fs::remove_file(tx::tx_path(env.data_dir));
            }
            stage_guard.cleanup_now();
            drop(err.exclusive_lock);
            return refuse(
                err.refusal.error,
                err.reason.unwrap_or("phase2_refused"),
                None,
                Some(&copied),
            );
        }
    };

    let result_tx_id = prepared.tx.tx_id.clone();
    let package_digest = copied.package_digest.clone();
    let version = copied.version.clone();
    let commit = copied.commit.clone();

    // 7. Spawn known-good supervisor with inherited exclusive update.lock handle.
    match spawn(&prepared, std::process::id(), false) {
        Ok(()) => {
            stage_guard.disarm();
            drop(prepared);
            Ok(json!({
                "status": "handed_off",
                "tx_id": result_tx_id,
                "package_digest": package_digest,
                "version": version,
                "commit": commit,
            }))
        }
        Err(failure @ (SpawnFailure::NotRunning(_) | SpawnFailure::JobNoBreakaway)) => {
            install::abort_before_swap(prepared);
            stage_guard.cleanup_now();
            let reason = match failure {
                SpawnFailure::JobNoBreakaway => "job_no_breakaway",
                _ => "supervisor_spawn_failed",
            };
            refuse(UpdateError::FileError, reason, None, Some(&copied))
        }
        Err(SpawnFailure::Unresolved(supervisor)) => Err(resolve_unacked_detached_supervisor(
            prepared,
            supervisor,
            _staging_lease,
            stage_guard,
            env.data_dir,
            &prechecked.install_dir,
            &expected,
            &copied,
            reacquire_budget,
            reacquire_exclusive,
            session_ending,
        )),
    }
}

/// Production entry point for `updates.source_install_swap`.
pub(crate) fn handle_swap(
    data_dir: &Path,
    params: &Value,
    locks: ExclusiveSwapLease,
) -> Result<Value, RpcError> {
    let exe_path = std::env::current_exe().map_err(|_| unavailable("not_installed", None))?;
    let env = BuildIdentity {
        channel: build_info::channel(),
        saved_developer_mode: None,
        running_semver: build_info::semver(),
        running_label: build_info::label(),
        running_commit: build_info::commit_sha(),
        exe_path: &exe_path,
        data_dir,
    };
    let tx_id = format!(
        "src-detached-{}-{}",
        std::process::id(),
        SystemClock::new().now_utc_ms()
    );
    let lock = UpdateLock::open(data_dir);
    swap_with(
        params,
        locks,
        &env,
        &HkcuUninstallRegistry,
        crate::singleton::is_running,
        install_env::other_session_active,
        || virtualization::probe_own_folders(data_dir),
        |record, exclusive_lock, install_dir| {
            if !tx::verified_supervisor(record) || install_env::other_session_active(install_dir) {
                return Err("interrupted_swap_recovery_failed");
            }
            install::spawn_recovery(record, exclusive_lock)
                .map_err(|_| "interrupted_swap_recovery_failed")
        },
        install::spawn_supervisor_outside_job,
        || lock.acquire_exclusive(),
        handoff::SHARED_REACQUIRE_BUDGET,
        handoff::session_ending,
        &tx_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::{
        sha256, stage,
        tx::{FileRecord, RecoveryDisposition},
        virtualization::IndeterminateReason,
    };
    use std::io;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct FixedRegistry(Option<PathBuf>);

    impl UninstallRegistry for FixedRegistry {
        fn read_install_location(&self) -> io::Result<Option<String>> {
            Ok(self.0.as_ref().map(|p| format!("\"{}\"", p.display())))
        }
        fn read_display_version(&self) -> io::Result<Option<String>> {
            Ok(None)
        }
        fn write_display_version(&self, _display_version: &str) -> io::Result<()> {
            Ok(())
        }
    }

    struct Fixture {
        root: PathBuf,
        install: PathBuf,
        data: PathBuf,
        exe: PathBuf,
        ext_pkg: PathBuf,
        expected: ExpectedSourceIdentity,
        pkg_digest: String,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let root = std::env::temp_dir().join(format!(
                "pt-detached-src-{name}-{}-{nanos}-{seq}",
                std::process::id()
            ));
            let install = root.join("install");
            let data = root.join("data");
            let exe = install.join("powertamer.exe");
            fs::create_dir_all(&install).unwrap();
            fs::create_dir_all(&data).unwrap();
            fs::write(&exe, b"old-core").unwrap();

            let ext_pkg = root.join("external-pkg");
            let commit = "1111111111111111111111111111111111111111";
            let source_digest = "2".repeat(64);
            let (expected, pkg_digest) = source_package::write_test_package(
                &ext_pkg,
                "0.1.0-local",
                commit,
                &source_digest,
                b"new-core-1",
                b"new-ui-1",
                b"new-cli-1",
                1,
                1,
            );
            Self {
                root,
                install,
                data,
                exe,
                ext_pkg,
                expected,
                pkg_digest,
            }
        }

        fn params(&self) -> Value {
            json!({
                "package_path": self.ext_pkg.to_string_lossy(),
                "expected_commit": self.expected.commit,
                "expected_source_digest": self.expected.source_digest,
                "expected_package_digest": self.pkg_digest,
                "expected_installed_version": "0.1.0-local",
                "expected_installed_commit": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            })
        }

        fn env(&self) -> BuildIdentity<'_> {
            BuildIdentity {
                channel: "local",
                saved_developer_mode: Some(true),
                running_semver: "0.1.0-local",
                running_label: "v0.1.0-local",
                running_commit: Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
                exe_path: &self.exe,
                data_dir: &self.data,
            }
        }

        fn registry(&self) -> FixedRegistry {
            FixedRegistry(Some(self.install.clone()))
        }

        fn write_schema_file(&self, subdir: &str, name: &str, schema_version: u32) {
            let dir = self.data.join(subdir);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join(name),
                format!(r#"{{"schema_version":{schema_version}}}"#),
            )
            .unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn reason_of(err: &RpcError) -> &str {
        err.details.as_ref().unwrap()["unavailable_reason"]
            .as_str()
            .unwrap()
    }

    fn detail_of(err: &RpcError) -> Option<&str> {
        err.details.as_ref().and_then(|d| d["detail"].as_str())
    }

    #[test]
    fn compatibility_json_matches_source_install_version() {
        let file: Value = serde_json::from_str(include_str!("../../compatibility.json")).unwrap();
        assert_eq!(file["source_install"], json!(SOURCE_INSTALL_VERSION));
        assert_eq!(SOURCE_INSTALL_VERSION, 1);
    }

    #[test]
    fn precheck_clean_pass_leaves_updates_dir_untouched() {
        let f = Fixture::new("precheck-pass");
        let res = precheck_with(&f.params(), &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap();
        assert_eq!(res["source_install_version"], 1);
        assert_eq!(res["developer_mode"], true);
        assert_eq!(res["installed_version"], "0.1.0-local");
        assert_eq!(
            res["installed_commit"],
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        assert_eq!(res["package"]["version"], "0.1.0-local");
        assert_eq!(res["package"]["commit"], f.expected.commit);
        assert_eq!(res["package"]["source_digest"], f.expected.source_digest);
        assert_eq!(res["package"]["package_digest"], f.pkg_digest);
        assert!(res["package"].get("commit_date").is_some());
        assert!(res["package"].get("commit_subject").is_some());
        assert!(!updates_dir(&f.data).exists());
        assert!(f.ext_pkg.exists());
    }

    #[test]
    fn precheck_refuses_developer_mode_off() {
        let f = Fixture::new("precheck-devmode");
        let mut env = f.env();
        env.channel = "stable";
        env.saved_developer_mode = None;
        let err = precheck_with(&f.params(), &env, &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
        assert_eq!(reason_of(&err), "developer_mode_off");
        assert!(!updates_dir(&f.data).exists());
    }

    #[test]
    fn precheck_refuses_installed_build_mismatch() {
        let f = Fixture::new("precheck-build-mismatch");
        let mut params = f.params();
        params["expected_installed_version"] = json!("0.9.9-local");
        let err = precheck_with(&params, &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err), "installed_build_mismatch");

        let mut params2 = f.params();
        params2["expected_installed_commit"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let err2 = precheck_with(&params2, &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err2), "installed_build_mismatch");
    }

    #[test]
    fn precheck_refuses_virtualization_and_probe_failure_with_path_free_detail() {
        let f = Fixture::new("precheck-virt");
        let err = precheck_with(&f.params(), &f.env(), &f.registry(), || {
            VirtualizationStatus::Virtualized {
                roaming: true,
                local: false,
            }
        })
        .unwrap_err();
        assert_eq!(reason_of(&err), "appdata_virtualized");
        assert_eq!(detail_of(&err), None);

        let err2 = precheck_with(&f.params(), &f.env(), &f.registry(), || {
            VirtualizationStatus::Indeterminate(IndeterminateReason::RootMismatch)
        })
        .unwrap_err();
        assert_eq!(reason_of(&err2), "virtualization_probe_failed");
        assert_eq!(detail_of(&err2), Some("root_mismatch"));
    }

    #[test]
    fn precheck_refuses_package_digest_mismatch() {
        let f = Fixture::new("precheck-digest");
        let mut params = f.params();
        params["expected_package_digest"] = json!("f".repeat(64));
        let err = precheck_with(&params, &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err), "expected_package_digest_mismatch");
    }

    #[test]
    fn precheck_refuses_package_inside_updates_source() {
        let f = Fixture::new("precheck-in-source");
        let inside = tx::source_stage_dir(&f.data, &f.pkg_digest);
        source_package::copy_and_verify_source_package(&f.ext_pkg, &inside, &f.expected).unwrap();
        let mut params = f.params();
        params["package_path"] = json!(inside.to_string_lossy());
        let err = precheck_with(&params, &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err), "invalid_package_path");
        assert!(inside.exists());
    }

    #[test]
    fn precheck_refuses_newer_data_and_unsupported_source_install() {
        let f = Fixture::new("precheck-schema");
        f.write_schema_file("config", "general.json", 2);
        let err = precheck_with(&f.params(), &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err), "newer_data_on_disk");

        let f2 = Fixture::new("precheck-unsupported");
        let manifest_path = f2.ext_pkg.join("manifest.json");
        let raw = fs::read_to_string(&manifest_path)
            .unwrap()
            .replace("\"source_install\": 1", "\"source_install\": 0");
        fs::write(&manifest_path, raw.as_bytes()).unwrap();
        let digest = sha256::to_hex(&sha256::digest(raw.as_bytes()));
        let mut params = f2.params();
        params["expected_package_digest"] = json!(digest);
        let err2 = precheck_with(&params, &f2.env(), &f2.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err2), "unsupported_source_install");
    }

    #[test]
    fn precheck_refuses_unreadable_schema_and_not_installed() {
        use std::os::windows::fs::OpenOptionsExt;

        let f = Fixture::new("precheck-schema-unreadable");
        f.write_schema_file("config", "general.json", 1);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(f.data.join("config").join("general.json"))
            .unwrap();
        let err = precheck_with(&f.params(), &f.env(), &f.registry(), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err), "disk_schemas_unreadable");
        drop(held);

        let err2 = precheck_with(&f.params(), &f.env(), &FixedRegistry(None), || {
            VirtualizationStatus::NotVirtualized
        })
        .unwrap_err();
        assert_eq!(reason_of(&err2), "not_installed");
    }

    #[test]
    fn swap_locks_enforce_order_and_refuse_when_either_held() {
        let f = Fixture::new("swap-locks");
        let lock = UpdateLock::open(&f.data);

        let staging = lock.acquire_staging_raw(&f.data).unwrap();
        assert_eq!(
            acquire_swap_locks(&f.data).err(),
            Some(SwapLockError::StagingHeld)
        );
        let (code, err) = SwapLockError::StagingHeld.into_rpc_error();
        assert_eq!(code, 5);
        assert_eq!(reason_of(&err), "staging_locked");
        drop(staging);

        let update = lock.acquire_exclusive().unwrap();
        assert_eq!(
            acquire_swap_locks(&f.data).err(),
            Some(SwapLockError::UpdateHeld)
        );
        let (code, err) = SwapLockError::UpdateHeld.into_rpc_error();
        assert_eq!(code, 5);
        assert_eq!(reason_of(&err), "update_in_progress");
        drop(update);

        let shared = lock.acquire_shared().unwrap();
        assert_eq!(
            acquire_swap_locks(&f.data).err(),
            Some(SwapLockError::UpdateHeld)
        );
        drop(shared);

        let held = acquire_swap_locks(&f.data).unwrap();
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        assert_eq!(lock.acquire_shared().err(), Some(LockError::Held));
        assert_eq!(
            lock.acquire_staging_raw(&f.data).err(),
            Some(LockError::Held)
        );
        drop(held);
    }

    #[test]
    fn swap_refuses_when_core_still_running() {
        let f = Fixture::new("swap-running");
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(true),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| panic!("must not spawn"),
            || panic!("must not reacquire"),
            Duration::from_millis(50),
            || false,
            "tx-running",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "core_still_running");
        assert!(!tx::tx_path(&f.data).exists());
    }

    #[test]
    fn swap_refuses_virtualization_and_probe_failure_before_any_side_effect() {
        for (name, phase, status, expected_reason, expected_detail) in [
            (
                "swap-virt-backing-up",
                TxPhase::BackingUp,
                VirtualizationStatus::Virtualized {
                    roaming: true,
                    local: false,
                },
                "appdata_virtualized",
                None,
            ),
            (
                "swap-virt-indeterminate-swapping",
                TxPhase::Swapping,
                VirtualizationStatus::Indeterminate(IndeterminateReason::RootMismatch),
                "virtualization_probe_failed",
                Some("root_mismatch"),
            ),
        ] {
            let f = Fixture::new(name);
            let sentinel_digest = "a".repeat(64);
            let sentinel_dir = tx::source_stage_dir(&f.data, &sentinel_digest);
            write_local_tx(&f, phase, &sentinel_digest, true);
            let sentinel_file = sentinel_dir.join("sentinel");
            fs::write(&sentinel_file, b"keep-sentinel").unwrap();
            let tx_before = fs::read(tx::tx_path(&f.data)).unwrap();
            assert!(!store::state_path(&f.data).exists());

            let locks = acquire_swap_locks(&f.data).unwrap();
            let err = swap_with(
                &f.params(),
                locks,
                &f.env(),
                &f.registry(),
                || Ok(false),
                |_| false,
                || status,
                |_, _, _| panic!("must not call recover_interrupted"),
                |_, _, _| panic!("must not call spawn"),
                || panic!("must not reacquire"),
                Duration::from_millis(50),
                || false,
                "tx-virt",
            )
            .unwrap_err();
            assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
            assert_eq!(reason_of(&err), expected_reason);
            assert_eq!(detail_of(&err), expected_detail);
            assert!(!store::state_path(&f.data).exists());
            assert_eq!(fs::read(&sentinel_file).unwrap(), b"keep-sentinel");
            assert_eq!(fs::read(tx::tx_path(&f.data)).unwrap(), tx_before);
        }
    }

    /// A build that is not the installed one answers, but never writes the installed one's record.
    #[test]
    fn swap_from_outside_the_install_leaves_its_record_alone() {
        let f = Fixture::new("swap-not-installed");
        let swap = || {
            swap_with(
                &f.params(),
                acquire_swap_locks(&f.data).unwrap(),
                &f.env(),
                &FixedRegistry(None),
                || Ok(false),
                |_| false,
                || VirtualizationStatus::NotVirtualized,
                |_, _, _| panic!("must not recover"),
                |_, _, _| panic!("must not spawn"),
                || panic!("must not reacquire"),
                Duration::from_millis(50),
                || false,
                "tx-outside",
            )
            .unwrap_err()
        };
        assert_eq!(reason_of(&swap()), "not_installed");
        assert!(!store::state_path(&f.data).exists());

        store::save(
            &store::state_path(&f.data),
            &store::PersistedState::default(),
        )
        .unwrap();
        let before = fs::read(store::state_path(&f.data)).unwrap();
        assert_eq!(reason_of(&swap()), "not_installed");
        assert_eq!(fs::read(store::state_path(&f.data)).unwrap(), before);
    }

    /// The swap uses the same word as the resident core when the data is newer than the package.
    #[test]
    fn swap_refuses_newer_data_and_records_it() {
        let f = Fixture::new("swap-newer-data");
        f.write_schema_file("config", "general.json", 2);
        let err = swap_with(
            &f.params(),
            acquire_swap_locks(&f.data).unwrap(),
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| panic!("must not spawn"),
            || panic!("must not reacquire"),
            Duration::from_millis(50),
            || false,
            "tx-newer",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "newer_data_on_disk");
        let state = store::load(&store::state_path(&f.data)).unwrap();
        let last = state.last_source_install.unwrap();
        assert_eq!(last.reason.as_deref(), Some("newer_data_on_disk"));
        assert!(!tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
    }

    fn write_local_tx(
        f: &Fixture,
        phase: TxPhase,
        digest: &str,
        with_old_files: bool,
    ) -> Transaction {
        let stage_dir = tx::source_stage_dir(&f.data, digest);
        fs::create_dir_all(&stage_dir).unwrap();
        let new_core = b"new-core-old";
        fs::write(stage_dir.join("powertamer.exe"), new_core).unwrap();
        let old_files = if with_old_files {
            vec![FileRecord {
                path: "powertamer.exe".into(),
                size_bytes: b"old-core".len() as u64,
                sha256: sha256::to_hex(&sha256::digest(b"old-core")),
            }]
        } else {
            Vec::new()
        };
        let record = Transaction {
            schema_version: tx::TX_SCHEMA_VERSION,
            tx_id: "tx-prev".into(),
            channel: TxChannel::Local,
            from_channel: Some("local".into()),
            from_version: "0.1.0-local".into(),
            from_label: "v0.1.0-local".into(),
            to_version: "0.1.0-local".into(),
            to_label: "v0.1.0-local".into(),
            package_digest: Some(digest.to_owned()),
            to_commit: Some(f.expected.commit.clone()),
            source_digest: Some(f.expected.source_digest.clone()),
            // Match `check_install_folder_with_probe` / `final_path` so 8.3 runner `%TEMP%` paths
            // compare equal to the resolved install directory.
            install_dir: install_env::final_path(&f.install).unwrap(),
            staged_dir: stage_dir,
            prev_dir: tx::prev_dir(&f.data),
            supervisor_path: tx::supervisor_exe_path(&f.data),
            config_backup_path: None,
            old_files,
            new_files: vec![FileRecord {
                path: "powertamer.exe".into(),
                size_bytes: new_core.len() as u64,
                sha256: sha256::to_hex(&sha256::digest(new_core)),
            }],
            phase,
            recovery_disposition: RecoveryDisposition::RollBack,
            keep_awake_handoff: false,
        };
        tx::save_tx(&tx::tx_path(&f.data), &record).unwrap();
        record
    }

    #[test]
    fn swap_cleans_staging_and_committed_tx_and_proceeds() {
        for (name, phase, with_old) in [
            ("swap-clean-staging", TxPhase::Staging, false),
            ("swap-clean-committed", TxPhase::Committed, true),
        ] {
            let f = Fixture::new(name);
            let old_digest = "c".repeat(64);
            let old_stage = tx::source_stage_dir(&f.data, &old_digest);
            write_local_tx(&f, phase, &old_digest, with_old);
            let locks = acquire_swap_locks(&f.data).unwrap();
            let res = swap_with(
                &f.params(),
                locks,
                &f.env(),
                &f.registry(),
                || Ok(false),
                |_| false,
                || VirtualizationStatus::NotVirtualized,
                |_, _, _| panic!("must not run interrupted recovery"),
                |prepared, parent_pid, keep_awake| {
                    assert_eq!(parent_pid, std::process::id());
                    assert!(!keep_awake);
                    assert_eq!(prepared.tx.tx_id, "tx-next");
                    assert!(!old_stage.exists());
                    Ok(())
                },
                || panic!("must not reacquire"),
                Duration::from_millis(50),
                || false,
                "tx-next",
            )
            .unwrap();
            assert_eq!(res["status"], "handed_off");
            assert_eq!(res["tx_id"], "tx-next");
            assert_eq!(res["package_digest"], f.pkg_digest);
            assert_eq!(res["version"], "0.1.0-local");
            assert_eq!(res["commit"], f.expected.commit);
            assert!(tx::tx_path(&f.data).exists());
            assert!(tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
            if phase == TxPhase::Staging {
                let state = store::load(&store::state_path(&f.data)).unwrap();
                let last = state.last_source_install.as_ref().unwrap();
                assert_eq!(last.outcome, "failed");
                assert_eq!(last.reason.as_deref(), Some("interrupted_before_swap"));
            }
        }
    }

    #[test]
    fn swap_recovers_and_refuses_on_swapping_verifying_or_rolling_back_tx() {
        for (name, phase) in [
            ("swap-rec-swapping", TxPhase::Swapping),
            ("swap-rec-verifying", TxPhase::Verifying),
            ("swap-rec-rollingback", TxPhase::RollingBack),
        ] {
            let f = Fixture::new(name);
            write_local_tx(&f, phase, &"d".repeat(64), true);
            let mut recovered = false;
            let locks = acquire_swap_locks(&f.data).unwrap();
            let err = swap_with(
                &f.params(),
                locks,
                &f.env(),
                &f.registry(),
                || Ok(false),
                |_| false,
                || VirtualizationStatus::NotVirtualized,
                |record, _, install_dir| {
                    assert_eq!(record.phase, phase);
                    assert_eq!(
                        install_env::normalize_for_compare(install_dir),
                        install_env::normalize_for_compare(
                            &install_env::final_path(&f.install).unwrap()
                        )
                    );
                    recovered = true;
                    Ok(())
                },
                |_, _, _| panic!("must not spawn new swap"),
                || panic!("must not reacquire"),
                Duration::from_millis(50),
                || false,
                "tx-new",
            )
            .unwrap_err();
            assert!(recovered);
            assert_eq!(reason_of(&err), "interrupted_swap_recovery_started");
            assert!(tx::tx_path(&f.data).exists());
        }

        let f = Fixture::new("swap-rec-fail");
        write_local_tx(&f, TxPhase::Swapping, &"e".repeat(64), true);
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| Err("interrupted_swap_recovery_failed"),
            |_, _, _| panic!("must not spawn new swap"),
            || panic!("must not reacquire"),
            Duration::from_millis(50),
            || false,
            "tx-new",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "interrupted_swap_recovery_failed");
        assert!(tx::tx_path(&f.data).exists());
    }

    #[test]
    fn swap_refuses_other_session_active_and_persists_refusal() {
        let f = Fixture::new("swap-other-session");
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| true,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| panic!("must not spawn"),
            || panic!("must not reacquire"),
            Duration::from_millis(50),
            || false,
            "tx-session",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "other_session_active");
        let state = store::load(&store::state_path(&f.data)).unwrap();
        let last = state.last_source_install.as_ref().unwrap();
        assert_eq!(last.outcome, "refused");
        assert_eq!(last.reason.as_deref(), Some("other_session_active"));
        assert!(f.ext_pkg.exists());
    }

    #[test]
    fn swap_cleans_internal_copy_on_not_running_without_touching_external_or_signed_staged() {
        for (failure, reason) in [
            (
                SpawnFailure::NotRunning(io::Error::other("no spawn")),
                "supervisor_spawn_failed",
            ),
            (SpawnFailure::JobNoBreakaway, "job_no_breakaway"),
        ] {
            check_swap_without_supervisor(failure, reason);
        }
    }

    fn check_swap_without_supervisor(failure: SpawnFailure, reason: &str) {
        let f = Fixture::new("swap-not-running");
        let signed_stage = stage::staged_build_dir(&f.data, "0.2.0-dev.9");
        fs::create_dir_all(&signed_stage).unwrap();
        fs::write(signed_stage.join("keep"), b"signed").unwrap();

        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| Err(failure),
            || panic!("must not reacquire"),
            Duration::from_millis(50),
            || false,
            "tx-nospawn",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), reason);
        assert!(!tx::tx_path(&f.data).exists());
        assert!(!tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(f.ext_pkg.exists());
        assert_eq!(fs::read(signed_stage.join("keep")).unwrap(), b"signed");
        assert_eq!(fs::read(&f.exe).unwrap(), b"old-core");
        let state = store::load(&store::state_path(&f.data)).unwrap();
        assert_eq!(
            state
                .last_source_install
                .as_ref()
                .unwrap()
                .reason
                .as_deref(),
            Some(reason)
        );
    }

    #[test]
    fn swap_unresolved_supervisor_lock_held_preserves_tx_and_stage() {
        let f = Fixture::new("swap-unresolved-held");
        let lock = UpdateLock::open(&f.data);
        let mut other_holder: Option<UpdateLease> = None;
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| {
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                ))
            },
            || {
                if other_holder.is_none() {
                    other_holder = Some(lock.acquire_exclusive().unwrap());
                }
                lock.acquire_exclusive()
            },
            Duration::from_millis(50),
            || false,
            "tx-unresolved-held",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "supervisor_unresolved");
        assert!(tx::tx_path(&f.data).exists());
        assert!(tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(!store::state_path(&f.data).exists());
        assert!(f.ext_pkg.exists());
        drop(other_holder);
    }

    #[test]
    fn swap_unresolved_supervisor_session_end_stops_early_and_preserves_tx_and_stage() {
        let f = Fixture::new("swap-unresolved-session-end");
        let lock = UpdateLock::open(&f.data);
        let mut other_holder: Option<UpdateLease> = None;
        let mut attempts = 0usize;
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| {
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                ))
            },
            || {
                attempts += 1;
                if other_holder.is_none() {
                    other_holder = Some(lock.acquire_exclusive().unwrap());
                }
                lock.acquire_exclusive()
            },
            Duration::from_secs(5),
            || true,
            "tx-unresolved-session-end",
        )
        .unwrap_err();
        assert_eq!(attempts, 1);
        assert_eq!(reason_of(&err), "session_end");
        assert!(tx::tx_path(&f.data).exists());
        assert!(tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(!store::state_path(&f.data).exists());
        assert!(f.ext_pkg.exists());
        drop(other_holder);
    }

    #[test]
    fn swap_unresolved_supervisor_reacquired_staging_cleans_up_and_persists_spawn_failed() {
        let f = Fixture::new("swap-unresolved-staging");
        let lock = UpdateLock::open(&f.data);
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| {
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                ))
            },
            || lock.acquire_exclusive(),
            Duration::from_millis(50),
            || false,
            "tx-unresolved-staging",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "supervisor_spawn_failed");
        assert!(!tx::tx_path(&f.data).exists());
        assert!(!tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(f.ext_pkg.exists());
        let state = store::load(&store::state_path(&f.data)).unwrap();
        let last = state.last_source_install.as_ref().unwrap();
        assert_eq!(last.outcome, "refused");
        assert_eq!(last.reason.as_deref(), Some("supervisor_spawn_failed"));
    }

    #[test]
    fn swap_unresolved_supervisor_reacquired_past_staging_returns_journal_unreconciled() {
        let f = Fixture::new("swap-unresolved-swapping");
        let lock = UpdateLock::open(&f.data);
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |prepared, _, _| {
                let mut advanced = prepared.tx.clone();
                advanced.phase = TxPhase::Swapping;
                advanced.old_files = vec![FileRecord {
                    path: "powertamer.exe".into(),
                    size_bytes: b"old-core".len() as u64,
                    sha256: sha256::to_hex(&sha256::digest(b"old-core")),
                }];
                tx::save_tx(&tx::tx_path(&f.data), &advanced).unwrap();
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                ))
            },
            || lock.acquire_exclusive(),
            Duration::from_millis(50),
            || false,
            "tx-unresolved-swapping",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "journal_unreconciled");
        assert!(tx::tx_path(&f.data).exists());
        assert!(tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(!store::state_path(&f.data).exists());
        assert!(f.ext_pkg.exists());
    }

    #[test]
    fn swap_unresolved_supervisor_reacquired_corrupt_tx_returns_journal_unreconciled() {
        let f = Fixture::new("swap-unresolved-corrupt");
        let lock = UpdateLock::open(&f.data);
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| {
                fs::write(tx::tx_path(&f.data), b"{corrupt-json").unwrap();
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                ))
            },
            || lock.acquire_exclusive(),
            Duration::from_millis(50),
            || false,
            "tx-unresolved-corrupt",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "journal_unreconciled");
        assert!(tx::tx_path(&f.data).exists());
        assert!(tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(!store::state_path(&f.data).exists());
        assert!(f.ext_pkg.exists());
    }

    #[test]
    fn swap_refuses_tampered_package_before_handing_off() {
        let f = Fixture::new("swap-tamper");
        // Tamper payload after recording expected_package_digest.
        fs::write(f.ext_pkg.join("powertamer.exe"), b"tampered!").unwrap();
        let locks = acquire_swap_locks(&f.data).unwrap();
        let err = swap_with(
            &f.params(),
            locks,
            &f.env(),
            &f.registry(),
            || Ok(false),
            |_| false,
            || VirtualizationStatus::NotVirtualized,
            |_, _, _| panic!("must not recover"),
            |_, _, _| panic!("must not spawn"),
            || panic!("must not reacquire"),
            Duration::from_millis(50),
            || false,
            "tx-tamper",
        )
        .unwrap_err();
        assert_eq!(reason_of(&err), "checksum_mismatch");
        assert!(!tx::tx_path(&f.data).exists());
        assert!(!tx::source_stage_dir(&f.data, &f.pkg_digest).exists());
        assert!(f.ext_pkg.exists());
    }

    #[test]
    fn readiness_returns_identity_and_snapshot_without_writing_files() {
        let f = Fixture::new("readiness-clean");
        let before_data: Vec<_> = fs::read_dir(&f.data).unwrap().collect();
        let before_install: Vec<_> = fs::read_dir(&f.install).unwrap().collect();
        let result = readiness_with(&f.env(), &f.registry(), |root| {
            assert_eq!(
                install_env::normalize_for_compare(root),
                install_env::normalize_for_compare(&install_env::final_path(&f.install).unwrap())
            );
            Ok(json!({
                "core": {
                    "running": true,
                    "from_install_folder": false,
                    "folder": "C:\\other",
                    "pid": 4242
                },
                "other_session_active": false,
                "can_outlive_caller": true
            }))
        })
        .unwrap();
        assert_eq!(result["source_install_version"], SOURCE_INSTALL_VERSION);
        assert_eq!(result["installed_version"], f.env().running_semver);
        assert_eq!(result["installed_commit"], json!(f.env().running_commit));
        assert_eq!(result["developer_mode"], true);
        assert_eq!(result["core"]["running"], true);
        assert_eq!(result["core"]["from_install_folder"], false);
        assert_eq!(result["core"]["folder"], "C:\\other");
        assert_eq!(result["core"]["pid"], 4242);
        assert_eq!(result["other_session_active"], false);
        assert_eq!(result["can_outlive_caller"], true);
        assert_eq!(fs::read_dir(&f.data).unwrap().count(), before_data.len());
        assert_eq!(
            fs::read_dir(&f.install).unwrap().count(),
            before_install.len()
        );
    }

    #[test]
    fn readiness_refuses_not_installed_without_inspecting() {
        let f = Fixture::new("readiness-not-installed");
        let err = readiness_with(&f.env(), &FixedRegistry(None), |_| {
            panic!("must not inspect when not installed")
        })
        .unwrap_err();
        assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
        assert_eq!(reason_of(&err), "not_installed");
    }
}
