//! The updater's state machine, hard safety gates and mode policy (ADR 0009 §3, ADR 0025).
//!
//! Pure: it performs no network, file or registry access. The service feeds it events and
//! reads back the phase it reports in `general.observed_context.updates`
//! (`docs/core-pipe-mock.md`, "Updater contract").

use serde_json::{Value, json};

use super::manifest::{UpdateError, UpdateMode};
use super::semver::SemVer;

/// The ADR 0009 §3 update states, as `observed_context.updates.phase` reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verifying,
    Staged,
    Error,
}

impl Phase {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::UpToDate => "up_to_date",
            Self::Available => "available",
            Self::Downloading => "downloading",
            Self::Verifying => "verifying",
            Self::Staged => "staged",
            Self::Error => "error",
        }
    }

    /// A step that must finish (or fail) before another check or download may start.
    fn is_busy(self) -> bool {
        matches!(self, Self::Checking | Self::Downloading | Self::Verifying)
    }
}

/// The ADR 0009 §3 hard safety gates, in that ADR's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    /// A live Remote-stream lease (ADR 0004).
    Lease,
    /// A DDC/CI worker job is queued or in flight (ADR 0005).
    DdcJob,
    /// `passive_yielded == true`.
    PassiveYielded,
    /// The ADR 0005 journal is degraded or holds an active, non-restored or unverified entry.
    Journal,
    /// Another same-account Windows session runs PowerTamer from this install, or its state is
    /// unknown.
    OtherSessionActive,
}

impl Gate {
    pub(crate) const ALL: [Self; 5] = [
        Self::Lease,
        Self::DdcJob,
        Self::PassiveYielded,
        Self::Journal,
        Self::OtherSessionActive,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Lease => "lease",
            Self::DdcJob => "ddc_job",
            Self::PassiveYielded => "passive_yielded",
            Self::Journal => "journal",
            Self::OtherSessionActive => "other_session_active",
        }
    }
}

/// What the core knows about each hard gate. Each field is `true` when that gate holds; an
/// unknown state is reported as holding, so every gate fails closed. `Default` is that unknown
/// state: every gate holds until the core has read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GateInputs {
    pub(crate) lease_active: bool,
    pub(crate) ddc_job_active: bool,
    pub(crate) passive_yielded: bool,
    pub(crate) journal_blocks: bool,
    pub(crate) other_session_active: bool,
}

impl GateInputs {
    /// Every gate known to be clear.
    pub(crate) const CLEAR: Self = Self {
        lease_active: false,
        ddc_job_active: false,
        passive_yielded: false,
        journal_blocks: false,
        other_session_active: false,
    };

    /// Every gate holding, the state before the core has read any of them.
    pub(crate) const UNKNOWN: Self = Self {
        lease_active: true,
        ddc_job_active: true,
        passive_yielded: true,
        journal_blocks: true,
        other_session_active: true,
    };
}

impl Default for GateInputs {
    fn default() -> Self {
        Self::UNKNOWN
    }
}

/// The gates that currently hold, in ADR 0009 §3 order.
pub(crate) fn blocked_by(inputs: GateInputs) -> Vec<Gate> {
    Gate::ALL
        .into_iter()
        .filter(|gate| match gate {
            Gate::Lease => inputs.lease_active,
            Gate::DdcJob => inputs.ddc_job_active,
            Gate::PassiveYielded => inputs.passive_yielded,
            Gate::Journal => inputs.journal_blocks,
            Gate::OtherSessionActive => inputs.other_session_active,
        })
        .collect()
}

/// Whether the core schedules background checks in `mode`. Manual keeps no timer and checks only
/// when the user asks (ADR 0025 §1, ADR 0009 §3 `disabled`).
pub(crate) fn checks_in_background(mode: UpdateMode) -> bool {
    !matches!(mode, UpdateMode::Manual)
}

/// Whether a build found by a check is downloaded without asking. Manual stops at `available`.
pub(crate) fn downloads_without_asking(mode: UpdateMode) -> bool {
    !matches!(mode, UpdateMode::Manual)
}

/// Whether a staged build is installed without asking: only in Automatic, and only when no hard
/// gate holds (ADR 0009 §3 "Opt-in automatic apply"). Ask me and Manual wait for the user.
pub(crate) fn installs_without_asking(mode: UpdateMode, blocked_by: &[Gate]) -> bool {
    matches!(mode, UpdateMode::Automatic) && blocked_by.is_empty()
}

/// A build as the contract reports it in `installed`, `previous` and `target`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuildRef {
    pub(crate) version: String,
    pub(crate) label: String,
    pub(crate) channel: String,
}

impl BuildRef {
    fn to_json(&self) -> Value {
        json!({"version": self.version, "label": self.label, "channel": self.channel})
    }
}

/// Download progress, in bytes. `total_bytes` is the signed archive size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Progress {
    pub(crate) received_bytes: u64,
    pub(crate) total_bytes: u64,
}

/// The result of a completed manifest check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckOutcome {
    UpToDate,
    Available(BuildRef),
}

/// Why a check or a download could not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartRefused {
    /// A check, download or verification runs: `update_in_progress`.
    InProgress,
    /// Nothing to start from this phase: a service bug, never shown to the user.
    Invalid(InvalidTransition),
}

impl StartRefused {
    /// The contract code for a refusal the user can see, if any.
    pub(crate) fn update_error(self) -> Option<UpdateError> {
        match self {
            Self::InProgress => Some(UpdateError::InProgress),
            Self::Invalid(_) => None,
        }
    }
}

/// An event that does not apply to the current phase. It is a service bug, never a user error,
/// and leaves the state unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InvalidTransition {
    pub(crate) from: Phase,
    pub(crate) event: &'static str,
}

/// The updater's in-memory state. Only `last_checked_at_utc` is persisted (see `store`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UpdaterState {
    phase: Phase,
    target: Option<BuildRef>,
    // Hidden while checking or replacing it. Only Phase::Staged permits installation.
    retained: Option<BuildRef>,
    progress: Option<Progress>,
    error: Option<UpdateError>,
    last_checked_at_utc: Option<String>,
}

impl UpdaterState {
    /// Starts from the last completed check that the store kept.
    pub(crate) fn new(last_checked_at_utc: Option<String>) -> Self {
        Self {
            last_checked_at_utc,
            ..Self::default()
        }
    }

    /// Restores a re-verified staged build waiting on disk across restart (ADR 0009 §3, ADR 0036 §1).
    pub(crate) fn restored_staged(target: BuildRef, last_checked_at_utc: Option<String>) -> Self {
        Self {
            phase: Phase::Staged,
            target: Some(target),
            last_checked_at_utc,
            ..Self::default()
        }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn target(&self) -> Option<&BuildRef> {
        self.target.as_ref()
    }

    pub(crate) fn has_retained(&self) -> bool {
        self.retained.is_some()
    }

    pub(super) fn pending_channel(&self) -> Option<&str> {
        self.target
            .as_ref()
            .or(self.retained.as_ref())
            .map(|build| build.channel.as_str())
    }

    pub(crate) fn last_checked_at_utc(&self) -> Option<&str> {
        self.last_checked_at_utc.as_deref()
    }

    /// A check, from the user or the background timer. Refused with `update_in_progress` while a
    /// check, download or verification runs. The service must exclude installation under update.lock.
    pub(crate) fn begin_check(&mut self) -> Result<(), StartRefused> {
        if self.phase.is_busy() {
            return Err(StartRefused::InProgress);
        }
        if self.phase == Phase::Staged {
            self.retained = self.target.take();
        }
        self.enter(Phase::Checking);
        Ok(())
    }

    /// A check completed. `checked_at_utc` becomes `last_checked_at_utc`.
    pub(crate) fn finish_check(
        &mut self,
        outcome: CheckOutcome,
        checked_at_utc: String,
    ) -> Result<(), InvalidTransition> {
        self.expect(Phase::Checking, "finish_check")?;
        match outcome {
            CheckOutcome::UpToDate => self.restore_or(Phase::UpToDate),
            CheckOutcome::Available(ref build)
                if self.retained.as_ref().is_some_and(|old| {
                    old.channel == build.channel
                        && SemVer::parse(&build.version) <= SemVer::parse(&old.version)
                }) =>
            {
                self.restore_or(Phase::Staged)
            }
            CheckOutcome::Available(build) => {
                self.enter(Phase::Available);
                self.target = Some(build);
            }
        }
        self.last_checked_at_utc = Some(checked_at_utc);
        Ok(())
    }

    /// Starts downloading the offered build. Refused with `update_in_progress` while another step
    /// runs; any other phase has nothing to download and is a service bug.
    pub(crate) fn begin_download(&mut self, total_bytes: u64) -> Result<(), StartRefused> {
        if self.phase.is_busy() {
            return Err(StartRefused::InProgress);
        }
        if self.phase != Phase::Available {
            return Err(StartRefused::Invalid(self.invalid("begin_download")));
        }
        let target = self.target.take();
        self.enter(Phase::Downloading);
        self.target = target;
        self.progress = Some(Progress {
            received_bytes: 0,
            total_bytes,
        });
        Ok(())
    }

    /// Records the bytes received so far. More bytes than the signed size fails the download
    /// with `update_checksum_mismatch`.
    pub(crate) fn record_progress(&mut self, received_bytes: u64) -> Result<(), InvalidTransition> {
        self.expect(Phase::Downloading, "record_progress")?;
        let Some(progress) = self.progress.as_mut() else {
            return Err(self.invalid("record_progress"));
        };
        if received_bytes > progress.total_bytes {
            self.enter_error(UpdateError::ChecksumMismatch);
        } else {
            progress.received_bytes = received_bytes;
        }
        Ok(())
    }

    /// The download ended. A short archive fails with `update_checksum_mismatch`; a complete one
    /// moves on to verification.
    pub(crate) fn finish_download(&mut self) -> Result<(), InvalidTransition> {
        self.expect(Phase::Downloading, "finish_download")?;
        match self.progress {
            Some(progress) if progress.received_bytes == progress.total_bytes => {
                self.phase = Phase::Verifying;
            }
            _ => self.enter_error(UpdateError::ChecksumMismatch),
        }
        Ok(())
    }

    /// The archive's hashes and files[] passed; the build waits staged.
    pub(crate) fn finish_verification(&mut self) -> Result<(), InvalidTransition> {
        self.expect(Phase::Verifying, "finish_verification")?;
        self.retained = None;
        self.phase = Phase::Staged;
        self.progress = None;
        Ok(())
    }

    /// A check, download or verification failed with `error`. Installed binaries and
    /// `last_checked_at_utc` stay as they were. A failed check while a build is staged changes
    /// nothing (ADR 0036 §1).
    pub(crate) fn fail(&mut self, error: UpdateError) -> Result<(), InvalidTransition> {
        if !matches!(
            self.phase,
            Phase::Checking | Phase::Downloading | Phase::Verifying
        ) {
            return Err(self.invalid("fail"));
        }
        if self.phase == Phase::Checking && self.retained.is_some() {
            self.restore_or(Phase::Staged);
        } else {
            self.enter_error(error);
        }
        Ok(())
    }

    /// Records an error that prevented a check or download from entering a busy phase (such as
    /// concurrent `state.json` drift or transport setup failure). A staged build is never replaced
    /// by an error; any retained build stays available to `clear()` or the next check.
    pub(crate) fn record_error(&mut self, error: UpdateError) {
        if self.phase == Phase::Staged {
            return;
        }
        if self.phase == Phase::Checking && self.retained.is_some() {
            self.restore_or(Phase::Staged);
        } else {
            self.enter_error(error);
        }
    }

    fn restore_or(&mut self, otherwise: Phase) {
        if let Some(staged) = self.retained.take() {
            self.enter(Phase::Staged);
            self.target = Some(staged);
        } else {
            self.enter(otherwise);
        }
    }

    /// Dismisses a result and returns to the previous staged build, or idle (ADR 0036 §1).
    pub(crate) fn clear(&mut self) -> Result<(), InvalidTransition> {
        if !matches!(
            self.phase,
            Phase::Error | Phase::UpToDate | Phase::Available
        ) {
            return Err(self.invalid("clear"));
        }
        self.restore_or(Phase::Idle);
        Ok(())
    }

    /// Drops the offered, downloading, verifying or staged build and returns to `idle`: the user
    /// dismissed it, or a channel change discards pending builds (ADR 0027 §4). The service
    /// deletes the staged files; installed binaries are untouched.
    pub(crate) fn discard(&mut self) -> Result<(), InvalidTransition> {
        if !matches!(
            self.phase,
            Phase::Available | Phase::Downloading | Phase::Verifying | Phase::Staged
        ) && !(self.phase == Phase::Error && self.retained.is_some())
        {
            return Err(self.invalid("discard"));
        }
        self.retained = None;
        self.enter(Phase::Idle);
        Ok(())
    }

    /// The state after startup found that the previous launch's new build failed its readiness
    /// check and the previous build was restored (ADR 0009 §3 startup rollback).
    pub(crate) fn after_rollback(last_checked_at_utc: Option<String>) -> Self {
        let mut state = Self::new(last_checked_at_utc);
        state.enter_error(UpdateError::RollbackTriggered);
        state
    }

    /// `observed_context.updates` for this state (`docs/core-pipe-mock.md`). `can_leave_dev` and
    /// `leave_dev_reason` stay `null` until the ADR 0027 slice, and the service sets
    /// `refusal_code`.
    pub(crate) fn context(
        &self,
        unavailable_reason: Option<&str>,
        installed: &BuildRef,
        previous: Option<&BuildRef>,
        blocked_by: &[Gate],
    ) -> Value {
        json!({
            "unavailable_reason": unavailable_reason,
            "installed": installed.to_json(),
            "previous": previous.map(BuildRef::to_json),
            "phase": self.phase.as_str(),
            "target": self.target.as_ref().map(BuildRef::to_json),
            "progress": self.progress.map(|progress| json!({
                "received_bytes": progress.received_bytes,
                "total_bytes": progress.total_bytes,
            })),
            "error_code": self.error.map(UpdateError::code),
            "refusal_code": null,
            "last_checked_at_utc": self.last_checked_at_utc,
            "blocked_by": blocked_by.iter().map(|gate| gate.as_str()).collect::<Vec<_>>(),
            "can_leave_dev": null,
            "leave_dev_reason": null,
            "last_source_install": null,
        })
    }

    /// Moves to `phase` and drops what belonged to the previous step.
    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.target = None;
        self.progress = None;
        self.error = None;
    }

    /// Once the replacement marks have been saved, the previous build is no longer eligible.
    pub(super) fn forget_retained(&mut self) {
        self.retained = None;
    }

    fn enter_error(&mut self, error: UpdateError) {
        self.enter(Phase::Error);
        self.error = Some(error);
    }

    fn expect(&self, phase: Phase, event: &'static str) -> Result<(), InvalidTransition> {
        if self.phase == phase {
            Ok(())
        } else {
            Err(self.invalid(event))
        }
    }

    fn invalid(&self, event: &'static str) -> InvalidTransition {
        InvalidTransition {
            from: self.phase,
            event,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-18T12:00:00Z";

    fn build(version: &str) -> BuildRef {
        BuildRef {
            version: version.to_owned(),
            label: format!("v{version}"),
            channel: "dev".to_owned(),
        }
    }

    fn staged() -> UpdaterState {
        let mut state = UpdaterState::default();
        state.begin_check().unwrap();
        state
            .finish_check(
                CheckOutcome::Available(build("0.1.0-dev.6")),
                NOW.to_owned(),
            )
            .unwrap();
        state.begin_download(10).unwrap();
        state.record_progress(10).unwrap();
        state.finish_download().unwrap();
        state.finish_verification().unwrap();
        state
    }

    #[test]
    fn phases_and_gates_use_the_contract_names() {
        let phases = [
            Phase::Idle,
            Phase::Checking,
            Phase::UpToDate,
            Phase::Available,
            Phase::Downloading,
            Phase::Verifying,
            Phase::Staged,
            Phase::Error,
        ]
        .map(Phase::as_str);
        assert_eq!(
            phases,
            [
                "idle",
                "checking",
                "up_to_date",
                "available",
                "downloading",
                "verifying",
                "staged",
                "error"
            ]
        );
        assert_eq!(
            Gate::ALL.map(Gate::as_str),
            [
                "lease",
                "ddc_job",
                "passive_yielded",
                "journal",
                "other_session_active"
            ]
        );
    }

    #[test]
    fn blocked_by_lists_holding_gates_in_adr_order() {
        assert!(blocked_by(GateInputs::CLEAR).is_empty());
        assert_eq!(blocked_by(GateInputs::UNKNOWN), Gate::ALL);
        assert_eq!(GateInputs::default(), GateInputs::UNKNOWN);
        let some = GateInputs {
            other_session_active: true,
            ddc_job_active: true,
            ..GateInputs::CLEAR
        };
        assert_eq!(blocked_by(some), [Gate::DdcJob, Gate::OtherSessionActive]);
    }

    #[test]
    fn modes_follow_adr_0025() {
        assert!(!checks_in_background(UpdateMode::Manual));
        assert!(checks_in_background(UpdateMode::Ask));
        assert!(checks_in_background(UpdateMode::Automatic));

        assert!(!downloads_without_asking(UpdateMode::Manual));
        assert!(downloads_without_asking(UpdateMode::Ask));
        assert!(downloads_without_asking(UpdateMode::Automatic));

        assert!(installs_without_asking(UpdateMode::Automatic, &[]));
        assert!(!installs_without_asking(
            UpdateMode::Automatic,
            &[Gate::Journal]
        ));
        assert!(!installs_without_asking(UpdateMode::Ask, &[]));
        assert!(!installs_without_asking(UpdateMode::Manual, &[]));
    }

    #[test]
    fn a_full_cycle_reaches_staged_with_its_target() {
        let state = staged();
        assert_eq!(state.phase(), Phase::Staged);
        assert_eq!(state.target(), Some(&build("0.1.0-dev.6")));
        assert_eq!(state.last_checked_at_utc(), Some(NOW));
        let context = state.context(None, &build("0.1.0-dev.5"), None, &[]);
        assert_eq!(context["phase"], "staged");
        assert_eq!(context["target"]["version"], "0.1.0-dev.6");
        assert!(context["progress"].is_null());
    }

    #[test]
    fn checks_and_downloads_are_refused_while_a_step_runs() {
        let mut state = UpdaterState::default();
        state.begin_check().unwrap();
        assert_eq!(state.begin_check(), Err(StartRefused::InProgress));
        assert_eq!(state.begin_download(10), Err(StartRefused::InProgress));
        state
            .finish_check(
                CheckOutcome::Available(build("0.1.0-dev.6")),
                NOW.to_owned(),
            )
            .unwrap();
        state.begin_download(10).unwrap();
        assert_eq!(state.begin_check(), Err(StartRefused::InProgress));
        assert_eq!(state.begin_download(10), Err(StartRefused::InProgress));

        state.record_progress(10).unwrap();
        state.finish_download().unwrap();
        assert_eq!(state.begin_check(), Err(StartRefused::InProgress));
    }

    #[test]
    fn rechecking_keeps_the_verified_build_until_replacement_succeeds() {
        let mut state = staged();
        let old = state.target().unwrap().clone();
        for result in [CheckOutcome::UpToDate, CheckOutcome::Available(old.clone())] {
            state.begin_check().unwrap();
            state.finish_check(result, NOW.into()).unwrap();
            assert_eq!(state.phase(), Phase::Staged);
            assert_eq!(state.target(), Some(&old));
        }
        state.begin_check().unwrap();
        state.fail(UpdateError::NetworkError).unwrap();
        assert_eq!(state.phase(), Phase::Staged);
        assert_eq!(state.target(), Some(&old));

        let new = build("0.1.0-dev.10");
        state.begin_check().unwrap();
        state
            .finish_check(CheckOutcome::Available(new.clone()), NOW.into())
            .unwrap();
        state.begin_download(10).unwrap();
        assert_eq!(state.target(), Some(&new));
        state.record_progress(10).unwrap();
        state.finish_download().unwrap();
        assert_eq!(state.target(), Some(&new));
        let mut failed = state.clone();
        failed.fail(UpdateError::ArchiveInvalid).unwrap();
        assert_eq!(failed.phase(), Phase::Error);
        failed.clear().unwrap();
        assert_eq!(failed.phase(), Phase::Staged);
        assert_eq!(failed.target(), Some(&old));
        state.finish_verification().unwrap();
        state.begin_check().unwrap();
        state
            .finish_check(CheckOutcome::UpToDate, NOW.into())
            .unwrap();
        assert_eq!(state.target(), Some(&new));
    }

    #[test]
    fn up_to_date_and_errors_can_be_checked_again() {
        let mut state = UpdaterState::default();
        state.begin_check().unwrap();
        state
            .finish_check(CheckOutcome::UpToDate, NOW.to_owned())
            .unwrap();
        assert_eq!(state.phase(), Phase::UpToDate);
        assert!(state.target().is_none());
        state.begin_check().unwrap();
        state.fail(UpdateError::NetworkError).unwrap();
        assert_eq!(state.phase(), Phase::Error);
        state.begin_check().unwrap();
        assert_eq!(state.phase(), Phase::Checking);
    }

    #[test]
    fn a_failed_check_keeps_the_last_completed_check_time() {
        let mut state = UpdaterState::new(Some("2026-12-17T08:00:00Z".to_owned()));
        state.begin_check().unwrap();
        state.fail(UpdateError::SignatureInvalid).unwrap();
        let context = state.context(None, &build("0.1.0-dev.5"), None, &[]);
        assert_eq!(context["phase"], "error");
        assert_eq!(context["error_code"], "update_signature_invalid");
        assert_eq!(context["last_checked_at_utc"], "2026-12-17T08:00:00Z");
        assert!(context["target"].is_null());
    }

    #[test]
    fn downloads_fail_closed_on_a_size_mismatch() {
        let mut state = UpdaterState::default();
        state.begin_check().unwrap();
        state
            .finish_check(
                CheckOutcome::Available(build("0.1.0-dev.6")),
                NOW.to_owned(),
            )
            .unwrap();
        state.begin_download(10).unwrap();
        state.record_progress(4).unwrap();
        let context = state.context(None, &build("0.1.0-dev.5"), None, &[]);
        assert_eq!(
            context["progress"],
            json!({"received_bytes": 4, "total_bytes": 10})
        );
        assert_eq!(context["target"]["version"], "0.1.0-dev.6");

        let mut short = state.clone();
        short.finish_download().unwrap();
        assert_eq!(short.phase(), Phase::Error);
        assert_eq!(short.error, Some(UpdateError::ChecksumMismatch));

        state.record_progress(11).unwrap();
        assert_eq!(state.phase(), Phase::Error);
        assert_eq!(state.error, Some(UpdateError::ChecksumMismatch));
        assert!(state.progress.is_none());
    }

    #[test]
    fn out_of_order_events_leave_the_state_unchanged() {
        let mut state = UpdaterState::default();
        let before = state.clone();
        assert_eq!(
            state.finish_check(CheckOutcome::UpToDate, NOW.to_owned()),
            Err(InvalidTransition {
                from: Phase::Idle,
                event: "finish_check"
            })
        );
        assert!(state.record_progress(1).is_err());
        assert!(state.finish_download().is_err());
        assert!(state.finish_verification().is_err());
        assert!(state.fail(UpdateError::NetworkError).is_err());
        assert!(state.clear().is_err());
        assert_eq!(
            state.begin_download(10),
            Err(StartRefused::Invalid(InvalidTransition {
                from: Phase::Idle,
                event: "begin_download"
            }))
        );
        assert!(state.discard().is_err());
        assert_eq!(state, before);

        let mut staged = staged();
        assert!(staged.clear().is_err());
        assert!(staged.fail(UpdateError::NetworkError).is_err());
        assert_eq!(staged.phase(), Phase::Staged);
    }

    #[test]
    fn refusals_map_to_user_codes_only_when_the_user_can_see_them() {
        assert_eq!(
            StartRefused::InProgress.update_error(),
            Some(UpdateError::InProgress)
        );
        let bug = StartRefused::Invalid(InvalidTransition {
            from: Phase::Idle,
            event: "begin_download",
        });
        assert_eq!(bug.update_error(), None);
    }

    #[test]
    fn a_pending_build_can_be_discarded_at_any_step() {
        let mut available = UpdaterState::default();
        available.begin_check().unwrap();
        available
            .finish_check(
                CheckOutcome::Available(build("0.1.0-dev.6")),
                NOW.to_owned(),
            )
            .unwrap();
        let mut downloading = available.clone();
        downloading.begin_download(10).unwrap();
        let mut verifying = downloading.clone();
        verifying.record_progress(10).unwrap();
        verifying.finish_download().unwrap();
        for mut state in [available, downloading, verifying, staged()] {
            state.discard().unwrap();
            assert_eq!(state.phase(), Phase::Idle);
            assert!(state.target().is_none());
            assert_eq!(state.last_checked_at_utc(), Some(NOW));
            state.begin_check().unwrap();
        }
    }

    #[test]
    fn every_error_code_reaches_the_context() {
        let installed = build("0.1.0-dev.5");
        for error in UpdateError::ALL {
            let mut state = UpdaterState::default();
            state.begin_check().unwrap();
            state.fail(error).unwrap();
            let context = state.context(None, &installed, None, &[]);
            assert_eq!(context["phase"], "error");
            assert_eq!(context["error_code"], error.code());
        }
        let rolled_back = UpdaterState::after_rollback(Some(NOW.to_owned()));
        let context = rolled_back.context(None, &installed, None, &[]);
        assert_eq!(context["phase"], "error");
        assert_eq!(context["error_code"], "update_rollback_triggered");
        assert_eq!(context["last_checked_at_utc"], NOW);
    }

    #[test]
    fn clear_returns_to_idle() {
        let mut state = UpdaterState::default();
        state.begin_check().unwrap();
        state.fail(UpdateError::NetworkError).unwrap();
        state.clear().unwrap();
        assert_eq!(state.phase(), Phase::Idle);
        assert!(state.error.is_none());
    }

    #[test]
    fn the_context_matches_the_contract_shape() {
        let state = UpdaterState::default();
        let context = state.context(
            Some("module_unimplemented"),
            &build("0.1.0-dev.5"),
            Some(&build("0.1.0-dev.4")),
            &[Gate::Lease, Gate::Journal],
        );
        assert_eq!(
            context,
            json!({
                "unavailable_reason": "module_unimplemented",
                "installed": {"version": "0.1.0-dev.5", "label": "v0.1.0-dev.5", "channel": "dev"},
                "previous": {"version": "0.1.0-dev.4", "label": "v0.1.0-dev.4", "channel": "dev"},
                "phase": "idle",
                "target": null,
                "progress": null,
                "error_code": null,
                "refusal_code": null,
                "last_checked_at_utc": null,
                "blocked_by": ["lease", "journal"],
                "can_leave_dev": null,
                "leave_dev_reason": null,
                "last_source_install": null,
            })
        );
    }
}
