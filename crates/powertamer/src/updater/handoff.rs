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
        SpawnFailure, UnresolvedSupervisor,
    },
    install_env,
    lock::{LockError, StagingLease, UpdateLease, UpdateLock},
    machine::{GateInputs, UpdaterState, blocked_by},
    manifest::{Channel, State, UpdateError},
    semver::SemVer,
    stage::{self, VerifyStagedInputs},
    startup, tx,
};
#[cfg(powertamer_mock)]
use crate::mock_gate::LaunchesClosed;
use crate::{journal::store::JournalWriter, platform::wts, workers::MonitorWorkerPool};

const EXCLUSIVE_RETRY_ATTEMPTS: usize = 5;
const EXCLUSIVE_RETRY_DELAY: Duration = Duration::from_millis(20);
/// ADR 0038 §3 (owner decision D1): how long Phase 2 polls to take the shared lease back.
const SHARED_REACQUIRE_BUDGET: Duration = Duration::from_secs(5);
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
fn poll_lock(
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
fn session_ending() -> bool {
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
}

/// Owned copy of [`PrepareInputs`] sent across the thread hop to the window thread.
pub(crate) struct OwnedPrepareInputs {
    pub(crate) policy: InstallPolicy,
    pub(crate) gates: GateInputs,
    pub(crate) failed_auto_version: Option<String>,
    pub(crate) current_exe: PathBuf,
    pub(crate) install_dir: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) from_version: String,
    pub(crate) from_label: String,
    pub(crate) tx_id: String,
    pub(crate) target_version: String,
    pub(crate) channel: Channel,
    pub(crate) running: SemVer,
    pub(crate) channel_state: State,
    pub(crate) stable_base_floor: SemVer,
    pub(crate) supported_ceilings: (u32, u32),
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
            from_version: inputs.from_version.to_owned(),
            from_label: inputs.from_label.to_owned(),
            tx_id: inputs.tx_id.to_owned(),
            target_version,
            channel: inputs.verify_inputs.channel,
            running: inputs.verify_inputs.running.clone(),
            channel_state: inputs.verify_inputs.state.clone(),
            stable_base_floor: inputs.verify_inputs.stable_base_floor.clone(),
            supported_ceilings: inputs.verify_inputs.supported_ceilings,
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
            from_version: &self.from_version,
            from_label: &self.from_label,
            tx_id: &self.tx_id,
            verify_inputs: VerifyStagedInputs {
                channel: self.channel,
                running: &self.running,
                state: &self.channel_state,
                stable_base_floor: &self.stable_base_floor,
                supported_ceilings: self.supported_ceilings,
                confirmed_channel_switch: self.confirmed_channel_switch,
                confirmed_downgrade: self.confirmed_downgrade,
                trusted_keys: self.trusted_keys,
            },
        }
    }
}

/// Staged in-process updater quit payload delivered to the window thread.
pub(crate) struct PendingUpdaterHandoff {
    pub(crate) inputs: OwnedPrepareInputs,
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
    AbortedKeepRunning(InstallRefusal),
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
    inputs: &OwnedPrepareInputs,
    keep_awake_handed_off: bool,
    other_session_check: impl FnOnce(&Path) -> bool,
    verify: impl FnOnce(&Path, &str, VerifyStagedInputs<'_>) -> Result<VerifiedManifest, UpdateError>,
    spawn: impl FnOnce(&PreparedInstall, u32, bool) -> Result<(), SpawnFailure>,
) -> Phase2Outcome {
    phase2_handoff_with(
        lease_slot,
        lock,
        inputs,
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
    inputs: &OwnedPrepareInputs,
    keep_awake_handed_off: bool,
    other_session_check: impl FnOnce(&Path) -> bool,
    verify: impl FnOnce(&Path, &str, VerifyStagedInputs<'_>) -> Result<VerifiedManifest, UpdateError>,
    spawn: impl FnOnce(&PreparedInstall, u32, bool) -> Result<(), SpawnFailure>,
    session_ending: impl Fn() -> bool + Copy,
) -> Phase2Outcome {
    let mut slot = lease_slot.lock().unwrap_or_else(|p| p.into_inner());
    // Drop the core's shared lease so we can attempt non-blocking exclusive acquisition.
    drop(slot.take());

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
                let peer_active = other_session_check(&inputs.install_dir);
                let mut gates = inputs.gates;
                if peer_active {
                    gates.other_session_active = true;
                }
                let refusal = InstallRefusal {
                    error: if peer_active {
                        UpdateError::OtherSessionActive
                    } else {
                        err.update_error()
                    },
                    blocked_by: blocked_by(gates),
                    quit_outcome: None,
                };
                return match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
                    Ok(shared) => {
                        *slot = Some(shared);
                        Phase2Outcome::AbortedKeepRunning(refusal)
                    }
                    Err(lost) => Phase2Outcome::ExitWithoutSupervisor(refusal, lost),
                };
            }
        }
    };

    let prepared = match install::prepare_install_with_exclusive_lock(
        &inputs.target_version,
        exclusive,
        inputs.as_prepare_inputs(),
        other_session_check,
        verify,
    ) {
        Ok(prepared) => prepared,
        Err(err) => {
            if err.tx_written {
                let _ = fs::remove_file(tx::tx_path(&inputs.data_dir));
            }
            drop(err.exclusive_lock);
            return match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
                Ok(shared) => {
                    *slot = Some(shared);
                    Phase2Outcome::AbortedKeepRunning(err.refusal)
                }
                Err(lost) => Phase2Outcome::ExitWithoutSupervisor(err.refusal, lost),
            };
        }
    };

    if let Err(failure) = spawn(&prepared, std::process::id(), keep_awake_handed_off) {
        let refusal = InstallRefusal {
            error: UpdateError::FileError,
            blocked_by: blocked_by(inputs.gates),
            quit_outcome: None,
        };
        match failure {
            // No supervisor runs: the transaction is this core's to remove.
            SpawnFailure::NotRunning(_) => install::abort_before_swap(prepared),
            SpawnFailure::Unresolved(supervisor) => {
                return resolve_unacked_supervisor(
                    prepared,
                    supervisor,
                    lock,
                    inputs,
                    &mut slot,
                    refusal,
                    session_ending,
                );
            }
        }
        return match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
            Ok(shared) => {
                *slot = Some(shared);
                Phase2Outcome::AbortedKeepRunning(refusal)
            }
            Err(lost) => Phase2Outcome::ExitWithoutSupervisor(refusal, lost),
        };
    }

    // Child supervisor now owns the inherited exclusive lock handle; drop our duplicate.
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
    inputs: &OwnedPrepareInputs,
    slot: &mut Option<UpdateLease>,
    refusal: InstallRefusal,
    session_ending: impl Fn() -> bool + Copy,
) -> Phase2Outcome {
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
    let resumable = match tx::load_tx(&inputs.data_dir, &inputs.install_dir) {
        Ok(None) => true,
        Ok(Some(record)) => record.phase == tx::TxPhase::Staging,
        Err(_) => false,
    };
    if !resumable || tx::recover_incomplete_tx(&inputs.data_dir, &inputs.install_dir).is_err() {
        drop(exclusive);
        drop(supervisor);
        return Phase2Outcome::ExitJournalUnreconciled(refusal);
    }
    drop(exclusive);
    match reacquire_shared_with(lock, SHARED_REACQUIRE_BUDGET, session_ending) {
        Ok(shared) => {
            *slot = Some(shared);
            Phase2Outcome::AbortedKeepRunning(refusal)
        }
        Err(lost) => Phase2Outcome::ExitWithoutSupervisor(refusal, lost),
    }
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
            inputs: OwnedPrepareInputs::from_borrowed(target.version, &inputs),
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
            Ok(HandoffResult::Refused(refusal)) => Err(refusal),
            Err(_) => Err(InstallRefusal {
                error: UpdateError::InProgress,
                blocked_by: blocked_by(gates),
                quit_outcome: None,
            }),
        }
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
            from_version: "0.2.0".into(),
            from_label: "v0.2.0".into(),
            tx_id: "tx-test-1".into(),
            target_version: version.into(),
            channel: Channel::Stable,
            running: SemVer::parse("0.2.0").unwrap(),
            channel_state: State::default(),
            stable_base_floor: SemVer::parse("0.1.0").unwrap(),
            supported_ceilings: (1, 1),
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
        let inputs = owned_inputs(&data, &exe, "1.2.3");

        let outcome = phase2_handoff(
            &slot,
            &lock,
            &inputs,
            false,
            |_| false,
            |_, v, _| Ok(fake_verified(v)),
            |_, _, _| panic!("must not spawn supervisor when update.lock is contended"),
        );
        assert!(matches!(outcome, Phase2Outcome::AbortedKeepRunning(_)));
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
        let inputs = owned_inputs(&data, &exe, "1.2.3");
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
        let inputs = owned_inputs(&data, &exe, "1.2.3");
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
        let inputs = owned_inputs(&data, &exe, "1.2.3");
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
        let inputs = owned_inputs(&data, &exe, "1.2.3");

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
        assert!(matches!(outcome, Phase2Outcome::AbortedKeepRunning(_)));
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
            let inputs = owned_inputs(&data, &exe, "1.2.3");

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
        let inputs = owned_inputs(&data, &exe, "1.2.3");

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
        assert!(matches!(outcome, Phase2Outcome::AbortedKeepRunning(_)));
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
        let inputs = owned_inputs(&data, &exe, "1.2.3");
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
                    blocked_by: blocked_by(handoff.inputs.gates),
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
}
