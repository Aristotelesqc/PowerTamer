//! In-memory section data. This module has no native power or persistence adapters.

use std::collections::BTreeMap;

use powertamer_contracts::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scenario {
    #[default]
    Normal,
    Degraded,
    Unsupported,
    Conflict,
    Unknown,
}

pub(crate) type Scenarios = BTreeMap<Section, Scenario>;

pub(crate) struct MockStore {
    sections: BTreeMap<Section, MockSection>,
    profile: MockProfile,
}

struct MockSection {
    scenario: Scenario,
    snapshot: SectionSnapshot,
    overrides: BTreeMap<String, (Value, u64)>,
}

use crate::section_settings::*;

impl MockStore {
    /// A mock store for the conformance profile unless `with_profile` says otherwise.
    pub(crate) fn new(scenarios: Scenarios) -> Self {
        Self {
            profile: MockProfile::default(),
            sections: Section::ACTIVE
                .into_iter()
                .chain(Section::RESERVED)
                .map(|section| {
                    (
                        section,
                        MockSection::new(
                            section,
                            scenarios.get(&section).copied().unwrap_or_default(),
                        ),
                    )
                })
                .collect(),
        }
    }

    pub(crate) fn with_profile(mut self, profile: MockProfile) -> Self {
        self.profile = profile;
        self
    }

    pub(crate) fn profile(&self) -> MockProfile {
        self.profile
    }

    pub(crate) fn get(&self, params: GetParams) -> RpcResult<SectionSnapshot> {
        Ok(self.sections[&section_from_name(&params.section)?]
            .snapshot
            .clone())
    }

    pub(crate) fn list(&self, params: ListParams) -> RpcResult<SectionList> {
        Ok(SectionList {
            sections: list_sections(params)?
                .into_iter()
                .map(|key| self.sections[&key].snapshot.clone())
                .collect(),
        })
    }

    pub(crate) fn patch(&mut self, params: PatchParams) -> RpcResult<SectionSnapshot> {
        let section = section_from_name(&params.section)?;
        authorize_patch(section, &params.patches)?;
        let section = self.sections.get_mut(&section).unwrap();
        section.authorize()?;
        check_revision(section.snapshot.revision, params.expected_revision)?;
        let revision = section
            .snapshot
            .revision
            .checked_add(1)
            .ok_or_else(|| RpcError::new(ErrorCode::InternalError))?;
        let mut candidate = section.overrides.clone();
        apply_patch(
            section.snapshot.section,
            params.patches,
            params.profile_id,
            revision,
            &mut candidate,
        )?;
        let desired = section.resolve(revision, &candidate);
        section.overrides = candidate;
        section.snapshot.revision = revision;
        section.snapshot.desired_settings = desired;
        section.update_control();
        Ok(section.snapshot.clone())
    }

    pub(crate) fn action(&mut self, params: ActionParams) -> RpcResult<SectionSnapshot> {
        let key = section_from_name(&params.section)?;
        let section = &self.sections[&key];
        if key == Section::Lighting
            && matches!(
                params.action_id.as_str(),
                "lighting.refresh" | "lighting.retry" | "lighting.capture"
            )
        {
            return self.lighting_action(params);
        }
        self.patch(action_patch(&section.snapshot, params)?)
    }

    /// Simulated OpenRGB: refresh changes nothing, capture adds a profile to the list.
    fn lighting_action(&mut self, params: ActionParams) -> RpcResult<SectionSnapshot> {
        let section = self.sections.get_mut(&Section::Lighting).unwrap();
        if let Some(reason) = section
            .snapshot
            .actions
            .iter()
            .find(|action| action.action_id == params.action_id)
            .and_then(|action| action.unavailable_reason.clone())
        {
            return Err(unavailable(&reason));
        }
        // No lighting action depends on the snapshot the page holds (as in the real core).
        if params.action_id == "lighting.capture" {
            let name = params
                .params
                .as_object()
                .filter(|args| args.len() == 1)
                .and_then(|args| args.get("name"))
                .and_then(Value::as_str)
                .filter(|name| crate::lighting::client::valid_capture_name(name))
                .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?
                .to_owned();
            let context = &mut section.snapshot.observed_context;
            // As the real client does, an existing name is refused and the list is unchanged.
            let mut error = None;
            if let Some(Value::Array(profiles)) = context.get_mut("profiles") {
                if profiles.iter().any(|known| known == &json!(name)) {
                    error = Some("name_exists");
                } else {
                    profiles.push(json!(name));
                }
            }
            let seq = context
                .get("last_capture")
                .and_then(|last| last.get("seq"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
                + 1;
            context.insert(
                "last_capture".into(),
                json!({"seq": seq, "name": name, "error": error}),
            );
            section.snapshot.revision += 1;
        }
        Ok(section.snapshot.clone())
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn tray_view(&self) -> MockTrayView {
        let keep_awake = &self.sections[&Section::KeepAwake].snapshot;
        let tiers = &self.sections[&Section::Tiers].snapshot;
        let status = &self.sections[&Section::Status];
        let monitors = &self.sections[&Section::Monitors];
        let general = &self.sections[&Section::General].snapshot;
        let control = &tiers.effective_tier_and_control;
        MockTrayView {
            keep_awake_enabled: keep_awake
                .desired_settings
                .values
                .get("enabled")
                .and_then(|v| v.value.as_bool())
                .unwrap_or(false),
            tiers_enabled: control.tiers_enabled,
            paused: matches!(control.control_mode, ControlMode::Paused),
            manual_override: control.manual_override.as_ref().map(|o| o.target_tier),
            effective_tier: status.snapshot.effective_tier_and_control.effective_tier,
            status_scenario: status.scenario,
            monitor_scenario: monitors.scenario,
            locale: general
                .desired_settings
                .values
                .get("locale")
                .and_then(|v| v.value.as_str())
                .map(str::to_owned),
        }
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn set_tray_keep_awake(&mut self, enabled: bool) -> RpcResult<SectionSnapshot> {
        self.patch(PatchParams {
            section: "keep_awake".into(),
            expected_revision: None,
            profile_id: None,
            patches: BTreeMap::from([(
                "enabled".into(),
                Patch::Override {
                    value: json!(enabled),
                },
            )]),
        })
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn set_tray_locale(&mut self, locale: &str) -> RpcResult<SectionSnapshot> {
        self.patch(PatchParams {
            section: "general".into(),
            expected_revision: None,
            profile_id: None,
            patches: BTreeMap::from([(
                "locale".into(),
                Patch::Override {
                    value: json!(locale),
                },
            )]),
        })
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn apply_tray_simulation(
        &mut self,
        paused: bool,
        manual_override: Option<Tier>,
    ) -> Vec<SectionSnapshot> {
        let tiers_setting_enabled = self
            .sections
            .get(&Section::Tiers)
            .and_then(|s| s.snapshot.desired_settings.values.get("enabled"))
            .and_then(|v| v.value.as_bool())
            .unwrap_or(false);
        let mut changed = Vec::new();
        for key in [Section::Tiers, Section::Status] {
            let section = self.sections.get_mut(&key).unwrap();
            let control = &mut section.snapshot.effective_tier_and_control;
            if paused {
                control.control_mode = ControlMode::Paused;
                control.tiers_enabled = false;
                control.effective_tier = Tier::Active;
                control.manual_override = None;
                control.cause_code = "manual_pause".into();
            } else if let Some(tier) = manual_override {
                control.control_mode = ControlMode::ManualOverride;
                control.tiers_enabled = true;
                control.effective_tier = tier;
                control.manual_override = Some(ManualOverride {
                    target_tier: tier,
                    remaining_ttl_sec: 3600,
                    throttles_live_lease: false,
                });
                control.cause_code = "manual_override".into();
            } else {
                control.tiers_enabled = tiers_setting_enabled;
                control.control_mode = if tiers_setting_enabled {
                    ControlMode::Automatic
                } else {
                    ControlMode::Disabled
                };
                control.effective_tier = Tier::Active;
                control.manual_override = None;
                control.cause_code = if tiers_setting_enabled {
                    "probable_local"
                } else {
                    "tiers_disabled"
                }
                .into();
            }
            if let Some(next_rev) = section.snapshot.revision.checked_add(1) {
                section.snapshot.revision = next_rev;
                section.snapshot.desired_settings.revision = next_rev;
            }
            changed.push(section.snapshot.clone());
        }
        changed
    }
}

#[cfg(powertamer_mock)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MockTrayView {
    pub keep_awake_enabled: bool,
    pub tiers_enabled: bool,
    pub paused: bool,
    pub manual_override: Option<Tier>,
    pub effective_tier: Tier,
    pub status_scenario: Scenario,
    pub monitor_scenario: Scenario,
    pub locale: Option<String>,
}

impl MockSection {
    fn new(section: Section, scenario: Scenario) -> Self {
        let reason = match (section, scenario) {
            (Section::Cpu | Section::Gpu | Section::Profiles, _) => Some("module_unimplemented"),
            (_, Scenario::Unsupported) => Some("unsupported_hardware"),
            (_, Scenario::Conflict) => Some("external_owner"),
            (_, Scenario::Degraded) => Some("subsystem_degraded"),
            (_, Scenario::Unknown) => Some("evidence_unknown"),
            (Section::Status, Scenario::Normal) => Some("read_only_section"),
            (_, Scenario::Normal) => None,
        };
        let write_role = match reason {
            None => WriteRole::AuthorizedWriter,
            Some("module_unimplemented" | "unsupported_hardware") => WriteRole::Unsupported,
            Some(_) => WriteRole::ReadOnlyYielding,
        };
        let mut observed = match section {
            Section::Status | Section::Tiers if matches!(scenario, Scenario::Normal) => json!({
                "presence": "present", "input_origin": "probable_local",
                "display_state": "on", "power_source": "ac", "energy_saver": false,
                "active_scheme": null, "away_inhibitors": [], "cpu_metrics": null,
                "external_owners": [], "pdh_sampler_state": "suspended", "sampling_suspended": true,
            }),
            Section::Status | Section::Tiers => json!({
                "presence": "unknown", "input_origin": "unknown_origin",
                "display_state": "unknown", "power_source": "unknown", "energy_saver": null,
                "active_scheme": null, "away_inhibitors": null, "cpu_metrics": null,
                "pdh_sampler_state": "suspended", "sampling_suspended": true,
            }),
            Section::KeepAwake => json!({"competing_keep_awake": null}),
            Section::General => {
                json!({"locale_scope": LOCALE_SCOPE, "updates": running_updates_context()})
            }
            Section::Monitors => Value::Object(mock_monitors(scenario)),
            Section::Lighting => mock_lighting(scenario),
            _ => json!({}),
        };
        observed["simulated"] = json!(true);
        observed["scenario"] = json!(scenario.code());
        let revision = 1;
        let mut state = Self {
            scenario,
            snapshot: SectionSnapshot {
                section,
                revision,
                capability: Capability {
                    scope: scope(section),
                    write_role,
                    unavailable_reason: reason.map(str::to_owned),
                    owner_hint: (reason == Some("external_owner")).then(|| "external_owner".into()),
                    simulated: true,
                },
                observed_context: observed.as_object_mut().map(std::mem::take).unwrap(),
                effective_tier_and_control: TierControl {
                    effective_tier: Tier::Active,
                    control_mode: ControlMode::Disabled,
                    tiers_enabled: false,
                    passive_yielded: false,
                    cause_code: if matches!(scenario, Scenario::Normal) {
                        "tiers_disabled"
                    } else {
                        reason.unwrap_or("evidence_unknown")
                    }
                    .into(),
                    manual_override: None,
                    remote_stream_leases: Vec::new(),
                    simulated: true,
                },
                desired_settings: DesiredSettings {
                    profile_id: "baseline".into(),
                    revision,
                    values: BTreeMap::new(),
                },
                verified_applied_settings: Vec::new(),
                actions: actions(section, reason),
            },
            overrides: BTreeMap::new(),
        };
        state.snapshot.desired_settings = state.resolve(revision, &state.overrides);
        state.update_control();
        state
    }

    fn resolve(
        &self,
        revision: u64,
        overrides: &BTreeMap<String, (Value, u64)>,
    ) -> DesiredSettings {
        resolve(
            self.snapshot.section,
            revision,
            overrides,
            self.snapshot.capability.unavailable_reason.as_deref(),
        )
    }
    fn authorize(&self) -> RpcResult<()> {
        match &self.snapshot.capability.unavailable_reason {
            Some(reason) => Err(unavailable(reason)),
            None => Ok(()),
        }
    }

    fn update_control(&mut self) {
        if self.snapshot.section == Section::Tiers && matches!(self.scenario, Scenario::Normal) {
            let enabled = self.snapshot.desired_settings.values["enabled"]
                .value
                .as_bool()
                == Some(true);
            let control = &mut self.snapshot.effective_tier_and_control;
            control.tiers_enabled = enabled;
            control.control_mode = if enabled {
                ControlMode::Automatic
            } else {
                ControlMode::Disabled
            };
            control.cause_code = if enabled {
                "probable_local"
            } else {
                "tiers_disabled"
            }
            .into();
        }
        if self.snapshot.section == Section::KeepAwake && matches!(self.scenario, Scenario::Normal)
        {
            self.snapshot
                .observed_context
                .insert("competing_keep_awake".into(), json!([]));
        }
    }
}

impl Scenario {
    fn code(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Degraded => "degraded",
            Self::Unsupported => "unsupported",
            Self::Conflict => "conflict",
            Self::Unknown => "unknown",
        }
    }
}

/// Simulated OpenRGB: reachable with a few profiles in the normal scenario.
fn mock_lighting(scenario: Scenario) -> Value {
    if matches!(scenario, Scenario::Normal) {
        json!({
            "server": "reachable", "protocol_version": 6, "active_profile_supported": true,
            "profiles": ["Rainbow", "Static white", "All off", "Gaming"],
            "last_load": null, "active_profile": null, "restore_owed": false, "last_capture": null,
            "console": true, "displays": "on",
        })
    } else {
        json!({
            "server": "unreachable", "protocol_version": null, "active_profile_supported": false,
            "profiles": null, "last_load": null, "active_profile": null, "restore_owed": false,
            "last_capture": null, "console": true, "displays": "on",
        })
    }
}

/// Simulated `monitors.observed_context`, in the resident core's shape. Normal shows two
/// unambiguous monitors, one with HDR on, and one clone-mode display. Conflict shows the monitors
/// Windows knows less about: an internal panel, one without EDID and one in a clone set. Unknown
/// has not discovered yet; Degraded reports a failed enumeration; Unsupported found no monitor.
fn mock_monitors(scenario: Scenario) -> serde_json::Map<String, Value> {
    use crate::monitors::facts::{
        ColorMode, ColorSpace, Connector, Known, ListedMode, ListedModes, Luminance,
        ManufactureDate, MonitorFacts, Source, Status,
    };
    use crate::monitors::identity::{
        AmbiguousDisplay, DiscoveredMonitor, DiscoverySnapshot, DisplayMode, MonitorDetails,
        PhysicalSize,
    };
    use crate::pipe::real::{MonitorsObservation, monitors_context};
    fn known<T>(source: Source, status: Status, value: T) -> Option<Known<T>> {
        Some(Known {
            value,
            status,
            source,
        })
    }
    let monitor = |index: u32, model: &str| DiscoveredMonitor {
        display_name: format!("\\\\.\\DISPLAY{index}"),
        resource_id: format!(
            "\\\\?\\DISPLAY#{model}#5&10000000&0&UID{index}#{{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}}"
        ),
        edid_model_id: Some(model.to_owned()),
        state_flags: 1,
        physical_monitor_count: 1,
    };
    let details = |name: Option<&str>, x, (width, height), refresh, facts| MonitorDetails {
        monitor_name: name.map(str::to_owned),
        adapter_name: Some("Simulated Graphics Adapter".into()),
        desktop_mode: Some(DisplayMode {
            x,
            y: 0,
            width,
            height,
            refresh_hz: Some(refresh),
            rotation: 0,
        }),
        facts: Some(facts),
    };
    // What the EDID and the mode list of a described monitor give.
    let described = |name: &str, year, size: (u32, u32), connector, best: (u32, u32, u32)| {
        let edid = Source::Edid;
        let mode = |rate| ListedMode::new(best.0, best.1, rate, 1);
        MonitorFacts {
            name: known(edid, Status::Reported, name.to_owned()),
            manufactured: known(
                edid,
                Status::Reported,
                ManufactureDate {
                    year,
                    week: Some(12),
                    model_year: false,
                },
            ),
            physical_size: known(
                edid,
                Status::Reported,
                PhysicalSize {
                    width: size.0,
                    height: size.1,
                },
            ),
            chromaticities: known(
                edid,
                Status::Reported,
                [[655, 338], [307, 614], [154, 61], [320, 337]],
            ),
            connector: known(Source::Wmi, Status::Reported, connector),
            listed_modes: known(
                Source::Wmi,
                Status::Reported,
                ListedModes {
                    preferred: mode(60),
                    modes: [mode(best.2), mode(60)].into_iter().flatten().collect(),
                },
            ),
            ..MonitorFacts::default()
        }
    };
    // What the display pipeline reports, `status` telling whether it describes the monitor.
    let driven = |facts, bits, mode, hdr_supported, peak: f32, status| MonitorFacts {
        bits_per_color: known(Source::Dxgi, status, bits),
        color_space: known(
            Source::Dxgi,
            status,
            match mode {
                ColorMode::Hdr => ColorSpace::Hdr10,
                ColorMode::Sdr | ColorMode::WideColor => ColorSpace::Srgb,
            },
        ),
        luminance: Luminance::from_nits(0.5, peak, peak)
            .and_then(|luminance| known(Source::Dxgi, status, luminance)),
        color_mode: known(Source::Ccd, Status::Reported, mode),
        hdr_supported: known(Source::Ccd, Status::Reported, hdr_supported),
        ..facts
    };
    let observation = match scenario {
        Scenario::Normal => Some(MonitorsObservation::Observed(
            DiscoverySnapshot {
                monitors: vec![monitor(1, "SIM0001"), monitor(2, "SIM0002")],
                ambiguous: vec![AmbiguousDisplay {
                    display_name: "\\\\.\\DISPLAY3".into(),
                    physical_monitor_count: 2,
                    interface_ids: Vec::new(),
                    reason: "clone_or_multi_monitor",
                }],
            },
            vec![
                {
                    let name = "Simulated 27 inch";
                    let facts = described(
                        name,
                        2024,
                        (597, 336),
                        Connector::DisplayPort,
                        (2560, 1440, 144),
                    );
                    let mut facts =
                        driven(facts, 8, ColorMode::Sdr, false, 270.0, Status::Reported);
                    // The EDID of an SDR monitor states no luminance, so Windows fills it in.
                    if let Some(luminance) = &mut facts.luminance {
                        luminance.status = Status::Default;
                    }
                    details(Some(name), 0, (2560, 1440), 144, facts)
                },
                {
                    let name = "Simulated 32 inch";
                    let facts =
                        described(name, 2025, (708, 398), Connector::Hdmi, (3840, 2160, 120));
                    let facts = driven(facts, 10, ColorMode::Hdr, true, 603.0, Status::Reported);
                    details(Some(name), 2560, (3840, 2160), 60, facts)
                },
            ],
        )),
        Scenario::Conflict => Some(MonitorsObservation::Observed(
            DiscoverySnapshot {
                monitors: vec![
                    monitor(1, "SIM0003"),
                    monitor(2, "SIM0004"),
                    monitor(3, "SIM0005"),
                ],
                ambiguous: Vec::new(),
            },
            vec![
                {
                    let name = "Simulated built-in panel";
                    let facts = described(
                        name,
                        2025,
                        (302, 189),
                        Connector::Internal,
                        (2880, 1800, 120),
                    );
                    let facts = driven(facts, 10, ColorMode::Sdr, true, 500.0, Status::Reported);
                    details(Some(name), 0, (1920, 1200), 120, facts)
                },
                {
                    // No EDID: only the connection is about this monitor.
                    let facts = MonitorFacts {
                        connector: known(Source::Ccd, Status::Reported, Connector::Vga),
                        ..MonitorFacts::default()
                    };
                    let facts = driven(facts, 8, ColorMode::Sdr, false, 270.0, Status::Default);
                    details(None, 1920, (1024, 768), 60, facts)
                },
                {
                    let name = "Simulated clone";
                    let facts =
                        described(name, 2023, (527, 296), Connector::Hdmi, (1920, 1080, 60));
                    let facts = driven(facts, 8, ColorMode::Sdr, false, 270.0, Status::Default);
                    details(Some(name), 2944, (1920, 1080), 60, facts)
                },
            ],
        )),
        Scenario::Unknown => None,
        Scenario::Degraded => Some(MonitorsObservation::Failed(31)),
        Scenario::Unsupported => Some(MonitorsObservation::Observed(
            DiscoverySnapshot::default(),
            Vec::new(),
        )),
    };
    monitors_context(observation.as_ref())
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    #[test]
    fn simulated_monitors_follow_the_resident_shape() {
        let normal = MockSection::new(Section::Monitors, Scenario::Normal).snapshot;
        assert_eq!(normal.capability.unavailable_reason, None);
        assert_eq!(
            normal.desired_settings.values["layout_scale"].value,
            "physical"
        );
        assert_eq!(
            normal.desired_settings.values["layout_anchor"].value,
            "start"
        );
        assert_eq!(normal.observed_context["simulated"], true);
        assert_eq!(normal.observed_context["discovery"], "observed");
        assert_eq!(
            normal.observed_context["monitors"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            normal.observed_context["monitors"][0]["monitor_name"],
            "Simulated 27 inch"
        );
        assert_eq!(
            normal.observed_context["monitors"][1]["desktop_mode"]["width"],
            3840
        );
        assert!(normal.actions.iter().all(|action| {
            action.unavailable_reason.as_deref()
                == (!matches!(
                    action.action_id.as_str(),
                    "monitors.set_layout_scale" | "monitors.set_layout_anchor"
                ))
                .then_some("module_unimplemented")
        }));

        let fact = |snapshot: &SectionSnapshot, monitor: usize, name: &str| {
            let fact = &snapshot.observed_context["monitors"][monitor]["facts"][name];
            (
                fact["value"].clone(),
                fact["status"].as_str().unwrap().to_owned(),
            )
        };
        let reported = |value: Value| (value, "reported".to_owned());
        assert_eq!(fact(&normal, 0, "hdr_supported"), reported(json!(false)));
        assert_eq!(fact(&normal, 0, "luminance_nits").1, "default");
        assert_eq!(fact(&normal, 1, "color_mode"), reported(json!("hdr")));
        assert_eq!(fact(&normal, 1, "luminance_nits").0["max"], 603.0);

        // The monitors Windows knows less about are still listed, read-only.
        let conflict = MockSection::new(Section::Monitors, Scenario::Conflict).snapshot;
        assert_eq!(
            conflict.capability.unavailable_reason.as_deref(),
            Some("external_owner")
        );
        assert_eq!(
            fact(&conflict, 0, "connection"),
            reported(json!("internal"))
        );
        assert_eq!(
            fact(&conflict, 1, "manufacture_date"),
            (Value::Null, "absent".to_owned())
        );
        assert_eq!(fact(&conflict, 1, "bits_per_color").1, "default");
        assert_eq!(fact(&conflict, 2, "manufacture_date").1, "reported");
        assert_eq!(fact(&conflict, 2, "bits_per_color").1, "default");

        let unknown = MockSection::new(Section::Monitors, Scenario::Unknown).snapshot;
        assert_eq!(unknown.observed_context["discovery"], "pending");
        let degraded = MockSection::new(Section::Monitors, Scenario::Degraded).snapshot;
        assert_eq!(degraded.observed_context["discovery"], "failed");
        assert_eq!(
            degraded.capability.unavailable_reason.as_deref(),
            Some("subsystem_degraded")
        );
    }
}

#[cfg(test)]
mod lighting_tests {
    use super::*;

    #[test]
    fn simulated_captures_are_numbered() {
        let mut store = MockStore::new(Scenarios::new());
        let capture = |store: &mut MockStore| {
            let revision = store.sections[&Section::Lighting].snapshot.revision;
            let snapshot = store
                .action(ActionParams {
                    section: "lighting".into(),
                    action_id: "lighting.capture".into(),
                    expected_revision: Some(revision),
                    params: json!({"name": "Capture 1"}),
                })
                .unwrap();
            snapshot.observed_context["last_capture"].clone()
        };
        assert_eq!(capture(&mut store)["seq"], 1);
        let again = capture(&mut store);
        // As the real client does, a name already listed is refused, and the result still gets
        // a new number.
        assert_eq!(
            again,
            json!({"seq": 2, "name": "Capture 1", "error": "name_exists"})
        );
    }
}
