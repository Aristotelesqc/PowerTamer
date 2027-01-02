//! Install admission, zero-gap `UpdateLock` supervisor handoff, bounded keep-awake continuity,
//! readiness verification and guaranteed restart (ADR 0009 §3, ADR 0025 §4, ADR 0034 §§1–4,
//! ADR 0035 §5, ADR 0036 §2).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::check::VerifiedManifest;
use super::install_env::UninstallRegistry;
use super::lock::{UpdateLease, UpdateLock};
use super::machine::{self, BuildRef, Gate, GateInputs, Phase, UpdaterState};
use super::manifest::{UpdateError, valid_sha256};
use super::schemas::DiskSchemas;
use super::semver::SemVer;
use super::source_package::{self, ExpectedSourceIdentity};
use super::stage::{self, VerifyStagedInputs};
use super::store::{self, StoredBuildRef, StoredSourceInstallResult};
use super::tx::{
    self, FileRecord, RecoveryDisposition, SwapError, Transaction, TxChannel, TxPhase,
};
use crate::clock::{Clock, SystemClock};
#[cfg(windows)]
use crate::core::KeepAwakeQuitHook;
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::quit::Outcome;

/// Whether an install was triggered by the user or by Automatic mode (ADR 0025 §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstallPolicy {
    UserConfirmed,
    Automatic,
}

/// Why an install was refused before the swap (ADR 0036 §2).
/// The staged build stays intact and `blocked_by` lists every holding hard gate in ADR order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstallRefusal {
    pub(crate) error: UpdateError,
    pub(crate) blocked_by: Vec<Gate>,
    pub(crate) quit_outcome: Option<Outcome>,
}

/// Pure admission check before taking `update.lock` or stopping the core (ADR 0009 §3, ADR 0036 §2).
/// Never mutates `updater` or discards staged files.
pub(crate) fn admit_install(
    updater: &UpdaterState,
    policy: InstallPolicy,
    gates: GateInputs,
    failed_auto_version: Option<&str>,
) -> Result<BuildRef, InstallRefusal> {
    let holding = machine::blocked_by(gates);
    if updater.phase() != Phase::Staged {
        return Err(InstallRefusal {
            error: UpdateError::InProgress,
            blocked_by: holding,
            quit_outcome: None,
        });
    }
    let Some(target) = updater.target().cloned() else {
        return Err(InstallRefusal {
            error: UpdateError::InProgress,
            blocked_by: holding,
            quit_outcome: None,
        });
    };
    if policy == InstallPolicy::Automatic && failed_auto_version == Some(target.version.as_str()) {
        return Err(InstallRefusal {
            error: UpdateError::RollbackTriggered,
            blocked_by: holding,
            quit_outcome: None,
        });
    }
    admit_gates(policy, gates)?;
    Ok(target)
}

/// The gate rules of each install policy, without the staged-build checks of
/// [`admit_install`]. Also used to re-admit an install with live state once the core is
/// fenced (ADR 0038 §3 Phase 1 step 5).
pub(crate) fn admit_gates(policy: InstallPolicy, gates: GateInputs) -> Result<(), InstallRefusal> {
    let holding = machine::blocked_by(gates);
    let error = match policy {
        InstallPolicy::Automatic if holding.contains(&Gate::OtherSessionActive) => {
            Some(UpdateError::OtherSessionActive)
        }
        InstallPolicy::Automatic if !holding.is_empty() => Some(UpdateError::InProgress),
        InstallPolicy::UserConfirmed if holding.contains(&Gate::OtherSessionActive) => {
            Some(UpdateError::OtherSessionActive)
        }
        InstallPolicy::UserConfirmed
            if holding.contains(&Gate::Lease) || holding.contains(&Gate::DdcJob) =>
        {
            Some(UpdateError::InProgress)
        }
        _ => None,
    };
    match error {
        Some(error) => Err(InstallRefusal {
            error,
            blocked_by: holding,
            quit_outcome: None,
        }),
        None => Ok(()),
    }
}

/// Verified install transaction holding the exclusive `update.lock` lease until the core either
/// aborts cleanly or transfers the lock handle to the known-good supervisor.
pub(crate) struct PreparedInstall {
    #[allow(
        dead_code,
        reason = "Retained for signed install verification callers and tests"
    )]
    pub(crate) verified: Option<VerifiedManifest>,
    pub(crate) tx: Transaction,
    pub(crate) tx_file: PathBuf,
    pub(crate) exclusive_lock: UpdateLease,
}

/// Copies the currently running known-good binary into `updates\supervisor\powertamer.exe`.
/// Never executes the untested staged binary as the rollback supervisor (ADR 0009 §3 step 4).
pub(crate) fn stage_known_good_supervisor(
    current_exe: &Path,
    data_dir: &Path,
) -> io::Result<PathBuf> {
    let dest = tx::supervisor_exe_path(data_dir);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = fs::read(current_exe)?;
    write_atomic_replace_file(&dest, &temp_path_for(&dest), &bytes)?;
    Ok(dest)
}

/// Inputs for [`prepare_install`].
pub(crate) struct PrepareInputs<'a> {
    pub(crate) policy: InstallPolicy,
    pub(crate) gates: GateInputs,
    pub(crate) failed_auto_version: Option<&'a str>,
    pub(crate) current_exe: &'a Path,
    pub(crate) install_dir: &'a Path,
    pub(crate) data_dir: &'a Path,
    pub(crate) from_channel: &'a str,
    pub(crate) from_version: &'a str,
    pub(crate) from_label: &'a str,
    pub(crate) tx_id: &'a str,
    pub(crate) verify_inputs: VerifyStagedInputs<'a>,
}

/// Inputs for [`prepare_source_install_with_exclusive_lock`] (ADR 0044 §1, ADR 0038 §3).
pub(crate) struct SourcePrepareInputs<'a> {
    pub(crate) gates: GateInputs,
    pub(crate) current_exe: &'a Path,
    pub(crate) install_dir: &'a Path,
    pub(crate) data_dir: &'a Path,
    pub(crate) from_channel: &'a str,
    pub(crate) from_version: &'a str,
    pub(crate) from_label: &'a str,
    pub(crate) tx_id: &'a str,
    pub(crate) internal_stage_dir: &'a Path,
    pub(crate) expected: &'a ExpectedSourceIdentity,
    pub(crate) expected_package_digest: &'a str,
}

/// Runtime conditions required before Automatic mode may initiate an unattended restart
/// (ADR 0009 §3 "Opt-in automatic apply").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AutoApplyBaseline {
    pub(crate) session_locked: Option<bool>,
    pub(crate) away_or_drowsy: bool,
    pub(crate) paused_or_disabled_or_yielded: bool,
}

impl AutoApplyBaseline {
    pub(crate) fn is_clean_active(self) -> bool {
        self.session_locked == Some(false)
            && !self.away_or_drowsy
            && !self.paused_or_disabled_or_yielded
    }
}

/// Refuses Automatic apply unless the session is in a clean `Active` baseline.
pub(crate) fn admit_auto_baseline(
    baseline: AutoApplyBaseline,
    gates: GateInputs,
) -> Result<(), InstallRefusal> {
    if baseline.is_clean_active() {
        Ok(())
    } else {
        Err(InstallRefusal {
            error: UpdateError::InProgress,
            blocked_by: machine::blocked_by(gates),
            quit_outcome: None,
        })
    }
}

/// Error returned by [`prepare_install_with_exclusive_lock`], handing the exclusive lease back so
/// Phase 2 can drop it and re-acquire a shared lease cleanly (ADR 0038).
pub(crate) struct PrepareWithLockError {
    pub(crate) refusal: InstallRefusal,
    pub(crate) reason: Option<&'static str>,
    pub(crate) exclusive_lock: UpdateLease,
    pub(crate) tx_written: bool,
}

/// Runs admission, peer-session check, exclusive `update.lock`, staged re-verification,
/// known-good supervisor copy, and initial `update-tx.json` (`Staging`) persistence.
///
/// Any failure leaves `updater` in `Phase::Staged` and staged files intact (ADR 0036 §2).
pub(crate) fn prepare_install(
    updater: &UpdaterState,
    lock: &UpdateLock,
    inputs: PrepareInputs<'_>,
    other_session_check: impl FnOnce(&Path) -> bool,
) -> Result<PreparedInstall, InstallRefusal> {
    let target = admit_install(
        updater,
        inputs.policy,
        inputs.gates,
        inputs.failed_auto_version,
    )?;
    if other_session_check(inputs.install_dir) {
        let mut gates = inputs.gates;
        gates.other_session_active = true;
        return Err(InstallRefusal {
            error: UpdateError::OtherSessionActive,
            blocked_by: machine::blocked_by(gates),
            quit_outcome: None,
        });
    }
    let exclusive_lock = lock.acquire_exclusive().map_err(|err| InstallRefusal {
        error: err.update_error(),
        blocked_by: machine::blocked_by(inputs.gates),
        quit_outcome: None,
    })?;
    let data_dir = inputs.data_dir.to_path_buf();
    prepare_install_with_exclusive_lock(
        &target.version,
        exclusive_lock,
        inputs,
        |_| false,
        stage::verify_staged,
    )
    .map_err(|err| {
        if err.tx_written {
            let _ = fs::remove_file(tx::tx_path(&data_dir));
        }
        err.refusal
    })
}

/// Prepares the install transaction using an already-acquired exclusive `update.lock` lease
/// (shared between [`prepare_install`] and ADR 0038 Phase 2 handoff).
pub(crate) fn prepare_install_with_exclusive_lock(
    target_version: &str,
    exclusive_lock: UpdateLease,
    inputs: PrepareInputs<'_>,
    other_session_check: impl FnOnce(&Path) -> bool,
    verify: impl FnOnce(&Path, &str, VerifyStagedInputs<'_>) -> Result<VerifiedManifest, UpdateError>,
) -> Result<PreparedInstall, PrepareWithLockError> {
    if other_session_check(inputs.install_dir) {
        let mut gates = inputs.gates;
        gates.other_session_active = true;
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::OtherSessionActive,
                blocked_by: machine::blocked_by(gates),
                quit_outcome: None,
            },
            reason: None,
            exclusive_lock,
            tx_written: false,
        });
    }
    if tx::validate_roots(inputs.data_dir, inputs.install_dir).is_err()
        || !matches!(tx::load_tx(inputs.data_dir, inputs.install_dir), Ok(None))
    {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::FileError,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: None,
            exclusive_lock,
            tx_written: false,
        });
    }
    let verified = match verify(inputs.data_dir, target_version, inputs.verify_inputs) {
        Ok(verified) => verified,
        Err(error) => {
            return Err(PrepareWithLockError {
                refusal: InstallRefusal {
                    error,
                    blocked_by: machine::blocked_by(inputs.gates),
                    quit_outcome: None,
                },
                reason: None,
                exclusive_lock,
                tx_written: false,
            });
        }
    };
    let supervisor_path = match stage_known_good_supervisor(inputs.current_exe, inputs.data_dir) {
        Ok(path) => path,
        Err(_) => {
            return Err(PrepareWithLockError {
                refusal: InstallRefusal {
                    error: UpdateError::FileError,
                    blocked_by: machine::blocked_by(inputs.gates),
                    quit_outcome: None,
                },
                reason: None,
                exclusive_lock,
                tx_written: false,
            });
        }
    };
    let new_files: Vec<FileRecord> = verified
        .manifest
        .files
        .iter()
        .map(|file| FileRecord {
            path: file.path.clone(),
            size_bytes: file.size_bytes,
            sha256: file.sha256.clone(),
        })
        .collect();
    let tx_file = tx::tx_path(inputs.data_dir);
    let tx = Transaction {
        schema_version: tx::TX_SCHEMA_VERSION,
        tx_id: inputs.tx_id.to_owned(),
        channel: TxChannel::from(verified.manifest.channel),
        from_channel: Some(inputs.from_channel.to_owned()),
        from_version: inputs.from_version.to_owned(),
        from_label: inputs.from_label.to_owned(),
        to_version: verified.manifest.version.clone(),
        to_label: verified.manifest.label.clone(),
        package_digest: None,
        to_commit: None,
        source_digest: None,
        install_dir: inputs.install_dir.to_path_buf(),
        staged_dir: stage::staged_build_dir(inputs.data_dir, &verified.manifest.version),
        prev_dir: tx::prev_dir(inputs.data_dir),
        supervisor_path,
        config_backup_path: None,
        old_files: Vec::new(),
        new_files,
        phase: TxPhase::Staging,
        recovery_disposition: RecoveryDisposition::RollBack,
        keep_awake_handoff: false,
    };
    if tx::save_tx(&tx_file, &tx).is_err() {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::FileError,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: None,
            exclusive_lock,
            tx_written: true,
        });
    }
    Ok(PreparedInstall {
        verified: Some(verified),
        tx,
        tx_file,
        exclusive_lock,
    })
}

/// Prepares a `local` source-install transaction under an already-acquired exclusive
/// `update.lock` lease (ADR 0038 §3 Phase 2, ADR 0044 §1, ADR 0047 §2).
///
/// Re-verifies the core's internal `updates\source\<package_digest>\` copy, bound
/// `expected_package_digest`, live disk schema ceilings, peer sessions, and transaction
/// cleanliness before staging the known-good supervisor and writing `update-tx.json`
/// (`Staging`).
pub(crate) fn prepare_source_install_with_exclusive_lock(
    exclusive_lock: UpdateLease,
    inputs: SourcePrepareInputs<'_>,
    other_session_check: impl FnOnce(&Path) -> bool,
) -> Result<PreparedInstall, PrepareWithLockError> {
    if other_session_check(inputs.install_dir) {
        let mut gates = inputs.gates;
        gates.other_session_active = true;
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::OtherSessionActive,
                blocked_by: machine::blocked_by(gates),
                quit_outcome: None,
            },
            reason: Some("other_session_active"),
            exclusive_lock,
            tx_written: false,
        });
    }
    if !valid_sha256(inputs.expected_package_digest) {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::ArchiveInvalid,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: Some("invalid_expected_package_digest"),
            exclusive_lock,
            tx_written: false,
        });
    }
    if tx::validate_roots(inputs.data_dir, inputs.install_dir).is_err()
        || !matches!(tx::load_tx(inputs.data_dir, inputs.install_dir), Ok(None))
    {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::FileError,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: Some("tx_in_progress"),
            exclusive_lock,
            tx_written: false,
        });
    }
    let expected_stage = tx::source_stage_dir(inputs.data_dir, inputs.expected_package_digest);
    if super::install_env::normalize_for_compare(inputs.internal_stage_dir)
        != super::install_env::normalize_for_compare(&expected_stage)
    {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::ArchiveInvalid,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: Some("invalid_stage_dir"),
            exclusive_lock,
            tx_written: false,
        });
    }
    let verified =
        match source_package::verify_source_package(inputs.internal_stage_dir, inputs.expected) {
            Ok(verified) => verified,
            Err(err) => {
                return Err(PrepareWithLockError {
                    refusal: InstallRefusal {
                        error: err.update_error(),
                        blocked_by: machine::blocked_by(inputs.gates),
                        quit_outcome: None,
                    },
                    reason: Some(err.reason_code()),
                    exclusive_lock,
                    tx_written: false,
                });
            }
        };
    if verified.package_digest != inputs.expected_package_digest {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::ChecksumMismatch,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: Some("expected_package_digest_mismatch"),
            exclusive_lock,
            tx_written: false,
        });
    }
    let disk_schemas = match DiskSchemas::read(inputs.data_dir) {
        Ok(disk) => disk,
        Err(error) => {
            return Err(PrepareWithLockError {
                refusal: InstallRefusal {
                    error,
                    blocked_by: machine::blocked_by(inputs.gates),
                    quit_outcome: None,
                },
                reason: Some("disk_schemas_unreadable"),
                exclusive_lock,
                tx_written: false,
            });
        }
    };
    if let Err(err) = verified.check_schema_compatibility(&disk_schemas) {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: err.update_error(),
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: Some(err.reason_code()),
            exclusive_lock,
            tx_written: false,
        });
    }
    let supervisor_path = match stage_known_good_supervisor(inputs.current_exe, inputs.data_dir) {
        Ok(path) => path,
        Err(_) => {
            return Err(PrepareWithLockError {
                refusal: InstallRefusal {
                    error: UpdateError::FileError,
                    blocked_by: machine::blocked_by(inputs.gates),
                    quit_outcome: None,
                },
                reason: Some("supervisor_stage_failed"),
                exclusive_lock,
                tx_written: false,
            });
        }
    };
    let new_files: Vec<FileRecord> = verified
        .files
        .iter()
        .map(|file| FileRecord {
            path: file.path.clone(),
            size_bytes: file.size_bytes,
            sha256: file.sha256.clone(),
        })
        .collect();
    let tx_file = tx::tx_path(inputs.data_dir);
    let tx = Transaction {
        schema_version: tx::TX_SCHEMA_VERSION,
        tx_id: inputs.tx_id.to_owned(),
        channel: TxChannel::Local,
        from_channel: Some(inputs.from_channel.to_owned()),
        from_version: inputs.from_version.to_owned(),
        from_label: inputs.from_label.to_owned(),
        to_version: verified.version.clone(),
        to_label: format!("v{}", verified.version),
        package_digest: Some(verified.package_digest),
        to_commit: Some(verified.commit),
        source_digest: Some(verified.source_digest),
        install_dir: inputs.install_dir.to_path_buf(),
        staged_dir: inputs.internal_stage_dir.to_path_buf(),
        prev_dir: tx::prev_dir(inputs.data_dir),
        supervisor_path,
        config_backup_path: None,
        old_files: Vec::new(),
        new_files,
        phase: TxPhase::Staging,
        recovery_disposition: RecoveryDisposition::RollBack,
        keep_awake_handoff: false,
    };
    if tx::save_tx(&tx_file, &tx).is_err() {
        return Err(PrepareWithLockError {
            refusal: InstallRefusal {
                error: UpdateError::FileError,
                blocked_by: machine::blocked_by(inputs.gates),
                quit_outcome: None,
            },
            reason: Some("tx_write_failed"),
            exclusive_lock,
            tx_written: true,
        });
    }
    Ok(PreparedInstall {
        verified: None,
        tx,
        tx_file,
        exclusive_lock,
    })
}

/// Aborts an install before the swap begins (for example after `restoration_not_clean`).
/// Removes the `Staging` marker and releases `update.lock` while keeping signed staged files
/// intact (ADR 0036 §2). For a `local` source install, also removes the core's internal
/// `updates\source\<package_digest>\` copy (ADR 0044 §1).
pub(crate) fn abort_before_swap(prepared: PreparedInstall) {
    tx::cleanup_source_stage_if_local(&prepared.tx);
    let _ = fs::remove_file(&prepared.tx_file);
    drop(prepared.exclusive_lock);
}

/// Why a supervisor handoff failed, and whether this core can prove that no supervisor still runs
/// (ADR 0038 §3). Only a supervisor that never started or has exited lets the core remove
/// `update-tx.json`.
#[derive(Debug)]
pub(crate) enum SpawnFailure {
    /// No supervisor was started, or the one started is proven to have exited.
    NotRunning(io::Error),
    /// No supervisor was started, because the job of this process forbids leaving it. Only
    /// `spawn_supervisor_outside_job` gives this answer.
    JobNoBreakaway,
    /// A supervisor was started, did not ACK, and its exit could not be proven: it may still own
    /// the inherited exclusive `update.lock` and may have read the transaction.
    Unresolved(UnresolvedSupervisor),
}

/// A supervisor whose exit this core could not prove. The process handle is kept until this core
/// exits, so the process is never confused with another one.
#[derive(Debug)]
pub(crate) struct UnresolvedSupervisor {
    /// What made the exit unprovable: `wait_failed`, `terminate_failed` or `exit_wait_timed_out`.
    pub(crate) reason: &'static str,
    #[cfg(windows)]
    pub(crate) child: Option<std::os::windows::io::OwnedHandle>,
}

impl UnresolvedSupervisor {
    #[cfg(test)]
    pub(crate) fn without_handle(reason: &'static str) -> Self {
        Self {
            reason,
            #[cfg(windows)]
            child: None,
        }
    }
}

/// What one wait on an un-ACKed supervisor process returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnackedWait {
    Exited,
    Running,
    Failed,
}

/// Decides from the first wait, the termination attempt and the bounded wait after it whether an
/// un-ACKed supervisor is proven to have exited (ADR 0038 §3). Any doubt is unresolved.
pub(crate) fn unacked_exit(
    first: UnackedWait,
    terminated: bool,
    last: UnackedWait,
) -> Result<(), &'static str> {
    match (first, last) {
        (UnackedWait::Exited, _) | (UnackedWait::Running, UnackedWait::Exited) => Ok(()),
        (UnackedWait::Failed, _) | (UnackedWait::Running, UnackedWait::Failed) => {
            Err("wait_failed")
        }
        (UnackedWait::Running, UnackedWait::Running) if !terminated => Err("terminate_failed"),
        (UnackedWait::Running, UnackedWait::Running) => Err("exit_wait_timed_out"),
    }
}

/// Tracks whether keep-awake should be held transiently by the supervisor (ADR 0009 §3 step 3).
#[derive(Debug, Default)]
pub(crate) struct SupervisorKeepAwakeHook {
    pub(crate) handed_off: bool,
}

#[cfg(windows)]
impl KeepAwakeQuitHook for SupervisorKeepAwakeHook {
    fn on_stop(&mut self, currently_active: bool) {
        self.handed_off = currently_active;
    }

    fn on_refused(&mut self) {
        self.handed_off = false;
    }
}

/// Configuration bounds for the known-good supervisor.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SupervisorConfig {
    pub(crate) parent_exit_timeout: Duration,
    pub(crate) verify_timeout: Duration,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            parent_exit_timeout: Duration::from_secs(15),
            verify_timeout: Duration::from_secs(15),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VerifyResult {
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SupervisorOutcome {
    Committed,
    ParentTimedOut,
    SwapFailedRestarted(UpdateError),
    RolledBackRestarted,
    RollbackFailed,
}

/// Platform operations driven by [`execute_supervisor`], injectable for deterministic tests.
pub(crate) trait SupervisorOps {
    fn wait_parent_exit(&self, parent_pid: u32, timeout: Duration) -> bool;
    fn launch_and_verify(&self, install_dir: &Path, tx_id: &str, timeout: Duration)
    -> VerifyResult;
    fn notify_committed(&self, _tx_id: &str) {}
    /// Closes the commit pipe to signal abort immediately, then waits/terminates the candidate.
    fn abort_candidate(&self) -> bool {
        false
    }
    fn relaunch_previous(&self, install_dir: &Path, rolled_back: bool) -> io::Result<()>;
}

fn utc_now_sec() -> String {
    let now = SystemClock::new().now_utc_rfc3339();
    format!("{}Z", &now[..19])
}

fn source_result_for_tx(
    tx: &Transaction,
    outcome: &str,
    error_code: Option<&str>,
    reason: Option<&str>,
) -> Option<StoredSourceInstallResult> {
    if tx.channel != TxChannel::Local {
        return None;
    }
    Some(StoredSourceInstallResult {
        outcome: outcome.to_owned(),
        version: Some(tx.to_version.clone()),
        commit: tx.to_commit.clone()?,
        source_digest: tx.source_digest.clone()?,
        package_digest: Some(tx.package_digest.clone()?),
        error_code: error_code.map(str::to_owned),
        reason: reason.map(str::to_owned),
        quit_outcome: None,
        completed_at_utc: utc_now_sec(),
    })
}

fn update_state_after_commit(data_dir: &Path, tx: &Transaction) {
    let path = store::state_path(data_dir);
    let Ok(mut persisted) = store::load(&path) else {
        return;
    };
    let previous_channel = tx.from_channel.as_deref().unwrap_or(tx.channel.as_str());
    if matches!(previous_channel, "stable" | "dev") && SemVer::parse(&tx.from_version).is_some() {
        persisted.previous = Some(StoredBuildRef {
            version: tx.from_version.clone(),
            label: tx.from_label.clone(),
            channel: previous_channel.to_owned(),
        });
    } else {
        // ADR 0044 §5: replacing an unsigned build leaves no signed revert target, whether the
        // new build is local or signed.
        persisted.previous = None;
    }
    if tx.channel == TxChannel::Local {
        if persisted.failed_source_digest.as_deref() == tx.package_digest.as_deref() {
            persisted.failed_source_digest = None;
        }
        persisted.last_source_install = source_result_for_tx(tx, "committed", None, None);
    } else {
        persisted.failed_auto_version = None;
    }
    let _ = store::save(&path, &persisted);
}

fn update_state_after_rollback(data_dir: &Path, tx: &Transaction) {
    let path = store::state_path(data_dir);
    let Ok(mut persisted) = store::load(&path) else {
        return;
    };
    if tx.channel == TxChannel::Local {
        // ADR 0044 §1: key failed source builds by digest, never by version, and leave
        // `failed_auto_version` and signed high-water marks untouched.
        persisted.failed_source_digest = tx.package_digest.clone();
        persisted.last_source_install = source_result_for_tx(
            tx,
            "rolled_back",
            Some(UpdateError::RollbackTriggered.code()),
            None,
        );
    } else if SemVer::parse(&tx.to_version).is_some() {
        persisted.failed_auto_version = Some(tx.to_version.clone());
    }
    let _ = store::save(&path, &persisted);
}

pub(crate) fn update_state_after_source_swap_failure(
    data_dir: &Path,
    tx: &Transaction,
    code: UpdateError,
    reason: Option<&str>,
) {
    if tx.channel != TxChannel::Local {
        return;
    }
    let path = store::state_path(data_dir);
    let Ok(mut persisted) = store::load(&path) else {
        return;
    };
    persisted.last_source_install = source_result_for_tx(tx, "failed", Some(code.code()), reason);
    let _ = store::save(&path, &persisted);
}

/// Executes the known-good supervisor lifecycle while holding the inherited exclusive `update.lock`
/// with zero unprotected gap until commit, rollback, or abort.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_supervisor(
    install_dir: &Path,
    data_dir: &Path,
    parent_pid: u32,
    exclusive_lock: UpdateLease,
    keep_awake_handoff: bool,
    config: SupervisorConfig,
    ops: &dyn SupervisorOps,
    registry: &dyn UninstallRegistry,
) -> SupervisorOutcome {
    #[cfg(windows)]
    let mut keep_awake = keep_awake_handoff.then(win32::TemporaryKeepAwake::acquire);
    #[cfg(not(windows))]
    let _ = keep_awake_handoff;

    let tx_file = &tx::tx_path(data_dir);
    let Ok(Some(mut tx)) = tx::load_tx(data_dir, install_dir) else {
        #[cfg(windows)]
        drop(keep_awake.take());
        drop(exclusive_lock);
        return SupervisorOutcome::RollbackFailed;
    };

    if tx.phase != TxPhase::Staging {
        return SupervisorOutcome::RollbackFailed;
    }
    if !ops.wait_parent_exit(parent_pid, config.parent_exit_timeout) {
        update_state_after_source_swap_failure(
            data_dir,
            &tx,
            UpdateError::InProgress,
            Some("parent_exit_timeout"),
        );
        tx::cleanup_source_stage_if_local(&tx);
        let _ = fs::remove_file(tx_file);
        #[cfg(windows)]
        drop(keep_awake.take());
        drop(exclusive_lock);
        return SupervisorOutcome::ParentTimedOut;
    }

    match tx::swap_in(&mut tx, tx_file) {
        Ok(()) => {}
        Err(SwapError::BeforeSwap(code)) | Err(SwapError::RolledBack(code)) => {
            update_state_after_source_swap_failure(data_dir, &tx, code, None);
            tx::cleanup_source_stage_if_local(&tx);
            #[cfg(windows)]
            drop(keep_awake.take());
            drop(exclusive_lock);
            if ops.relaunch_previous(&tx.install_dir, false).is_err() {
                return SupervisorOutcome::RollbackFailed;
            }
            return SupervisorOutcome::SwapFailedRestarted(code);
        }
        Err(SwapError::RollbackFailed(_)) => {
            #[cfg(windows)]
            drop(keep_awake.take());
            drop(exclusive_lock);
            return SupervisorOutcome::RollbackFailed;
        }
    }

    match ops.launch_and_verify(&tx.install_dir, &tx.tx_id, config.verify_timeout) {
        VerifyResult::Ready => {
            tx.phase = TxPhase::Committed;
            if tx::save_tx(tx_file, &tx).is_err() {
                // Keep the exclusive lease while aborting the uncommitted candidate.
                #[cfg(windows)]
                drop(keep_awake.take());
                let exited = ops.abort_candidate();
                if !exited || tx::rollback_to_prev(&mut tx, tx_file).is_err() {
                    drop(exclusive_lock);
                    return SupervisorOutcome::RollbackFailed;
                }
                update_state_after_rollback(data_dir, &tx);
                drop(exclusive_lock);
                return if ops.relaunch_previous(&tx.install_dir, true).is_ok() {
                    SupervisorOutcome::RolledBackRestarted
                } else {
                    SupervisorOutcome::RollbackFailed
                };
            }
            ops.notify_committed(&tx.tx_id);
            update_state_after_commit(data_dir, &tx);
            tx::cleanup_committed(&tx, tx_file);
            #[cfg(windows)]
            drop(keep_awake.take());
            drop(exclusive_lock);
            // ADR 0034 §4: DisplayVersion update is best-effort outside the candidate's lock wait.
            let _ = registry.write_display_version(&tx.to_version);
            SupervisorOutcome::Committed
        }
        VerifyResult::Failed => {
            let rolled_back = tx::rollback_to_prev(&mut tx, tx_file);
            if rolled_back.is_err() {
                #[cfg(windows)]
                drop(keep_awake.take());
                drop(exclusive_lock);
                return SupervisorOutcome::RollbackFailed;
            }
            update_state_after_rollback(data_dir, &tx);
            #[cfg(windows)]
            drop(keep_awake.take());
            // Release exclusive lock before relaunching so the previous core can take it shared.
            drop(exclusive_lock);
            if ops.relaunch_previous(&tx.install_dir, true).is_err() {
                return SupervisorOutcome::RollbackFailed;
            }
            SupervisorOutcome::RolledBackRestarted
        }
    }
}

#[cfg(all(windows, test))]
use win32::RealSupervisorOps;
#[cfg(windows)]
#[allow(unused_imports, reason = "Invoked by the updater service in #354")]
pub(crate) use win32::spawn_supervisor;
#[cfg(windows)]
pub(crate) use win32::spawn_supervisor_outside_job;
#[cfg(all(test, windows))]
pub(crate) use win32::spawn_with_handles;
#[cfg(windows)]
pub(crate) use win32::{run_supervisor_from_args, spawn_recovery};

#[cfg(windows)]
mod win32 {
    use super::{
        PreparedInstall, SpawnFailure, SupervisorConfig, SupervisorOps, SupervisorOutcome,
        UnackedWait, UnresolvedSupervisor, VerifyResult, execute_supervisor, unacked_exit,
    };
    use crate::i18n::{keep_awake_reason, windows_ui_language};
    use crate::keep_awake::PowerRequests;
    use crate::platform::keep_awake::Win32PowerRequests;
    use crate::updater::install_env::HkcuUninstallRegistry;
    use crate::updater::lock::UpdateLease;
    use std::ffi::{OsStr, OsString};
    use std::io::{self, BufRead, BufReader};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::Path;
    use std::process::ExitCode;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, GetLastError, HANDLE, HANDLE_FLAG_INHERIT,
        SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
        DETACHED_PROCESS, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        GetCurrentProcess, InitializeProcThreadAttributeList, OpenProcess,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTF_FORCEOFFFEEDBACK,
        STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute,
        WaitForSingleObject,
    };

    const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

    fn wide_nul(value: &OsStr) -> io::Result<Vec<u16>> {
        let mut units: Vec<u16> = value.encode_wide().collect();
        if units.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "embedded nul in path",
            ));
        }
        units.push(0);
        Ok(units)
    }

    /// Bounded temporary `PowerRequestSystemRequired` hold owned by the supervisor only during
    /// swap/readiness verification (ADR 0009 §3 step 3).
    pub(super) struct TemporaryKeepAwake {
        api: Win32PowerRequests,
        handle: Option<HANDLE>,
    }

    impl TemporaryKeepAwake {
        pub(super) fn acquire() -> Self {
            let mut api = Win32PowerRequests;
            let language = windows_ui_language();
            let reason = keep_awake_reason(language.as_deref(), |_, _| {});
            let handle = api.create(&reason).ok().filter(|&h| {
                if api.set_system_required(&h).is_ok() {
                    true
                } else {
                    let _ = api.close(&h);
                    false
                }
            });
            Self { api, handle }
        }
    }

    impl Drop for TemporaryKeepAwake {
        fn drop(&mut self) {
            if let Some(handle) = self.handle.take() {
                let _ = self.api.clear_system_required(&handle);
                let _ = self.api.close(&handle);
            }
        }
    }

    fn build_unicode_env_block(extra_env: &[(&str, &OsStr)]) -> io::Result<Vec<u16>> {
        let mut entries: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        for &(key, value) in extra_env {
            if key.is_empty() || key.contains(['=', '\0']) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid environment variable name",
                ));
            }
            let key_upper = key.to_ascii_uppercase();
            entries.retain(|(existing, _)| {
                existing
                    .to_str()
                    .is_none_or(|s| s.to_ascii_uppercase() != key_upper)
            });
            entries.push((OsString::from(key), value.to_os_string()));
        }
        entries.sort_by(|(a, _), (b, _)| {
            let a_key = a.to_string_lossy().to_ascii_uppercase();
            let b_key = b.to_string_lossy().to_ascii_uppercase();
            a_key.cmp(&b_key)
        });
        let mut block = Vec::new();
        for (key, value) in entries {
            let mut key_u16: Vec<u16> = key.encode_wide().collect();
            let mut val_u16: Vec<u16> = value.encode_wide().collect();
            if key_u16.contains(&0) || val_u16.contains(&0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "embedded nul in environment variable",
                ));
            }
            block.append(&mut key_u16);
            block.push(b'=' as u16);
            block.append(&mut val_u16);
            block.push(0);
        }
        block.push(0);
        Ok(block)
    }

    /// Spawns a child process inheriting ONLY the single `inherited_handle`.
    /// Clears inheritance on the parent's copy before returning.
    pub(super) fn spawn_with_single_handle(
        exe: &Path,
        command_line: &OsStr,
        cwd: &Path,
        inherited_handle: HANDLE,
        extra_flags: u32,
        extra_env: &[(&str, &OsStr)],
    ) -> io::Result<OwnedHandle> {
        spawn_with_handles(
            exe,
            command_line,
            cwd,
            &mut [inherited_handle],
            extra_flags,
            extra_env,
        )
    }

    pub(crate) fn spawn_with_handles(
        exe: &Path,
        command_line: &OsStr,
        cwd: &Path,
        handles: &mut [HANDLE],
        extra_flags: u32,
        extra_env: &[(&str, &OsStr)],
    ) -> io::Result<OwnedHandle> {
        spawn_child(
            exe,
            command_line,
            cwd,
            handles,
            extra_flags,
            extra_env,
            CallerJob::LeaveIfAllowed,
        )
    }

    /// What to do with the job of this process, which can end every process inside it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum CallerJob {
        /// Start the child inside the job when the job forbids leaving it. A core that someone
        /// uses, a recovery and the first start of a build do better there than not at all.
        LeaveIfAllowed,
        /// Start nothing then.
        MustLeave,
    }

    fn spawn_child(
        exe: &Path,
        command_line: &OsStr,
        cwd: &Path,
        handles: &mut [HANDLE],
        extra_flags: u32,
        extra_env: &[(&str, &OsStr)],
        job: CallerJob,
    ) -> io::Result<OwnedHandle> {
        let image = wide_nul(exe.as_os_str())?;
        let directory = wide_nul(cwd.as_os_str())?;
        let command_template: Vec<u16> = command_line.encode_wide().chain([0]).collect();
        let env_block = if extra_env.is_empty() {
            None
        } else {
            Some(build_unicode_env_block(extra_env)?)
        };
        let env_ptr = env_block
            .as_ref()
            .map_or(null(), |block| block.as_ptr().cast());
        let env_flag = if env_block.is_some() {
            CREATE_UNICODE_ENVIRONMENT
        } else {
            0
        };

        let result = (|| -> io::Result<OwnedHandle> {
            for &handle in handles.iter() {
                // SAFETY: caller holds each handle through process creation.
                if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }
                    == 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            let mut bytes = 0usize;
            // SAFETY: null list queries required byte size for one attribute.
            unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes) };
            let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            let list = storage.as_mut_ptr().cast();
            if bytes == 0
                // SAFETY: pointer-aligned storage spans at least `bytes`.
                || unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut bytes) } == 0
            {
                return Err(io::Error::last_os_error());
            }

            let startup = STARTUPINFOEXW {
                StartupInfo: STARTUPINFOW {
                    cb: size_of::<STARTUPINFOEXW>() as u32,
                    dwFlags: STARTF_FORCEOFFFEEDBACK,
                    ..Default::default()
                },
                lpAttributeList: list,
            };
            let mut info = PROCESS_INFORMATION::default();
            let created = unsafe {
                let updated = UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    handles.as_mut_ptr().cast(),
                    size_of_val(handles),
                    null_mut(),
                    null(),
                ) != 0;
                let mut command = command_template.clone();
                let mut ok = updated
                    && CreateProcessW(
                        image.as_ptr(),
                        command.as_mut_ptr(),
                        null(),
                        null(),
                        1,
                        CREATE_NO_WINDOW
                            | EXTENDED_STARTUPINFO_PRESENT
                            | CREATE_BREAKAWAY_FROM_JOB
                            | env_flag
                            | extra_flags,
                        env_ptr,
                        directory.as_ptr(),
                        &startup.StartupInfo,
                        &mut info,
                    ) != 0;
                if !ok
                    && updated
                    && job == CallerJob::LeaveIfAllowed
                    && GetLastError() == ERROR_ACCESS_DENIED
                {
                    let mut retry_command = command_template.clone();
                    ok = CreateProcessW(
                        image.as_ptr(),
                        retry_command.as_mut_ptr(),
                        null(),
                        null(),
                        1,
                        CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT | env_flag | extra_flags,
                        env_ptr,
                        directory.as_ptr(),
                        &startup.StartupInfo,
                        &mut info,
                    ) != 0;
                }
                let err = if ok { 0 } else { GetLastError() };
                DeleteProcThreadAttributeList(list);
                if ok {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(err as i32))
                }
            };
            created?;
            // SAFETY: CreateProcessW returned ownership of thread and process handles.
            unsafe {
                drop(OwnedHandle::from_raw_handle(info.hThread));
                Ok(OwnedHandle::from_raw_handle(info.hProcess))
            }
        })();

        // Never leave the handle inheritable for any unrelated future child process.
        // SAFETY: clears inherit flag on our handle copy.
        for &handle in handles.iter() {
            // SAFETY: release the temporary inheritance bit on every exit.
            unsafe {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
        result
    }

    fn spawn_detached_no_handles(
        exe: &Path,
        command_line: &OsStr,
        cwd: &Path,
    ) -> io::Result<OwnedHandle> {
        let image = wide_nul(exe.as_os_str())?;
        let directory = wide_nul(cwd.as_os_str())?;
        let command_template: Vec<u16> = command_line.encode_wide().chain([0]).collect();
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_FORCEOFFFEEDBACK,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: valid nul-terminated strings, no inherited handles.
        let ok = unsafe {
            let mut command = command_template.clone();
            let mut ok = CreateProcessW(
                image.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB,
                null(),
                directory.as_ptr(),
                &startup,
                &mut info,
            ) != 0;
            if !ok && GetLastError() == ERROR_ACCESS_DENIED {
                let mut retry_command = command_template.clone();
                ok = CreateProcessW(
                    image.as_ptr(),
                    retry_command.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    CREATE_NO_WINDOW | DETACHED_PROCESS,
                    null(),
                    directory.as_ptr(),
                    &startup,
                    &mut info,
                ) != 0;
            }
            ok
        };
        if !ok {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateProcessW returned ownership of thread and process handles.
        unsafe {
            drop(OwnedHandle::from_raw_handle(info.hThread));
            Ok(OwnedHandle::from_raw_handle(info.hProcess))
        }
    }

    /// Spawns the preserved known-good supervisor with zero-gap inheritance of the exclusive
    /// `update.lock` handle (ADR 0009 §3).
    pub(crate) fn spawn_supervisor(
        prepared: &PreparedInstall,
        parent_pid: u32,
        keep_awake_handoff: bool,
    ) -> Result<(), SpawnFailure> {
        handoff(
            &prepared.tx,
            &prepared.exclusive_lock,
            parent_pid,
            keep_awake_handoff,
            false,
            CallerJob::LeaveIfAllowed,
        )
    }

    /// Same, for a request that a script started: no supervisor inside the script's own job, which
    /// could end it between two file moves. Fails with `JobNoBreakaway` instead, before any
    /// program file moves. An outer job that forbids leaving it goes unseen here, because Windows
    /// then starts the child in that one without an error.
    pub(crate) fn spawn_supervisor_outside_job(
        prepared: &PreparedInstall,
        parent_pid: u32,
        keep_awake_handoff: bool,
    ) -> Result<(), SpawnFailure> {
        handoff(
            &prepared.tx,
            &prepared.exclusive_lock,
            parent_pid,
            keep_awake_handoff,
            false,
            CallerJob::MustLeave,
        )
    }

    /// Starts a supervisor and says when only the job of this process prevented it.
    pub(super) fn start_supervisor(
        exe: &Path,
        command_line: &OsStr,
        cwd: &Path,
        handles: &mut [HANDLE],
        job: CallerJob,
    ) -> Result<OwnedHandle, SpawnFailure> {
        spawn_child(exe, command_line, cwd, handles, 0, &[], job).map_err(|error| {
            let denied = error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32);
            if job == CallerJob::MustLeave && denied && in_a_job() {
                SpawnFailure::JobNoBreakaway
            } else {
                SpawnFailure::NotRunning(error)
            }
        })
    }

    fn in_a_job() -> bool {
        let mut inside = 0;
        // SAFETY: The pseudo-handle needs no closing, and a null job means any job.
        unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut inside) != 0 && inside != 0 }
    }

    pub(crate) fn spawn_recovery(
        tx: &super::Transaction,
        lease: &UpdateLease,
    ) -> Result<(), SpawnFailure> {
        let job = CallerJob::LeaveIfAllowed;
        handoff(tx, lease, std::process::id(), false, true, job)
    }

    fn handoff(
        tx: &super::Transaction,
        lease: &UpdateLease,
        parent_pid: u32,
        keep_awake: bool,
        recover: bool,
        job: CallerJob,
    ) -> Result<(), SpawnFailure> {
        let lock = lease
            .raw_handle()
            .ok_or_else(|| SpawnFailure::NotRunning(io::Error::other("missing lock")))?;
        let (reader, writer) = io::pipe().map_err(SpawnFailure::NotRunning)?;
        // Start the ACK reader before the supervisor, so no failure after the spawn can return
        // without ending it. If the spawn fails, dropping `writer` ends the reader.
        let acked = ack_listener(reader).map_err(SpawnFailure::NotRunning)?;
        let ack = writer.as_raw_handle();
        let exe = &tx.supervisor_path;
        let mut cmd = OsString::from("\"");
        cmd.push(exe);
        cmd.push(format!(
            "\" --update-supervisor --parent-pid {parent_pid} --lock-handle {} --ack-handle {}",
            lock as usize, ack as usize
        ));
        if keep_awake {
            cmd.push(" --keep-awake");
        }
        if recover {
            cmd.push(" --recover");
        }
        let cwd = exe.parent().ok_or_else(|| {
            SpawnFailure::NotRunning(io::Error::other("missing supervisor directory"))
        })?;
        let child = start_supervisor(exe, &cmd, cwd, &mut [lock, ack], job)?;
        drop(writer);
        wait_ack_or_terminate(child, acked, Duration::from_secs(5))
    }

    /// Reads the supervisor's one-byte readiness ACK on its own thread.
    pub(super) fn ack_listener(mut reader: io::PipeReader) -> io::Result<mpsc::Receiver<bool>> {
        use std::io::Read;
        let (send, recv) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let mut byte = [0];
            let _ = send.send(reader.read_exact(&mut byte).is_ok() && byte == [1]);
        })?;
        Ok(recv)
    }

    fn wait_state(code: u32) -> UnackedWait {
        match code {
            WAIT_OBJECT_0 => UnackedWait::Exited,
            WAIT_TIMEOUT => UnackedWait::Running,
            _ => UnackedWait::Failed,
        }
    }

    /// Waits for the ACK; without it, ends the supervisor through its own process handle and
    /// reports whether its exit is proven (ADR 0038 §3). The handle is kept when it is not.
    pub(super) fn wait_ack_or_terminate(
        child: OwnedHandle,
        acked: mpsc::Receiver<bool>,
        timeout: Duration,
    ) -> Result<(), SpawnFailure> {
        if acked.recv_timeout(timeout) == Ok(true) {
            return Ok(());
        }
        let process = child.as_raw_handle();
        // SAFETY: `child` is uniquely owned and was spawned by this caller.
        let (first, terminated, last) = unsafe {
            let first = wait_state(WaitForSingleObject(process, 0));
            if first == UnackedWait::Running {
                let terminated = TerminateProcess(process, 1) != 0;
                (
                    first,
                    terminated,
                    wait_state(WaitForSingleObject(process, 5_000)),
                )
            } else {
                (first, false, first)
            }
        };
        match unacked_exit(first, terminated, last) {
            Ok(()) => Err(SpawnFailure::NotRunning(io::Error::other(
                "supervisor handoff failed",
            ))),
            Err(reason) => Err(SpawnFailure::Unresolved(UnresolvedSupervisor {
                reason,
                child: Some(child),
            })),
        }
    }

    /// Real Windows supervisor operations.
    #[derive(Default)]
    pub(crate) struct RealSupervisorOps {
        candidate: std::cell::RefCell<Option<(OwnedHandle, Option<io::PipeWriter>)>>,
        parent: std::cell::RefCell<Option<OwnedHandle>>,
    }

    impl RealSupervisorOps {
        fn with_parent(parent: OwnedHandle) -> Self {
            Self {
                candidate: std::cell::RefCell::new(None),
                parent: std::cell::RefCell::new(Some(parent)),
            }
        }
    }

    impl SupervisorOps for RealSupervisorOps {
        fn notify_committed(&self, tx_id: &str) {
            use std::io::Write;
            let commit_write = self
                .candidate
                .borrow_mut()
                .as_mut()
                .and_then(|(_, writer)| writer.take());
            if let Some(mut writer) = commit_write {
                let _ = writeln!(writer, "{tx_id}").and_then(|()| writer.flush());
                drop(writer);
            }
        }

        fn abort_candidate(&self) -> bool {
            let Some((child, commit_write)) = self.candidate.borrow_mut().take() else {
                return false;
            };
            // Closing the write end delivers immediate EOF on the candidate's commit_read.
            drop(commit_write);
            // SAFETY: `child` is uniquely owned and was spawned by this supervisor.
            unsafe {
                let wait = WaitForSingleObject(child.as_raw_handle(), 5_000);
                if wait == WAIT_OBJECT_0 {
                    return true;
                }
                if wait == WAIT_TIMEOUT {
                    let _ = TerminateProcess(child.as_raw_handle(), 1);
                    return WaitForSingleObject(child.as_raw_handle(), 5_000) == WAIT_OBJECT_0;
                }
                false
            }
        }

        fn wait_parent_exit(&self, parent_pid: u32, timeout: Duration) -> bool {
            let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
            if let Some(handle) = self.parent.borrow().as_ref() {
                // SAFETY: handle was opened with SYNCHRONIZE access during inherited_lease.
                return unsafe { WaitForSingleObject(handle.as_raw_handle(), ms) == WAIT_OBJECT_0 };
            }
            // SAFETY: requests wait-only access to the exiting parent process.
            let raw = unsafe { OpenProcess(SYNCHRONIZE_ACCESS, 0, parent_pid) };
            if raw.is_null() {
                // SAFETY: GetLastError has no preconditions.
                return unsafe { GetLastError() } == ERROR_INVALID_PARAMETER;
            }
            // SAFETY: OpenProcess returned an owned handle.
            let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
            // SAFETY: handle has SYNCHRONIZE access.
            unsafe { WaitForSingleObject(handle.as_raw_handle(), ms) == WAIT_OBJECT_0 }
        }

        fn launch_and_verify(
            &self,
            install_dir: &Path,
            tx_id: &str,
            timeout: Duration,
        ) -> VerifyResult {
            if tx_id.is_empty()
                || tx_id
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\\' | '\0'))
            {
                return VerifyResult::Failed;
            }
            let exe = install_dir.join("powertamer.exe");
            let Ok((ready_read, ready_write)) = io::pipe() else {
                return VerifyResult::Failed;
            };
            let Ok((commit_read, commit_write)) = io::pipe() else {
                return VerifyResult::Failed;
            };
            let raw_ready_write = ready_write.as_raw_handle();
            let raw_commit_read = commit_read.as_raw_handle();
            let mut cmd = OsString::from("\"");
            cmd.push(&exe);
            cmd.push(format!(
                "\" --background --update-verify {tx_id} --ready-handle {} --commit-handle {}",
                raw_ready_write as usize, raw_commit_read as usize
            ));
            let Ok(child) = spawn_with_handles(
                &exe,
                &cmd,
                install_dir,
                &mut [raw_ready_write, raw_commit_read],
                0,
                &[],
            ) else {
                return VerifyResult::Failed;
            };
            // Drop parent copies so EOF fires immediately if the child exits without signalling.
            drop(ready_write);
            drop(commit_read);

            let (tx, rx) = mpsc::channel();
            let expected = tx_id.to_owned();
            let _reader = std::thread::spawn(move || {
                let mut reader = BufReader::new(ready_read);
                let mut line = String::new();
                let ok = reader
                    .read_line(&mut line)
                    .is_ok_and(|n| n > 0 && line.trim_end() == expected);
                let _ = tx.send(ok);
            });

            let deadline = Instant::now() + timeout;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                match rx.recv_timeout(left.min(Duration::from_millis(50))) {
                    Ok(true) => {
                        // SAFETY: the spawned process is still owned here.
                        if unsafe { WaitForSingleObject(child.as_raw_handle(), 0) } != WAIT_TIMEOUT
                        {
                            break;
                        }
                        self.candidate.replace(Some((child, Some(commit_write))));
                        return VerifyResult::Ready;
                    }
                    Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // SAFETY: checks whether this spawned child already exited.
                        if unsafe { WaitForSingleObject(child.as_raw_handle(), 0) } != WAIT_TIMEOUT
                        {
                            break;
                        }
                    }
                }
            }
            drop(commit_write);
            // Terminate ONLY the child process handle we just spawned, then wait up to 5 s so
            // file locks release before rollback.
            // SAFETY: `child` is owned and was spawned by this function.
            unsafe {
                if WaitForSingleObject(child.as_raw_handle(), 0) == WAIT_TIMEOUT {
                    let _ = TerminateProcess(child.as_raw_handle(), 1);
                    let _ = WaitForSingleObject(child.as_raw_handle(), 5_000);
                }
            }
            VerifyResult::Failed
        }

        fn relaunch_previous(&self, install_dir: &Path, rolled_back: bool) -> io::Result<()> {
            let exe = install_dir.join("powertamer.exe");
            let mut cmd = OsString::from("\"");
            cmd.push(&exe);
            cmd.push("\" --background");
            if rolled_back {
                cmd.push(" --update-rolled-back");
            }
            let _child = spawn_detached_no_handles(&exe, &cmd, install_dir)?;
            Ok(())
        }
    }

    struct SupervisorArgs {
        ack: usize,
        parent_pid: u32,
        lock_handle: usize,
        keep_awake: bool,
        recover: bool,
    }

    fn parse_supervisor_args(args: impl IntoIterator<Item = OsString>) -> Option<SupervisorArgs> {
        let mut args = args.into_iter().skip(2);
        let mut next = |flag: &str| {
            (args.next()? == flag)
                .then(|| args.next()?.to_str()?.parse::<usize>().ok())
                .flatten()
        };
        let parent_pid = u32::try_from(next("--parent-pid")?).ok()?;
        let lock_handle = next("--lock-handle")?;
        let ack = next("--ack-handle")?;
        if parent_pid == 0 || lock_handle == 0 || ack == 0 || ack == lock_handle {
            return None;
        }
        let mut parsed = SupervisorArgs {
            ack,
            parent_pid,
            lock_handle,
            keep_awake: false,
            recover: false,
        };
        match args.next().as_deref().and_then(OsStr::to_str) {
            None => {}
            Some("--keep-awake") => parsed.keep_awake = true,
            Some("--recover") => parsed.recover = true,
            _ => return None,
        }
        args.next().is_none().then_some(parsed)
    }

    fn supervise(parsed: SupervisorArgs) -> Option<SupervisorOutcome> {
        use crate::updater::{lock, startup, tx};
        use std::io::Write;
        let data = crate::paths::default_data_dir().ok()?;
        let root = startup::registered_root(&data)?;
        let exe = root.join("powertamer.exe");
        if !startup::is_current(&tx::supervisor_exe_path(&data)) {
            return None;
        }
        let (exclusive, parent_handle) =
            lock::inherited_lease(parsed.lock_handle, parsed.parent_pid, &exe, &data)?;
        let mut ack = lock::inherited_ready(parsed.ack, &exe)?;
        let record = tx::load_tx(&data, &root).ok()??;
        if parsed.recover {
            if !tx::verified_supervisor(&record)
                || matches!(record.phase, tx::TxPhase::Committed | tx::TxPhase::Staging)
            {
                return None;
            }
        } else if record.phase != tx::TxPhase::Staging
            || record.from_version != crate::build_info::semver()
        {
            return None;
        }
        ack.write_all(&[1]).ok()?;
        drop(ack);
        let config = SupervisorConfig::default();
        let ops = RealSupervisorOps::with_parent(parent_handle);
        if parsed.recover {
            if !ops.wait_parent_exit(parsed.parent_pid, config.parent_exit_timeout) {
                return None;
            }
            let tx::RecoveryOutcome::RolledBack { .. } =
                tx::recover_incomplete_tx(&data, &root).ok()?
            else {
                return None;
            };
            super::update_state_after_rollback(&data, &record);
            drop(exclusive);
            ops.relaunch_previous(&root, true).ok()?;
            return Some(SupervisorOutcome::RolledBackRestarted);
        }
        Some(execute_supervisor(
            &root,
            &data,
            parsed.parent_pid,
            exclusive,
            parsed.keep_awake,
            config,
            &ops,
            &HkcuUninstallRegistry,
        ))
    }

    pub(crate) fn run_supervisor_from_args() -> ExitCode {
        let Some(parsed) = parse_supervisor_args(std::env::args_os()) else {
            return ExitCode::from(2);
        };
        match supervise(parsed) {
            Some(SupervisorOutcome::Committed | SupervisorOutcome::RolledBackRestarted) => {
                ExitCode::SUCCESS
            }
            _ => ExitCode::FAILURE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_proven_exit_lets_the_core_clean_up_after_a_missed_ack() {
        use UnackedWait::{Exited, Failed, Running};
        assert_eq!(unacked_exit(Exited, false, Exited), Ok(()));
        assert_eq!(unacked_exit(Running, true, Exited), Ok(()));
        // It exited on its own although the termination call failed.
        assert_eq!(unacked_exit(Running, false, Exited), Ok(()));
        assert_eq!(unacked_exit(Failed, false, Failed), Err("wait_failed"));
        assert_eq!(unacked_exit(Running, true, Failed), Err("wait_failed"));
        assert_eq!(
            unacked_exit(Running, false, Running),
            Err("terminate_failed")
        );
        assert_eq!(
            unacked_exit(Running, true, Running),
            Err("exit_wait_timed_out")
        );
    }
    use crate::gate::test_support::FakeConfigLock;
    use crate::updater::machine::CheckOutcome;
    use crate::updater::manifest::{Archive, Channel, File, Manifest, SchemaCeilings};
    use crate::updater::sha256;
    use std::cell::RefCell;

    #[derive(Default)]
    struct FakeRegistry {
        display_version: RefCell<Option<String>>,
    }

    impl UninstallRegistry for FakeRegistry {
        fn read_install_location(&self) -> io::Result<Option<String>> {
            Ok(None)
        }

        fn read_display_version(&self) -> io::Result<Option<String>> {
            Ok(self.display_version.borrow().clone())
        }
        fn write_display_version(&self, display_version: &str) -> io::Result<()> {
            *self.display_version.borrow_mut() = Some(display_version.to_owned());
            Ok(())
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-updater-install-{name}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn staged_state(version: &str) -> UpdaterState {
        let mut state = UpdaterState::default();
        state.begin_check().unwrap();
        state
            .finish_check(
                CheckOutcome::Available(BuildRef {
                    version: version.into(),
                    label: format!("v{version}"),
                    channel: "dev".into(),
                }),
                "2026-12-20T00:00:00Z".into(),
            )
            .unwrap();
        state.begin_download(10).unwrap();
        state.record_progress(10).unwrap();
        state.finish_download().unwrap();
        state.finish_verification().unwrap();
        state
    }

    fn file_rec(path: &str, bytes: &[u8]) -> FileRecord {
        FileRecord {
            path: path.into(),
            size_bytes: bytes.len() as u64,
            sha256: sha256::to_hex(&sha256::digest(bytes)),
        }
    }

    #[test]
    fn admit_install_keeps_staged_and_reports_blocked_by_in_adr_order() {
        let state = staged_state("0.2.0-dev.5");
        assert!(admit_install(&state, InstallPolicy::Automatic, GateInputs::CLEAR, None).is_ok());

        // Automatic refuses on each of the five hard gates, keeping Phase::Staged.
        for (gates, expected_error, expected_gate) in [
            (
                GateInputs {
                    lease_active: true,
                    ..GateInputs::CLEAR
                },
                UpdateError::InProgress,
                Gate::Lease,
            ),
            (
                GateInputs {
                    ddc_job_active: true,
                    ..GateInputs::CLEAR
                },
                UpdateError::InProgress,
                Gate::DdcJob,
            ),
            (
                GateInputs {
                    passive_yielded: true,
                    ..GateInputs::CLEAR
                },
                UpdateError::InProgress,
                Gate::PassiveYielded,
            ),
            (
                GateInputs {
                    journal_blocks: true,
                    ..GateInputs::CLEAR
                },
                UpdateError::InProgress,
                Gate::Journal,
            ),
            (
                GateInputs {
                    other_session_active: true,
                    ..GateInputs::CLEAR
                },
                UpdateError::OtherSessionActive,
                Gate::OtherSessionActive,
            ),
        ] {
            let refused = admit_install(&state, InstallPolicy::Automatic, gates, None).unwrap_err();
            assert_eq!(refused.error, expected_error);
            assert_eq!(refused.blocked_by, vec![expected_gate]);
            assert_eq!(state.phase(), Phase::Staged);
        }

        // Automatic refuses a previously rolled-back version.
        let refused = admit_install(
            &state,
            InstallPolicy::Automatic,
            GateInputs::CLEAR,
            Some("0.2.0-dev.5"),
        )
        .unwrap_err();
        assert_eq!(refused.error, UpdateError::RollbackTriggered);
        assert_eq!(state.phase(), Phase::Staged);

        // UserConfirmed refuses OtherSessionActive, Lease, DdcJob; PassiveYielded alone is allowed.
        let other = admit_install(
            &state,
            InstallPolicy::UserConfirmed,
            GateInputs {
                other_session_active: true,
                lease_active: true,
                ..GateInputs::CLEAR
            },
            None,
        )
        .unwrap_err();
        assert_eq!(other.error, UpdateError::OtherSessionActive);
        assert_eq!(
            other.blocked_by,
            vec![Gate::Lease, Gate::OtherSessionActive]
        );

        assert!(
            admit_install(
                &state,
                InstallPolicy::UserConfirmed,
                GateInputs {
                    passive_yielded: true,
                    ..GateInputs::CLEAR
                },
                None,
            )
            .is_ok()
        );

        // abort_before_swap releases lock and deletes Staging tx marker, keeping staged files.
        let dir = TempDir::new("abort");
        let tx_file = tx::tx_path(&dir.0);
        fs::create_dir_all(tx_file.parent().unwrap()).unwrap();
        fs::write(&tx_file, b"{}").unwrap();
        let staged_marker = stage::staged_build_dir(&dir.0, "0.2.0-dev.5").join("manifest.json");
        fs::create_dir_all(staged_marker.parent().unwrap()).unwrap();
        fs::write(&staged_marker, b"keep").unwrap();
        let fake_lock = UpdateLock::new(Box::new(FakeConfigLock::new()));
        let lease = fake_lock.acquire_exclusive().unwrap();
        let manifest = Manifest {
            schema_version: 1,
            channel: Channel::Dev,
            arch: "x64".into(),
            version: "0.2.0-dev.5".into(),
            label: "v0.2.0-dev.5".into(),
            published_at_utc: "2026-12-20T00:00:00Z".into(),
            archive: Archive {
                filename: "a.zip".into(),
                url: "https://github.com/Aristotelesqc/PowerTamer/releases/download/t/a.zip".into(),
                size_bytes: 1,
                sha256: "a".repeat(64),
            },
            files: vec![File {
                path: "powertamer.exe".into(),
                size_bytes: 1,
                sha256: "a".repeat(64),
            }],
            min_supported_upgrade_from: "0.1.0".into(),
            elevated_helper_protocol_version: 1,
            schema_ceilings: SchemaCeilings {
                config: 1,
                journal: 1,
            },
            capabilities: Vec::new(),
        };
        let prepared = PreparedInstall {
            verified: Some(VerifiedManifest {
                manifest,
                raw_json: Vec::new(),
                signature: String::new(),
            }),
            tx: Transaction {
                schema_version: tx::TX_SCHEMA_VERSION,
                tx_id: "tx-abort".into(),
                channel: TxChannel::Dev,
                from_channel: None,
                from_version: "0.2.0-dev.4".into(),
                from_label: "v0.2.0-dev.4".into(),
                to_version: "0.2.0-dev.5".into(),
                to_label: "v0.2.0-dev.5".into(),
                package_digest: None,
                to_commit: None,
                source_digest: None,
                install_dir: dir.0.clone(),
                staged_dir: stage::staged_build_dir(&dir.0, "0.2.0-dev.5"),
                prev_dir: tx::prev_dir(&dir.0),
                supervisor_path: tx::supervisor_exe_path(&dir.0),
                config_backup_path: None,
                old_files: Vec::new(),
                new_files: vec![file_rec("powertamer.exe", b"a")],
                phase: TxPhase::Staging,
                recovery_disposition: RecoveryDisposition::RollBack,
                keep_awake_handoff: false,
            },
            tx_file: tx_file.clone(),
            exclusive_lock: lease,
        };
        abort_before_swap(prepared);
        assert!(!tx_file.exists());
        assert!(staged_marker.exists());
        assert!(fake_lock.acquire_shared().is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn win32_zero_gap_inherited_update_lock_survives_parent_drop() {
        use std::ffi::{OsStr, OsString};
        use std::os::windows::io::AsRawHandle;

        let dir = TempDir::new("zero-gap-lock");
        let lock = UpdateLock::open(&dir.0);
        let exclusive = lock.acquire_exclusive().unwrap();
        let raw_handle = exclusive.raw_handle().unwrap();
        let exe = std::env::current_exe().unwrap();
        let ready = dir.0.join("child-ready");
        let release = dir.0.join("child-release");
        let mut child_cmd = OsString::from("\"");
        child_cmd.push(&exe);
        child_cmd.push("\" --exact updater::install::tests::win32_lock_child_helper --nocapture");
        let handle_env = (raw_handle as usize).to_string();
        let extra_env = [
            ("POWERTAMER_TEST_LOCK_HANDLE", OsStr::new(&handle_env)),
            ("POWERTAMER_TEST_LOCK_READY", ready.as_os_str()),
            ("POWERTAMER_TEST_LOCK_RELEASE", release.as_os_str()),
        ];
        let child =
            win32::spawn_with_single_handle(&exe, &child_cmd, &dir.0, raw_handle, 0, &extra_env)
                .unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ready.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "child did not signal ready"
            );
            std::thread::sleep(Duration::from_millis(20));
        }

        // Drop parent lease BEFORE checking: lock must STILL be held exclusively with zero gap.
        drop(exclusive);
        assert_eq!(
            lock.acquire_shared().err(),
            Some(super::super::lock::LockError::Held)
        );
        assert_eq!(
            lock.acquire_exclusive().err(),
            Some(super::super::lock::LockError::Held)
        );

        fs::write(&release, b"go").unwrap();
        // SAFETY: wait for the spawned child to exit and release its inherited handle.
        unsafe {
            assert_eq!(
                windows_sys::Win32::System::Threading::WaitForSingleObject(
                    child.as_raw_handle(),
                    5_000
                ),
                windows_sys::Win32::Foundation::WAIT_OBJECT_0
            );
        }
        assert!(lock.acquire_shared().is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn win32_lock_child_helper() {
        let Ok(raw) = std::env::var("POWERTAMER_TEST_LOCK_HANDLE") else {
            return;
        };
        let ready = PathBuf::from(std::env::var_os("POWERTAMER_TEST_LOCK_READY").unwrap());
        let release = PathBuf::from(std::env::var_os("POWERTAMER_TEST_LOCK_RELEASE").unwrap());
        let handle = raw.parse::<usize>().unwrap() as windows_sys::Win32::Foundation::HANDLE;
        // SAFETY: parent explicitly transferred this lock handle.
        let lease = unsafe { UpdateLease::from_inherited_handle(handle) };
        fs::write(&ready, b"ready").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !release.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(lease);
    }

    #[cfg(windows)]
    mod win32_supervisor_tests {
        use super::*;
        use std::ffi::OsString;
        use std::io::Write;
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use std::sync::mpsc;

        #[derive(Clone, Copy)]
        enum ChildBehavior {
            Ready,
            Crash,
        }

        struct ScriptedProcessOps {
            behavior: ChildBehavior,
            relaunch_marker: PathBuf,
            relaunched: RefCell<Option<bool>>,
        }

        impl SupervisorOps for ScriptedProcessOps {
            fn wait_parent_exit(&self, parent_pid: u32, timeout: Duration) -> bool {
                RealSupervisorOps::default().wait_parent_exit(parent_pid, timeout)
            }

            fn launch_and_verify(
                &self,
                install_dir: &Path,
                tx_id: &str,
                timeout: Duration,
            ) -> VerifyResult {
                let exe = install_dir.join("powertamer.exe");
                let Ok((read_end, write_end)) = io::pipe() else {
                    return VerifyResult::Failed;
                };
                match self.behavior {
                    ChildBehavior::Ready => {
                        let raw_write = write_end.as_raw_handle();
                        let mut cmd = OsString::from("\"");
                        cmd.push(&exe);
                        cmd.push("\" --exact updater::install::tests::win32_supervisor_tests::verify_child_helper --nocapture");
                        let handle_env = (raw_write as usize).to_string();
                        let extra_env = [
                            ("PT_TEST_VERIFY_TX", std::ffi::OsStr::new(tx_id)),
                            ("PT_TEST_VERIFY_HANDLE", std::ffi::OsStr::new(&handle_env)),
                        ];
                        let spawned = win32::spawn_with_single_handle(
                            &exe,
                            &cmd,
                            install_dir,
                            raw_write,
                            0,
                            &extra_env,
                        );
                        let Ok(_child) = spawned else {
                            return VerifyResult::Failed;
                        };
                        drop(write_end);
                        let (tx, rx) = mpsc::channel();
                        let expected = tx_id.to_owned();
                        let _ = std::thread::spawn(move || {
                            let mut reader = std::io::BufReader::new(read_end);
                            let mut line = String::new();
                            let ok = std::io::BufRead::read_line(&mut reader, &mut line)
                                .is_ok_and(|n| n > 0 && line.trim_end() == expected);
                            let _ = tx.send(ok);
                        });
                        if matches!(rx.recv_timeout(timeout), Ok(true)) {
                            VerifyResult::Ready
                        } else {
                            VerifyResult::Failed
                        }
                    }
                    ChildBehavior::Crash => {
                        drop(read_end);
                        drop(write_end);
                        VerifyResult::Failed
                    }
                }
            }

            fn relaunch_previous(&self, _install_dir: &Path, rolled_back: bool) -> io::Result<()> {
                *self.relaunched.borrow_mut() = Some(rolled_back);
                fs::write(
                    &self.relaunch_marker,
                    if rolled_back {
                        b"rolled_back"
                    } else {
                        b"swap_failed"
                    },
                )
            }
        }

        #[test]
        fn verify_child_helper() {
            let Ok(tx_id) = std::env::var("PT_TEST_VERIFY_TX") else {
                return;
            };
            let raw = std::env::var("PT_TEST_VERIFY_HANDLE")
                .unwrap()
                .parse::<usize>()
                .unwrap() as windows_sys::Win32::Foundation::HANDLE;
            // SAFETY: parent transferred this write pipe end exclusively.
            let mut file = fs::File::from(unsafe { OwnedHandle::from_raw_handle(raw) });
            writeln!(file, "{tx_id}").unwrap();
            let _ = file.flush();
        }

        fn make_fixture(name: &str) -> (TempDir, PathBuf, PathBuf, PathBuf, Transaction) {
            let root = TempDir::new(name);
            let install = root.0.join("install");
            let data = root.0.join("data");
            let staged = stage::staged_build_dir(&data, "0.2.0-dev.2");
            let payload = stage::staged_payload_dir(&staged);
            fs::create_dir_all(&install).unwrap();
            fs::create_dir_all(install.join("journal")).unwrap();
            fs::create_dir_all(&payload).unwrap();
            fs::create_dir_all(payload.join("cli")).unwrap();

            let self_exe = std::env::current_exe().unwrap();
            let v1_bytes = fs::read(&self_exe).unwrap();
            let mut v2_bytes = v1_bytes.clone();
            // Append a benign trailing marker so v1 and v2 have distinct SHA-256 digests while
            // staying valid executable copies of the test binary.
            v2_bytes.extend_from_slice(b"POWERTAMER_V2_MARKER");
            let cli_bytes = b"pwrtmr v2 bytes";

            fs::write(install.join("powertamer.exe"), &v1_bytes).unwrap();
            fs::write(install.join("uninstall.exe"), b"uninstaller").unwrap();
            fs::write(
                install.join("journal").join("session-1.json"),
                b"journal-keep",
            )
            .unwrap();

            fs::write(payload.join("powertamer.exe"), &v2_bytes).unwrap();
            fs::write(payload.join(crate::updater::manifest::CLI_PATH), cli_bytes).unwrap();

            let tx_file = tx::tx_path(&data);
            let tx = Transaction {
                schema_version: tx::TX_SCHEMA_VERSION,
                tx_id: format!("tx-{name}"),
                channel: TxChannel::Dev,
                from_channel: None,
                from_version: "0.2.0-dev.1".into(),
                from_label: "v0.2.0-dev.1".into(),
                to_version: "0.2.0-dev.2".into(),
                to_label: "v0.2.0-dev.2".into(),
                package_digest: None,
                to_commit: None,
                source_digest: None,
                install_dir: install.clone(),
                staged_dir: staged,
                prev_dir: tx::prev_dir(&data),
                supervisor_path: tx::supervisor_exe_path(&data),
                config_backup_path: None,
                old_files: Vec::new(),
                new_files: vec![
                    file_rec("powertamer.exe", &v2_bytes),
                    file_rec(crate::updater::manifest::CLI_PATH, cli_bytes),
                ],
                phase: TxPhase::Staging,
                recovery_disposition: RecoveryDisposition::RollBack,
                keep_awake_handoff: false,
            };
            tx::save_tx(&tx_file, &tx).unwrap();
            (root, install, data, tx_file, tx)
        }

        fn exited_parent_pid() -> u32 {
            let mut child = std::process::Command::new("cmd")
                .args(["/C", "exit", "0"])
                .spawn()
                .unwrap();
            let pid = child.id();
            let _ = child.wait();
            pid
        }

        #[test]
        fn win32_supervisor_nominal_swap_commits_updates_registry_and_records_previous() {
            let (_root, install, data, tx_file, tx) = make_fixture("sup-commit");
            let v2_expected = tx.new_files[0].sha256.clone();
            let lock = UpdateLock::open(&data);
            let exclusive = lock.acquire_exclusive().unwrap();
            let reg = FakeRegistry::default();
            let ops = ScriptedProcessOps {
                behavior: ChildBehavior::Ready,
                relaunch_marker: data.join("relaunch"),
                relaunched: RefCell::new(None),
            };
            let outcome = execute_supervisor(
                &tx.install_dir,
                &data,
                exited_parent_pid(),
                exclusive,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &ops,
                &reg,
            );
            assert_eq!(outcome, SupervisorOutcome::Committed);
            assert_eq!(
                sha256::file_size_and_sha256(&install.join("powertamer.exe"))
                    .unwrap()
                    .1,
                v2_expected
            );
            assert!(install.join(crate::updater::manifest::CLI_PATH).is_file());
            assert_eq!(reg.display_version.borrow().as_deref(), Some("0.2.0-dev.2"));
            let state = store::load(&store::state_path(&data)).unwrap();
            assert_eq!(
                state.previous,
                Some(StoredBuildRef {
                    version: "0.2.0-dev.1".into(),
                    label: "v0.2.0-dev.1".into(),
                    channel: "dev".into(),
                })
            );
            assert_eq!(state.failed_auto_version, None);
            assert!(!tx_file.exists());
            assert!(!tx.prev_dir.exists());
            assert!(!tx.staged_dir.exists());
            assert_eq!(
                fs::read(install.join("uninstall.exe")).unwrap(),
                b"uninstaller"
            );
            assert_eq!(
                fs::read(install.join("journal").join("session-1.json")).unwrap(),
                b"journal-keep"
            );
            assert!(lock.acquire_shared().is_ok());
        }

        #[test]
        fn win32_supervisor_commit_notifies_and_cleans_up_before_unlock() {
            struct CommitOrderOps {
                data: PathBuf,
                install: PathBuf,
                notified: RefCell<Option<String>>,
            }
            impl SupervisorOps for CommitOrderOps {
                fn wait_parent_exit(&self, parent_pid: u32, timeout: Duration) -> bool {
                    RealSupervisorOps::default().wait_parent_exit(parent_pid, timeout)
                }
                fn launch_and_verify(
                    &self,
                    _install_dir: &Path,
                    _tx_id: &str,
                    _timeout: Duration,
                ) -> VerifyResult {
                    VerifyResult::Ready
                }
                fn notify_committed(&self, tx_id: &str) {
                    let receipt = tx::load_tx(&self.data, &self.install).unwrap().unwrap();
                    assert_eq!(receipt.phase, TxPhase::Committed);
                    assert_eq!(receipt.tx_id, tx_id);
                    // Exclusive lock must still be held when notifying the candidate.
                    assert_eq!(
                        UpdateLock::open(&self.data).acquire_shared().err(),
                        Some(crate::updater::lock::LockError::Held)
                    );
                    *self.notified.borrow_mut() = Some(tx_id.to_owned());
                }
                fn relaunch_previous(
                    &self,
                    _install_dir: &Path,
                    _rolled_back: bool,
                ) -> io::Result<()> {
                    panic!("must not relaunch previous on commit");
                }
            }
            struct PostUnlockRegistry {
                data: PathBuf,
                tx_file: PathBuf,
                display_version: RefCell<Option<String>>,
            }
            impl UninstallRegistry for PostUnlockRegistry {
                fn read_install_location(&self) -> io::Result<Option<String>> {
                    Ok(None)
                }
                fn read_display_version(&self) -> io::Result<Option<String>> {
                    Ok(self.display_version.borrow().clone())
                }
                fn write_display_version(&self, display_version: &str) -> io::Result<()> {
                    // DisplayVersion write happens after cleanup and lock release.
                    assert!(!self.tx_file.exists());
                    assert!(UpdateLock::open(&self.data).acquire_shared().is_ok());
                    *self.display_version.borrow_mut() = Some(display_version.to_owned());
                    Ok(())
                }
            }

            let (_root, install, data, tx_file, tx) = make_fixture("sup-commit-order");
            let lock = UpdateLock::open(&data);
            let exclusive = lock.acquire_exclusive().unwrap();
            let ops = CommitOrderOps {
                data: data.clone(),
                install: install.clone(),
                notified: RefCell::new(None),
            };
            let reg = PostUnlockRegistry {
                data: data.clone(),
                tx_file: tx_file.clone(),
                display_version: RefCell::new(None),
            };
            let outcome = execute_supervisor(
                &tx.install_dir,
                &data,
                exited_parent_pid(),
                exclusive,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &ops,
                &reg,
            );
            assert_eq!(outcome, SupervisorOutcome::Committed);
            assert_eq!(ops.notified.borrow().as_deref(), Some(tx.tx_id.as_str()));
            assert_eq!(reg.display_version.borrow().as_deref(), Some("0.2.0-dev.2"));
            assert!(!tx_file.exists());
            assert!(!tx.prev_dir.exists());
            assert!(!tx.staged_dir.exists());
            // A concurrent ordinary launch arriving right after unlock sees no update-tx.json.
            let _shared = lock.acquire_shared().unwrap();
            assert!(!tx_file.try_exists().unwrap());
        }

        /// Runs itself three times: the test, a caller inside a job, and the child of this one.
        #[test]
        fn a_supervisor_stays_outside_a_job_that_forbids_leaving_it_only_on_request() {
            use std::io::{BufRead, BufReader};
            use std::process::{Command, Stdio};
            use windows_sys::Win32::System::JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, SetInformationJobObject,
            };
            const NAME: &str = "updater::install::tests::win32_supervisor_tests::\
                a_supervisor_stays_outside_a_job_that_forbids_leaving_it_only_on_request";
            const CALLER: &str = "POWERTAMER_TEST_JOB_CALLER";
            let exe = std::env::current_exe().unwrap();
            let here = exe.parent().unwrap();

            if std::env::var_os(CALLER).is_some() {
                // Wait until the test has put this process in its job.
                io::stdin().read_line(&mut String::new()).unwrap();
                // The child matches no test, so it ends at once.
                let mut command = OsString::from("\"");
                command.push(&exe);
                command.push("\" --exact no-such-test");
                for (name, job) in [
                    ("must_leave", win32::CallerJob::MustLeave),
                    ("leave_if_allowed", win32::CallerJob::LeaveIfAllowed),
                ] {
                    let (_reader, writer) = io::pipe().unwrap();
                    let handles = &mut [writer.as_raw_handle()];
                    let result = match win32::start_supervisor(&exe, &command, here, handles, job) {
                        Ok(_) => "started".to_owned(),
                        Err(failure) => format!("{failure:?}"),
                    };
                    println!("\nresult={name}:{result}");
                }
                return;
            }

            for (limits, must_leave) in [
                (JOB_OBJECT_LIMIT_BREAKAWAY_OK, "started"),
                (0, "JobNoBreakaway"),
            ] {
                // SAFETY: Null arguments make a private job, and its owned handle closes it.
                let job = unsafe {
                    let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                    assert!(!job.is_null());
                    OwnedHandle::from_raw_handle(job)
                };
                let mut information = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                information.BasicLimitInformation.LimitFlags =
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | limits;
                let mut caller = Command::new(&exe)
                    .args(["--exact", NAME, "--nocapture"])
                    .env(CALLER, "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                // SAFETY: The structure and both owned handles outlive these calls.
                unsafe {
                    assert!(
                        SetInformationJobObject(
                            job.as_raw_handle(),
                            JobObjectExtendedLimitInformation,
                            (&raw const information).cast(),
                            size_of_val(&information) as u32,
                        ) != 0
                    );
                    assert!(
                        AssignProcessToJobObject(job.as_raw_handle(), caller.as_raw_handle()) != 0
                    );
                }
                writeln!(caller.stdin.as_mut().unwrap()).unwrap();
                let results: Vec<String> = BufReader::new(caller.stdout.take().unwrap())
                    .lines()
                    .filter_map(|line| line.unwrap().strip_prefix("result=").map(str::to_owned))
                    .collect();
                assert!(caller.wait().unwrap().success());
                assert_eq!(
                    results,
                    [
                        format!("must_leave:{must_leave}"),
                        "leave_if_allowed:started".to_owned(),
                    ]
                );
            }
        }

        #[test]
        fn win32_handoff_timeout_terminates_stalled_child() {
            use std::ffi::OsStr;
            let dir = TempDir::new("handoff-timeout");
            let lock = UpdateLock::open(&dir.0);
            let exclusive = lock.acquire_exclusive().unwrap();
            let raw_lock = exclusive.raw_handle().unwrap();
            let (reader, writer) = io::pipe().unwrap();
            let raw_ack = writer.as_raw_handle();
            let ready = dir.0.join("stalled-ready");
            let exe = std::env::current_exe().unwrap();
            let mut cmd = OsString::from("\"");
            cmd.push(&exe);
            cmd.push("\" --exact updater::install::tests::win32_supervisor_tests::win32_handoff_timeout_child --nocapture");
            let lock_env = (raw_lock as usize).to_string();
            let ack_env = (raw_ack as usize).to_string();
            let extra_env = [
                ("POWERTAMER_TEST_HANDOFF_TIMEOUT_HOLD", OsStr::new("1")),
                (
                    "POWERTAMER_TEST_HANDOFF_TIMEOUT_LOCK",
                    OsStr::new(&lock_env),
                ),
                ("POWERTAMER_TEST_HANDOFF_TIMEOUT_ACK", OsStr::new(&ack_env)),
                ("POWERTAMER_TEST_HANDOFF_TIMEOUT_READY", ready.as_os_str()),
            ];
            let child = win32::spawn_with_handles(
                &exe,
                &cmd,
                &dir.0,
                &mut [raw_lock, raw_ack],
                0,
                &extra_env,
            )
            .unwrap();
            drop(writer);
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !ready.exists() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "stalled handoff child did not start"
                );
                std::thread::sleep(Duration::from_millis(15));
            }
            // The stalled child is ended through its own handle and its exit is proven, so the
            // caller may clean up (ADR 0038 §3).
            assert!(matches!(
                win32::wait_ack_or_terminate(
                    child,
                    win32::ack_listener(reader).unwrap(),
                    Duration::from_millis(300)
                ),
                Err(SpawnFailure::NotRunning(_))
            ));
            drop(exclusive);
            assert!(lock.acquire_shared().is_ok());
        }

        #[test]
        fn win32_handoff_timeout_child() {
            if std::env::var_os("POWERTAMER_TEST_HANDOFF_TIMEOUT_HOLD").is_none() {
                return;
            }
            let raw_lock = std::env::var("POWERTAMER_TEST_HANDOFF_TIMEOUT_LOCK")
                .unwrap()
                .parse::<usize>()
                .unwrap() as windows_sys::Win32::Foundation::HANDLE;
            let raw_ack = std::env::var("POWERTAMER_TEST_HANDOFF_TIMEOUT_ACK")
                .unwrap()
                .parse::<usize>()
                .unwrap() as windows_sys::Win32::Foundation::HANDLE;
            let ready =
                PathBuf::from(std::env::var_os("POWERTAMER_TEST_HANDOFF_TIMEOUT_READY").unwrap());
            // SAFETY: parent transferred both handles exclusively to this child.
            let _lease = unsafe { UpdateLease::from_inherited_handle(raw_lock) };
            let _ack = unsafe { OwnedHandle::from_raw_handle(raw_ack) };
            fs::write(&ready, b"holding").unwrap();
            // Intentionally stall without writing ack so the parent times out and terminates us.
            std::thread::sleep(Duration::from_secs(15));
        }

        #[test]
        fn win32_supervisor_failed_readiness_rolls_back_and_restarts_previous() {
            let (_root, install, data, tx_file, tx) = make_fixture("sup-rollback");
            let v1_expected = sha256::file_size_and_sha256(&install.join("powertamer.exe"))
                .unwrap()
                .1;
            let lock = UpdateLock::open(&data);
            let exclusive = lock.acquire_exclusive().unwrap();
            let reg = FakeRegistry::default();
            let ops = ScriptedProcessOps {
                behavior: ChildBehavior::Crash,
                relaunch_marker: data.join("relaunch"),
                relaunched: RefCell::new(None),
            };
            let outcome = execute_supervisor(
                &tx.install_dir,
                &data,
                exited_parent_pid(),
                exclusive,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &ops,
                &reg,
            );
            assert_eq!(outcome, SupervisorOutcome::RolledBackRestarted);
            assert_eq!(
                sha256::file_size_and_sha256(&install.join("powertamer.exe"))
                    .unwrap()
                    .1,
                v1_expected
            );
            assert!(!install.join("cli").exists());
            assert_eq!(*reg.display_version.borrow(), None);
            let state = store::load(&store::state_path(&data)).unwrap();
            assert_eq!(state.failed_auto_version.as_deref(), Some("0.2.0-dev.2"));
            assert_eq!(*ops.relaunched.borrow(), Some(true));
            assert!(!tx_file.exists());
            assert!(!tx.prev_dir.exists());
            assert_eq!(
                fs::read(install.join("journal").join("session-1.json")).unwrap(),
                b"journal-keep"
            );
            assert!(lock.acquire_shared().is_ok());
        }

        #[test]
        fn win32_supervisor_swap_failure_restarts_previous() {
            let (_root, install, data, _tx_file, tx) = make_fixture("sup-swap-fail");
            let v1_expected = sha256::file_size_and_sha256(&install.join("powertamer.exe"))
                .unwrap()
                .1;
            // Corrupt staged CLI binary so swap fails and rolls back.
            fs::write(
                stage::staged_payload_dir(&tx.staged_dir).join(crate::updater::manifest::CLI_PATH),
                b"corrupted",
            )
            .unwrap();
            let lock = UpdateLock::open(&data);
            let exclusive = lock.acquire_exclusive().unwrap();
            let reg = FakeRegistry::default();
            let ops = ScriptedProcessOps {
                behavior: ChildBehavior::Ready,
                relaunch_marker: data.join("relaunch"),
                relaunched: RefCell::new(None),
            };
            let outcome = execute_supervisor(
                &tx.install_dir,
                &data,
                exited_parent_pid(),
                exclusive,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &ops,
                &reg,
            );
            assert_eq!(
                outcome,
                SupervisorOutcome::SwapFailedRestarted(UpdateError::ChecksumMismatch)
            );
            assert_eq!(
                sha256::file_size_and_sha256(&install.join("powertamer.exe"))
                    .unwrap()
                    .1,
                v1_expected
            );
            assert_eq!(*ops.relaunched.borrow(), Some(false));
            assert!(lock.acquire_shared().is_ok());
        }

        #[test]
        fn win32_supervisor_commit_save_tx_failure_preserves_prev_dir() {
            struct SabotageTxFileOps {
                tx_file: PathBuf,
            }
            impl SupervisorOps for SabotageTxFileOps {
                fn wait_parent_exit(&self, parent_pid: u32, timeout: Duration) -> bool {
                    RealSupervisorOps::default().wait_parent_exit(parent_pid, timeout)
                }
                fn launch_and_verify(
                    &self,
                    _install_dir: &Path,
                    _tx_id: &str,
                    _timeout: Duration,
                ) -> VerifyResult {
                    // Replace tx_file with a directory so persisting TxPhase::Committed fails.
                    let _ = fs::remove_file(&self.tx_file);
                    fs::create_dir(&self.tx_file).unwrap();
                    VerifyResult::Ready
                }
                fn relaunch_previous(
                    &self,
                    _install_dir: &Path,
                    _rolled_back: bool,
                ) -> io::Result<()> {
                    panic!("must not relaunch previous after Ready when commit save fails");
                }
            }

            let (_root, _install, data, tx_file, tx) = make_fixture("sup-commit-save-fail");
            let lock = UpdateLock::open(&data);
            let exclusive = lock.acquire_exclusive().unwrap();
            let reg = FakeRegistry::default();
            let ops = SabotageTxFileOps {
                tx_file: tx_file.clone(),
            };
            let outcome = execute_supervisor(
                &tx.install_dir,
                &data,
                exited_parent_pid(),
                exclusive,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &ops,
                &reg,
            );
            assert_eq!(outcome, SupervisorOutcome::RollbackFailed);
            assert!(tx.prev_dir.is_dir());
            assert!(tx.staged_dir.is_dir());
            assert_eq!(*reg.display_version.borrow(), None);
            assert!(lock.acquire_shared().is_ok());
            // Clean up directory created in place of tx_file so TempDir drops cleanly.
            let _ = fs::remove_dir(&tx_file);
        }

        #[test]
        fn source_prepare_and_supervisor_commit_and_rollback_keep_signed_state_separate() {
            struct FixedVerifyOps(VerifyResult);
            impl SupervisorOps for FixedVerifyOps {
                fn wait_parent_exit(&self, _pid: u32, _timeout: Duration) -> bool {
                    true
                }
                fn launch_and_verify(
                    &self,
                    _install_dir: &Path,
                    _tx_id: &str,
                    _timeout: Duration,
                ) -> VerifyResult {
                    self.0
                }
                fn relaunch_previous(
                    &self,
                    _install_dir: &Path,
                    _rolled_back: bool,
                ) -> io::Result<()> {
                    Ok(())
                }
            }

            let root = TempDir::new("src-sup-commit");
            let install = root.0.join("install");
            let data = root.0.join("data");
            let signed_stage = stage::staged_build_dir(&data, "0.2.0-dev.9");
            fs::create_dir_all(&install).unwrap();
            fs::create_dir_all(&signed_stage).unwrap();
            fs::write(install.join("powertamer.exe"), b"old-core").unwrap();
            fs::write(signed_stage.join("keep"), b"signed").unwrap();

            // Seed signed high-water mark and failed_auto_version to prove source installs never touch them.
            let mut initial_state = store::PersistedState::default();
            initial_state.failed_auto_version = Some("0.2.0-dev.8".into());
            let dev_manifest: crate::updater::manifest::Manifest = serde_json::from_str(&format!(
                r#"{{"schema_version":1,"channel":"dev","arch":"x64","version":"0.2.0-dev.7","label":"v0.2.0-dev.7","published_at_utc":"2026-12-20T00:00:00Z","archive":{{"filename":"a.zip","url":"https://github.com/Aristotelesqc/PowerTamer/releases/download/t/a.zip","size_bytes":1,"sha256":"{h}"}},"files":[{{"path":"powertamer.exe","size_bytes":1,"sha256":"{h}"}}],"min_supported_upgrade_from":"0.1.0","elevated_helper_protocol_version":1,"schema_ceilings":{{"config":1,"journal":1}}}}"#,
                h = "a".repeat(64)
            ))
            .unwrap();
            initial_state.accept(&dev_manifest);
            store::save(&store::state_path(&data), &initial_state).unwrap();

            let commit = "1111111111111111111111111111111111111111";
            let source_digest = "2".repeat(64);
            let ext_pkg = root.0.join("external-pkg");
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
            let internal_stage = tx::source_stage_dir(&data, &pkg_digest);
            source_package::copy_and_verify_source_package(&ext_pkg, &internal_stage, &expected)
                .unwrap();

            let lock = UpdateLock::open(&data);
            let exclusive = lock.acquire_exclusive().unwrap();
            let exe = install.join("powertamer.exe");
            let prepared = prepare_source_install_with_exclusive_lock(
                exclusive,
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "dev",
                    from_version: "0.2.0-dev.5+abcdef0",
                    from_label: "v0.2.0-dev.5",
                    tx_id: "src-commit-1",
                    internal_stage_dir: &internal_stage,
                    expected: &expected,
                    expected_package_digest: &pkg_digest,
                },
                |_| false,
            )
            .ok()
            .expect("source prepare must succeed");

            let reg = FakeRegistry::default();
            let outcome = execute_supervisor(
                &install,
                &data,
                exited_parent_pid(),
                prepared.exclusive_lock,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &FixedVerifyOps(VerifyResult::Ready),
                &reg,
            );
            assert_eq!(outcome, SupervisorOutcome::Committed);
            assert_eq!(reg.display_version.borrow().as_deref(), Some("0.1.0-local"));
            assert!(!internal_stage.exists());
            assert!(
                ext_pkg.is_dir(),
                "caller external package must never be deleted"
            );
            assert!(signed_stage.join("keep").exists());

            let after_commit = store::load(&store::state_path(&data)).unwrap();
            assert_eq!(
                after_commit.previous,
                Some(StoredBuildRef {
                    version: "0.2.0-dev.5+abcdef0".into(),
                    label: "v0.2.0-dev.5".into(),
                    channel: "dev".into(),
                })
            );
            assert_eq!(
                after_commit.failed_auto_version.as_deref(),
                Some("0.2.0-dev.8")
            );
            assert_eq!(
                after_commit
                    .channel(crate::updater::manifest::Channel::Dev)
                    .highest_accepted_version
                    .as_deref(),
                Some("0.2.0-dev.7")
            );
            assert_eq!(
                after_commit
                    .last_source_install
                    .as_ref()
                    .map(|r| r.outcome.as_str()),
                Some("committed")
            );

            // Second source build sharing the exact same `0.1.0-local` version rolls back and
            // records `failed_source_digest` without touching `failed_auto_version`. Replacing
            // a `local` build clears `previous` on commit (ADR 0044 §5).
            let ext_pkg2 = root.0.join("external-pkg-2");
            let (expected2, pkg_digest2) = source_package::write_test_package(
                &ext_pkg2,
                "0.1.0-local",
                "3333333333333333333333333333333333333333",
                &"4".repeat(64),
                b"bad-core-2",
                b"bad-ui-2",
                b"bad-cli-2",
                1,
                1,
            );
            let internal_stage2 = tx::source_stage_dir(&data, &pkg_digest2);
            source_package::copy_and_verify_source_package(&ext_pkg2, &internal_stage2, &expected2)
                .unwrap();
            let exclusive2 = lock.acquire_exclusive().unwrap();
            let prepared2 = prepare_source_install_with_exclusive_lock(
                exclusive2,
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-rollback-2",
                    internal_stage_dir: &internal_stage2,
                    expected: &expected2,
                    expected_package_digest: &pkg_digest2,
                },
                |_| false,
            )
            .ok()
            .expect("second source prepare must succeed");
            let outcome2 = execute_supervisor(
                &install,
                &data,
                exited_parent_pid(),
                prepared2.exclusive_lock,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &FixedVerifyOps(VerifyResult::Failed),
                &reg,
            );
            assert_eq!(outcome2, SupervisorOutcome::RolledBackRestarted);
            assert!(!internal_stage2.exists());
            assert!(ext_pkg2.is_dir());
            assert!(signed_stage.join("keep").exists());

            let after_rollback = store::load(&store::state_path(&data)).unwrap();
            assert_eq!(
                after_rollback.failed_source_digest.as_deref(),
                Some(pkg_digest2.as_str())
            );
            assert_eq!(
                after_rollback.failed_auto_version.as_deref(),
                Some("0.2.0-dev.8")
            );
            assert_eq!(
                after_rollback
                    .last_source_install
                    .as_ref()
                    .and_then(|r| r.error_code.as_deref()),
                Some(UpdateError::RollbackTriggered.code())
            );
            assert_eq!(
                after_rollback
                    .last_source_install
                    .as_ref()
                    .map(|r| r.outcome.as_str()),
                Some("rolled_back")
            );

            // Replacing a `local` build clears `previous` on commit (no unsigned revert target).
            let ext_pkg3 = root.0.join("external-pkg-3");
            let (expected3, pkg_digest3) = source_package::write_test_package(
                &ext_pkg3,
                "0.1.0-local",
                "5555555555555555555555555555555555555555",
                &"6".repeat(64),
                b"good-core-3",
                b"good-ui-3",
                b"good-cli-3",
                1,
                1,
            );
            let internal_stage3 = tx::source_stage_dir(&data, &pkg_digest3);
            source_package::copy_and_verify_source_package(&ext_pkg3, &internal_stage3, &expected3)
                .unwrap();
            let exclusive3 = lock.acquire_exclusive().unwrap();
            let prepared3 = prepare_source_install_with_exclusive_lock(
                exclusive3,
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-commit-3",
                    internal_stage_dir: &internal_stage3,
                    expected: &expected3,
                    expected_package_digest: &pkg_digest3,
                },
                |_| false,
            )
            .ok()
            .expect("third source prepare must succeed");
            let outcome3 = execute_supervisor(
                &install,
                &data,
                exited_parent_pid(),
                prepared3.exclusive_lock,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(5),
                    verify_timeout: Duration::from_secs(5),
                },
                &FixedVerifyOps(VerifyResult::Ready),
                &reg,
            );
            assert_eq!(outcome3, SupervisorOutcome::Committed);
            let after_local_commit = store::load(&store::state_path(&data)).unwrap();
            assert_eq!(after_local_commit.previous, None);
            assert!(ext_pkg3.is_dir());
        }

        #[test]
        fn source_prepare_refuses_tampered_copy_and_schema_ceiling() {
            let root = TempDir::new("src-prepare-refuse");
            let install = root.0.join("install");
            let data = root.0.join("data");
            fs::create_dir_all(&install).unwrap();
            fs::create_dir_all(data.join("config")).unwrap();
            let exe = install.join("powertamer.exe");
            fs::write(&exe, b"core").unwrap();
            fs::write(
                data.join("config").join("general.json"),
                r#"{"schema_version":2}"#,
            )
            .unwrap();

            let ext_pkg = root.0.join("ext");
            let (expected, pkg_digest) = source_package::write_test_package(
                &ext_pkg,
                "0.1.0-local",
                "1111111111111111111111111111111111111111",
                &"2".repeat(64),
                b"core-v2",
                b"ui-v2",
                b"cli-v2",
                1,
                1,
            );
            let internal_stage = tx::source_stage_dir(&data, &pkg_digest);
            source_package::copy_and_verify_source_package(&ext_pkg, &internal_stage, &expected)
                .unwrap();

            let lock = UpdateLock::open(&data);
            let err = prepare_source_install_with_exclusive_lock(
                lock.acquire_exclusive().unwrap(),
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-schema",
                    internal_stage_dir: &internal_stage,
                    expected: &expected,
                    expected_package_digest: &pkg_digest,
                },
                |_| false,
            )
            .err()
            .expect("schema ceiling mismatch must refuse");
            assert_eq!(err.refusal.error, UpdateError::ArchiveInvalid);
            drop(err.exclusive_lock);

            // Restore schema compatibility, then tamper with internal copy -> checksum mismatch.
            fs::write(
                data.join("config").join("general.json"),
                r#"{"schema_version":1}"#,
            )
            .unwrap();
            fs::write(internal_stage.join("powertamer.exe"), b"tampered").unwrap();
            let err = prepare_source_install_with_exclusive_lock(
                lock.acquire_exclusive().unwrap(),
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-tamper",
                    internal_stage_dir: &internal_stage,
                    expected: &expected,
                    expected_package_digest: &pkg_digest,
                },
                |_| false,
            )
            .err()
            .expect("tampered internal copy must refuse");
            assert_eq!(err.refusal.error, UpdateError::ChecksumMismatch);
            drop(err.exclusive_lock);

            // Restore manifest/payload, then verify Phase 2 refuses mismatched or malformed
            // `expected_package_digest` under exclusive lock (ADR 0047 §2).
            let other_stage = tx::source_stage_dir(&data, &"9".repeat(64));
            fs::remove_dir_all(&internal_stage).unwrap();
            source_package::copy_and_verify_source_package(&ext_pkg, &other_stage, &expected)
                .unwrap();
            let err = prepare_source_install_with_exclusive_lock(
                lock.acquire_exclusive().unwrap(),
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-pkg-digest-mismatch",
                    internal_stage_dir: &other_stage,
                    expected: &expected,
                    expected_package_digest: &"9".repeat(64),
                },
                |_| false,
            )
            .err()
            .expect("Phase 2 package digest mismatch must refuse");
            assert_eq!(err.refusal.error, UpdateError::ChecksumMismatch);
            assert_eq!(err.reason, Some("expected_package_digest_mismatch"));
            drop(err.exclusive_lock);

            let err = prepare_source_install_with_exclusive_lock(
                lock.acquire_exclusive().unwrap(),
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-pkg-digest-bad",
                    internal_stage_dir: &other_stage,
                    expected: &expected,
                    expected_package_digest: "NOT-A-DIGEST",
                },
                |_| false,
            )
            .err()
            .expect("Phase 2 invalid package digest format must refuse");
            assert_eq!(err.refusal.error, UpdateError::ArchiveInvalid);
            assert_eq!(err.reason, Some("invalid_expected_package_digest"));
            drop(err.exclusive_lock);
            assert!(ext_pkg.is_dir());
        }

        #[test]
        fn source_parent_timeout_records_failed_and_signed_replacing_local_clears_previous() {
            struct TimeoutOps;
            impl SupervisorOps for TimeoutOps {
                fn wait_parent_exit(&self, _parent_pid: u32, _timeout: Duration) -> bool {
                    false
                }
                fn launch_and_verify(
                    &self,
                    _install_dir: &Path,
                    _tx_id: &str,
                    _timeout: Duration,
                ) -> VerifyResult {
                    panic!("must not launch after parent timeout");
                }
                fn relaunch_previous(
                    &self,
                    _install_dir: &Path,
                    _rolled_back: bool,
                ) -> io::Result<()> {
                    Ok(())
                }
            }

            let root = TempDir::new("src-timeout-prev");
            let install = root.0.join("install");
            let data = root.0.join("data");
            fs::create_dir_all(&install).unwrap();
            let exe = install.join("powertamer.exe");
            fs::write(&exe, b"old-core").unwrap();

            let mut state = store::PersistedState::default();
            state.previous = Some(StoredBuildRef {
                version: "0.2.0-dev.5".into(),
                label: "v0.2.0-dev.5".into(),
                channel: "dev".into(),
            });
            store::save(&store::state_path(&data), &state).unwrap();

            let ext_pkg = root.0.join("ext");
            let (expected, pkg_digest) = source_package::write_test_package(
                &ext_pkg,
                "0.1.0-local",
                "1111111111111111111111111111111111111111",
                &"2".repeat(64),
                b"new-core",
                b"new-ui",
                b"new-cli",
                1,
                1,
            );
            let internal_stage = tx::source_stage_dir(&data, &pkg_digest);
            source_package::copy_and_verify_source_package(&ext_pkg, &internal_stage, &expected)
                .unwrap();

            let lock = UpdateLock::open(&data);
            let prepared = prepare_source_install_with_exclusive_lock(
                lock.acquire_exclusive().unwrap(),
                SourcePrepareInputs {
                    gates: GateInputs::CLEAR,
                    current_exe: &exe,
                    install_dir: &install,
                    data_dir: &data,
                    from_channel: "local",
                    from_version: "0.1.0-local",
                    from_label: "v0.1.0-local",
                    tx_id: "src-timeout",
                    internal_stage_dir: &internal_stage,
                    expected: &expected,
                    expected_package_digest: &pkg_digest,
                },
                |_| false,
            )
            .ok()
            .expect("source prepare must succeed");

            let reg = FakeRegistry::default();
            let outcome = execute_supervisor(
                &install,
                &data,
                exited_parent_pid(),
                prepared.exclusive_lock,
                false,
                SupervisorConfig {
                    parent_exit_timeout: Duration::from_secs(1),
                    verify_timeout: Duration::from_secs(1),
                },
                &TimeoutOps,
                &reg,
            );
            assert_eq!(outcome, SupervisorOutcome::ParentTimedOut);
            assert!(!internal_stage.exists());
            assert!(ext_pkg.is_dir());
            let after_timeout = store::load(&store::state_path(&data)).unwrap();
            let last = after_timeout.last_source_install.as_ref().unwrap();
            assert_eq!(last.outcome, "failed");
            assert_eq!(last.error_code.as_deref(), Some("update_in_progress"));
            assert_eq!(last.reason.as_deref(), Some("parent_exit_timeout"));

            // Signed `dev` replacing `local` clears `previous` (ADR 0044 §5).
            let signed_tx = Transaction {
                schema_version: tx::TX_SCHEMA_VERSION,
                tx_id: "signed-over-local".into(),
                channel: TxChannel::Dev,
                from_channel: Some("local".into()),
                from_version: "0.1.0-local".into(),
                from_label: "v0.1.0-local".into(),
                to_version: "0.2.0-dev.10".into(),
                to_label: "v0.2.0-dev.10".into(),
                package_digest: None,
                to_commit: None,
                source_digest: None,
                install_dir: install.clone(),
                staged_dir: stage::staged_build_dir(&data, "0.2.0-dev.10"),
                prev_dir: tx::prev_dir(&data),
                supervisor_path: tx::supervisor_exe_path(&data),
                config_backup_path: None,
                old_files: Vec::new(),
                new_files: Vec::new(),
                phase: tx::TxPhase::Committed,
                recovery_disposition: tx::RecoveryDisposition::ContinueCommit,
                keep_awake_handoff: false,
            };
            update_state_after_commit(&data, &signed_tx);
            let after_signed = store::load(&store::state_path(&data)).unwrap();
            assert_eq!(after_signed.previous, None);
        }
    }
}
