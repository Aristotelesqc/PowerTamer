//! Shared stop policy (ADR 0035 §5). No I/O and no authority to initiate a stop.
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct QuitParams {
    pub require_clean: bool,
    pub installer_stop: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Requirement {
    Plain,
    Clean,
    /// Only the in-process updater can choose this level.
    SwapSafe,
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

#[derive(Debug, Clone, Copy, Serialize)]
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

/// One attempt from admission through restoration. A shared result channel
/// keeps a disconnected caller from cancelling an already admitted stop.
#[derive(Debug, Default)]
pub(crate) struct Coordinator(std::sync::Mutex<Phase>);

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Restoring {
        user: bool,
        requirement: Requirement,
        replies: tokio::sync::watch::Sender<Option<Outcome>>,
    },
    Finishing,
}

pub(crate) struct Decision {
    pub exit: bool,
    pub restore_lighting: bool,
    outcome: Outcome,
    replies: tokio::sync::watch::Sender<Option<Outcome>>,
}

impl Coordinator {
    pub fn quitting(&self) -> bool {
        !matches!(*self.0.lock().unwrap(), Phase::Idle)
    }

    /// Admission and posting to the window are atomic with respect to other
    /// callers. The post must be asynchronous and never wait for the window.
    pub fn request(
        &self,
        params: QuitParams,
        post: impl FnOnce() -> bool,
    ) -> Option<tokio::sync::watch::Receiver<Option<Outcome>>> {
        let mut phase = self.0.lock().unwrap();
        match &mut *phase {
            Phase::Idle => {
                if !post() {
                    return None;
                }
                let (replies, receiver) = tokio::sync::watch::channel(None);
                *phase = Phase::Restoring {
                    user: !params.installer_stop,
                    requirement: params.requirement(),
                    replies,
                };
                Some(receiver)
            }
            Phase::Restoring {
                requirement,
                replies,
                ..
            } => {
                if !params.require_clean {
                    *requirement = Requirement::Plain;
                }
                Some(replies.subscribe())
            }
            Phase::Finishing => None,
        }
    }

    /// Freeze the set of joined callers before committing any exit-only work.
    pub fn decide(&self, outcome: Outcome) -> Decision {
        let mut phase = self.0.lock().unwrap();
        let Phase::Restoring {
            user,
            requirement,
            replies,
        } = std::mem::replace(&mut *phase, Phase::Finishing)
        else {
            unreachable!("only the window thread decides an admitted quit")
        };
        let exit = outcome.permits(requirement);
        Decision {
            exit,
            restore_lighting: exit && user,
            outcome,
            replies,
        }
    }

    /// Publish after the window thread has restored normal operation or
    /// committed to exit. Callers apply their own requirement to this outcome.
    pub fn finish(&self, decision: Decision) {
        if !decision.exit {
            *self.0.lock().unwrap() = Phase::Idle;
        }
        let _ = decision.replies.send(Some(decision.outcome));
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
                .request(
                    QuitParams {
                        require_clean: true,
                        installer_stop,
                    },
                    || true,
                )
                .unwrap();
            let second = coordinator
                .request(
                    QuitParams {
                        require_clean: false,
                        installer_stop: !installer_stop,
                    },
                    || panic!("duplicate dispatch"),
                )
                .unwrap();
            let decision = coordinator.decide(Outcome {
                restoration: Restoration::Incomplete,
                unresolved_records: 1,
                workers_in_flight: 0,
                ui_exited: true,
            });
            assert!(decision.exit);
            assert_eq!(decision.restore_lighting, !installer_stop);
            assert!(first.borrow().is_none());
            coordinator.finish(decision);
            assert!(!first.borrow().unwrap().permits(Requirement::Clean));
            assert!(second.borrow().unwrap().permits(Requirement::Plain));
            assert!(coordinator.quitting());
            assert!(
                coordinator
                    .request(QuitParams::default(), || true)
                    .is_none()
            );
        }
    }

    #[test]
    fn failed_post_and_refusal_both_leave_room_for_another_attempt() {
        let coordinator = Coordinator::default();
        assert!(
            coordinator
                .request(QuitParams::default(), || false)
                .is_none()
        );
        assert!(!coordinator.quitting());
        let reply = coordinator
            .request(
                QuitParams {
                    require_clean: true,
                    installer_stop: false,
                },
                || true,
            )
            .unwrap();
        let decision = coordinator.decide(Outcome {
            restoration: Restoration::Complete,
            unresolved_records: 0,
            workers_in_flight: 0,
            ui_exited: false,
        });
        assert!(!decision.exit);
        assert!(!decision.restore_lighting);
        assert!(coordinator.quitting());
        coordinator.finish(decision);
        assert!(!reply.borrow().unwrap().ui_exited);
        assert!(!coordinator.quitting());
        assert!(
            coordinator
                .request(QuitParams::default(), || true)
                .is_some()
        );
    }
}
