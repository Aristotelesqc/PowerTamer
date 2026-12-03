//! Keep-awake request lifecycle and read-only competing tool observations.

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

    /// A failed clear and close can leave an earlier request masking external holders.
    pub const fn request_may_be_held(&self) -> bool {
        self.needs_clear
    }

    pub fn set_enabled(&mut self, enabled: bool, mut report: impl FnMut(PowerFailure)) {
        self.enabled = enabled;
        if enabled {
            if !self.active {
                self.refresh(&mut report, || {});
            }
        } else {
            self.release(&mut report);
        }
    }

    #[cfg(test)]
    fn on_observation(&mut self, observation: Observation, report: impl FnMut(PowerFailure)) {
        self.on_observation_with_release(observation, report, || {});
    }

    pub fn on_observation_with_release(
        &mut self,
        observation: Observation,
        mut report: impl FnMut(PowerFailure),
        after_release: impl FnOnce(),
    ) {
        if !self.enabled {
            return;
        }

        match observation {
            Observation::ResumeAutomatic | Observation::ResumeSystem
            // Legacy PBT_APMRESUMECRITICAL, left as raw evidence for the monitor runtime.
            | Observation::Unknown { source: UnknownSource::PowerBroadcast, raw: 0x0006 } => {
                self.refresh(&mut report, after_release);
            }
            Observation::PowerSource(source) if self.source != Some(source) => {
                self.source = Some(source);
                self.refresh(&mut report, after_release);
            }
            _ => {}
        }
    }

    fn refresh(&mut self, report: &mut impl FnMut(PowerFailure), after_release: impl FnOnce()) {
        let was_held = self.request_may_be_held();
        self.release(report);
        if was_held && !self.request_may_be_held() {
            after_release();
        }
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

#[derive(Clone, Copy)]
struct ProcessEvidence {
    tool_id: &'static str,
    detection_source: &'static str,
    // In this snapshot evidence, active means the executable was present.
    active: bool,
}

const TOOLS: &[(&str, &[&str])] = &[
    ("powertoys_awake", &["PowerToys.Awake.exe"]),
    (
        "caffeine",
        &["caffeine.exe", "caffeine32.exe", "caffeine64.exe"],
    ),
    ("process_lasso_keep_awake", &["ProcessGovernor.exe"]),
];

fn detect_competitors<I, S>(process_names: I) -> Vec<ProcessEvidence>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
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
                .then_some(ProcessEvidence {
                    tool_id,
                    detection_source: "process",
                    active: true,
                })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecutionFlags {
    pub system_required: bool,
    pub display_required: bool,
    pub away_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemExecutionState {
    Sampled(ExecutionFlags),
    UnknownWhileOursActive,
    Unavailable(i32),
}

pub fn sample_execution_state(
    request_may_be_held: bool,
    read: impl FnOnce() -> Result<ExecutionFlags, i32>,
) -> SystemExecutionState {
    if request_may_be_held {
        return SystemExecutionState::UnknownWhileOursActive;
    }
    match read() {
        Ok(flags) => SystemExecutionState::Sampled(flags),
        Err(status) => SystemExecutionState::Unavailable(status),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsFile {
    PowerToysAwake,
    ProcessLasso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompetingKeepAwake {
    pub tool_id: &'static str,
    pub detection_source: &'static str,
    pub setting: &'static str,
    pub process_running: Option<bool>,
    pub keep_display_on: Option<bool>,
    pub per_process_pc: Option<bool>,
    pub per_process_display: Option<bool>,
    pub system_keep_awake: Option<&'static str>,
}

#[derive(Debug)]
pub struct ObservedContext {
    pub competing_keep_awake: Vec<CompetingKeepAwake>,
    pub system_execution_state: SystemExecutionState,
}

impl ObservedContext {
    pub fn read(
        system_execution_state: SystemExecutionState,
        read_processes: impl FnOnce() -> Option<Vec<String>>,
        mut read_settings: impl FnMut(SettingsFile) -> Option<String>,
    ) -> Self {
        let processes = read_processes().map(detect_competitors);
        let awake = read_settings(SettingsFile::PowerToysAwake)
            .as_deref()
            .and_then(parse_awake_settings);
        let lasso = read_settings(SettingsFile::ProcessLasso)
            .as_deref()
            .and_then(parse_lasso_rules);
        let competing_keep_awake = TOOLS
            .iter()
            .map(|&(tool_id, _)| {
                let evidence = processes
                    .as_ref()
                    .and_then(|items| items.iter().find(|item| item.tool_id == tool_id));
                let process_running = processes
                    .as_ref()
                    .map(|_| evidence.is_some_and(|item| item.active));
                let mut entry = CompetingKeepAwake {
                    tool_id,
                    detection_source: evidence.map_or("process", |item| item.detection_source),
                    setting: "unknown",
                    process_running,
                    keep_display_on: None,
                    per_process_pc: None,
                    per_process_display: None,
                    system_keep_awake: None,
                };
                match tool_id {
                    "powertoys_awake" => {
                        if let Some((mode, keep_display_on)) = awake {
                            entry.detection_source = if processes.is_some() {
                                "process_and_config"
                            } else {
                                "config_file"
                            };
                            entry.setting = mode;
                            entry.keep_display_on = keep_display_on;
                        }
                    }
                    "process_lasso_keep_awake" => {
                        // Bitsum documents the per-process lists. The temporary system toggle
                        // has no documented persisted setting.
                        entry.system_keep_awake = Some("unknown");
                        if let Some((pc, display)) = lasso {
                            entry.detection_source = if processes.is_some() {
                                "process_and_config"
                            } else {
                                "config_file"
                            };
                            entry.per_process_pc = pc;
                            entry.per_process_display = display;
                            if pc == Some(true) || display == Some(true) {
                                entry.setting = "enabled";
                            }
                        }
                    }
                    "caffeine" => entry.setting = "not_readable",
                    _ => {}
                }
                entry
            })
            .collect();
        Self {
            competing_keep_awake,
            system_execution_state,
        }
    }
}

fn parse_awake_settings(source: &str) -> Option<(&'static str, Option<bool>)> {
    use crate::journal::codec::{JsonValue, parse_json_document, req_bool, req_u64};

    let JsonValue::Object(settings) = parse_json_document(source).ok()? else {
        return None;
    };
    if !matches!(settings.get("version"), Some(JsonValue::Str(version)) if version == "1.0")
        || !matches!(settings.get("name"), Some(JsonValue::Str(name)) if name == "Awake")
    {
        return None;
    }
    let JsonValue::Object(properties) = settings.get("properties")? else {
        return None;
    };
    let mode = match req_u64(properties, "mode").ok()? {
        0 => "passive",
        1 => "indefinite",
        2 => "timed",
        3 => "expirable",
        _ => return None,
    };
    Some((mode, req_bool(properties, "keepDisplayOn").ok()))
}

fn parse_lasso_rules(source: &str) -> Option<(Option<bool>, Option<bool>)> {
    let mut in_power_management = false;
    let mut seen_power_management = false;
    let mut pc = None;
    let mut display = None;
    for line in source.lines().map(str::trim) {
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if let Some(section) = line.strip_prefix('[') {
            in_power_management = section
                .strip_suffix(']')?
                .eq_ignore_ascii_case("PowerManagement");
            if in_power_management {
                if seen_power_management {
                    return None;
                }
                seen_power_management = true;
            }
        } else if in_power_management {
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            let slot = if key.eq_ignore_ascii_case("PC") {
                &mut pc
            } else if key.eq_ignore_ascii_case("Display") {
                &mut display
            } else {
                continue;
            };
            if slot.is_some() {
                return None;
            }
            // A documented nonempty list means a rule is configured. Its match may
            // depend on process paths, command lines, or other attributes.
            let has_rules = value.split(',').any(|item| !item.trim().is_empty());
            *slot = Some(has_rules);
        }
    }
    (pc.is_some() || display.is_some()).then_some((pc, display))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{map_end_session_flags, map_power_broadcast};

    const EXTERNAL_FLAGS: ExecutionFlags = ExecutionFlags {
        system_required: true,
        display_required: false,
        away_mode: true,
    };

    #[test]
    fn reads_documented_awake_modes_and_display_preference() {
        for (raw, mode) in [
            (0, "passive"),
            (1, "indefinite"),
            (2, "timed"),
            (3, "expirable"),
        ] {
            let text = format!(
                r#"{{"name":"Awake","version":"1.0","properties":{{"mode":{raw},"keepDisplayOn":true}}}}"#,
            );
            assert_eq!(parse_awake_settings(&text), Some((mode, Some(true))));
        }
    }

    #[test]
    fn reports_settings_and_running_evidence_without_mutating_sources() {
        let snapshot = vec![
            "PowerToys.Awake.exe".to_owned(),
            "ProcessGovernor.exe".to_owned(),
            "Caffeine64.exe".to_owned(),
        ];
        let mut reads = Vec::new();
        let observed = ObservedContext::read(
            SystemExecutionState::Sampled(EXTERNAL_FLAGS),
            || Some(snapshot.clone()),
            |file| {
                reads.push(file);
                Some(
                    match file {
                        SettingsFile::PowerToysAwake => {
                            r#"{"name":"Awake","version":"1.0","properties":{"mode":0}}"#
                        }
                        SettingsFile::ProcessLasso => {
                            "[PowerManagement]\nPC=editor.exe,render*.exe\nDisplay="
                        }
                    }
                    .to_owned(),
                )
            },
        );
        assert_eq!(
            observed.system_execution_state,
            SystemExecutionState::Sampled(EXTERNAL_FLAGS)
        );
        assert_eq!(
            reads,
            [SettingsFile::PowerToysAwake, SettingsFile::ProcessLasso]
        );
        let [awake, caffeine, lasso] = observed.competing_keep_awake.as_slice() else {
            panic!("expected three known tools");
        };
        assert_eq!(awake.setting, "passive");
        assert_eq!(awake.detection_source, "process_and_config");
        assert_eq!(caffeine.setting, "not_readable");
        assert_eq!(caffeine.detection_source, "process");
        assert_eq!(lasso.setting, "enabled");
        assert_eq!(lasso.per_process_pc, Some(true));
        assert_eq!(lasso.per_process_display, Some(false));
        assert_eq!(lasso.system_keep_awake, Some("unknown"));
        assert!(
            observed
                .competing_keep_awake
                .iter()
                .all(|entry| entry.process_running == Some(true))
        );
        assert_eq!(
            snapshot,
            [
                "PowerToys.Awake.exe",
                "ProcessGovernor.exe",
                "Caffeine64.exe"
            ]
        );
    }

    #[test]
    fn missing_corrupt_and_unknown_settings_do_not_imply_a_tool_is_active() {
        for awake_file in [
            None,
            Some("{bad json"),
            Some(r#"{"name":"Awake","version":"2.0","properties":{"mode":1}}"#),
            Some(r#"{"name":"Awake","version":"1.0","properties":{"mode":9}}"#),
        ] {
            let observed = ObservedContext::read(
                SystemExecutionState::Unavailable(-1),
                || {
                    Some(vec![
                        "PowerToys.Awake.exe".to_owned(),
                        "ProcessGovernor.exe".to_owned(),
                    ])
                },
                |file| match file {
                    SettingsFile::PowerToysAwake => awake_file.map(str::to_owned),
                    SettingsFile::ProcessLasso => {
                        Some("[PowerManagement]\nUnknownKey=1".to_owned())
                    }
                },
            );
            assert_eq!(observed.competing_keep_awake[0].process_running, Some(true));
            assert_eq!(observed.competing_keep_awake[0].setting, "unknown");
            assert_eq!(
                observed.competing_keep_awake[1].process_running,
                Some(false)
            );
            assert_eq!(observed.competing_keep_awake[2].process_running, Some(true));
            assert_eq!(observed.competing_keep_awake[2].setting, "unknown");
        }
        let unavailable =
            ObservedContext::read(SystemExecutionState::Unavailable(-1), || None, |_| None);
        assert!(
            unavailable
                .competing_keep_awake
                .iter()
                .all(|entry| entry.process_running.is_none())
        );
        assert_eq!(
            parse_lasso_rules("[PowerManagement]\nDisplay=renderer.exe\n[GUI]\nPC="),
            Some((None, Some(true)))
        );
        assert_eq!(
            parse_lasso_rules("[PowerManagement]\nPC=\nPC=renderer.exe"),
            None
        );
    }

    #[test]
    fn samples_at_startup_and_release_but_never_while_a_request_may_be_held() {
        use std::cell::Cell;

        struct TrackedRequest<'a>(&'a Cell<bool>);
        impl PowerRequests for TrackedRequest<'_> {
            type Handle = ();
            fn create(&mut self, _reason: &str) -> Result<(), u32> {
                Ok(())
            }
            fn set_system_required(&mut self, (): &()) -> Result<(), u32> {
                self.0.set(true);
                Ok(())
            }
            fn clear_system_required(&mut self, (): &()) -> Result<(), u32> {
                self.0.set(false);
                Ok(())
            }
            fn close(&mut self, (): &()) -> Result<(), u32> {
                assert!(!self.0.get());
                Ok(())
            }
        }

        let held = Cell::new(false);
        let calls = Cell::new(0);
        let read = || {
            assert!(!held.get());
            calls.set(calls.get() + 1);
            Ok(EXTERNAL_FLAGS)
        };
        let mut request =
            KeepAwake::new(TrackedRequest(&held), String::new(), Some(PowerSource::Ac));
        let sample = SystemExecutionState::Sampled(EXTERNAL_FLAGS);
        assert_eq!(
            sample_execution_state(request.request_may_be_held(), read),
            sample
        );
        request.set_enabled(true, unexpected);
        assert_eq!(
            sample_execution_state(request.request_may_be_held(), read),
            SystemExecutionState::UnknownWhileOursActive,
        );
        assert_eq!(calls.get(), 1);

        request.on_observation_with_release(Observation::ResumeAutomatic, unexpected, || {
            assert_eq!(sample_execution_state(false, read), sample);
        });
        assert!(held.get());
        assert_eq!(calls.get(), 2);
        request.set_enabled(false, unexpected);
        assert_eq!(
            sample_execution_state(request.request_may_be_held(), read),
            sample
        );
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn failed_clear_and_close_suppress_sampling_until_release_succeeds() {
        let mut request = request();
        request.set_enabled(true, unexpected);
        request.api.failures.extend([("clear", 5), ("close", 6)]);
        request.on_observation_with_release(
            Observation::ResumeAutomatic,
            |_| {},
            || {
                panic!("request may still be held");
            },
        );
        assert!(!request.active());
        assert_eq!(
            sample_execution_state(request.request_may_be_held(), || panic!("masked read")),
            SystemExecutionState::UnknownWhileOursActive,
        );
        request.set_enabled(false, unexpected);
        assert_eq!(
            sample_execution_state(request.request_may_be_held(), || Err(-1)),
            SystemExecutionState::Unavailable(-1),
        );
    }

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
