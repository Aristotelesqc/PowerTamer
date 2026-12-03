//! Keep-awake request lifecycle and read-only process classification.

pub mod config;

use crate::events::{Observation, PowerSource, UnknownSource};

pub trait PowerRequests {
    type Handle;

    fn create(&mut self, reason: &str) -> Result<Self::Handle, u32>;
    fn set_system_required(&mut self, handle: &Self::Handle) -> Result<(), u32>;
    fn clear_system_required(&mut self, handle: &Self::Handle) -> Result<(), u32>;
    fn close(&mut self, handle: &Self::Handle) -> Result<(), u32>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerFailure {
    pub code: &'static str,
    pub error_code: u32,
}

#[derive(Debug)]
pub struct KeepAwake<A: PowerRequests> {
    api: A,
    reason: String,
    enabled: bool,
    source: Option<PowerSource>,
    handle: Option<A::Handle>,
    needs_clear: bool,
    active: bool,
}

impl<A: PowerRequests> KeepAwake<A> {
    pub fn new(api: A, reason: String, source: Option<PowerSource>) -> Self {
        Self {
            api,
            reason,
            enabled: false,
            source,
            handle: None,
            needs_clear: false,
            active: false,
        }
    }

    /// Windows accepted the latest activation on this handle.
    pub const fn active(&self) -> bool {
        self.active
    }

    pub fn set_enabled(&mut self, enabled: bool, mut report: impl FnMut(PowerFailure)) {
        self.enabled = enabled;
        if enabled {
            if !self.active {
                self.refresh(&mut report);
            }
        } else {
            self.release(&mut report);
        }
    }

    pub fn on_observation(
        &mut self,
        observation: Observation,
        mut report: impl FnMut(PowerFailure),
    ) {
        if !self.enabled {
            return;
        }

        match observation {
            Observation::ResumeAutomatic | Observation::ResumeSystem
            // Legacy PBT_APMRESUMECRITICAL, left as raw evidence for the monitor runtime.
            | Observation::Unknown { source: UnknownSource::PowerBroadcast, raw: 0x0006 } => {
                self.refresh(&mut report);
            }
            Observation::PowerSource(source) if self.source != Some(source) => {
                self.source = Some(source);
                self.refresh(&mut report);
            }
            _ => {}
        }
    }

    fn refresh(&mut self, report: &mut impl FnMut(PowerFailure)) {
        self.release(report);
        if self.handle.is_some() {
            // Retry the outstanding close at the next lifecycle event instead of leaking handles.
            return;
        }
        let handle = match self.api.create(&self.reason) {
            Ok(handle) => handle,
            Err(error_code) => {
                report(PowerFailure {
                    code: "power_create_request_failed",
                    error_code,
                });
                return;
            }
        };
        let result = self.api.set_system_required(&handle);
        self.handle = Some(handle);
        match result {
            Ok(()) => {
                self.needs_clear = true;
                self.active = true;
            }
            Err(error_code) => {
                report(PowerFailure {
                    code: "power_set_request_failed",
                    error_code,
                });
                self.release(report);
            }
        }
    }

    fn release(&mut self, report: &mut impl FnMut(PowerFailure)) {
        self.active = false;
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        if self.needs_clear {
            match self.api.clear_system_required(handle) {
                Ok(()) => self.needs_clear = false,
                Err(error_code) => report(PowerFailure {
                    code: "power_clear_request_failed",
                    error_code,
                }),
            }
        }
        match self.api.close(handle) {
            Ok(()) => {
                self.handle = None;
                self.needs_clear = false;
            }
            Err(error_code) => report(PowerFailure {
                code: "power_close_request_failed",
                error_code,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompetingKeepAwake {
    pub tool_id: &'static str,
    pub detection_source: &'static str,
    pub active: bool,
}

pub fn detect_competitors<I, S>(process_names: I) -> Vec<CompetingKeepAwake>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    const TOOLS: &[(&str, &[&str])] = &[
        ("powertoys_awake", &["PowerToys.Awake.exe"]),
        (
            "caffeine",
            &["caffeine.exe", "caffeine32.exe", "caffeine64.exe"],
        ),
        ("process_lasso_keep_awake", &["ProcessGovernor.exe"]),
    ];
    let names: Vec<S> = process_names.into_iter().collect();
    TOOLS
        .iter()
        .filter_map(|(tool_id, executables)| {
            names
                .iter()
                .any(|name| {
                    executables
                        .iter()
                        .any(|exe| exe.eq_ignore_ascii_case(name.as_ref()))
                })
                .then_some(CompetingKeepAwake {
                    tool_id,
                    detection_source: "process",
                    active: true,
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{map_end_session_flags, map_power_broadcast};

    #[derive(Default)]
    struct FakePowerRequests {
        calls: Vec<(&'static str, u32)>,
        failures: Vec<(&'static str, u32)>,
        reasons: Vec<String>,
        next_handle: u32,
    }

    impl FakePowerRequests {
        fn record(&mut self, name: &'static str, handle: u32) -> Result<(), u32> {
            self.calls.push((name, handle));
            match self
                .failures
                .iter()
                .position(|(operation, _)| *operation == name)
            {
                Some(index) => Err(self.failures.remove(index).1),
                None => Ok(()),
            }
        }
    }

    impl PowerRequests for FakePowerRequests {
        type Handle = u32;

        fn create(&mut self, reason: &str) -> Result<u32, u32> {
            self.next_handle += 1;
            self.reasons.push(reason.to_owned());
            self.record("create", self.next_handle)?;
            Ok(self.next_handle)
        }

        fn set_system_required(&mut self, handle: &u32) -> Result<(), u32> {
            self.record("set", *handle)
        }

        fn clear_system_required(&mut self, handle: &u32) -> Result<(), u32> {
            self.record("clear", *handle)
        }

        fn close(&mut self, handle: &u32) -> Result<(), u32> {
            self.record("close", *handle)
        }
    }

    fn request() -> KeepAwake<FakePowerRequests> {
        KeepAwake::new(
            FakePowerRequests::default(),
            "test reason".to_owned(),
            Some(PowerSource::Ac),
        )
    }

    fn unexpected(failure: PowerFailure) {
        panic!("{failure:?}");
    }

    #[test]
    fn default_off_enable_and_disable_balance_a_single_request() {
        let mut request = request();
        request.on_observation(Observation::ResumeAutomatic, unexpected);
        request.on_observation(Observation::PowerSource(PowerSource::Dc), unexpected);
        assert!(!request.active());
        assert!(request.api.calls.is_empty());

        request.set_enabled(true, unexpected);
        assert!(request.active());
        request.set_enabled(true, unexpected);
        let flags = map_end_session_flags(0);
        request.on_observation(Observation::SessionLock { session_id: 1 }, unexpected);
        request.on_observation(Observation::QueryEndSession { flags }, unexpected);
        request.on_observation(
            Observation::EndSession {
                ending: false,
                flags,
            },
            unexpected,
        );
        assert!(request.active());
        assert_eq!(request.api.reasons, ["test reason"]);
        request.set_enabled(false, unexpected);
        request.set_enabled(false, unexpected);
        request.on_observation(Observation::ResumeSystem, unexpected);
        assert!(!request.active());
        assert_eq!(
            request.api.calls,
            [("create", 1), ("set", 1), ("clear", 1), ("close", 1)]
        );
    }

    #[test]
    fn resume_and_ac_dc_changes_reapply_and_check_the_new_set_result() {
        let mut request = request();
        request.set_enabled(true, unexpected);
        request.on_observation(Observation::PowerSource(PowerSource::Ac), unexpected);
        request.on_observation(Observation::Suspend, unexpected);
        assert_eq!(request.api.calls, [("create", 1), ("set", 1)]);

        for (old, observation) in [
            Observation::ResumeAutomatic,
            Observation::ResumeSystem,
            map_power_broadcast(0x0006),
            Observation::PowerSource(PowerSource::Dc),
            Observation::PowerSource(PowerSource::Ac),
        ]
        .into_iter()
        .enumerate()
        {
            let old = old as u32 + 1;
            request.on_observation(observation, unexpected);
            assert!(request.active());
            assert!(request.api.calls.ends_with(&[
                ("clear", old),
                ("close", old),
                ("create", old + 1),
                ("set", old + 1),
            ]));
        }

        request.api.failures.push(("set", 5));
        let mut failures = Vec::new();
        request.on_observation(Observation::ResumeAutomatic, |failure| {
            failures.push(failure)
        });
        assert!(!request.active());
        assert!(
            request
                .api
                .calls
                .ends_with(&[("create", 7), ("set", 7), ("close", 7)])
        );
        assert_eq!(
            failures,
            [PowerFailure {
                code: "power_set_request_failed",
                error_code: 5
            }]
        );

        request.on_observation(Observation::ResumeSystem, unexpected);
        assert!(request.active());
        assert!(request.api.calls.ends_with(&[("create", 8), ("set", 8)]));
    }

    #[test]
    fn reports_create_clear_and_close_errors_and_retries_cleanup() {
        let mut request = request();
        let mut failures = Vec::new();
        request.api.failures.push(("create", 5));
        request.set_enabled(true, |failure| failures.push(failure));
        assert!(!request.active());
        assert_eq!(request.api.calls, [("create", 1)]);

        request.set_enabled(true, unexpected);
        request.api.failures.extend([("clear", 87), ("close", 6)]);
        request.set_enabled(false, |failure| failures.push(failure));
        assert!(!request.active());
        assert_eq!(
            failures,
            [
                PowerFailure {
                    code: "power_create_request_failed",
                    error_code: 5
                },
                PowerFailure {
                    code: "power_clear_request_failed",
                    error_code: 87
                },
                PowerFailure {
                    code: "power_close_request_failed",
                    error_code: 6
                },
            ]
        );
        assert!(request.api.calls.ends_with(&[("clear", 2), ("close", 2)]));

        request.set_enabled(false, unexpected);
        assert!(request.handle.is_none());
        assert!(request.api.calls.ends_with(&[
            ("clear", 2),
            ("close", 2),
            ("clear", 2),
            ("close", 2)
        ]));
    }

    #[test]
    fn process_detection_matches_case_insensitively_without_mutating_the_snapshot() {
        // The detector has only the observed executable names and no handles or mutation API.
        let processes = [
            "powerTOYS.awake.EXE",
            "caffeine64.exe",
            "Caffeine.exe",
            "ProcessGovernor.exe",
            "PowerToys.exe",
            "ProcessLasso.exe",
            "not-caffeine.exe",
        ];
        let detections = detect_competitors(processes.iter().copied());
        assert_eq!(
            detections
                .iter()
                .map(|detection| detection.tool_id)
                .collect::<Vec<_>>(),
            ["powertoys_awake", "caffeine", "process_lasso_keep_awake"]
        );
        assert!(
            detections
                .iter()
                .all(|detection| detection.detection_source == "process" && detection.active)
        );
        assert!(detect_competitors(&processes[4..]).is_empty());
    }
}
