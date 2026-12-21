//! Read-only evidence for resident install admission (ADR 0009 §3, ADR 0036 §2).
//! Never release the resident's shared update.lock to attempt an exclusive reopen.
//! The Windows share-mode lock cannot be promoted in place. An install must preserve
//! continuous coverage, including on refusal, before draining or requesting quit.

use std::sync::{Arc, Weak};
use std::time::Instant;

use super::{
    install::{self, InstallPolicy, InstallRefusal, PrepareInputs},
    install_env,
    lock::LockError,
    machine::{GateInputs, UpdaterState, blocked_by},
    startup,
};
use crate::{journal::store::JournalWriter, platform::wts, workers::MonitorWorkerPool};

/// Do not extend monitor or journal lease lifetimes through a background task.
pub(crate) struct Resident {
    pool: Weak<MonitorWorkerPool>,
    journal: Weak<JournalWriter>,
    installed_default: bool,
    rolled_back: bool,
}

impl Resident {
    #[cfg(test)]
    pub(crate) fn isolated() -> Arc<Self> {
        Arc::new(Self {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: false,
            rolled_back: false,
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
    ) -> Self {
        Self {
            pool: Arc::downgrade(pool),
            journal: Arc::downgrade(journal),
            installed_default,
            rolled_back,
        }
    }

    /// Keep the install action unavailable while the resident's own shared
    /// lease prevents prepare_install from obtaining exclusive access.
    pub(crate) fn can_handoff(&self) -> bool {
        false
    }

    pub(crate) fn install(
        &self,
        updater: &UpdaterState,
        inputs: PrepareInputs<'_>,
    ) -> Result<(), InstallRefusal> {
        // A stale request cannot override a live gate or drop a running lease.
        refuse_before_handoff(
            updater,
            inputs.policy,
            self.gates(),
            inputs.failed_auto_version,
        )
    }

    /// A snapshot for reporting, never permission to restart. Automatic admission
    /// also requires evidence of the Active tier and a drain preventing new jobs.
    pub(crate) fn gates(&self) -> GateInputs {
        if !self.installed_default {
            return GateInputs::UNKNOWN;
        }
        let peer = crate::paths::default_data_dir()
            .ok()
            .and_then(|data| startup::registered_root(&data))
            .filter(|root| startup::is_current(&root.join("powertamer.exe")))
            .is_none_or(|root| install_env::other_session_active(&root));
        let (Some(pool), Some(journal)) = (self.pool.upgrade(), self.journal.upgrade()) else {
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
}

fn refuse_before_handoff(
    updater: &UpdaterState,
    policy: InstallPolicy,
    gates: GateInputs,
    failed_auto_version: Option<&str>,
) -> Result<(), InstallRefusal> {
    install::admit_install(updater, policy, gates, failed_auto_version)?;
    Err(InstallRefusal {
        error: LockError::Held.update_error(),
        blocked_by: blocked_by(gates),
        quit_outcome: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::{
        machine::{BuildRef, CheckOutcome, Phase},
        manifest::UpdateError,
    };

    #[test]
    fn isolated_resident_never_reports_clear_or_offers_restart() {
        let resident = Resident {
            pool: Weak::new(),
            journal: Weak::new(),
            installed_default: false,
            rolled_back: false,
        };
        assert!(!resident.can_handoff());
        assert_eq!(resident.gates(), GateInputs::UNKNOWN);
    }

    #[test]
    fn shared_lease_refusal_keeps_the_build_without_hiding_a_peer_refusal() {
        let mut state = UpdaterState::default();
        let build = BuildRef {
            version: "1.2.3".into(),
            label: "v1.2.3".into(),
            channel: "stable".into(),
        };
        state.begin_check().unwrap();
        state
            .finish_check(
                CheckOutcome::Available(build.clone()),
                "2026-12-20T00:00:00Z".into(),
            )
            .unwrap();
        state.begin_download(1).unwrap();
        state.record_progress(1).unwrap();
        state.finish_download().unwrap();
        state.finish_verification().unwrap();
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
}
