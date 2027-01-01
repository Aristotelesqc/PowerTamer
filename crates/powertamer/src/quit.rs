//! Shared stop policy (ADR 0035 §5). No I/O and no authority to initiate a stop.
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) const QUIT_FLUSH_TIMEOUT: Duration = Duration::from_millis(500);
pub(crate) const QUIT_FLUSH_WAIT: Duration = Duration::from_millis(650);
pub(crate) const UI_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct QuitParams {
    pub require_clean: bool,
    pub installer_stop: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Requirement {
    Plain,
    /// Only the in-process updater can choose this level.
    SwapSafe,
    Clean,
}

impl Requirement {
    /// Strictest level is `Clean`; joining with a less-strict level relaxes exit policy.
    pub fn relax(self, other: Self) -> Self {
        match (self, other) {
            (Self::Plain, _) | (_, Self::Plain) => Self::Plain,
            (Self::SwapSafe, _) | (_, Self::SwapSafe) => Self::SwapSafe,
            (Self::Clean, Self::Clean) => Self::Clean,
        }
    }
}

impl QuitParams {
    pub fn requirement(&self) -> Requirement {
        if self.require_clean {
            Requirement::Clean
        } else {
            Requirement::Plain
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QuitRequest {
    pub requirement: Requirement,
    pub user_intent: bool,
    pub updater_owned: bool,
}

impl QuitRequest {
    pub fn from_pipe(params: QuitParams) -> Self {
        Self {
            requirement: params.requirement(),
            user_intent: !params.installer_stop,
            updater_owned: false,
        }
    }

    pub fn tray_quit() -> Self {
        Self {
            requirement: Requirement::Plain,
            user_intent: true,
            updater_owned: false,
        }
    }

    pub fn unclassified_wm_close() -> Self {
        Self {
            requirement: Requirement::Plain,
            user_intent: false,
            updater_owned: false,
        }
    }

    #[allow(dead_code, reason = "Used by the in-process updater service in #353")]
    pub fn updater(swap_safe_only: bool) -> Self {
        Self {
            requirement: if swap_safe_only {
                Requirement::SwapSafe
            } else {
                Requirement::Clean
            },
            user_intent: false,
            updater_owned: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuitRefusal {
    Finishing,
    UpdateInProgress,
    PostFailed,
}

impl QuitRefusal {
    pub fn unavailable_reason(self) -> &'static str {
        match self {
            Self::UpdateInProgress => "update_in_progress",
            Self::Finishing | Self::PostFailed => "quit_in_progress",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocalAdmission {
    RunNow,
    AlreadyRunning,
    AlreadyFinishing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Restoration {
    Complete,
    NoneOwned,
    RestoredUnverified,
    Incomplete,
    Unavailable,
}

#[derive(Debug)]
pub(crate) struct MonitorOutcome {
    pub restoration: Restoration,
    pub unresolved_records: usize,
    pub workers_in_flight: usize,
}

impl MonitorOutcome {
    pub fn with_ui(self, ui_exited: bool) -> Outcome {
        Outcome {
            restoration: self.restoration,
            unresolved_records: self.unresolved_records,
            workers_in_flight: self.workers_in_flight,
            ui_exited,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct Outcome {
    pub restoration: Restoration,
    pub unresolved_records: usize,
    pub workers_in_flight: usize,
    pub ui_exited: bool,
}

impl Outcome {
    /// Decide separately for each caller. A plain quit can commit exit while a
    /// concurrent clean request still receives restoration_not_clean.
    pub fn permits(self, requirement: Requirement) -> bool {
        match requirement {
            Requirement::Plain => true,
            Requirement::SwapSafe => self.workers_in_flight == 0 && self.ui_exited,
            Requirement::Clean => {
                self.permits(Requirement::SwapSafe)
                    && self.unresolved_records == 0
                    && matches!(
                        self.restoration,
                        Restoration::Complete | Restoration::NoneOwned
                    )
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CompletedQuit {
    pub outcome: Outcome,
    pub exiting: bool,
}

#[derive(Debug, Default)]
pub(crate) struct FlushBarrier {
    pending: Mutex<usize>,
    done: Condvar,
}

impl FlushBarrier {
    fn register(self: &Arc<Self>) -> FlushGuard {
        *self.pending.lock().unwrap_or_else(|p| p.into_inner()) += 1;
        FlushGuard {
            barrier: Arc::clone(self),
        }
    }

    fn wait_timeout(&self, budget: Duration) -> bool {
        let deadline = Instant::now() + budget;
        let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        while *pending > 0 {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (next, _) = self
                .done
                .wait_timeout(pending, deadline.saturating_duration_since(now))
                .unwrap_or_else(|p| p.into_inner());
            pending = next;
        }
        true
    }
}

#[derive(Debug)]
pub(crate) struct FlushGuard {
    barrier: Arc<FlushBarrier>,
}

impl Drop for FlushGuard {
    fn drop(&mut self) {
        let mut pending = self
            .barrier
            .pending
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *pending = pending.saturating_sub(1);
        if *pending == 0 {
            self.barrier.done.notify_all();
        }
    }
}

pub(crate) struct PipeQuitTicket {
    pub requirement: Requirement,
    pub receiver: tokio::sync::watch::Receiver<Option<CompletedQuit>>,
    pub flush_guard: Option<FlushGuard>,
}

#[allow(dead_code, reason = "Used by the in-process updater service in #353")]
pub(crate) struct UpdaterQuitWait {
    pub requirement: Requirement,
    pub receiver: tokio::sync::watch::Receiver<Option<CompletedQuit>>,
}

/// One attempt from admission through restoration. A shared result channel
/// keeps a disconnected caller from cancelling an already admitted stop.
#[derive(Debug, Default)]
pub(crate) struct Coordinator(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    next_attempt: usize,
    phase: Phase,
    updating_draining: bool,
    /// A plain user quit (tray Quit, `WM_CLOSE`, `core.quit` without `installer_stop` or
    /// `require_clean`) joined an updater-owned stop. The install is abandoned before Phase 2
    /// and the core exits (ADR 0038 §3, owner decision D2).
    user_quit_joined: bool,
    /// A user `core.quit` with `require_clean` joined an updater-owned stop. The install is
    /// abandoned; the core exits only if the outcome is clean (ADR 0038 §3, D2).
    clean_quit_joined: bool,
    /// Set while Phase 2 of an updater handoff runs: user quits that arrive meanwhile are held
    /// and answered once the supervisor ACKs or Phase 2 recovers (ADR 0038 §3, D2).
    phase2: Option<Phase2Hold>,
}

/// User quits held while Phase 2 runs. Only user quits are held (an installer stop is refused).
#[derive(Debug)]
struct Phase2Hold {
    receiver: tokio::sync::watch::Receiver<Option<CompletedQuit>>,
    barrier: Arc<FlushBarrier>,
    plain: bool,
    clean: bool,
}

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Restoring {
        attempt_id: usize,
        started: bool,
        user: bool,
        updater_owned: bool,
        requirement: Requirement,
        replies: tokio::sync::watch::Sender<Option<CompletedQuit>>,
        barrier: Arc<FlushBarrier>,
    },
    Finishing,
}

pub(crate) struct Decision {
    pub exit: bool,
    pub restore_lighting: bool,
    /// Taken atomically with the move to `Finishing`, so no quit can join after it is read.
    pub user_quit_joined: bool,
    outcome: Outcome,
    replies: tokio::sync::watch::Sender<Option<CompletedQuit>>,
    barrier: Arc<FlushBarrier>,
}

impl Coordinator {
    pub fn quitting(&self) -> bool {
        let state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        state.updating_draining || !matches!(state.phase, Phase::Idle)
    }

    pub fn updating_draining(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .updating_draining
    }

    pub fn set_updating_draining(&self, active: bool) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .updating_draining = active;
    }

    /// Returns whether `core.quit` can currently be admitted over the pipe.
    pub fn pipe_quit_availability(&self) -> Result<(), &'static str> {
        let state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        match &state.phase {
            Phase::Idle => Ok(()),
            // A user quit joins an updater-owned stop, or is held during its Phase 2; an
            // installer stop is refused at admission with `update_in_progress`.
            Phase::Restoring { .. } => Ok(()),
            Phase::Finishing if state.phase2.is_some() => Ok(()),
            Phase::Finishing => Err("quit_in_progress"),
        }
    }

    /// Admission and posting to the window are atomic with respect to other
    /// callers. The post must be asynchronous and never wait for the window.
    pub fn request_pipe(
        &self,
        params: QuitParams,
        post: impl FnOnce(usize) -> bool,
    ) -> Result<PipeQuitTicket, QuitRefusal> {
        let req = QuitRequest::from_pipe(params);
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let updater_attempt = matches!(
            state.phase,
            Phase::Restoring {
                updater_owned: true,
                ..
            }
        ) || state.phase2.is_some();
        // ADR 0038 §3: an installer stop never joins the updater's stop.
        if updater_attempt && !req.user_intent {
            return Err(QuitRefusal::UpdateInProgress);
        }
        if let Some(hold) = &mut state.phase2 {
            // Phase 2 runs: the request waits for the supervisor's ACK or for recovery.
            if req.requirement == Requirement::Plain {
                hold.plain = true;
            } else {
                hold.clean = true;
            }
            return Ok(PipeQuitTicket {
                requirement: req.requirement,
                receiver: hold.receiver.clone(),
                flush_guard: Some(hold.barrier.register()),
            });
        }
        if updater_attempt {
            // A user quit wins before Phase 2: the install is abandoned, and the stop is now the
            // user's, so it restores the lighting like any user quit (ADR 0032 §6, ADR 0038 §3).
            if req.requirement == Requirement::Plain {
                state.user_quit_joined = true;
            } else {
                state.clean_quit_joined = true;
            }
            if let Phase::Restoring { user, .. } = &mut state.phase {
                *user = true;
            }
        }
        match &mut state.phase {
            Phase::Idle => {
                let attempt_id = state.next_attempt.wrapping_add(1).max(1);
                if !post(attempt_id) {
                    return Err(QuitRefusal::PostFailed);
                }
                state.next_attempt = attempt_id;
                let (replies, receiver) = tokio::sync::watch::channel(None);
                let barrier = Arc::new(FlushBarrier::default());
                let flush_guard = barrier.register();
                state.phase = Phase::Restoring {
                    attempt_id,
                    started: false,
                    user: req.user_intent,
                    updater_owned: false,
                    requirement: req.requirement,
                    replies,
                    barrier,
                };
                Ok(PipeQuitTicket {
                    requirement: req.requirement,
                    receiver,
                    flush_guard: Some(flush_guard),
                })
            }
            Phase::Restoring {
                requirement,
                replies,
                barrier,
                ..
            } => {
                *requirement = requirement.relax(req.requirement);
                let flush_guard = barrier.register();
                Ok(PipeQuitTicket {
                    requirement: req.requirement,
                    receiver: replies.subscribe(),
                    flush_guard: Some(flush_guard),
                })
            }
            Phase::Finishing => Err(QuitRefusal::Finishing),
        }
    }

    /// Admits an internal updater quit (which may request `SwapSafe`).
    /// Never exposed on the pipe.
    #[allow(dead_code, reason = "Used by the in-process updater service in #353")]
    pub fn request_updater(
        &self,
        swap_safe_only: bool,
        post: impl FnOnce(usize) -> bool,
    ) -> Result<UpdaterQuitWait, QuitRefusal> {
        let req = QuitRequest::updater(swap_safe_only);
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        match &mut state.phase {
            Phase::Idle => {
                let attempt_id = state.next_attempt.wrapping_add(1).max(1);
                if !post(attempt_id) {
                    return Err(QuitRefusal::PostFailed);
                }
                state.next_attempt = attempt_id;
                let (replies, receiver) = tokio::sync::watch::channel(None);
                state.phase = Phase::Restoring {
                    attempt_id,
                    started: false,
                    user: false,
                    updater_owned: true,
                    requirement: req.requirement,
                    replies,
                    barrier: Arc::new(FlushBarrier::default()),
                };
                Ok(UpdaterQuitWait {
                    requirement: req.requirement,
                    receiver,
                })
            }
            // One updater attempt at a time: a second request would carry a handoff that no
            // message runs (ADR 0038 §3).
            Phase::Restoring { updater_owned, .. } if *updater_owned => {
                Err(QuitRefusal::UpdateInProgress)
            }
            Phase::Restoring { .. } => Err(QuitRefusal::Finishing),
            Phase::Finishing => Err(QuitRefusal::Finishing),
        }
    }

    /// Admits a local stop (tray Quit or unclassified `WM_CLOSE`) directly on
    /// the window thread without posting a duplicate message.
    pub fn admit_local(&self, req: QuitRequest) -> LocalAdmission {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if !req.updater_owned
            && let Phase::Restoring {
                updater_owned: true,
                requirement,
                user,
                ..
            } = &mut state.phase
        {
            // A tray Quit or `WM_CLOSE` never runs the updater's handoff itself: the queued
            // `WM_APP_QUIT` does. It joins as a plain quit, so the install is abandoned before
            // Phase 2 and the core exits (ADR 0038 §3, ADR 0005 §4). A tray Quit restores the
            // lighting; an unclassified `WM_CLOSE` does not (ADR 0032 §6).
            *requirement = requirement.relax(req.requirement);
            *user |= req.user_intent;
            state.user_quit_joined = true;
            return LocalAdmission::AlreadyRunning;
        }
        match &mut state.phase {
            Phase::Idle => {
                let attempt_id = state.next_attempt.wrapping_add(1).max(1);
                state.next_attempt = attempt_id;
                let (replies, _) = tokio::sync::watch::channel(None);
                state.phase = Phase::Restoring {
                    attempt_id,
                    started: true,
                    user: req.user_intent,
                    updater_owned: req.updater_owned,
                    requirement: req.requirement,
                    replies,
                    barrier: Arc::new(FlushBarrier::default()),
                };
                LocalAdmission::RunNow
            }
            Phase::Restoring {
                started,
                updater_owned,
                requirement,
                ..
            } => {
                if !*updater_owned {
                    *requirement = requirement.relax(req.requirement);
                }
                if *started {
                    LocalAdmission::AlreadyRunning
                } else {
                    *started = true;
                    LocalAdmission::RunNow
                }
            }
            Phase::Finishing => LocalAdmission::AlreadyFinishing,
        }
    }

    /// Marks the queued `WM_APP_QUIT` attempt as started on the window thread.
    /// Returns `false` for stale or already-run messages so they become no-ops.
    pub fn begin_run(&self, expected_attempt: usize) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Phase::Restoring {
            attempt_id,
            started,
            ..
        } = &mut state.phase
            && *attempt_id == expected_attempt
            && !*started
        {
            *started = true;
            return true;
        }
        false
    }

    /// Freeze the set of joined callers before committing any exit-only work.
    pub fn decide(&self, outcome: Outcome) -> Decision {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let Phase::Restoring {
            user,
            updater_owned,
            requirement,
            replies,
            barrier,
            ..
        } = std::mem::replace(&mut state.phase, Phase::Finishing)
        else {
            unreachable!("only the window thread decides an admitted quit")
        };
        let plain = std::mem::take(&mut state.user_quit_joined);
        let clean = std::mem::take(&mut state.clean_quit_joined);
        // A joined user quit abandons the install: a plain one exits, a `require_clean` one
        // exits only on a clean outcome (ADR 0038 §3, D2).
        let user_quit_joined = updater_owned && (plain || clean);
        let exit = if user_quit_joined {
            plain || outcome.permits(Requirement::Clean)
        } else {
            outcome.permits(requirement)
        };
        if updater_owned && exit && !user_quit_joined {
            // This is the cutoff: Phase 2 starts, and user quits are held from here on.
            state.phase2 = Some(Phase2Hold {
                receiver: replies.subscribe(),
                barrier: Arc::clone(&barrier),
                plain: false,
                clean: false,
            });
        }
        Decision {
            exit,
            restore_lighting: exit && user,
            user_quit_joined,
            outcome,
            replies,
            barrier,
        }
    }

    /// Publish after the window thread has restored normal operation or
    /// committed to exit, then wait up to `flush_wait` for joined pipe clients
    /// to write and flush their terminal responses.
    pub fn finish_and_flush(&self, decision: Decision, flush_wait: Duration) -> bool {
        {
            let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
            state.phase2 = None;
            if !decision.exit {
                state.phase = Phase::Idle;
                state.updating_draining = false;
                state.user_quit_joined = false;
                state.clean_quit_joined = false;
            }
        }
        let _ = decision.replies.send(Some(CompletedQuit {
            outcome: decision.outcome,
            exiting: decision.exit,
        }));
        if decision.exit && !flush_wait.is_zero() {
            decision.barrier.wait_timeout(flush_wait)
        } else {
            true
        }
    }

    /// Ends an updater-owned attempt before its quit routine ran, when the install is refused
    /// right after the drain fence (ADR 0038 §3 Phase 1 step 5). Returns `true` when a plain user
    /// quit had joined: the attempt then becomes that quit, and the caller runs the ordinary
    /// quit routine, which exits.
    pub fn abandon_updater_before_routine(&self) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        state.updating_draining = false;
        let plain = std::mem::take(&mut state.user_quit_joined);
        let clean = std::mem::take(&mut state.clean_quit_joined);
        let joined = plain || clean;
        let mut idle = false;
        if let Phase::Restoring {
            updater_owned,
            requirement,
            ..
        } = &mut state.phase
            && *updater_owned
        {
            if joined {
                *updater_owned = false;
                *requirement = if plain {
                    Requirement::Plain
                } else {
                    Requirement::Clean
                };
            } else {
                idle = true;
            }
        }
        if idle {
            state.phase = Phase::Idle;
        }
        joined
    }

    /// Ends Phase 2 when it recovered to running, in one locked step so no quit falls between the
    /// hold and the return to `Idle` (ADR 0038 §3, D2). A held plain user quit, or a held
    /// `require_clean` one with a clean outcome, makes the core exit: the decision is returned
    /// for the window thread to commit, restoring the lighting as a user quit does. Otherwise
    /// the coordinator returns to `Idle` and answers every held request as not exiting.
    pub fn end_phase2_recovered(
        &self,
        mut decision: Decision,
        outcome: Outcome,
    ) -> Option<Decision> {
        {
            let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
            let exits = state.phase2.take().is_some_and(|hold| {
                hold.plain || (hold.clean && outcome.permits(Requirement::Clean))
            });
            if exits {
                debug_assert!(decision.exit, "Phase 2 runs only after an exit decision");
                decision.restore_lighting = true;
                return Some(decision);
            }
            state.phase = Phase::Idle;
            state.updating_draining = false;
            state.user_quit_joined = false;
            state.clean_quit_joined = false;
        }
        let _ = decision.replies.send(Some(CompletedQuit {
            outcome,
            exiting: false,
        }));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pipe_cannot_request_the_private_updater_level() {
        let user: QuitParams = serde_json::from_value(json!({})).unwrap();
        assert_eq!(user.requirement(), Requirement::Plain);
        assert!(!user.installer_stop);
        let installer: QuitParams = serde_json::from_value(json!({
            "require_clean": true, "installer_stop": true
        }))
        .unwrap();
        assert_eq!(installer.requirement(), Requirement::Clean);
        assert!(installer.installer_stop);
        for bad in [
            json!({"require_swap_safe": true}),
            json!({"require_clean": null}),
            json!({"installer_stop": 1}),
            json!({"require_clean": "false"}),
        ] {
            assert!(serde_json::from_value::<QuitParams>(bad).is_err());
        }
    }

    #[test]
    fn requirement_relaxation_follows_plain_swap_safe_clean_order() {
        use Requirement::*;
        assert_eq!(Clean.relax(Clean), Clean);
        assert_eq!(Clean.relax(SwapSafe), SwapSafe);
        assert_eq!(SwapSafe.relax(Clean), SwapSafe);
        assert_eq!(SwapSafe.relax(Plain), Plain);
        assert_eq!(Plain.relax(Clean), Plain);
        assert_eq!(Clean.relax(Plain), Plain);
    }

    #[test]
    fn exit_checks_cover_every_restoration_and_quiescence_combination() {
        use Restoration::*;
        for (restoration, code, verified) in [
            (Complete, "complete", true),
            (NoneOwned, "none_owned", true),
            (RestoredUnverified, "restored_unverified", false),
            (Incomplete, "incomplete", false),
            (Unavailable, "unavailable", false),
        ] {
            for workers_in_flight in [0, 1] {
                for ui_exited in [false, true] {
                    for unresolved_records in [0, 2] {
                        let outcome = Outcome {
                            restoration,
                            unresolved_records,
                            workers_in_flight,
                            ui_exited,
                        };
                        let idle = workers_in_flight == 0 && ui_exited;
                        assert!(outcome.permits(Requirement::Plain));
                        assert_eq!(outcome.permits(Requirement::SwapSafe), idle);
                        assert_eq!(
                            outcome.permits(Requirement::Clean),
                            idle && verified && unresolved_records == 0
                        );
                        assert_eq!(
                            json!(outcome),
                            json!({
                                "restoration":code, "unresolved_records":unresolved_records,
                                "workers_in_flight":workers_in_flight, "ui_exited":ui_exited
                            })
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn joined_requests_share_one_outcome_and_keep_the_initiating_lighting_intent() {
        for installer_stop in [true, false] {
            let coordinator = Coordinator::default();
            let first = coordinator
                .request_pipe(
                    QuitParams {
                        require_clean: true,
                        installer_stop,
                    },
                    |attempt| attempt == 1,
                )
                .unwrap();
            let second = coordinator
                .request_pipe(
                    QuitParams {
                        require_clean: false,
                        installer_stop: !installer_stop,
                    },
                    |_| panic!("duplicate dispatch"),
                )
                .unwrap();
            assert!(coordinator.begin_run(1));
            assert!(!coordinator.begin_run(1));
            let decision = coordinator.decide(Outcome {
                restoration: Restoration::Incomplete,
                unresolved_records: 1,
                workers_in_flight: 0,
                ui_exited: true,
            });
            assert!(decision.exit);
            assert_eq!(decision.restore_lighting, !installer_stop);
            assert!(first.receiver.borrow().is_none());
            drop(first.flush_guard);
            drop(second.flush_guard);
            assert!(coordinator.finish_and_flush(decision, QUIT_FLUSH_WAIT));
            let done_first = first.receiver.borrow().unwrap();
            let done_second = second.receiver.borrow().unwrap();
            assert!(done_first.exiting);
            assert!(done_second.exiting);
            assert!(!done_first.outcome.permits(first.requirement));
            assert!(done_second.outcome.permits(second.requirement));
            assert!(coordinator.quitting());
            assert_eq!(
                coordinator
                    .request_pipe(QuitParams::default(), |_| true)
                    .err(),
                Some(QuitRefusal::Finishing)
            );
            assert_eq!(
                coordinator.pipe_quit_availability(),
                Err("quit_in_progress")
            );
        }
    }

    #[test]
    fn updater_owned_quit_refuses_installer_joins_and_accepts_swap_safe() {
        let coordinator = Coordinator::default();
        let wait = coordinator
            .request_updater(true, |attempt| attempt == 1)
            .unwrap();
        // A plain user quit may join (ADR 0038 §3); the installer's stop is refused, so the
        // hook aborts with code 2 instead of racing the drain (ADR 0035 §5).
        assert_eq!(coordinator.pipe_quit_availability(), Ok(()));
        assert_eq!(
            coordinator
                .request_pipe(
                    QuitParams {
                        require_clean: false,
                        installer_stop: true,
                    },
                    |_| panic!("must not post"),
                )
                .err(),
            Some(QuitRefusal::UpdateInProgress)
        );
        assert!(coordinator.begin_run(1));
        let decision = coordinator.decide(Outcome {
            restoration: Restoration::RestoredUnverified,
            unresolved_records: 1,
            workers_in_flight: 0,
            ui_exited: true,
        });
        assert!(decision.exit);
        assert!(!decision.restore_lighting);
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
        let done = wait.receiver.borrow().unwrap();
        assert!(done.exiting);
        assert!(done.outcome.permits(wait.requirement));
    }

    #[test]
    fn local_admission_runs_before_stale_window_message_without_panicking() {
        let coordinator = Coordinator::default();
        let mut posted = 0usize;
        let _ticket = coordinator
            .request_pipe(
                QuitParams {
                    require_clean: true,
                    installer_stop: false,
                },
                |attempt| {
                    posted = attempt;
                    true
                },
            )
            .unwrap();
        assert_eq!(
            coordinator.admit_local(QuitRequest::unclassified_wm_close()),
            LocalAdmission::RunNow
        );
        // The queued WM_APP_QUIT arrives late and must be ignored.
        assert!(!coordinator.begin_run(posted));
        let decision = coordinator.decide(Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        });
        assert!(decision.exit);
        assert!(decision.restore_lighting);
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
    }

    #[test]
    fn flush_barrier_waits_for_guards_and_bounds_stalled_clients() {
        let coordinator = Coordinator::default();
        let first = coordinator
            .request_pipe(QuitParams::default(), |_| true)
            .unwrap();
        let second = coordinator
            .request_pipe(QuitParams::default(), |_| true)
            .unwrap();
        assert!(coordinator.begin_run(1));
        let decision = coordinator.decide(Outcome {
            restoration: Restoration::NoneOwned,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        });
        drop(first.flush_guard);
        let guard = second.flush_guard.unwrap();
        let started = Instant::now();
        let flushed = coordinator.finish_and_flush(decision, Duration::from_millis(60));
        assert!(!flushed);
        assert!(started.elapsed() >= Duration::from_millis(45));
        drop(guard);

        let coordinator = Coordinator::default();
        let ticket = coordinator
            .request_pipe(QuitParams::default(), |_| true)
            .unwrap();
        assert!(coordinator.begin_run(1));
        let decision = coordinator.decide(Outcome {
            restoration: Restoration::NoneOwned,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        });
        let guard = ticket.flush_guard.unwrap();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            drop(guard);
        });
        assert!(coordinator.finish_and_flush(decision, Duration::from_millis(500)));
        releaser.join().unwrap();
    }

    #[test]
    fn failed_post_and_refusal_both_leave_room_for_another_attempt() {
        let coordinator = Coordinator::default();
        assert_eq!(
            coordinator
                .request_pipe(QuitParams::default(), |_| false)
                .err(),
            Some(QuitRefusal::PostFailed)
        );
        assert!(!coordinator.quitting());
        let reply = coordinator
            .request_pipe(
                QuitParams {
                    require_clean: true,
                    installer_stop: false,
                },
                |_| true,
            )
            .unwrap();
        assert!(coordinator.begin_run(1));
        let decision = coordinator.decide(Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: false,
        });
        assert!(!decision.exit);
        assert!(!decision.restore_lighting);
        assert!(coordinator.quitting());
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
        assert!(!reply.receiver.borrow().unwrap().outcome.ui_exited);
        assert!(!reply.receiver.borrow().unwrap().exiting);
        assert!(!coordinator.quitting());
        assert!(
            coordinator
                .request_pipe(QuitParams::default(), |_| true)
                .is_ok()
        );
    }

    fn clean() -> Outcome {
        Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: true,
        }
    }

    fn unclean() -> Outcome {
        Outcome {
            restoration: Restoration::Incomplete,
            unresolved_records: 1,
            workers_in_flight: 0,
            ui_exited: true,
        }
    }

    #[test]
    fn updating_draining_and_phase2_rollback_restore_clean_idle_state() {
        let coordinator = Coordinator::default();
        let wait = coordinator
            .request_updater(false, |attempt| attempt == 1)
            .unwrap();
        assert!(coordinator.begin_run(1));
        coordinator.set_updating_draining(true);
        assert!(coordinator.updating_draining());
        assert!(coordinator.quitting());
        // An installer stop stays refused during the drain.
        assert_eq!(
            coordinator
                .request_pipe(
                    QuitParams {
                        require_clean: true,
                        installer_stop: true,
                    },
                    |_| panic!("must not post")
                )
                .err(),
            Some(QuitRefusal::UpdateInProgress)
        );
        let decision = coordinator.decide(clean());
        assert!(decision.exit);
        assert!(!decision.user_quit_joined);
        assert!(coordinator.quitting());

        assert!(
            coordinator
                .end_phase2_recovered(decision, clean())
                .is_none()
        );
        assert!(!coordinator.updating_draining());
        assert!(!coordinator.quitting());
        assert_eq!(coordinator.pipe_quit_availability(), Ok(()));
        assert!(!wait.receiver.borrow().unwrap().exiting);
        assert!(
            coordinator
                .request_pipe(QuitParams::default(), |_| true)
                .is_ok()
        );
    }

    #[test]
    fn a_plain_pipe_quit_joins_the_updater_stop_and_wins() {
        let coordinator = Coordinator::default();
        let _wait = coordinator.request_updater(false, |_| true).unwrap();
        assert!(coordinator.begin_run(1));
        coordinator.set_updating_draining(true);
        assert_eq!(coordinator.pipe_quit_availability(), Ok(()));
        let ticket = coordinator
            .request_pipe(QuitParams::default(), |_| panic!("a join posts nothing"))
            .unwrap();
        assert_eq!(ticket.requirement, Requirement::Plain);
        // The updater's Clean requirement is relaxed, so even an unclean outcome exits.
        let decision = coordinator.decide(unclean());
        assert!(decision.exit);
        assert!(decision.user_quit_joined);
        // The stop is now the user's quit: it restores the lighting (ADR 0032 §6, ADR 0038 §3).
        assert!(decision.restore_lighting);
    }

    #[test]
    fn a_local_stop_never_runs_the_updater_handoff_but_joins_it() {
        let coordinator = Coordinator::default();
        let _wait = coordinator.request_updater(false, |_| true).unwrap();
        for req in [
            QuitRequest::tray_quit(),
            QuitRequest::unclassified_wm_close(),
        ] {
            assert_eq!(coordinator.admit_local(req), LocalAdmission::AlreadyRunning);
        }
        // The queued WM_APP_QUIT of the updater's attempt still runs it.
        assert!(coordinator.begin_run(1));
        let decision = coordinator.decide(unclean());
        assert!(decision.exit);
        assert!(decision.user_quit_joined);
    }

    #[test]
    fn abandoning_before_the_routine_hands_the_attempt_to_a_joined_quit() {
        let coordinator = Coordinator::default();
        let _wait = coordinator.request_updater(false, |_| true).unwrap();
        assert!(coordinator.begin_run(1));
        coordinator.set_updating_draining(true);
        assert!(!coordinator.abandon_updater_before_routine());
        assert!(!coordinator.quitting(), "no joined quit: back to idle");

        let _wait = coordinator.request_updater(false, |_| true).unwrap();
        assert!(coordinator.begin_run(2));
        coordinator.set_updating_draining(true);
        assert_eq!(
            coordinator.admit_local(QuitRequest::tray_quit()),
            LocalAdmission::AlreadyRunning
        );
        assert!(coordinator.abandon_updater_before_routine());
        assert!(!coordinator.updating_draining());
        // The attempt is now an ordinary plain quit: a pipe quit joins it like any other.
        assert!(
            coordinator
                .request_pipe(
                    QuitParams {
                        require_clean: false,
                        installer_stop: true,
                    },
                    |_| panic!("a join posts nothing"),
                )
                .is_ok()
        );
        let decision = coordinator.decide(unclean());
        assert!(decision.exit);
        assert!(!decision.user_quit_joined);
    }

    fn clean_quit() -> QuitParams {
        QuitParams {
            require_clean: true,
            installer_stop: false,
        }
    }

    fn installer_stop() -> QuitParams {
        QuitParams {
            require_clean: false,
            installer_stop: true,
        }
    }

    #[test]
    fn a_require_clean_quit_joins_abandons_the_install_and_exits_only_when_clean() {
        let coordinator = Coordinator::default();
        let _wait = coordinator.request_updater(true, |_| true).unwrap();
        assert!(coordinator.begin_run(1));
        coordinator.set_updating_draining(true);
        let ticket = coordinator
            .request_pipe(clean_quit(), |_| panic!("a join posts nothing"))
            .unwrap();
        // Swap-safe but not clean: the updater alone would go on to Phase 2, but the user's
        // conditional quit abandons the install and the core keeps running (ADR 0038 §3).
        let decision = coordinator.decide(unclean());
        assert!(!decision.exit);
        assert!(decision.user_quit_joined);
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
        let done = ticket.receiver.borrow().unwrap();
        assert!(!done.exiting);
        assert!(
            !done.outcome.permits(ticket.requirement),
            "restoration_not_clean"
        );
        assert!(!coordinator.quitting());

        let _wait = coordinator.request_updater(true, |_| true).unwrap();
        assert!(coordinator.begin_run(2));
        let ticket = coordinator
            .request_pipe(clean_quit(), |_| panic!("a join posts nothing"))
            .unwrap();
        let decision = coordinator.decide(clean());
        assert!(decision.exit);
        assert!(decision.user_quit_joined, "the install is abandoned");
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
        let done = ticket.receiver.borrow().unwrap();
        assert!(done.exiting && done.outcome.permits(ticket.requirement));
    }

    /// ADR 0044 §4: a stop that gave way to another quit never reads as `restoration_not_clean`,
    /// which allows the forced steps.
    #[test]
    fn a_joined_quit_is_the_cause_of_a_refused_install_whether_the_core_stays_or_not() {
        use crate::updater::handoff::RefusalCause;

        let cause = |joined: Option<QuitParams>, outcome| {
            let coordinator = Coordinator::default();
            let _wait = coordinator.request_updater(false, |_| true).unwrap();
            assert!(coordinator.begin_run(1));
            let _ticket = joined.map(|quit| {
                coordinator
                    .request_pipe(quit, |_| panic!("a join posts nothing"))
                    .unwrap()
            });
            let decision = coordinator.decide(outcome);
            let cause = RefusalCause::after_stop(decision.exit, decision.user_quit_joined);
            (decision.exit, cause)
        };
        assert_eq!(cause(None, clean()), (true, None));
        assert_eq!(
            cause(None, unclean()),
            (false, Some(RefusalCause::NotClean))
        );
        let user = Some(RefusalCause::UserQuit);
        assert_eq!(cause(Some(QuitParams::default()), unclean()), (true, user));
        assert_eq!(cause(Some(clean_quit()), clean()), (true, user));
        assert_eq!(cause(Some(clean_quit()), unclean()), (false, user));
    }

    #[test]
    fn a_plain_quit_exits_while_a_joined_clean_quit_learns_it_was_not_clean() {
        let coordinator = Coordinator::default();
        let _wait = coordinator.request_updater(false, |_| true).unwrap();
        assert!(coordinator.begin_run(1));
        let conditional = coordinator
            .request_pipe(clean_quit(), |_| panic!("a join posts nothing"))
            .unwrap();
        let plain = coordinator
            .request_pipe(QuitParams::default(), |_| panic!("a join posts nothing"))
            .unwrap();
        let decision = coordinator.decide(unclean());
        assert!(decision.exit && decision.user_quit_joined);
        // A user quit won, so the lighting is restored (ADR 0032 §6, ADR 0038 §3).
        assert!(decision.restore_lighting);
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
        let done = plain.receiver.borrow().unwrap();
        assert!(done.exiting && done.outcome.permits(plain.requirement));
        let done = conditional.receiver.borrow().unwrap();
        assert!(done.exiting && !done.outcome.permits(conditional.requirement));
    }

    #[test]
    fn user_quits_during_phase2_are_held_and_answered_when_the_supervisor_acks() {
        let coordinator = Coordinator::default();
        let _wait = coordinator.request_updater(false, |_| true).unwrap();
        assert!(coordinator.begin_run(1));
        coordinator.set_updating_draining(true);
        let decision = coordinator.decide(clean());
        assert!(
            decision.exit && !decision.user_quit_joined,
            "Phase 2 starts"
        );
        assert_eq!(coordinator.pipe_quit_availability(), Ok(()));
        assert_eq!(
            coordinator
                .request_pipe(installer_stop(), |_| panic!("must not post"))
                .err(),
            Some(QuitRefusal::UpdateInProgress)
        );
        let held = coordinator
            .request_pipe(QuitParams::default(), |_| {
                panic!("a held quit posts nothing")
            })
            .unwrap();
        assert!(held.receiver.borrow().is_none(), "held until Phase 2 ends");
        // The supervisor ACKed: the held request is answered as the core exits.
        assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
        assert!(held.receiver.borrow().unwrap().exiting);
        assert_eq!(
            coordinator.pipe_quit_availability(),
            Err("quit_in_progress")
        );
    }

    #[test]
    fn phase2_recovery_exits_for_a_held_user_quit_and_otherwise_returns_to_idle() {
        // (held request, outcome of the quit routine, core exits)
        let cases = [
            (None, clean(), false),
            (Some(QuitParams::default()), unclean(), true),
            (Some(clean_quit()), clean(), true),
            // Swap-safe but not clean: the conditional request is refused and the core runs on.
            (Some(clean_quit()), unclean(), false),
        ];
        for (params, outcome, exits) in cases {
            let coordinator = Coordinator::default();
            let _wait = coordinator.request_updater(true, |_| true).unwrap();
            assert!(coordinator.begin_run(1));
            coordinator.set_updating_draining(true);
            let decision = coordinator.decide(outcome);
            assert!(decision.exit, "Phase 2 starts");
            assert!(!decision.restore_lighting, "the updater initiated the stop");
            let ticket = params.map(|params| {
                coordinator
                    .request_pipe(params, |_| panic!("a held quit posts nothing"))
                    .unwrap()
            });
            match coordinator.end_phase2_recovered(decision, outcome) {
                Some(decision) => {
                    assert!(exits);
                    // The stop is now the user's: it restores the lighting (ADR 0032 §6).
                    assert!(decision.restore_lighting);
                    // No quit falls between the hold and the exit.
                    assert_eq!(
                        coordinator.pipe_quit_availability(),
                        Err("quit_in_progress")
                    );
                    assert!(coordinator.finish_and_flush(decision, Duration::ZERO));
                    let ticket = ticket.unwrap();
                    let done = ticket.receiver.borrow().unwrap();
                    assert!(done.exiting && done.outcome.permits(ticket.requirement));
                }
                None => {
                    assert!(!exits);
                    assert!(!coordinator.quitting());
                    assert!(!coordinator.updating_draining());
                    if let Some(ticket) = ticket {
                        let done = ticket.receiver.borrow().unwrap();
                        assert!(!done.exiting);
                        assert!(
                            !done.outcome.permits(ticket.requirement),
                            "restoration_not_clean"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_user_quit_that_wins_over_the_updater_restores_the_lighting() {
        for (local, restores) in [
            (Some(QuitRequest::tray_quit()), true),
            (Some(QuitRequest::unclassified_wm_close()), false),
            (None, true),
        ] {
            let coordinator = Coordinator::default();
            let _wait = coordinator.request_updater(false, |_| true).unwrap();
            match local {
                Some(req) => {
                    assert_eq!(coordinator.admit_local(req), LocalAdmission::AlreadyRunning);
                }
                None => {
                    let _ticket = coordinator
                        .request_pipe(QuitParams::default(), |_| panic!("a join posts nothing"))
                        .unwrap();
                }
            }
            assert!(coordinator.begin_run(1));
            let decision = coordinator.decide(unclean());
            assert!(decision.exit && decision.user_quit_joined);
            assert_eq!(decision.restore_lighting, restores);
        }
    }
}
