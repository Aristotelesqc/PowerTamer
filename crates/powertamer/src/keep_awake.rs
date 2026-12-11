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
    reason_pending: bool,
    enabled: bool,
    source: Option<PowerSource>,
    handle: Option<RequestHandle<A::Handle>>,
    retiring: Option<RequestHandle<A::Handle>>,
}

#[derive(Debug)]
struct RequestHandle<H> {
    raw: H,
    needs_clear: bool,
}

impl<A: PowerRequests> KeepAwake<A> {
    pub fn new(api: A, reason: String, source: Option<PowerSource>) -> Self {
        Self {
            api,
            reason,
            reason_pending: false,
            enabled: false,
            source,
            handle: None,
            retiring: None,
        }
    }

    /// A system-required request may still be held, including after failed cleanup.
    pub const fn active(&self) -> bool {
        self.request_may_be_held()
    }

    #[cfg(windows)]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// A failed clear and close can leave an earlier request masking external holders.
    pub const fn request_may_be_held(&self) -> bool {
        matches!(
            self.handle,
            Some(RequestHandle {
                needs_clear: true,
                ..
            })
        ) || matches!(
            self.retiring,
            Some(RequestHandle {
                needs_clear: true,
                ..
            })
        )
    }

    pub fn set_enabled(&mut self, enabled: bool, mut report: impl FnMut(PowerFailure)) {
        let was_enabled = std::mem::replace(&mut self.enabled, enabled);
        if enabled {
            if !was_enabled
                || !matches!(
                    self.handle,
                    Some(RequestHandle {
                        needs_clear: true,
                        ..
                    })
                )
            {
                self.refresh(&mut report);
            } else {
                Self::release_handle(&mut self.api, &mut self.retiring, &mut report);
            }
        } else {
            self.release(&mut report);
        }
    }

    /// Returns whether an enabled request attempted replacement with the current reason.
    pub fn set_reason(&mut self, reason: String, mut report: impl FnMut(PowerFailure)) -> bool {
        if self.reason != reason {
            self.reason = reason;
            self.reason_pending = true;
        }
        if self.enabled && self.reason_pending {
            self.refresh(&mut report);
            return true;
        }
        if self.enabled {
            Self::release_handle(&mut self.api, &mut self.retiring, &mut report);
        }
        false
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
    ) -> bool {
        match observation {
            Observation::ResumeAutomatic | Observation::ResumeSystem
            // Legacy PBT_APMRESUMECRITICAL, left as raw evidence for the monitor runtime.
            | Observation::Unknown { source: UnknownSource::PowerBroadcast, raw: 0x0006 } => {
            }
            Observation::PowerSource(source) if self.source != Some(source) => {
                self.source = Some(source);
            }
            _ => return false,
        }
        let was_held = self.request_may_be_held();
        if self.enabled {
            self.refresh(&mut report);
        } else {
            self.release(&mut report);
        }
        if was_held && !self.request_may_be_held() {
            after_release();
        }
        true
    }

    fn refresh(&mut self, report: &mut impl FnMut(PowerFailure)) {
        Self::release_handle(&mut self.api, &mut self.retiring, report);
        if self.retiring.is_some() {
            // Keep at most one outstanding cleanup alongside the primary request.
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
        let candidate = self.retiring.insert(RequestHandle {
            raw: handle,
            needs_clear: false,
        });
        if let Err(error_code) = self.api.set_system_required(&candidate.raw) {
            report(PowerFailure {
                code: "power_set_request_failed",
                error_code,
            });
            Self::release_handle(&mut self.api, &mut self.retiring, report);
            return;
        }
        candidate.needs_clear = true;
        self.reason_pending = false;
        std::mem::swap(&mut self.handle, &mut self.retiring);
        Self::release_handle(&mut self.api, &mut self.retiring, report);
    }

    fn release(&mut self, report: &mut impl FnMut(PowerFailure)) {
        Self::release_handle(&mut self.api, &mut self.handle, report);
        Self::release_handle(&mut self.api, &mut self.retiring, report);
    }

    fn release_handle(
        api: &mut A,
        slot: &mut Option<RequestHandle<A::Handle>>,
        report: &mut impl FnMut(PowerFailure),
    ) {
        let Some(handle) = slot.as_mut() else {
            return;
        };
        if handle.needs_clear {
            match api.clear_system_required(&handle.raw) {
                Ok(()) => handle.needs_clear = false,
                Err(error_code) => report(PowerFailure {
                    code: "power_clear_request_failed",
                    error_code,
                }),
            }
        }
        match api.close(&handle.raw) {
            Ok(()) => *slot = None,
            Err(error_code) => report(PowerFailure {
                code: "power_close_request_failed",
                error_code,
            }),
        }
    }
}

impl<A: PowerRequests> Drop for KeepAwake<A> {
    fn drop(&mut self) {
        self.release(&mut |_| {});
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
pub enum Freshness {
    Pending,
    Unavailable,
    ObservedAt(u64),
    /// Cached evidence with its original observation timestamp.
    StaleAt(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence<T> {
    pub value: T,
    pub source: &'static str,
    pub freshness: Freshness,
    pub confidence: &'static str,
}

pub type ExecutionObservation = Evidence<SystemExecutionState>;

impl ExecutionObservation {
    pub fn execution(state: SystemExecutionState) -> Self {
        Self {
            value: state,
            source: "CallNtPowerInformation",
            freshness: Freshness::ObservedAt(crate::log::now_unix_ms()),
            confidence: if matches!(state, SystemExecutionState::Sampled(_)) {
                "system_aggregate_only"
            } else {
                "unknown"
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedSetting {
    Unknown,
    PowerToys {
        mode: &'static str,
        keep_display_on: Option<bool>,
    },
    ProcessLasso {
        per_process_pc: Option<bool>,
        per_process_display: Option<bool>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompetingKeepAwake {
    pub tool_id: &'static str,
    /// Only snapshot presence. A running executable's effect is always unknown here.
    pub process: Evidence<Option<bool>>,
    /// The persisted preference, with an unknown value when it could not be read.
    pub setting: Option<Evidence<SavedSetting>>,
}

#[derive(Clone, Debug)]
pub struct ObservedContext {
    pub competing_keep_awake: Vec<CompetingKeepAwake>,
    pub system_execution_state: ExecutionObservation,
}

impl ObservedContext {
    pub fn unobserved(execution: ExecutionObservation, freshness: Freshness) -> Self {
        let competing_keep_awake = TOOLS
            .iter()
            .map(|&(tool_id, _)| CompetingKeepAwake {
                tool_id,
                process: Evidence {
                    value: None,
                    source: "process",
                    freshness,
                    confidence: "unknown",
                },
                setting: match tool_id {
                    "powertoys_awake" => Some("powertoys_awake_settings_json"),
                    "process_lasso_keep_awake" => Some("process_lasso_prolasso_ini"),
                    _ => None,
                }
                .map(|source| Evidence {
                    value: SavedSetting::Unknown,
                    source,
                    freshness,
                    confidence: "unknown",
                }),
            })
            .collect();
        Self {
            competing_keep_awake,
            system_execution_state: execution,
        }
    }

    pub fn read(
        system_execution_state: SystemExecutionState,
        read_processes: impl FnOnce() -> Option<Vec<String>>,
        mut read_settings: impl FnMut(SettingsFile) -> Option<String>,
    ) -> Self {
        let mut context = Self::unobserved(
            ExecutionObservation::execution(system_execution_state),
            Freshness::Pending,
        );
        let processes = read_processes().map(detect_competitors);
        let snapshot_freshness = Freshness::ObservedAt(crate::log::now_unix_ms());
        for entry in &mut context.competing_keep_awake {
            entry.process.freshness = snapshot_freshness;
            if let Some(processes) = &processes {
                let evidence = processes.iter().find(|item| item.tool_id == entry.tool_id);
                if let Some(evidence) = evidence {
                    entry.process.source = evidence.detection_source;
                }
                entry.process.value = Some(evidence.is_some_and(|item| item.active));
                entry.process.confidence = "process_presence_only";
            }
            if let Some(setting) = &mut entry.setting {
                let value = match entry.tool_id {
                    "powertoys_awake" => read_settings(SettingsFile::PowerToysAwake)
                        .as_deref()
                        .and_then(parse_awake_settings)
                        .map(|(mode, keep_display_on)| SavedSetting::PowerToys {
                            mode,
                            keep_display_on,
                        }),
                    "process_lasso_keep_awake" => read_settings(SettingsFile::ProcessLasso)
                        .as_deref()
                        .and_then(parse_lasso_rules)
                        .map(
                            |(per_process_pc, per_process_display)| SavedSetting::ProcessLasso {
                                per_process_pc,
                                per_process_display,
                            },
                        ),
                    _ => None,
                };
                setting.freshness = Freshness::ObservedAt(crate::log::now_unix_ms());
                if let Some(value) = value {
                    setting.value = value;
                    setting.confidence = "persisted_setting_only";
                }
            }
        }
        context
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
            observed.system_execution_state.value,
            SystemExecutionState::Sampled(EXTERNAL_FLAGS)
        );
        assert_eq!(
            reads,
            [SettingsFile::PowerToysAwake, SettingsFile::ProcessLasso]
        );
        let [awake, caffeine, lasso] = observed.competing_keep_awake.as_slice() else {
            panic!("expected three known tools");
        };
        let awake_setting = awake.setting.unwrap();
        assert_eq!(
            awake_setting.value,
            SavedSetting::PowerToys {
                mode: "passive",
                keep_display_on: None
            }
        );
        assert_eq!(awake_setting.source, "powertoys_awake_settings_json");
        assert_eq!(awake.process.source, "process");
        assert!(caffeine.setting.is_none());
        assert_eq!(caffeine.process.source, "process");
        assert_eq!(
            lasso.setting.unwrap().value,
            SavedSetting::ProcessLasso {
                per_process_pc: Some(true),
                per_process_display: Some(false),
            }
        );
        assert!(
            observed
                .competing_keep_awake
                .iter()
                .all(|entry| entry.process.value == Some(true))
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
            assert_eq!(observed.competing_keep_awake[0].process.value, Some(true));
            assert_eq!(
                observed.competing_keep_awake[0].setting.unwrap().value,
                SavedSetting::Unknown
            );
            assert_eq!(observed.competing_keep_awake[1].process.value, Some(false));
            assert_eq!(observed.competing_keep_awake[2].process.value, Some(true));
            assert_eq!(
                observed.competing_keep_awake[2].setting.unwrap().value,
                SavedSetting::Unknown
            );
        }
        let unavailable =
            ObservedContext::read(SystemExecutionState::Unavailable(-1), || None, |_| None);
        assert!(
            unavailable
                .competing_keep_awake
                .iter()
                .all(|entry| entry.process.value.is_none())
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
    fn reports_freshness_and_confidence_for_each_source_independently() {
        let masked = SystemExecutionState::UnknownWhileOursActive;
        let pending = ObservedContext::unobserved(
            ExecutionObservation::execution(masked),
            Freshness::Pending,
        );
        assert_eq!(pending.system_execution_state.value, masked);
        assert_eq!(pending.system_execution_state.confidence, "unknown");
        assert!(pending.competing_keep_awake.iter().all(|entry| {
            entry.process.freshness == Freshness::Pending && entry.process.value.is_none()
        }));

        let observed = ObservedContext::read(
            masked,
            || None,
            |file| {
                match file {
            SettingsFile::PowerToysAwake => Some(
                r#"{"name":"Awake","version":"1.0","properties":{"mode":2,"keepDisplayOn":false}}"#
                    .to_owned(),
            ),
            SettingsFile::ProcessLasso => None,
        }
            },
        );
        let awake = observed.competing_keep_awake[0];
        assert_eq!(awake.process.value, None);
        assert_eq!(awake.process.confidence, "unknown");
        assert!(matches!(awake.process.freshness, Freshness::ObservedAt(_)));
        let setting = awake.setting.unwrap();
        assert_eq!(setting.confidence, "persisted_setting_only");
        assert_eq!(
            setting.value,
            SavedSetting::PowerToys {
                mode: "timed",
                keep_display_on: Some(false)
            }
        );
        assert!(matches!(setting.freshness, Freshness::ObservedAt(_)));
        let unreadable = observed.competing_keep_awake[2].setting.unwrap();
        assert_eq!(unreadable.confidence, "unknown");
        assert_eq!(unreadable.value, SavedSetting::Unknown);
        assert!(matches!(unreadable.freshness, Freshness::ObservedAt(_)));
    }

    #[test]
    fn samples_at_startup_and_release_but_never_while_a_request_may_be_held() {
        use std::cell::Cell;

        struct TrackedRequest<'a>(&'a Cell<u32>);
        impl PowerRequests for TrackedRequest<'_> {
            type Handle = ();
            fn create(&mut self, _reason: &str) -> Result<(), u32> {
                Ok(())
            }
            fn set_system_required(&mut self, (): &()) -> Result<(), u32> {
                self.0.set(self.0.get() + 1);
                Ok(())
            }
            fn clear_system_required(&mut self, (): &()) -> Result<(), u32> {
                self.0.set(self.0.get() - 1);
                Ok(())
            }
            fn close(&mut self, (): &()) -> Result<(), u32> {
                assert!(self.0.get() <= 1);
                Ok(())
            }
        }

        let held = Cell::new(0);
        let calls = Cell::new(0);
        let read = || {
            assert_eq!(held.get(), 0);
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
            panic!("refresh must never release all requests");
        });
        assert_eq!(held.get(), 1);
        assert_eq!(calls.get(), 1);
        request.set_enabled(false, unexpected);
        assert_eq!(
            sample_execution_state(request.request_may_be_held(), read),
            sample
        );
        assert_eq!(calls.get(), 2);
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
        assert!(request.active());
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

    type PowerCalls = Vec<(&'static str, u32)>;

    #[derive(Default)]
    struct FakePowerRequests {
        calls: PowerCalls,
        failures: Vec<(&'static str, u32)>,
        reasons: Vec<String>,
        next_handle: u32,
        drop_calls: Option<std::rc::Rc<std::cell::RefCell<PowerCalls>>>,
    }

    impl Drop for FakePowerRequests {
        fn drop(&mut self) {
            if let Some(calls) = &self.drop_calls {
                *calls.borrow_mut() = std::mem::take(&mut self.calls);
            }
        }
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
                ("create", old + 1),
                ("set", old + 1),
                ("clear", old),
                ("close", old),
            ]));
        }

        request.api.failures.push(("set", 5));
        let mut failures = Vec::new();
        request.on_observation(Observation::ResumeAutomatic, |failure| {
            failures.push(failure)
        });
        assert!(request.active());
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
        assert!(request.api.calls.ends_with(&[
            ("create", 8),
            ("set", 8),
            ("clear", 6),
            ("close", 6)
        ]));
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
        assert!(request.active());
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
    fn refresh_creation_failure_preserves_the_previous_request() {
        let mut request = request();
        request.set_enabled(true, unexpected);
        request.api.failures.push(("create", 5));
        request.on_observation(Observation::PowerSource(PowerSource::Dc), |failure| {
            assert_eq!(failure.code, "power_create_request_failed");
        });
        assert!(request.active());
        assert_eq!(
            request.api.calls,
            [("create", 1), ("set", 1), ("create", 2)]
        );
        request.set_enabled(false, unexpected);
        assert!(request.api.calls.ends_with(&[("clear", 1), ("close", 1)]));
    }

    #[test]
    fn reason_change_retries_failed_activation_and_skips_an_unchanged_reason() {
        let mut request = request();
        request.set_reason("first reason".to_owned(), unexpected);
        assert!(request.api.calls.is_empty());
        request.set_enabled(true, unexpected);
        request.set_reason("first reason".to_owned(), unexpected);
        assert_eq!(request.api.calls, [("create", 1), ("set", 1)]);

        request.api.failures.push(("set", 5));
        request.set_reason("new reason".to_owned(), |failure| {
            assert_eq!(failure.code, "power_set_request_failed");
        });
        assert!(request.active());
        assert!(
            request
                .api
                .calls
                .ends_with(&[("create", 2), ("set", 2), ("close", 2)])
        );
        request.set_reason("new reason".to_owned(), unexpected);
        assert_eq!(
            request.api.reasons,
            ["first reason", "new reason", "new reason"]
        );
        assert!(request.api.calls.ends_with(&[
            ("create", 3),
            ("set", 3),
            ("clear", 1),
            ("close", 1)
        ]));
    }

    #[test]
    fn repeated_cleanup_failure_bounds_replacements_and_drop_releases_both_handles() {
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut request = request();
        request.api.drop_calls = Some(calls.clone());
        request.set_enabled(true, unexpected);
        for _ in 0..3 {
            request.api.failures.extend([("clear", 5), ("close", 6)]);
            request.on_observation(Observation::ResumeAutomatic, |_| {});
            assert!(request.active());
            assert_eq!(request.api.next_handle, 2);
        }
        drop(request);
        assert!(calls.borrow().ends_with(&[
            ("clear", 2),
            ("close", 2),
            ("clear", 1),
            ("close", 1)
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
