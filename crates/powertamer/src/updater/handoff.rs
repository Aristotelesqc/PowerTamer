//! Two-phase resident update lock handoff (ADR 0009 §3, ADR 0036 §2, ADR 0038).
//!
//! Phase 1 runs under exclusive `staging.lock` and the resident's existing shared `update.lock`:
//! admit hard gates, verify staged payload, enter `updating_draining`, drain workers, stop
//! keep-awake, and close `powertamer-ui.exe` (releasing its shared `update.lock`).
//!
//! Phase 2 runs on the window thread only after drain and UI exit succeed, before committing
//! shutdown: drop the core's shared `update.lock`, acquire exclusive `update.lock` (bounded
//! retry for asynchronous kernel handle closure after UI exit), re-verify and persist
//! `update-tx.json (Staging)`, and spawn the known-good supervisor with zero-gap inheritance.
//! Any failure before `spawn_supervisor` succeeds re-acquires shared `update.lock` and restores
//! normal operation with the staged build preserved.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use super::{
    check::VerifiedManifest,
    install::{
        self, AutoApplyBaseline, InstallPolicy, InstallRefusal, PrepareInputs, PreparedInstall,
        SourcePrepareInputs, SpawnFailure, UnresolvedSupervisor,
    },
    install_env,
    lock::{LockError, StagingLease, UpdateLease, UpdateLock},
    machine::{GateInputs, UpdaterState, blocked_by},
    manifest::{Channel, State, UpdateError, valid_sha256},
    schemas::DiskSchemas,
    semver::SemVer,
    source_package::{self, ExpectedSourceIdentity, VerifiedSourcePackage},
    stage::{self, VerifyStagedInputs},
    startup,
    store::{self, StoredQuitOutcome, StoredSourceInstallResult, updates_dir},
    tx,
    virtualization::{self, VirtualizationStatus},
};
#[cfg(powertamer_mock)]
use crate::mock_gate::LaunchesClosed;
use crate::{journal::store::JournalWriter, platform::wts, workers::MonitorWorkerPool};

const EXCLUSIVE_RETRY_ATTEMPTS: usize = 5;
const EXCLUSIVE_RETRY_DELAY: Duration = Duration::from_millis(20);
/// ADR 0038 §3 (owner decision D1): how long Phase 2 polls to take the shared lease back.
pub(super) const SHARED_REACQUIRE_BUDGET: Duration = Duration::from_secs(5);
const SHARED_REACQUIRE_DELAY: Duration = Duration::from_millis(50);

/// Polls for the shared lease without blocking on it. Nothing is written and no binary is
/// touched meanwhile; the core is still draining.
fn reacquire_shared_with(
    lock: &UpdateLock,
    budget: Duration,
    session_ending: impl Fn() -> bool,
) -> Result<UpdateLease, LockLost> {
    poll_lock(budget, session_ending, || lock.acquire_shared())
}

/// Polls a non-blocking lock attempt until it succeeds, the budget ends, or the session ends.
pub(super) fn poll_lock(
    budget: Duration,
    session_ending: impl Fn() -> bool,
    mut attempt: impl FnMut() -> Result<UpdateLease, LockError>,
) -> Result<UpdateLease, LockLost> {
    let deadline = Instant::now() + budget;
    loop {
        match attempt() {
            Ok(shared) => return Ok(shared),
            Err(_) if session_ending() => return Err(LockLost::SessionEnd),
            Err(_) if Instant::now() < deadline => std::thread::sleep(SHARED_REACQUIRE_DELAY),
            Err(err) => return Err(LockLost::Lock(err)),
        }
    }
}

/// Why Phase 2 could not take the shared lease back (logged as `update_lock_lost`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockLost {
    Lock(LockError),
    /// Windows is ending the session; the polling stops at once (ADR 0038 §3).
    SessionEnd,
}

/// Whether Windows is shutting down or signing out. Read without the message loop, which is
/// busy with the handoff, so nothing re-enters the window procedure.
pub(super) fn session_ending() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
        // SAFETY: GetSystemMetrics has no preconditions.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Result sent back from the window thread to the updater worker after an in-process quit handoff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HandoffResult {
    CommittedAndExiting,
    Refused(InstallRefusal),
    RefusedWithReason(InstallRefusal, &'static str),
    /// The window thread already decided what `last_source_install` holds.
    RefusedAndSettled(InstallRefusal, &'static str, RefusalRecord),
}

/// Who writes `last_source_install` after a refused source install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefusalRecord {
    /// The updater worker, once it has the answer.
    ByWorker,
    /// The window thread wrote this while it still held `staging.lock`.
    Written(Box<StoredSourceInstallResult>),
    /// Nobody: another process may own the install and the record.
    Untouched,
}

/// Why the window thread gives an install back (ADR 0038 §3, ADR 0044 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefusalCause {
    /// Another quit request joined, so the install is abandoned. It wins over any other cause
    /// except `OwnerUnknown`, where the update ends the core and not the request.
    UserQuit,
    /// The stop was not clean, so the core keeps running.
    NotClean,
    /// A hard gate came back before the stop began.
    Gate,
    /// Phase 2 refused, and the core keeps running.
    Phase2(Option<&'static str>),
    /// The core exits without knowing who owns the install.
    OwnerUnknown(&'static str),
}

impl RefusalCause {
    /// The cause to report when a quit request may have joined the attempt meanwhile.
    pub(crate) fn unless_user_quit(self, joined: bool) -> Self {
        if joined { Self::UserQuit } else { self }
    }

    /// The cause once the quit routine ended, or `None` when Phase 2 may start. A joined
    /// `require_clean` quit abandons the install too, even when the core then stays.
    pub(crate) fn after_stop(exit: bool, user_quit_joined: bool) -> Option<Self> {
        match (exit, user_quit_joined) {
            (_, true) => Some(Self::UserQuit),
            (false, false) => Some(Self::NotClean),
            (true, false) => None,
        }
    }
}

impl HandoffResult {
    pub(crate) fn refused(refusal: InstallRefusal, reason: Option<&'static str>) -> Self {
        match reason {
            Some(reason) => Self::RefusedWithReason(refusal, reason),
            None => Self::Refused(refusal),
        }
    }
}

/// Owned copy of [`PrepareInputs`] sent across the thread hop to the window thread.
pub(crate) struct OwnedPrepareInputs {
    pub(crate) policy: InstallPolicy,
    pub(crate) gates: GateInputs,
    pub(crate) failed_auto_version: Option<String>,
    pub(crate) current_exe: PathBuf,
    pub(crate) install_dir: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) from_channel: String,
    pub(crate) from_version: String,
    pub(crate) from_label: String,
    pub(crate) tx_id: String,
    pub(crate) target_version: String,
    pub(crate) channel: Channel,
    pub(crate) running: SemVer,
    pub(crate) channel_state: State,
    pub(crate) stable_base_floor: SemVer,
    pub(crate) on_disk_schemas: (u32, u32),
    pub(crate) confirmed_channel_switch: bool,
    pub(crate) confirmed_downgrade: bool,
    pub(crate) trusted_keys: &'static [&'static str],
}

impl OwnedPrepareInputs {
    fn from_borrowed(target_version: String, inputs: &PrepareInputs<'_>) -> Self {
        Self {
            policy: inputs.policy,
            gates: inputs.gates,
            failed_auto_version: inputs.failed_auto_version.map(str::to_owned),
            current_exe: inputs.current_exe.to_path_buf(),
            install_dir: inputs.install_dir.to_path_buf(),
            data_dir: inputs.data_dir.to_path_buf(),
            from_channel: inputs.from_channel.to_owned(),
            from_version: inputs.from_version.to_owned(),
            from_label: inputs.from_label.to_owned(),
            tx_id: inputs.tx_id.to_owned(),
            target_version,
            channel: inputs.verify_inputs.channel,
            running: inputs.verify_inputs.running.clone(),
            channel_state: inputs.verify_inputs.state.clone(),
            stable_base_floor: inputs.verify_inputs.stable_base_floor.clone(),
            on_disk_schemas: inputs.verify_inputs.on_disk_schemas,
            confirmed_channel_switch: inputs.verify_inputs.confirmed_channel_switch,
            confirmed_downgrade: inputs.verify_inputs.confirmed_downgrade,
            trusted_keys: super::check::TRUSTED_KEYS,
        }
    }

    pub(crate) fn as_prepare_inputs(&self) -> PrepareInputs<'_> {
        PrepareInputs {
            policy: self.policy,
            gates: self.gates,
            failed_auto_version: self.failed_auto_version.as_deref(),
            current_exe: &self.current_exe,
            install_dir: &self.install_dir,
            data_dir: &self.data_dir,
            from_channel: &self.from_channel,
            from_version: &self.from_version,
            from_label: &self.from_label,
            tx_id: &self.tx_id,
            verify_inputs: VerifyStagedInputs {
                channel: self.channel,
                running: &self.running,
                state: &self.channel_state,
                stable_base_floor: &self.stable_base_floor,
                on_disk_schemas: self.on_disk_schemas,
                confirmed_channel_switch: self.confirmed_channel_switch,
                confirmed_downgrade: self.confirmed_downgrade,
                trusted_keys: self.trusted_keys,
            },
        }
    }
}

/// Ensures the core's internal `updates\source\<package_digest>\` copy is deleted on every
/// refusal, error, or dropped handoff, unless explicitly disarmed once handed to the supervisor
/// or left for startup recovery (ADR 0044 §1). Never touches the caller's external package folder.
pub(crate) struct SourceStageGuard(Mutex<Option<PathBuf>>);

impl SourceStageGuard {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self(Mutex::new(Some(dir)))
    }

    pub(crate) fn disarm(&self) {
        let _ = self.0.lock().unwrap_or_else(|p| p.into_inner()).take();
    }

    pub(crate) fn cleanup_now(&self) {
        if let Some(dir) = self.0.lock().unwrap_or_else(|p| p.into_inner()).take() {
            tx::cleanup_source_stage_dir(&dir);
        }
    }
}

impl Drop for SourceStageGuard {
    fn drop(&mut self) {
        self.cleanup_now();
    }
}

/// Owned copy of [`SourcePrepareInputs`] sent across the thread hop to the window thread.
pub(crate) struct OwnedSourcePrepareInputs {
    pub(crate) gates: GateInputs,
    pub(crate) current_exe: PathBuf,
    pub(crate) install_dir: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) from_channel: String,
    pub(crate) from_version: String,
    pub(crate) from_label: String,
    pub(crate) tx_id: String,
    pub(crate) internal_stage_dir: PathBuf,
    pub(crate) expected: ExpectedSourceIdentity,
    pub(crate) expected_package_digest: String,
    /// The version of the verified package, for the record of a refusal.
    pub(crate) package_version: String,
    pub(crate) stage_guard: SourceStageGuard,
}

impl OwnedSourcePrepareInputs {
    pub(crate) fn as_source_prepare_inputs(&self) -> SourcePrepareInputs<'_> {
        SourcePrepareInputs {
            gates: self.gates,
            current_exe: &self.current_exe,
            install_dir: &self.install_dir,
            data_dir: &self.data_dir,
            from_channel: &self.from_channel,
            from_version: &self.from_version,
            from_label: &self.from_label,
            tx_id: &self.tx_id,
            internal_stage_dir: &self.internal_stage_dir,
            expected: &self.expected,
            expected_package_digest: &self.expected_package_digest,
        }
    }
}

/// Target carried by [`PendingUpdaterHandoff`] through the ADR 0038 two-phase lock transfer.
pub(crate) enum OwnedInstallTarget {
    Signed(OwnedPrepareInputs),
    Source(OwnedSourcePrepareInputs),
}

impl OwnedInstallTarget {
    pub(crate) fn gates(&self) -> GateInputs {
        match self {
            Self::Signed(inputs) => inputs.gates,
            Self::Source(inputs) => inputs.gates,
        }
    }

    pub(crate) fn data_dir(&self) -> &Path {
        match self {
            Self::Signed(inputs) => &inputs.data_dir,
            Self::Source(inputs) => &inputs.data_dir,
        }
    }

    pub(crate) fn install_dir(&self) -> &Path {
        match self {
            Self::Signed(inputs) => &inputs.install_dir,
            Self::Source(inputs) => &inputs.install_dir,
        }
    }

    /// The answer to give back with an install that the window thread refuses.
    ///
    /// For a source install whose stop failed or gave way to another quit, this also writes
    /// `last_source_install`. The caller still holds `staging.lock`, as `_staging` shows, and the
    /// shared `update.lock`. The worker could not do it: after a quit, this process may end first.
    pub(crate) fn refusal(
        &self,
        _staging: &StagingLease,
        refusal: InstallRefusal,
        cause: RefusalCause,
    ) -> HandoffResult {
        let (reason, quit_outcome) = match cause {
            RefusalCause::UserQuit => ("user_quit", None),
            RefusalCause::NotClean => ("restoration_not_clean", refusal.quit_outcome),
            RefusalCause::Gate => {
                return HandoffResult::RefusedWithReason(refusal, "hard_gate_blocked");
            }
            RefusalCause::Phase2(reason) => return HandoffResult::refused(refusal, reason),
            RefusalCause::OwnerUnknown(reason) => {
                return HandoffResult::RefusedAndSettled(refusal, reason, RefusalRecord::Untouched);
            }
        };
        let Self::Source(inputs) = self else {
            return HandoffResult::RefusedWithReason(refusal, reason);
        };
        let package = (
            inputs.package_version.as_str(),
            inputs.expected_package_digest.as_str(),
        );
        let mut result = StoredSourceInstallResult::refused(
            &inputs.expected,
            Some(package),
            refusal.error,
            Some(reason),
        );
        result.quit_outcome = quit_outcome.and_then(StoredQuitOutcome::from_outcome);
        store::save_source_result(&inputs.data_dir, &result);
        HandoffResult::RefusedAndSettled(refusal, reason, RefusalRecord::Written(Box::new(result)))
    }

    pub(crate) fn cleanup_source_stage_if_local(&self) {
        if let Self::Source(inputs) = self {
            inputs.stage_guard.cleanup_now();
        }
    }

    pub(crate) fn disarm_source_stage_if_local(&self) {
        if let Self::Source(inputs) = self {
            inputs.stage_guard.disarm();
        }
    }
}

/// Staged in-process updater quit payload delivered to the window thread.
pub(crate) struct PendingUpdaterHandoff {
    pub(crate) target: OwnedInstallTarget,
    pub(crate) staging_lease: StagingLease,
    /// `update_stop` defaults to `false` (`Clean`) in Step B.
    pub(crate) swap_safe_only: bool,
    pub(crate) reply: oneshot::Sender<HandoffResult>,
    /// Re-admits the install with live state, using the rules of its own policy. Run on the
    /// window thread right after the drain fence (ADR 0038 §3 Phase 1 step 5).
    pub(crate) readmit: Box<dyn Fn() -> Result<(), InstallRefusal> + Send>,
    /// Refuses mock launches until the install is refused or this core exits (ADR 0038 §3
    /// Phase 1 step 3). Dropped with the payload, so every refusal reopens them; once a
    /// supervisor runs, its exclusive `update.lock` refuses them instead.
    #[cfg(powertamer_mock)]
    pub(crate) mock_launches: LaunchesClosed,
}

/// Abstraction implemented by the window bridge so the updater worker can trigger an in-process
/// updater-owned quit without holding window state directly.
pub(crate) trait UpdaterQuitTrigger: Send + Sync {
    fn request_updater_quit(&self, handoff: PendingUpdaterHandoff) -> Result<(), InstallRefusal>;
}

/// Shared handles wiring the resident core to the ADR 0038 two-phase handoff.
#[derive(Clone)]
pub(crate) struct HandoffContext {
    pub(crate) lease_slot: Arc<Mutex<Option<UpdateLease>>>,
    /// Set while an install drains; fences new monitor jobs (ADR 0038 §3).
    pub(crate) update_draining: Arc<AtomicBool>,
    pub(crate) trigger: Arc<dyn UpdaterQuitTrigger>,
    /// Closes mock launches, or returns `None` while an installed mock is starting or running.
    #[cfg(powertamer_mock)]
    pub(crate) close_mock_launches: Arc<dyn Fn() -> Option<LaunchesClosed> + Send + Sync>,
}

/// Outcome of Phase 2 lock transfer, prepare, and supervisor spawn on the window thread.
pub(crate) enum Phase2Outcome {
    /// Supervisor was spawned with inherited exclusive `update.lock`; proceed to exit.
    SpawnedSupervisor,
    /// Phase 2 failed before spawn and shared `update.lock` was re-acquired; roll back quit and
    /// resume normal operation with the staged build preserved.
    AbortedKeepRunning(InstallRefusal, Option<&'static str>),
    /// Phase 2 failed and shared `update.lock` could not be taken back within
    /// [`SHARED_REACQUIRE_BUDGET`]; log `update_lock_lost` with the cause and exit without a
    /// supervisor. The holder is never assumed to restart PowerTamer (ADR 0038 §3, D1).
    ExitWithoutSupervisor(InstallRefusal, LockLost),
    /// A supervisor was spawned, did not ACK, and neither its exit nor the release of
    /// `update.lock` could be proven within [`SHARED_REACQUIRE_BUDGET`]. It may own the
    /// transaction, so `update-tx.json` stays: a live supervisor goes on once this core exits,
    /// and otherwise the next start reconciles it (ADR 0009 §3 step 6, ADR 0038 §3). Logged as
    /// `update_lock_lost` with the cause `supervisor_unresolved`, or `session_end`.
    ExitSupervisorUnresolved {
        refusal: InstallRefusal,
        supervisor: UnresolvedSupervisor,
        session_end: bool,
    },
    /// No process holds `update.lock` any more, but `update-tx.json` is past `Staging` or cannot
    /// be read or removed, so the core keeps it and exits; the next start reconciles it (ADR 0009
    /// §3 step 6). Logged as `update_lock_lost` with the cause `journal_unreconciled`.
    ExitJournalUnreconciled(InstallRefusal),
}

/// Executes Phase 2 on the window thread after worker drain and `powertamer-ui.exe` exit.
pub(crate) fn phase2_handoff(
    lease_slot: &Mutex<Option<UpdateLease>>,
    lock: &UpdateLock,
    target: &OwnedInstallTarget,
    keep_awake_handed_off: bool,
    other_session_check: impl FnOnce(&Path) -> bool,
    verify: impl FnOnce(&Path, &str, VerifyStagedInputs<'_>) -> Result<VerifiedManifest, UpdateError>,
    spawn: impl FnOnce(&PreparedInstall, u32, bool) -> Result<(), SpawnFailure>,
) -> Phase2Outcome {
    phase2_handoff_with(
        lease_slot,
        lock,
        target,
        keep_awake_handed_off,
        other_session_check,
        verify,
        spawn,
        session_ending,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Phase 2 steps injected for tests"
)]
fn phase2_handoff_with(
    lease_slot: &Mutex<Option<UpdateLease>>,
    lock: &UpdateLock,
    target: &OwnedInstallTarget,
    keep_awake_handed_off: bool,
    other_session_check: impl FnOnce(&Path) -> bool,
    verify: impl FnOnce(&Path, &str, VerifyStagedInputs<'_>) -> Result<VerifiedManifest, UpdateError>,
    spawn: impl FnOnce(&PreparedInstall, u32, bool) -> Result<(), SpawnFailure>,
    session_ending: impl Fn() -> bool + Copy,
) -> Phase2Outcome {
    let mut slot = lease_slot.lock().unwrap_or_else(|p| p.into_inner());
    // Drop the core's shared lease so we can attempt non-blocking exclusive acquisition.
    drop(slot.take());

    let gates = target.gates();
    let install_dir = target.install_dir();
    let data_dir = target.data_dir();

    let mut attempt = 0usize;
    let exclusive = loop {
        match lock.acquire_exclusive() {
            Ok(lease) => break lease,
            Err(err) if attempt < EXCLUSIVE_RETRY_ATTEMPTS => {
                let _ = err;
                attempt += 1;
                std::thread::sleep(EXCLUSIVE_RETRY_DELAY);
            }
            Err(err) => {
                let peer_active = other_session_check(install_dir);
                let mut next = gates;
                if peer_active {
                    next.other_session_active = true;
                }
                let refusal = InstallRefusal {
                    error: if peer_active {
                        UpdateError::OtherSessionActive
                    } else {
                        err.update_error()
                    },
                    blocked_by: blocked_by(next),
                    quit_outcome: None,
                };
                let reason = peer_active.then_some("other_session_active");
                target.cleanup_source_stage_if_local();
                return match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
                    Ok(shared) => {
                        *slot = Some(shared);
                        Phase2Outcome::AbortedKeepRunning(refusal, reason)
                    }
                    Err(lost) => Phase2Outcome::ExitWithoutSupervisor(refusal, lost),
                };
            }
        }
    };

    let prepared_result = match target {
        OwnedInstallTarget::Signed(inputs) => install::prepare_install_with_exclusive_lock(
            &inputs.target_version,
            exclusive,
            inputs.as_prepare_inputs(),
            other_session_check,
            verify,
        ),
        OwnedInstallTarget::Source(inputs) => install::prepare_source_install_with_exclusive_lock(
            exclusive,
            inputs.as_source_prepare_inputs(),
            other_session_check,
        ),
    };
    let prepared = match prepared_result {
        Ok(prepared) => prepared,
        Err(err) => {
            if err.tx_written {
                let _ = fs::remove_file(tx::tx_path(data_dir));
            }
            target.cleanup_source_stage_if_local();
            drop(err.exclusive_lock);
            return match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
                Ok(shared) => {
                    *slot = Some(shared);
                    Phase2Outcome::AbortedKeepRunning(err.refusal, err.reason)
                }
                Err(lost) => Phase2Outcome::ExitWithoutSupervisor(err.refusal, lost),
            };
        }
    };

    if let Err(failure) = spawn(&prepared, std::process::id(), keep_awake_handed_off) {
        let refusal = InstallRefusal {
            error: UpdateError::FileError,
            blocked_by: blocked_by(gates),
            quit_outcome: None,
        };
        match failure {
            // No supervisor runs: the transaction is this core's to remove.
            SpawnFailure::NotRunning(_) | SpawnFailure::JobNoBreakaway => {
                install::abort_before_swap(prepared);
                target.cleanup_source_stage_if_local();
            }
            SpawnFailure::Unresolved(supervisor) => {
                let outcome = resolve_unacked_supervisor(
                    prepared,
                    supervisor,
                    lock,
                    target,
                    &mut slot,
                    refusal,
                    session_ending,
                );
                if matches!(
                    outcome,
                    Phase2Outcome::ExitSupervisorUnresolved { .. }
                        | Phase2Outcome::ExitJournalUnreconciled(_)
                ) {
                    target.disarm_source_stage_if_local();
                } else {
                    target.cleanup_source_stage_if_local();
                }
                return outcome;
            }
        }
        return match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
            Ok(shared) => {
                *slot = Some(shared);
                Phase2Outcome::AbortedKeepRunning(refusal, None)
            }
            Err(lost) => Phase2Outcome::ExitWithoutSupervisor(refusal, lost),
        };
    }

    // Child supervisor now owns the inherited exclusive lock handle and any internal source copy.
    target.disarm_source_stage_if_local();
    drop(prepared);
    Phase2Outcome::SpawnedSupervisor
}

/// A supervisor that did not ACK and whose exit is unproven may still hold the inherited exclusive
/// `update.lock` and may have read `update-tx.json`, so the transaction stays until this core can
/// prove that no process holds the lock (ADR 0038 §3). Dropping this core's copy of the exclusive
/// handle and then taking `update.lock` exclusively again is that proof: the supervisor's
/// inherited handle shares the lock until the supervisor closes it or exits.
fn resolve_unacked_supervisor(
    prepared: PreparedInstall,
    supervisor: UnresolvedSupervisor,
    lock: &UpdateLock,
    target: &OwnedInstallTarget,
    slot: &mut Option<UpdateLease>,
    refusal: InstallRefusal,
    session_ending: impl Fn() -> bool + Copy,
) -> Phase2Outcome {
    let data_dir = target.data_dir();
    let install_dir = target.install_dir();
    drop(prepared.exclusive_lock);
    let unresolved = |refusal, supervisor, session_end| Phase2Outcome::ExitSupervisorUnresolved {
        refusal,
        supervisor,
        session_end,
    };
    let exclusive = match poll_lock(SHARED_REACQUIRE_BUDGET, session_ending, || {
        lock.acquire_exclusive()
    }) {
        Ok(exclusive) => exclusive,
        Err(lost) => return unresolved(refusal, supervisor, lost == LockLost::SessionEnd),
    };
    // No process holds `update.lock` any more, so no supervisor runs. Reconcile the journal as
    // startup does (ADR 0009 §3 step 6). A supervisor only advances past `Staging` after this
    // core exits, so any other phase is left for the next start.
    let resumable = match tx::load_tx(data_dir, install_dir) {
        Ok(None) => true,
        Ok(Some(record)) => record.phase == tx::TxPhase::Staging,
        Err(_) => false,
    };
    if !resumable || tx::recover_incomplete_tx(data_dir, install_dir).is_err() {
        drop(exclusive);
        drop(supervisor);
        return Phase2Outcome::ExitJournalUnreconciled(refusal);
    }
    drop(exclusive);
    match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
        Ok(shared) => {
            *slot = Some(shared);
            Phase2Outcome::AbortedKeepRunning(refusal, None)
        }
        Err(lost) => Phase2Outcome::ExitWithoutSupervisor(refusal, lost),
    }
}

/// Typed failure returned by [`Resident::install_source`] and [`Resident::install_source_with`].
#[derive(Debug)]
pub(crate) struct SourceInstallError {
    pub(crate) refusal: InstallRefusal,
    pub(crate) reason: Option<&'static str>,
    pub(crate) detail: Option<String>,
    pub(crate) verified: Option<VerifiedSourcePackage>,
    pub(crate) record: RefusalRecord,
}

/// Do not extend monitor or journal lease lifetimes through a background task.
pub(crate) struct Resident {
    pool: Weak<MonitorWorkerPool>,
    journal: Weak<JournalWriter>,
    installed_default: bool,
    rolled_back: bool,
    handoff: Option<HandoffContext>,
}

impl Resident {
    #[cfg(test)]
    pub(crate) fn isolated() -> Arc<Self> {
        Arc::new(Self {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: false,
            rolled_back: false,
            handoff: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test_installed(handoff: HandoffContext) -> Arc<Self> {
        Arc::new(Self {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(handoff),
        })
    }

    pub(super) fn installed_default(&self) -> bool {
        self.installed_default
    }

    pub(super) fn rolled_back(&self) -> bool {
        self.rolled_back
    }

    pub(crate) fn new(
        pool: &Arc<MonitorWorkerPool>,
        journal: &Arc<JournalWriter>,
        installed_default: bool,
        rolled_back: bool,
        handoff: Option<HandoffContext>,
    ) -> Self {
        Self {
            pool: Arc::downgrade(pool),
            journal: Arc::downgrade(journal),
            installed_default,
            rolled_back,
            handoff,
        }
    }

    /// Returns `true` only for an installed default launch with the ADR 0038 two-phase handoff
    /// wired. Always `false` in isolated/portable/test launches without handoff context.
    pub(crate) fn can_handoff(&self) -> bool {
        self.installed_default && self.handoff.is_some()
    }

    /// See [`auto_baseline_for`].
    fn auto_baseline(&self) -> AutoApplyBaseline {
        auto_baseline_for(&self.pool)
    }

    pub(crate) fn install(
        &self,
        updater: &UpdaterState,
        inputs: PrepareInputs<'_>,
    ) -> Result<(), InstallRefusal> {
        self.install_with(
            updater,
            inputs,
            self.auto_baseline(),
            install_env::other_session_active,
            stage::verify_staged,
        )
    }

    fn install_with(
        &self,
        updater: &UpdaterState,
        inputs: PrepareInputs<'_>,
        auto_baseline: AutoApplyBaseline,
        other_session_check: impl FnOnce(&Path) -> bool,
        verify: impl FnOnce(
            &Path,
            &str,
            VerifyStagedInputs<'_>,
        ) -> Result<VerifiedManifest, UpdateError>,
    ) -> Result<(), InstallRefusal> {
        let gates = inputs.gates;
        let Some(handoff_ctx) = &self.handoff else {
            return refuse_before_handoff(
                updater,
                inputs.policy,
                gates,
                inputs.failed_auto_version,
            );
        };
        if !self.installed_default {
            return refuse_before_handoff(
                updater,
                inputs.policy,
                gates,
                inputs.failed_auto_version,
            );
        }
        // Phase 1: acquire exclusive staging.lock WITHOUT taking a second update.lock handle.
        let staging_lease = UpdateLock::open(inputs.data_dir)
            .acquire_staging_only(inputs.data_dir)
            .map_err(|error| InstallRefusal {
                error,
                blocked_by: blocked_by(gates),
                quit_outcome: None,
            })?;
        let target =
            install::admit_install(updater, inputs.policy, gates, inputs.failed_auto_version)?;
        if inputs.policy == InstallPolicy::Automatic {
            install::admit_auto_baseline(auto_baseline, gates)?;
        }
        if other_session_check(inputs.install_dir) {
            let mut next = gates;
            next.other_session_active = true;
            return Err(InstallRefusal {
                error: UpdateError::OtherSessionActive,
                blocked_by: blocked_by(next),
                quit_outcome: None,
            });
        }
        // Closed before the look-up, and before anything drains (ADR 0038 §3 Phase 1 step 3).
        #[cfg(powertamer_mock)]
        let mock_launches = (handoff_ctx.close_mock_launches)().ok_or_else(|| InstallRefusal {
            error: UpdateError::MockRunning,
            blocked_by: blocked_by(gates),
            quit_outcome: None,
        })?;
        verify(inputs.data_dir, &target.version, inputs.verify_inputs).map_err(|error| {
            InstallRefusal {
                error,
                blocked_by: blocked_by(gates),
                quit_outcome: None,
            }
        })?;
        let (reply_tx, reply_rx) = oneshot::channel();
        let policy = inputs.policy;
        let (pool, journal, installed_default) = (
            self.pool.clone(),
            self.journal.clone(),
            self.installed_default,
        );
        let readmit = Box::new(move || {
            let live = live_gates(&pool, &journal, installed_default);
            if policy == InstallPolicy::Automatic {
                install::admit_auto_baseline(auto_baseline_for(&pool), live)?;
            }
            install::admit_gates(policy, live)
        });
        let pending = PendingUpdaterHandoff {
            target: OwnedInstallTarget::Signed(OwnedPrepareInputs::from_borrowed(
                target.version,
                &inputs,
            )),
            staging_lease,
            swap_safe_only: false,
            reply: reply_tx,
            readmit,
            #[cfg(powertamer_mock)]
            mock_launches,
        };
        handoff_ctx.trigger.request_updater_quit(pending)?;
        match reply_rx.blocking_recv() {
            Ok(HandoffResult::CommittedAndExiting) => Ok(()),
            Ok(
                HandoffResult::Refused(refusal)
                | HandoffResult::RefusedWithReason(refusal, _)
                | HandoffResult::RefusedAndSettled(refusal, _, _),
            ) => Err(refusal),
            Err(_) => Err(InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: blocked_by(gates),
                quit_outcome: None,
            }),
        }
    }

    /// Runs Phase 1 and Phase 2 for a caller-approved `local` source package (ADR 0044 §§1–2,
    /// ADR 0038 §3, ADR 0047 §§2, 5).
    ///
    /// Probes Known Folders (`FOLDERID_RoamingAppData` / `FOLDERID_LocalAppData`) and `data_dir`
    /// for MSIX virtualization and binds `expected_package_digest` in both phases. Copies the
    /// external `package_path` into `updates\source\<package_digest>\` (strictly separate from
    /// ADR 0036 `updates\staged\`) and cleans up only that internal copy on any refusal or
    /// failure. Never modifies or deletes `package_path`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn install_source(
        &self,
        package_path: &Path,
        expected: &ExpectedSourceIdentity,
        expected_package_digest: &str,
        gates: GateInputs,
        current_exe: &Path,
        install_dir: &Path,
        data_dir: &Path,
        from_channel: &str,
        from_version: &str,
        from_label: &str,
        tx_id: &str,
    ) -> Result<VerifiedSourcePackage, Box<SourceInstallError>> {
        self.install_source_with(
            package_path,
            expected,
            expected_package_digest,
            gates,
            current_exe,
            install_dir,
            data_dir,
            from_channel,
            from_version,
            from_label,
            tx_id,
            install_env::other_session_active,
            || virtualization::probe_own_folders(data_dir),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn install_source_with(
        &self,
        package_path: &Path,
        expected: &ExpectedSourceIdentity,
        expected_package_digest: &str,
        gates: GateInputs,
        current_exe: &Path,
        install_dir: &Path,
        data_dir: &Path,
        from_channel: &str,
        from_version: &str,
        from_label: &str,
        tx_id: &str,
        other_session_check: impl FnOnce(&Path) -> bool,
        virt_probe: impl FnOnce() -> VirtualizationStatus,
    ) -> Result<VerifiedSourcePackage, Box<SourceInstallError>> {
        let refused = |error,
                       blocked,
                       reason: Option<&'static str>,
                       detail: Option<String>,
                       verified: Option<VerifiedSourcePackage>| {
            Err(Box::new(SourceInstallError {
                refusal: InstallRefusal {
                    error,
                    blocked_by: blocked,
                    quit_outcome: None,
                },
                reason,
                detail,
                verified,
                record: RefusalRecord::ByWorker,
            }))
        };
        let Some(handoff_ctx) = &self.handoff else {
            return refused(
                UpdateError::InProgress,
                blocked_by(gates),
                Some("not_installed"),
                None,
                None,
            );
        };
        if !self.installed_default {
            return refused(
                UpdateError::InProgress,
                blocked_by(gates),
                Some("not_installed"),
                None,
                None,
            );
        }
        // Fail-closed MSIX LocalCache virtualization self-probe before staging, copying, or
        // stopping the core (ADR 0047 §5). Never include raw machine paths or usernames.
        let virt = virt_probe();
        if let Some(reason) = virt.refusal_reason() {
            return refused(
                UpdateError::FileError,
                blocked_by(gates),
                Some(reason),
                virt.detail_code().map(str::to_owned),
                None,
            );
        }
        if !valid_sha256(expected_package_digest) {
            return refused(
                UpdateError::ArchiveInvalid,
                blocked_by(gates),
                Some("invalid_expected_package_digest"),
                None,
                None,
            );
        }
        // Phase 1: acquire exclusive staging.lock WITHOUT taking a second update.lock handle.
        let staging_lease = match UpdateLock::open(data_dir).acquire_staging_only(data_dir) {
            Ok(lease) => lease,
            Err(error) => {
                return refused(error, blocked_by(gates), Some("staging_locked"), None, None);
            }
        };
        if let Err(refusal) = install::admit_gates(InstallPolicy::UserConfirmed, gates) {
            return Err(Box::new(SourceInstallError {
                refusal,
                reason: Some("hard_gate_blocked"),
                detail: None,
                verified: None,
                record: RefusalRecord::ByWorker,
            }));
        }
        if other_session_check(install_dir) {
            let mut next = gates;
            next.other_session_active = true;
            return refused(
                UpdateError::OtherSessionActive,
                blocked_by(next),
                Some("other_session_active"),
                None,
                None,
            );
        }
        // Closed before reading the package or draining (ADR 0038 §3 Phase 1 step 3, ADR 0044 §3).
        #[cfg(powertamer_mock)]
        let mock_launches = match (handoff_ctx.close_mock_launches)() {
            Some(closed) => closed,
            None => {
                return refused(
                    UpdateError::MockRunning,
                    blocked_by(gates),
                    Some("mock_running"),
                    None,
                    None,
                );
            }
        };
        if tx::validate_roots(data_dir, install_dir).is_err() {
            return refused(
                UpdateError::FileError,
                blocked_by(gates),
                Some("invalid_roots"),
                None,
                None,
            );
        }
        match tx::load_tx(data_dir, install_dir) {
            Ok(None) => {}
            Ok(Some(_)) => {
                return refused(
                    UpdateError::InProgress,
                    blocked_by(gates),
                    Some("tx_in_progress"),
                    None,
                    None,
                );
            }
            Err(_) => {
                return refused(
                    UpdateError::FileError,
                    blocked_by(gates),
                    Some("tx_unreadable"),
                    None,
                    None,
                );
            }
        }
        // The sweep below must never reach a folder of the caller (ADR 0046 §1).
        match tx::package_is_in_source_root(package_path, data_dir) {
            Ok(false) => {}
            Ok(true) => {
                return refused(
                    UpdateError::ArchiveInvalid,
                    blocked_by(gates),
                    Some("invalid_package_path"),
                    None,
                    None,
                );
            }
            Err(error) => {
                return refused(
                    UpdateError::FileError,
                    blocked_by(gates),
                    Some("invalid_package_path"),
                    Some(error.to_string()),
                    None,
                );
            }
        }
        // Safe because no transaction is active and we hold exclusive `staging.lock`.
        if tx::cleanup_all_source_stages(data_dir).is_err() {
            return refused(
                UpdateError::FileError,
                blocked_by(gates),
                Some("cleanup_failed"),
                None,
                None,
            );
        }
        let verified = match source_package::verify_source_package(package_path, expected) {
            Ok(pkg) => pkg,
            Err(err) => {
                return refused(
                    err.update_error(),
                    blocked_by(gates),
                    Some(err.reason_code()),
                    Some(err.to_string()),
                    None,
                );
            }
        };
        if verified.package_digest != expected_package_digest {
            return refused(
                UpdateError::ChecksumMismatch,
                blocked_by(gates),
                Some("expected_package_digest_mismatch"),
                None,
                Some(verified),
            );
        }
        let disk_schemas = match DiskSchemas::read(data_dir) {
            Ok(disk) => disk,
            Err(error) => {
                return refused(
                    error,
                    blocked_by(gates),
                    Some("disk_schemas_unreadable"),
                    None,
                    Some(verified),
                );
            }
        };
        if let Err(err) = verified.check_schema_compatibility(&disk_schemas) {
            return refused(
                err.update_error(),
                blocked_by(gates),
                Some(err.reason_code()),
                Some(err.to_string()),
                Some(verified),
            );
        }
        let internal_stage_dir = tx::source_stage_dir(data_dir, &verified.package_digest);
        if tx::check_under_root(&updates_dir(data_dir), &internal_stage_dir).is_err() {
            return refused(
                UpdateError::FileError,
                blocked_by(gates),
                Some("invalid_roots"),
                None,
                Some(verified),
            );
        }
        let copied = match source_package::copy_and_verify_source_package(
            package_path,
            &internal_stage_dir,
            expected,
        ) {
            Ok(pkg) => pkg,
            Err(err) => {
                return refused(
                    err.update_error(),
                    blocked_by(gates),
                    Some(err.reason_code()),
                    Some(err.to_string()),
                    Some(verified),
                );
            }
        };
        let stage_guard = SourceStageGuard::new(internal_stage_dir.clone());
        if copied.package_digest != expected_package_digest {
            return refused(
                UpdateError::ChecksumMismatch,
                blocked_by(gates),
                Some("expected_package_digest_mismatch"),
                None,
                Some(copied),
            );
        }
        let disk_after_copy = match DiskSchemas::read(data_dir) {
            Ok(disk) => disk,
            Err(error) => {
                return refused(
                    error,
                    blocked_by(gates),
                    Some("disk_schemas_unreadable"),
                    None,
                    Some(copied),
                );
            }
        };
        if let Err(err) = copied.check_schema_compatibility(&disk_after_copy) {
            return refused(
                err.update_error(),
                blocked_by(gates),
                Some(err.reason_code()),
                Some(err.to_string()),
                Some(copied),
            );
        }
        let (reply_tx, reply_rx) = oneshot::channel();
        let (pool, journal, installed_default) = (
            self.pool.clone(),
            self.journal.clone(),
            self.installed_default,
        );
        let readmit = Box::new(move || {
            let live = live_gates(&pool, &journal, installed_default);
            install::admit_gates(InstallPolicy::UserConfirmed, live)
        });
        let expected_package_digest = expected_package_digest.to_owned();
        let pending = PendingUpdaterHandoff {
            target: OwnedInstallTarget::Source(OwnedSourcePrepareInputs {
                gates,
                current_exe: current_exe.to_path_buf(),
                install_dir: install_dir.to_path_buf(),
                data_dir: data_dir.to_path_buf(),
                from_channel: from_channel.to_owned(),
                from_version: from_version.to_owned(),
                from_label: from_label.to_owned(),
                tx_id: tx_id.to_owned(),
                internal_stage_dir,
                expected: expected.clone(),
                expected_package_digest,
                package_version: copied.version.clone(),
                stage_guard,
            }),
            staging_lease,
            swap_safe_only: false,
            reply: reply_tx,
            readmit,
            #[cfg(powertamer_mock)]
            mock_launches,
        };
        if let Err(refusal) = handoff_ctx.trigger.request_updater_quit(pending) {
            return Err(Box::new(SourceInstallError {
                refusal,
                reason: Some("drain_refused"),
                detail: None,
                verified: Some(copied),
                record: RefusalRecord::ByWorker,
            }));
        }
        let (refusal, reason, record) = match reply_rx.blocking_recv() {
            Ok(HandoffResult::CommittedAndExiting) => return Ok(copied),
            Ok(HandoffResult::Refused(refusal)) => {
                (refusal, "phase2_refused", RefusalRecord::ByWorker)
            }
            Ok(HandoffResult::RefusedWithReason(refusal, reason)) => {
                (refusal, reason, RefusalRecord::ByWorker)
            }
            Ok(HandoffResult::RefusedAndSettled(refusal, reason, record)) => {
                (refusal, reason, record)
            }
            Err(_) => {
                return refused(
                    UpdateError::InProgress,
                    blocked_by(gates),
                    Some("drain_refused"),
                    None,
                    Some(copied),
                );
            }
        };
        Err(Box::new(SourceInstallError {
            refusal,
            reason: Some(reason),
            detail: None,
            verified: Some(copied),
            record,
        }))
    }

    /// A snapshot for reporting, never permission to restart. Automatic admission
    /// also requires evidence of the Active tier and a drain preventing new jobs.
    pub(crate) fn gates(&self) -> GateInputs {
        live_gates(&self.pool, &self.journal, self.installed_default)
    }
}

/// Conservative baseline for Automatic apply. While the live tier engine is not yet wired
/// into `CoreState`, `away_or_drowsy` reports `true` so unattended Automatic restarts fail
/// closed without blocking `UserConfirmed` restarts.
fn auto_baseline_for(pool: &Weak<MonitorWorkerPool>) -> AutoApplyBaseline {
    let auth = wts::query_session_auth(wts::query_session_id().ok(), wts::is_remote_session());
    let yielded = pool.upgrade().is_none_or(|pool| pool.is_display_yielded());
    AutoApplyBaseline {
        session_locked: None,
        away_or_drowsy: true,
        paused_or_disabled_or_yielded: yielded
            || !auth.holds_physical_console()
            || auth.remote_or_disconnected,
    }
}

/// A snapshot of the hard safety gates (ADR 0009 §3), read from live state.
fn live_gates(
    pool: &Weak<MonitorWorkerPool>,
    journal: &Weak<JournalWriter>,
    installed_default: bool,
) -> GateInputs {
    if !installed_default {
        return GateInputs::UNKNOWN;
    }
    let peer = crate::paths::default_data_dir()
        .ok()
        .and_then(|data| startup::registered_root(&data))
        .filter(|root| startup::is_current(&root.join("powertamer.exe")))
        .is_none_or(|root| install_env::other_session_active(&root));
    let (Some(pool), Some(journal)) = (pool.upgrade(), journal.upgrade()) else {
        return GateInputs::UNKNOWN;
    };
    let auth = wts::query_session_auth(wts::query_session_id().ok(), wts::is_remote_session());
    GateInputs {
        // The resident has no lease.acquire implementation. Stream yield is
        // the worker pool's current indication of a remote-stream lease.
        lease_active: pool.is_display_yielded(),
        ddc_job_active: !pool.wait_all_workers_until(Instant::now()),
        passive_yielded: !auth.holds_physical_console() || auth.remote_or_disconnected,
        journal_blocks: !journal.holds_gate()
            || journal.is_degraded()
            || journal
                .entries()
                .iter()
                .any(|e| e.phase.has_unresolved_restore()),
        other_session_active: peer,
    }
}

fn refuse_before_handoff(
    updater: &UpdaterState,
    policy: InstallPolicy,
    gates: GateInputs,
    failed_auto_version: Option<&str>,
) -> Result<(), InstallRefusal> {
    install::admit_install(updater, policy, gates, failed_auto_version)?;
    Err(InstallRefusal {
        error: UpdateError::InProgress,
        blocked_by: blocked_by(gates),
        quit_outcome: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(powertamer_mock)]
    use {crate::mock_gate::MockGate, std::sync::atomic::Ordering};

    #[test]
    fn shared_reacquire_polls_within_its_budget_and_reports_the_cause() {
        use crate::gate::test_support::FakeConfigLock;
        let fake = FakeConfigLock::new();
        let lock = UpdateLock::new(Box::new(fake.clone()));

        let exclusive = lock.acquire_exclusive().unwrap();
        let started = Instant::now();
        assert_eq!(
            reacquire_shared_with(&lock, Duration::from_millis(120), || false).err(),
            Some(LockLost::Lock(LockError::Held))
        );
        assert!(started.elapsed() >= Duration::from_millis(120));
        drop(exclusive);

        // A holder that goes away within the budget lets the core take its lease back.
        let exclusive = lock.acquire_exclusive().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(exclusive);
        });
        assert!(reacquire_shared_with(&lock, Duration::from_secs(2), || false).is_ok());
        release.join().unwrap();

        // Session end stops the polling at once instead of using the whole budget.
        let exclusive = lock.acquire_exclusive().unwrap();
        let started = Instant::now();
        assert_eq!(
            reacquire_shared_with(&lock, Duration::from_secs(5), || true).err(),
            Some(LockLost::SessionEnd)
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(exclusive);

        fake.set_fail_io(true);
        assert!(matches!(
            reacquire_shared_with(&lock, Duration::from_millis(60), || false),
            Err(LockLost::Lock(LockError::Io { .. }))
        ));
    }
    use crate::updater::{
        lock::LockError,
        machine::{BuildRef, CheckOutcome, Phase},
        manifest::{Archive, File, Manifest, SchemaCeilings},
    };

    fn temp_dir(name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("pt-handoff-{name}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn staged_state(version: &str) -> (UpdaterState, BuildRef) {
        let mut state = UpdaterState::default();
        let build = BuildRef {
            version: version.into(),
            label: format!("v{version}"),
            channel: "stable".into(),
        };
        state.begin_check().unwrap();
        state
            .finish_check(
                CheckOutcome::Available(build.clone()),
                "2026-12-21T00:00:00Z".into(),
            )
            .unwrap();
        state.begin_download(1).unwrap();
        state.record_progress(1).unwrap();
        state.finish_download().unwrap();
        state.finish_verification().unwrap();
        (state, build)
    }

    fn fake_verified(version: &str) -> VerifiedManifest {
        VerifiedManifest {
            manifest: Manifest {
                schema_version: 1,
                channel: Channel::Stable,
                arch: "x64".into(),
                version: version.into(),
                label: format!("v{version}"),
                published_at_utc: "2026-12-21T00:00:00Z".into(),
                archive: Archive {
                    filename: format!("powertamer-{version}-windows-x64.zip"),
                    url: format!(
                        "https://github.com/Aristotelesqc/PowerTamer/releases/download/v{version}/powertamer-{version}-windows-x64.zip"
                    ),
                    size_bytes: 10,
                    sha256: "a".repeat(64),
                },
                files: vec![File {
                    path: "powertamer.exe".into(),
                    size_bytes: 5,
                    sha256: "a".repeat(64),
                }],
                min_supported_upgrade_from: "0.1.0".into(),
                elevated_helper_protocol_version: 1,
                schema_ceilings: SchemaCeilings {
                    config: 1,
                    journal: 1,
                },
                capabilities: Vec::new(),
            },
            raw_json: Vec::new(),
            signature: String::new(),
        }
    }

    fn owned_inputs(data: &Path, exe: &Path, version: &str) -> OwnedPrepareInputs {
        OwnedPrepareInputs {
            policy: InstallPolicy::UserConfirmed,
            gates: GateInputs::CLEAR,
            failed_auto_version: None,
            current_exe: exe.to_path_buf(),
            install_dir: data.to_path_buf(),
            data_dir: data.to_path_buf(),
            from_channel: "stable".into(),
            from_version: "0.2.0".into(),
            from_label: "v0.2.0".into(),
            tx_id: "tx-test-1".into(),
            target_version: version.into(),
            channel: Channel::Stable,
            running: SemVer::parse("0.2.0").unwrap(),
            channel_state: State::default(),
            stable_base_floor: SemVer::parse("0.1.0").unwrap(),
            on_disk_schemas: (1, 1),
            confirmed_channel_switch: false,
            confirmed_downgrade: false,
            trusted_keys: &[],
        }
    }

    #[cfg(powertamer_mock)]
    fn mock_launches(
        gate: &'static MockGate,
    ) -> Arc<dyn Fn() -> Option<LaunchesClosed> + Send + Sync> {
        Arc::new(move || gate.close(|| false))
    }

    #[cfg(powertamer_mock)]
    fn no_mocks() -> Arc<dyn Fn() -> Option<LaunchesClosed> + Send + Sync> {
        mock_launches(Box::leak(Box::default()))
    }

    struct StubTrigger {
        result: Mutex<Option<HandoffResult>>,
    }

    impl UpdaterQuitTrigger for StubTrigger {
        fn request_updater_quit(
            &self,
            handoff: PendingUpdaterHandoff,
        ) -> Result<(), InstallRefusal> {
            let outcome = self
                .result
                .lock()
                .unwrap()
                .take()
                .unwrap_or(HandoffResult::CommittedAndExiting);
            let _ = handoff.reply.send(outcome);
            Ok(())
        }
    }

    #[test]
    fn isolated_resident_never_reports_clear_or_offers_restart() {
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: false,
            rolled_back: false,
            handoff: None,
        };
        assert!(!resident.can_handoff());
        assert_eq!(resident.gates(), GateInputs::UNKNOWN);
    }

    #[test]
    fn shared_lease_refusal_keeps_the_build_without_hiding_a_peer_refusal() {
        let (state, build) = staged_state("1.2.3");
        for policy in [InstallPolicy::Automatic, InstallPolicy::UserConfirmed] {
            for (gates, error) in [
                (GateInputs::CLEAR, UpdateError::InProgress),
                (GateInputs::UNKNOWN, UpdateError::OtherSessionActive),
            ] {
                let refusal = refuse_before_handoff(&state, policy, gates, None).unwrap_err();
                assert_eq!(refusal.error, error);
                assert_eq!(refusal.blocked_by, blocked_by(gates));
                assert!(refusal.quit_outcome.is_none());
                assert_eq!(state.phase(), Phase::Staged);
                assert_eq!(state.target(), Some(&build));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn contended_staging_lock_refuses_without_touching_update_lock_or_staged_files() {
        let data = temp_dir("staging-contended");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();
        let staged_file = stage::staged_build_dir(&data, "1.2.3").join("keep");
        fs::create_dir_all(staged_file.parent().unwrap()).unwrap();
        fs::write(&staged_file, b"ok").unwrap();

        let lock = UpdateLock::open(&data);
        let shared = lock.acquire_shared().unwrap();
        let held_staging = lock.acquire_staging_only(&data).unwrap();

        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(shared))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: Arc::new(StubTrigger {
                    result: Mutex::new(None),
                }),
                #[cfg(powertamer_mock)]
                close_mock_launches: no_mocks(),
            }),
        };
        let (state, _build) = staged_state("1.2.3");
        let owned = owned_inputs(&data, &exe, "1.2.3");
        let refusal = resident
            .install_with(
                &state,
                owned.as_prepare_inputs(),
                AutoApplyBaseline {
                    session_locked: Some(false),
                    away_or_drowsy: false,
                    paused_or_disabled_or_yielded: false,
                },
                |_| false,
                |_, v, _| Ok(fake_verified(v)),
            )
            .unwrap_err();
        assert_eq!(refusal.error, UpdateError::InProgress);
        // Shared update.lock remains held (exclusive acquisition still fails).
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        assert!(staged_file.exists());
        drop(held_staging);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn phase2_contended_update_lock_reacquires_shared_and_leaves_no_tx() {
        let data = temp_dir("phase2-contended");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();
        let lock = UpdateLock::open(&data);
        let core_shared = lock.acquire_shared().unwrap();
        let ui_shared = lock.acquire_shared().unwrap();
        let slot = Mutex::new(Some(core_shared));
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));

        let outcome = phase2_handoff(
            &slot,
            &lock,
            &inputs,
            false,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |_, _, _| panic!("must not spawn supervisor when update.lock is contended"),
        );
        assert!(matches!(
            outcome,
            Phase2Outcome::AbortedKeepRunning(_, None)
        ));
        // A core of another session keeps its own name, as in Phase 1.
        let outcome = phase2_handoff(
            &slot,
            &lock,
            &inputs,
            false,
            |_| true,
            |_, v, _| Ok(fake_verified(v)),
            |_, _, _| panic!("must not spawn supervisor when update.lock is contended"),
        );
        assert!(matches!(
            outcome,
            Phase2Outcome::AbortedKeepRunning(ref r, Some("other_session_active"))
                if r.error == UpdateError::OtherSessionActive
        ));
        // Core re-acquired shared update.lock into the slot.
        assert!(slot.lock().unwrap().is_some());
        assert!(!tx::tx_path(&data).exists());
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        drop(ui_shared);
        drop(slot);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn a_lock_taken_by_another_process_during_phase2_ends_in_update_lock_lost() {
        let data = temp_dir("phase2-lock-lost");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();
        let lock = UpdateLock::open(&data);
        let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
        let ui_shared = lock.acquire_shared().unwrap();
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));
        let intruder = std::cell::RefCell::new(None);

        let outcome = phase2_handoff_with(
            &slot,
            &lock,
            &inputs,
            false,
            |_| {
                // Between the failed exclusive attempt and the shared re-acquire, another
                // process (an installer, say) takes update.lock exclusively.
                drop(ui_shared);
                *intruder.borrow_mut() = Some(UpdateLock::open(&data).acquire_exclusive().unwrap());
                false
            },
            |_, v, _| Ok(fake_verified(v)),
            |_, _, _| panic!("must not spawn supervisor when update.lock is contended"),
            || false,
        );
        // ADR 0038 §3 (D1): after the 5 s budget the core exits without a supervisor and logs
        // update_lock_lost with the cause; nothing was written.
        assert!(matches!(
            outcome,
            Phase2Outcome::ExitWithoutSupervisor(_, LockLost::Lock(LockError::Held))
        ));
        assert!(slot.lock().unwrap().is_none());
        assert!(!tx::tx_path(&data).exists());
        drop(intruder);
        let _ = fs::remove_dir_all(data);
    }

    /// Stands in for a supervisor that inherited the exclusive handle: a duplicate shares the
    /// same lock until it is closed.
    #[cfg(windows)]
    fn inherited_copy(prepared: &PreparedInstall) -> std::os::windows::io::OwnedHandle {
        use std::os::windows::io::BorrowedHandle;
        let raw = prepared.exclusive_lock.raw_handle().unwrap();
        // SAFETY: the prepared lease keeps the handle open for this call.
        unsafe { BorrowedHandle::borrow_raw(raw) }
            .try_clone_to_owned()
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn an_unresolved_supervisor_that_still_holds_the_lock_keeps_the_transaction() {
        let data = temp_dir("phase2-unresolved-held");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"known-good-core").unwrap();
        let lock = UpdateLock::open(&data);
        let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));
        let mut supervisor_copy = None;

        let outcome = phase2_handoff_with(
            &slot,
            &lock,
            &inputs,
            false,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |prepared, _, _| {
                supervisor_copy = Some(inherited_copy(prepared));
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("terminate_failed"),
                ))
            },
            || false,
        );
        assert!(matches!(
            outcome,
            Phase2Outcome::ExitSupervisorUnresolved {
                session_end: false,
                ..
            }
        ));
        // The transaction stays for the supervisor or the next start (ADR 0038 §3).
        assert!(tx::tx_path(&data).exists());
        assert!(slot.lock().unwrap().is_none());
        assert_eq!(lock.acquire_shared().err(), Some(LockError::Held));
        drop(supervisor_copy);
        assert!(lock.acquire_shared().is_ok());
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn session_end_stops_waiting_for_an_unresolved_supervisor_and_keeps_the_transaction() {
        let data = temp_dir("phase2-unresolved-session-end");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"known-good-core").unwrap();
        let lock = UpdateLock::open(&data);
        let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));
        let mut supervisor_copy = None;

        let outcome = phase2_handoff_with(
            &slot,
            &lock,
            &inputs,
            false,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |prepared, _, _| {
                supervisor_copy = Some(inherited_copy(prepared));
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("wait_failed"),
                ))
            },
            || true,
        );
        assert!(matches!(
            outcome,
            Phase2Outcome::ExitSupervisorUnresolved {
                session_end: true,
                ..
            }
        ));
        assert!(tx::tx_path(&data).exists());
        drop(supervisor_copy);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn an_unresolved_supervisor_that_released_the_lock_is_reconciled_and_the_core_resumes() {
        let data = temp_dir("phase2-unresolved-gone");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"known-good-core").unwrap();
        let lock = UpdateLock::open(&data);
        let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));

        let outcome = phase2_handoff_with(
            &slot,
            &lock,
            &inputs,
            false,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |_, _, _| {
                Err(SpawnFailure::Unresolved(
                    UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                ))
            },
            || false,
        );
        // Taking update.lock exclusively again proves that no supervisor holds it, so the
        // Staging transaction is removed as startup would, and the core keeps running.
        assert!(matches!(outcome, Phase2Outcome::AbortedKeepRunning(_, _)));
        assert!(!tx::tx_path(&data).exists());
        assert!(slot.lock().unwrap().is_some());
        drop(slot);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn a_journal_that_cannot_be_reconciled_is_kept_when_an_unresolved_supervisor_is_gone() {
        // An unreadable journal, then one that the supervisor advanced past `Staging`.
        for past_staging in [false, true] {
            let data = temp_dir(if past_staging {
                "phase2-unresolved-backing-up"
            } else {
                "phase2-unresolved-unreadable"
            });
            let exe = data.join("powertamer.exe");
            fs::write(&exe, b"known-good-core").unwrap();
            let lock = UpdateLock::open(&data);
            let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
            let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));

            let outcome = phase2_handoff_with(
                &slot,
                &lock,
                &inputs,
                false,
                |_| false,
                |_, v, _| Ok(fake_verified(v)),
                |prepared, _, _| {
                    if past_staging {
                        let mut record = prepared.tx.clone();
                        record.phase = tx::TxPhase::BackingUp;
                        record.old_files = record.new_files.clone();
                        tx::save_tx(&prepared.tx_file, &record).unwrap();
                    } else {
                        fs::write(&prepared.tx_file, b"{}").unwrap();
                    }
                    Err(SpawnFailure::Unresolved(
                        UnresolvedSupervisor::without_handle("exit_wait_timed_out"),
                    ))
                },
                || false,
            );
            assert!(matches!(outcome, Phase2Outcome::ExitJournalUnreconciled(_)));
            // Left for the next start's recovery under the exclusive lock (ADR 0009 §3 step 6).
            assert!(tx::tx_path(&data).exists());
            let _ = fs::remove_dir_all(data);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_supervisor_proven_gone_lets_phase2_remove_the_transaction() {
        let data = temp_dir("phase2-not-running");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"known-good-core").unwrap();
        let lock = UpdateLock::open(&data);
        let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));

        let outcome = phase2_handoff_with(
            &slot,
            &lock,
            &inputs,
            false,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |_, _, _| {
                Err(SpawnFailure::NotRunning(std::io::Error::other(
                    "supervisor handoff failed",
                )))
            },
            || false,
        );
        assert!(matches!(outcome, Phase2Outcome::AbortedKeepRunning(_, _)));
        assert!(!tx::tx_path(&data).exists());
        assert!(slot.lock().unwrap().is_some());
        drop(slot);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn phase2_succeeds_with_zero_gap_exclusive_lock_transfer() {
        let data = temp_dir("phase2-ok");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"known-good-core").unwrap();
        let lock = UpdateLock::open(&data);
        let core_shared = lock.acquire_shared().unwrap();
        let slot = Mutex::new(Some(core_shared));
        let inputs = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));
        let mut saw_exclusive = false;

        let outcome = phase2_handoff(
            &slot,
            &lock,
            &inputs,
            true,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |prepared, _pid, keep_awake| {
                assert!(keep_awake);
                assert!(prepared.exclusive_lock.raw_handle().is_some());
                assert_eq!(lock.acquire_shared().err(), Some(LockError::Held));
                assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
                assert!(prepared.tx_file.exists());
                saw_exclusive = true;
                Ok(())
            },
        );
        assert!(matches!(outcome, Phase2Outcome::SpawnedSupervisor));
        assert!(saw_exclusive);
        assert!(slot.lock().unwrap().is_none());
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn automatic_apply_gates_refuse_unclean_baseline_and_failed_auto_version() {
        let data = temp_dir("auto-gates");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();
        let lock = UpdateLock::open(&data);
        let shared = lock.acquire_shared().unwrap();
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(shared))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: Arc::new(StubTrigger {
                    result: Mutex::new(None),
                }),
                #[cfg(powertamer_mock)]
                close_mock_launches: no_mocks(),
            }),
        };
        let (state, build) = staged_state("1.2.3");

        // Unclean baseline (locked / away / yielded) refuses Automatic apply.
        for baseline in [
            AutoApplyBaseline {
                session_locked: Some(true),
                away_or_drowsy: false,
                paused_or_disabled_or_yielded: false,
            },
            AutoApplyBaseline {
                session_locked: None,
                away_or_drowsy: false,
                paused_or_disabled_or_yielded: false,
            },
            AutoApplyBaseline {
                session_locked: Some(false),
                away_or_drowsy: true,
                paused_or_disabled_or_yielded: false,
            },
            AutoApplyBaseline {
                session_locked: Some(false),
                away_or_drowsy: false,
                paused_or_disabled_or_yielded: true,
            },
        ] {
            let mut owned = owned_inputs(&data, &exe, "1.2.3");
            owned.policy = InstallPolicy::Automatic;
            assert!(
                resident
                    .install_with(
                        &state,
                        owned.as_prepare_inputs(),
                        baseline,
                        |_| false,
                        |_, v, _| Ok(fake_verified(v)),
                    )
                    .is_err()
            );
            assert_eq!(state.phase(), Phase::Staged);
            assert_eq!(state.target(), Some(&build));
        }

        // failed_auto_version match refuses Automatic apply.
        let mut owned = owned_inputs(&data, &exe, "1.2.3");
        owned.policy = InstallPolicy::Automatic;
        owned.failed_auto_version = Some("1.2.3".into());
        let err = resident
            .install_with(
                &state,
                owned.as_prepare_inputs(),
                AutoApplyBaseline {
                    session_locked: Some(false),
                    away_or_drowsy: false,
                    paused_or_disabled_or_yielded: false,
                },
                |_| false,
                |_, v, _| Ok(fake_verified(v)),
            )
            .unwrap_err();
        assert_eq!(err.error, UpdateError::RollbackTriggered);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn a_running_mock_refuses_the_install_before_anything_drains() {
        let data = temp_dir("mock-running");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();
        let lock = UpdateLock::open(&data);
        let gate: &'static MockGate = Box::leak(Box::default());

        /// Checks what the window thread sees, then refuses there.
        struct WindowThread {
            gate: &'static MockGate,
            reached: AtomicBool,
        }
        impl UpdaterQuitTrigger for WindowThread {
            fn request_updater_quit(
                &self,
                handoff: PendingUpdaterHandoff,
            ) -> Result<(), InstallRefusal> {
                self.reached.store(true, Ordering::Release);
                assert!(self.gate.begin_launch().is_none());
                Err(InstallRefusal {
                    error: UpdateError::InProgress,
                    blocked_by: blocked_by(handoff.target.gates()),
                    quit_outcome: None,
                })
            }
        }
        let window = Arc::new(WindowThread {
            gate,
            reached: AtomicBool::new(false),
        });
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(lock.acquire_shared().unwrap()))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: window.clone(),
                close_mock_launches: mock_launches(gate),
            }),
        };
        let (state, build) = staged_state("1.2.3");
        let install = |verify: fn(&str) -> Result<VerifiedManifest, UpdateError>| {
            let owned = owned_inputs(&data, &exe, "1.2.3");
            resident
                .install_with(
                    &state,
                    owned.as_prepare_inputs(),
                    AutoApplyBaseline {
                        session_locked: Some(false),
                        away_or_drowsy: false,
                        paused_or_disabled_or_yielded: false,
                    },
                    |_| false,
                    |_, version, _| verify(version),
                )
                .unwrap_err()
        };

        // While a mock is open: refused before the payload is read or the window is asked.
        let mock = gate.begin_launch().unwrap();
        let refusal = install(|_| panic!("refused before the payload is verified"));
        assert_eq!(refusal.error, UpdateError::MockRunning);
        assert!(refusal.blocked_by.is_empty() && refusal.quit_outcome.is_none());
        assert!(!window.reached.load(Ordering::Acquire));
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        assert_eq!(state.target(), Some(&build));
        drop(mock);

        // Each later refusal reopens mock launches, on the worker and on the window thread.
        let refusal = install(|_| Err(UpdateError::ChecksumMismatch));
        assert_eq!(refusal.error, UpdateError::ChecksumMismatch);
        assert!(gate.begin_launch().is_some());
        let refusal = install(|version| Ok(fake_verified(version)));
        assert_eq!(refusal.error, UpdateError::InProgress);
        assert!(window.reached.load(Ordering::Acquire));
        assert!(gate.begin_launch().is_some());
        assert_eq!(state.phase(), Phase::Staged);
        drop(resident);
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn refused_quit_drain_preserves_shared_lock_and_staged_build() {
        use crate::quit::{Outcome, Restoration};

        let data = temp_dir("drain-refused");
        let exe = data.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();
        let staged_file = stage::staged_build_dir(&data, "1.2.3").join("keep");
        fs::create_dir_all(staged_file.parent().unwrap()).unwrap();
        fs::write(&staged_file, b"ok").unwrap();

        let lock = UpdateLock::open(&data);
        let shared = lock.acquire_shared().unwrap();
        let refused_outcome = Outcome {
            restoration: Restoration::Incomplete,
            unresolved_records: 1,
            workers_in_flight: 0,
            ui_exited: false,
        };
        let refusal = InstallRefusal {
            error: UpdateError::InProgress,
            blocked_by: vec![],
            quit_outcome: Some(refused_outcome),
        };
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(shared))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: Arc::new(StubTrigger {
                    result: Mutex::new(Some(HandoffResult::Refused(refusal.clone()))),
                }),
                #[cfg(powertamer_mock)]
                close_mock_launches: no_mocks(),
            }),
        };
        let (state, build) = staged_state("1.2.3");
        let owned = owned_inputs(&data, &exe, "1.2.3");
        let got = resident
            .install_with(
                &state,
                owned.as_prepare_inputs(),
                AutoApplyBaseline {
                    session_locked: Some(false),
                    away_or_drowsy: false,
                    paused_or_disabled_or_yielded: false,
                },
                |_| false,
                |_, v, _| Ok(fake_verified(v)),
            )
            .unwrap_err();
        assert_eq!(got, refusal);
        // Shared update.lock stayed held continuously and staged build stayed intact.
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        assert!(staged_file.exists());
        assert_eq!(state.phase(), Phase::Staged);
        assert_eq!(state.target(), Some(&build));
        drop(resident);
        let _ = fs::remove_dir_all(data);
    }

    /// ADR 0044 §4: the caller of a source install can tell a stop that was not clean from a
    /// person who quit, and the record says the same as the answer.
    #[cfg(windows)]
    #[test]
    fn a_refused_stop_keeps_its_cause_and_settles_its_record() {
        use crate::quit::{Outcome, Restoration};

        let data = temp_dir("refusal-cause");
        let lock = UpdateLock::open(&data);
        let shared = lock.acquire_shared().unwrap();
        let staging = lock.acquire_staging_only(&data).unwrap();
        let digest = "b".repeat(64);
        let stage_dir = tx::source_stage_dir(&data, &digest);
        let source = OwnedInstallTarget::Source(OwnedSourcePrepareInputs {
            gates: GateInputs::CLEAR,
            current_exe: data.join("powertamer.exe"),
            install_dir: data.clone(),
            data_dir: data.clone(),
            from_channel: "dev".into(),
            from_version: "0.1.0-dev.1".into(),
            from_label: "v0.1.0-dev.1".into(),
            tx_id: "cause".into(),
            internal_stage_dir: stage_dir.clone(),
            expected: ExpectedSourceIdentity {
                commit: "0123456789abcdef0123456789abcdef01234567".into(),
                source_digest: "a".repeat(64),
            },
            expected_package_digest: digest.clone(),
            package_version: "0.1.0-local".into(),
            stage_guard: SourceStageGuard::new(stage_dir),
        });
        let refusal = InstallRefusal {
            error: UpdateError::InProgress,
            blocked_by: vec![crate::updater::machine::Gate::Lease],
            quit_outcome: Some(Outcome {
                restoration: Restoration::Incomplete,
                unresolved_records: 1,
                workers_in_flight: 0,
                ui_exited: true,
            }),
        };
        let record = || {
            store::load(&store::state_path(&data))
                .unwrap()
                .last_source_install
        };

        // The worker, or nobody, writes for these: `state.json` does not even appear.
        let untouched = |cause: RefusalCause, expected: HandoffResult| {
            assert_eq!(source.refusal(&staging, refusal.clone(), cause), expected);
            assert!(!store::state_path(&data).exists());
        };
        untouched(
            RefusalCause::Gate,
            HandoffResult::RefusedWithReason(refusal.clone(), "hard_gate_blocked"),
        );
        untouched(
            RefusalCause::Phase2(None),
            HandoffResult::Refused(refusal.clone()),
        );
        untouched(
            RefusalCause::Phase2(Some("checksum_mismatch")),
            HandoffResult::RefusedWithReason(refusal.clone(), "checksum_mismatch"),
        );
        for reason in [
            "update_lock_lost",
            "session_end",
            "supervisor_unresolved",
            "journal_unreconciled",
        ] {
            untouched(
                RefusalCause::OwnerUnknown(reason),
                HandoffResult::RefusedAndSettled(refusal.clone(), reason, RefusalRecord::Untouched),
            );
        }

        for (cause, reason) in [
            (RefusalCause::NotClean, "restoration_not_clean"),
            (RefusalCause::UserQuit, "user_quit"),
            // A quit that joined wins over the gate that came back.
            (RefusalCause::Gate.unless_user_quit(true), "user_quit"),
        ] {
            let answer = source.refusal(&staging, refusal.clone(), cause);
            let HandoffResult::RefusedAndSettled(_, told, RefusalRecord::Written(written)) = answer
            else {
                panic!("{reason}: the window thread must settle the record");
            };
            assert_eq!(told, reason);
            assert_eq!(record().as_ref(), Some(&*written));
            assert_eq!(written.outcome, "refused");
            assert_eq!(written.reason.as_deref(), Some(reason));
            assert_eq!(written.version.as_deref(), Some("0.1.0-local"));
            assert_eq!(written.package_digest.as_deref(), Some(digest.as_str()));
            let restoration = written.quit_outcome.map(|quit| quit.restoration);
            let expected = (reason == "restoration_not_clean").then(|| "incomplete".to_owned());
            assert_eq!(restoration, expected);
        }
        assert_eq!(
            RefusalCause::Gate.unless_user_quit(false),
            RefusalCause::Gate
        );

        // A signed install has no such record, so nothing about the last one changes.
        let before = record();
        let exe = data.join("powertamer.exe");
        let signed = OwnedInstallTarget::Signed(owned_inputs(&data, &exe, "1.2.3"));
        assert_eq!(
            signed.refusal(&staging, refusal.clone(), RefusalCause::NotClean),
            HandoffResult::RefusedWithReason(refusal, "restoration_not_clean")
        );
        assert_eq!(record(), before);
        drop((staging, shared));
        let _ = fs::remove_dir_all(data);
    }

    #[cfg(windows)]
    #[test]
    fn install_source_never_deletes_external_folder_and_cleans_internal_copy_on_refusal_or_tamper()
    {
        let root = temp_dir("source-handoff");
        let data = root.join("data");
        let install = root.join("install");
        let ext_pkg = root.join("external-source-pkg");
        let signed_stage = stage::staged_build_dir(&data, "0.2.0-dev.9");
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(&signed_stage).unwrap();
        let exe = install.join("powertamer.exe");
        fs::write(&exe, b"known-good-core").unwrap();
        fs::write(signed_stage.join("keep-signed"), b"signed").unwrap();

        let (expected, pkg_digest) = source_package::write_test_package(
            &ext_pkg,
            "0.1.0-local",
            "0123456789abcdef0123456789abcdef01234567",
            &"a".repeat(64),
            b"core-v2",
            b"ui-v2",
            b"cli-v2",
            1,
            1,
        );
        let internal_stage = tx::source_stage_dir(&data, &pkg_digest);
        let lock = UpdateLock::open(&data);

        // 1. Hard gate refusal keeps external folder untouched and creates no internal copy.
        let trigger = Arc::new(StubTrigger {
            result: Mutex::new(None),
        });
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(lock.acquire_shared().unwrap()))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: trigger.clone(),
                #[cfg(powertamer_mock)]
                close_mock_launches: no_mocks(),
            }),
        };
        let mut lease_gates = GateInputs::CLEAR;
        lease_gates.lease_active = true;
        let err = *resident
            .install_source_with(
                &ext_pkg,
                &expected,
                &pkg_digest,
                lease_gates,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-1",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::InProgress);
        assert_eq!(err.reason, Some("hard_gate_blocked"));
        assert!(ext_pkg.is_dir());
        assert!(!internal_stage.exists());
        assert!(signed_stage.join("keep-signed").exists());

        // 1b. Virtualization self-probe refusals happen before sweeping, copying, or stopping
        //     the core and never include raw paths in `detail` (ADR 0047 §5).
        let sentinel = tx::source_stage_dir(&data, &"8".repeat(64));
        fs::create_dir_all(&sentinel).unwrap();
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
                VirtualizationStatus::Virtualized {
                    roaming: false,
                    local: true,
                },
                "appdata_virtualized",
                None,
            ),
            (
                VirtualizationStatus::Indeterminate(
                    virtualization::IndeterminateReason::ScanFailed,
                ),
                "virtualization_probe_failed",
                Some("scan_failed"),
            ),
        ] {
            let err = *resident
                .install_source_with(
                    &ext_pkg,
                    &expected,
                    &pkg_digest,
                    GateInputs::CLEAR,
                    &exe,
                    &install,
                    &data,
                    "local",
                    "0.1.0-local",
                    "v0.1.0-local",
                    "src-virt",
                    |_| false,
                    || status,
                )
                .unwrap_err();
            assert_eq!(err.refusal.error, UpdateError::FileError);
            assert_eq!(err.reason, Some(expected_reason));
            assert_eq!(err.detail.as_deref(), expected_detail);
            assert!(err.verified.is_none());
            assert!(sentinel.exists(), "must refuse before sweeping or copying");
            assert!(!internal_stage.exists());
            assert!(ext_pkg.is_dir());
        }
        fs::remove_dir_all(&sentinel).unwrap();

        // 1c. Phase 1 `expected_package_digest` invalid format and mismatch refuse before copy.
        let err = *resident
            .install_source_with(
                &ext_pkg,
                &expected,
                "not-a-digest",
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-bad-pkg-digest",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::ArchiveInvalid);
        assert_eq!(err.reason, Some("invalid_expected_package_digest"));
        assert!(err.detail.is_none());
        assert!(!internal_stage.exists());

        let err = *resident
            .install_source_with(
                &ext_pkg,
                &expected,
                &"f".repeat(64),
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-pkg-digest-mismatch",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::ChecksumMismatch);
        assert_eq!(err.reason, Some("expected_package_digest_mismatch"));
        assert!(err.detail.is_none());
        assert_eq!(err.verified.unwrap().package_digest, pkg_digest);
        assert!(!internal_stage.exists());
        assert!(ext_pkg.is_dir());

        // 2. Permanent refusal (mismatched commit) sweeps orphan `updates\source\*` dirs, leaves
        //    signed staged and external folders intact, and reports `identity_mismatch`.
        let orphan = tx::source_stage_dir(&data, &"9".repeat(64));
        fs::create_dir_all(&orphan).unwrap();
        fs::write(orphan.join("stale"), b"orphan").unwrap();
        let wrong = ExpectedSourceIdentity {
            commit: "ffffffffffffffffffffffffffffffffffffffff".into(),
            source_digest: expected.source_digest.clone(),
        };
        let err = *resident
            .install_source_with(
                &ext_pkg,
                &wrong,
                &pkg_digest,
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-2",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::ArchiveInvalid);
        assert_eq!(err.reason, Some("identity_mismatch"));
        assert!(err.verified.is_none());
        assert!(err.detail.is_some());
        assert!(!orphan.exists());
        assert!(ext_pkg.is_dir());
        assert!(!internal_stage.exists());
        assert!(signed_stage.join("keep-signed").exists());

        // 2b. A package with `source_install: 0` is refused before core stop and leaves the
        //     external folder untouched.
        let old_pkg = root.join("old-source-pkg");
        let (old_expected, old_pkg_digest) = source_package::write_test_package(
            &old_pkg,
            "0.1.0-local",
            "0123456789abcdef0123456789abcdef01234567",
            &"a".repeat(64),
            b"core-v0",
            b"ui-v0",
            b"cli-v0",
            1,
            1,
        );
        let manifest_path = old_pkg.join("manifest.json");
        let manifest_text = fs::read_to_string(&manifest_path)
            .unwrap()
            .replace("\"source_install\": 1", "\"source_install\": 0");
        fs::write(&manifest_path, manifest_text).unwrap();
        let err = *resident
            .install_source_with(
                &old_pkg,
                &old_expected,
                &old_pkg_digest,
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-2b",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::ArchiveInvalid);
        assert_eq!(err.reason, Some("unsupported_source_install"));
        assert!(err.verified.is_none());
        assert!(old_pkg.is_dir());
        assert!(!tx::source_root_dir(&data).exists());

        // 2c. A package inside `updates\source\`, or that folder itself, is refused before the
        //     sweep, and nothing in it is deleted. The last path is over 260 characters.
        let inside = tx::source_root_dir(&data).join("callers-package");
        fs::create_dir_all(&inside).unwrap();
        fs::write(inside.join("keep"), b"caller").unwrap();
        let long = inside.join("x".repeat(240));
        fs::create_dir_all(&long).unwrap();
        for package in [
            inside.clone(),
            tx::source_root_dir(&data),
            ext_pkg
                .join("..")
                .join("data")
                .join("updates")
                .join("SOURCE")
                .join("callers-package"),
            long,
        ] {
            let err = *resident
                .install_source_with(
                    &package,
                    &expected,
                    &pkg_digest,
                    GateInputs::CLEAR,
                    &exe,
                    &install,
                    &data,
                    "local",
                    "0.1.0-local",
                    "v0.1.0-local",
                    "src-2c",
                    |_| false,
                    || VirtualizationStatus::NotVirtualized,
                )
                .unwrap_err();
            assert_eq!(err.refusal.error, UpdateError::ArchiveInvalid);
            assert_eq!(err.reason, Some("invalid_package_path"));
            assert!(inside.join("keep").exists(), "{}", package.display());
        }
        fs::remove_dir_all(tx::source_root_dir(&data)).unwrap();

        // 3. Refusal after copying into `updates\source\<digest>` deletes internal copy via Drop
        //    guard and preserves external folder and signed staged folder.
        let refuse_trigger = Arc::new(StubTrigger {
            result: Mutex::new(Some(HandoffResult::Refused(InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: Vec::new(),
                quit_outcome: None,
            }))),
        });
        let refusing_resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(lock.acquire_shared().unwrap()))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: refuse_trigger.clone(),
                #[cfg(powertamer_mock)]
                close_mock_launches: no_mocks(),
            }),
        };
        let err = *refusing_resident
            .install_source_with(
                &ext_pkg,
                &expected,
                &pkg_digest,
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-3",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::InProgress);
        assert_eq!(err.reason, Some("phase2_refused"));
        assert_eq!(err.record, RefusalRecord::ByWorker);
        assert_eq!(err.verified.unwrap().package_digest, pkg_digest);
        assert!(!internal_stage.exists());
        assert!(ext_pkg.is_dir());
        assert!(signed_stage.join("keep-signed").exists());

        // 3b. What the window thread settled reaches the caller unchanged.
        *refuse_trigger.result.lock().unwrap() = Some(HandoffResult::RefusedAndSettled(
            InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: Vec::new(),
                quit_outcome: None,
            },
            "supervisor_unresolved",
            RefusalRecord::Untouched,
        ));
        let err = *refusing_resident
            .install_source_with(
                &ext_pkg,
                &expected,
                &pkg_digest,
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-3b",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.reason, Some("supervisor_unresolved"));
        assert_eq!(err.record, RefusalRecord::Untouched);

        // Drop earlier Phase 1 residents so their shared `update.lock` leases do not block
        // Phase 2's exclusive acquisition.
        drop(refusing_resident);
        drop(resident);

        // 4. Phase 2 tamper detection between Phase 1 copy and Phase 2 prepare deletes internal
        //    copy and preserves external folder.
        source_package::copy_and_verify_source_package(&ext_pkg, &internal_stage, &expected)
            .unwrap();
        fs::write(
            internal_stage.join("powertamer.exe"),
            b"tampered-mid-flight",
        )
        .unwrap();
        let slot = Mutex::new(Some(lock.acquire_shared().unwrap()));
        let target = OwnedInstallTarget::Source(OwnedSourcePrepareInputs {
            gates: GateInputs::CLEAR,
            current_exe: exe.clone(),
            install_dir: install.clone(),
            data_dir: data.clone(),
            from_channel: "local".into(),
            from_version: "0.1.0-local".into(),
            from_label: "v0.1.0-local".into(),
            tx_id: "src-4".into(),
            internal_stage_dir: internal_stage.clone(),
            expected: expected.clone(),
            expected_package_digest: pkg_digest.clone(),
            package_version: "0.1.0-local".into(),
            stage_guard: SourceStageGuard::new(internal_stage.clone()),
        });
        let outcome = phase2_handoff_with(
            &slot,
            &lock,
            &target,
            false,
            |_| false,
            |_, _, _| panic!("signed verifier must not run for source installs"),
            |_, _, _| panic!("must not spawn supervisor for tampered source copy"),
            || false,
        );
        assert!(matches!(
            outcome,
            Phase2Outcome::AbortedKeepRunning(ref r, Some("checksum_mismatch"))
                if r.error == UpdateError::ChecksumMismatch
        ));
        assert!(!internal_stage.exists());
        assert!(ext_pkg.is_dir());
        assert!(slot.lock().unwrap().is_some());

        // 4b. Phase 2 `expected_package_digest` mismatch propagates structured reason and deletes
        //     only the internal copy.
        let wrong_pkg_digest = "e".repeat(64);
        let wrong_stage = tx::source_stage_dir(&data, &wrong_pkg_digest);
        source_package::copy_and_verify_source_package(&ext_pkg, &wrong_stage, &expected).unwrap();
        let target_mismatch = OwnedInstallTarget::Source(OwnedSourcePrepareInputs {
            gates: GateInputs::CLEAR,
            current_exe: exe.clone(),
            install_dir: install.clone(),
            data_dir: data.clone(),
            from_channel: "local".into(),
            from_version: "0.1.0-local".into(),
            from_label: "v0.1.0-local".into(),
            tx_id: "src-4b".into(),
            internal_stage_dir: wrong_stage.clone(),
            expected: expected.clone(),
            expected_package_digest: wrong_pkg_digest,
            package_version: "0.1.0-local".into(),
            stage_guard: SourceStageGuard::new(wrong_stage.clone()),
        });
        let outcome_mismatch = phase2_handoff_with(
            &slot,
            &lock,
            &target_mismatch,
            false,
            |_| false,
            |_, _, _| panic!("signed verifier must not run for source installs"),
            |_, _, _| panic!("must not spawn supervisor for mismatched expected_package_digest"),
            || false,
        );
        assert!(matches!(
            outcome_mismatch,
            Phase2Outcome::AbortedKeepRunning(ref r, Some("expected_package_digest_mismatch"))
                if r.error == UpdateError::ChecksumMismatch
        ));
        assert!(!wrong_stage.exists());
        assert!(ext_pkg.is_dir());
        assert!(slot.lock().unwrap().is_some());

        // 5. Phase 2 SpawnFailure::NotRunning cleans up tx and internal copy, keeps external dir.
        source_package::copy_and_verify_source_package(&ext_pkg, &internal_stage, &expected)
            .unwrap();
        let target2 = OwnedInstallTarget::Source(OwnedSourcePrepareInputs {
            gates: GateInputs::CLEAR,
            current_exe: exe,
            install_dir: install,
            data_dir: data.clone(),
            from_channel: "local".into(),
            from_version: "0.1.0-local".into(),
            from_label: "v0.1.0-local".into(),
            tx_id: "src-5".into(),
            internal_stage_dir: internal_stage.clone(),
            expected,
            expected_package_digest: pkg_digest,
            package_version: "0.1.0-local".into(),
            stage_guard: SourceStageGuard::new(internal_stage.clone()),
        });
        let outcome2 = phase2_handoff_with(
            &slot,
            &lock,
            &target2,
            false,
            |_| false,
            |_, _, _| panic!("signed verifier must not run for source installs"),
            |_, _, _| Err(SpawnFailure::NotRunning(std::io::Error::other("no spawn"))),
            || false,
        );
        assert!(matches!(
            outcome2,
            Phase2Outcome::AbortedKeepRunning(ref r, None) if r.error == UpdateError::FileError
        ));
        assert!(!tx::tx_path(&data).exists());
        assert!(!internal_stage.exists());
        assert!(ext_pkg.is_dir());
        assert!(signed_stage.join("keep-signed").exists());

        drop(slot);
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn install_source_refuses_open_mock_and_leaves_external_package_intact() {
        let root = temp_dir("source-mock");
        let data = root.join("data");
        let install = root.join("install");
        let ext_pkg = root.join("external-source-pkg");
        fs::create_dir_all(&install).unwrap();
        let exe = install.join("powertamer.exe");
        fs::write(&exe, b"core").unwrap();
        let (expected, pkg_digest) = source_package::write_test_package(
            &ext_pkg,
            "0.1.0-local",
            "0123456789abcdef0123456789abcdef01234567",
            &"a".repeat(64),
            b"core-v2",
            b"ui-v2",
            b"cli-v2",
            1,
            1,
        );
        let gate: &'static MockGate = Box::leak(Box::default());
        let lock = UpdateLock::open(&data);
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: true,
            rolled_back: false,
            handoff: Some(HandoffContext {
                lease_slot: Arc::new(Mutex::new(Some(lock.acquire_shared().unwrap()))),
                update_draining: Arc::new(AtomicBool::new(false)),
                trigger: Arc::new(StubTrigger {
                    result: Mutex::new(None),
                }),
                close_mock_launches: mock_launches(gate),
            }),
        };
        let open_mock = gate.begin_launch().unwrap();
        let err = *resident
            .install_source_with(
                &ext_pkg,
                &expected,
                &pkg_digest,
                GateInputs::CLEAR,
                &exe,
                &install,
                &data,
                "local",
                "0.1.0-local",
                "v0.1.0-local",
                "src-mock",
                |_| false,
                || VirtualizationStatus::NotVirtualized,
            )
            .unwrap_err();
        assert_eq!(err.refusal.error, UpdateError::MockRunning);
        assert_eq!(err.reason, Some("mock_running"));
        assert!(ext_pkg.is_dir());
        drop(open_mock);
        drop(resident);
        let _ = fs::remove_dir_all(root);
    }
}
