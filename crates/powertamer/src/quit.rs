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
}
