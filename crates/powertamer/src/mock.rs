//! In-memory section data. This module has no native power or persistence adapters.

use std::collections::BTreeMap;

use powertamer_contracts::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Default, Deserialize)]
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
}

struct MockSection {
    scenario: Scenario,
    snapshot: SectionSnapshot,
    overrides: BTreeMap<String, (Value, u64)>,
}

type RpcResult<T> = Result<T, RpcError>;

impl MockStore {
    pub(crate) fn new(scenarios: Scenarios) -> Self {
        Self {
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

    pub(crate) fn get(&self, params: GetParams) -> RpcResult<SectionSnapshot> {
        Ok(self.sections[&section_from_name(&params.section)?]
            .snapshot
            .clone())
    }

    pub(crate) fn list(&self, params: ListParams) -> RpcResult<SectionList> {
        let keys: Vec<Section> = match params.sections {
            Some(names) => {
                let mut keys = Vec::new();
                for name in names {
                    let section = section_from_name(&name)?;
                    if keys.contains(&section) {
                        return Err(RpcError::new(ErrorCode::InvalidParams));
                    }
                    keys.push(section);
                }
                keys
            }
            None => Section::ACTIVE
                .into_iter()
                .chain(
                    Section::RESERVED
                        .into_iter()
                        .filter(|_| params.include_reserved),
                )
                .collect(),
        };
        Ok(SectionList {
            sections: keys
                .into_iter()
                .map(|key| self.sections[&key].snapshot.clone())
                .collect(),
        })
    }

    pub(crate) fn patch(&mut self, params: PatchParams) -> RpcResult<SectionSnapshot> {
        let section = self
            .sections
            .get_mut(&section_from_name(&params.section)?)
            .unwrap();
        section.authorize()?;
        section.check_revision(params.expected_revision)?;
        if params.patches.is_empty()
            || params
                .profile_id
                .as_deref()
                .is_some_and(|id| id != "baseline")
        {
            return Err(RpcError::new(ErrorCode::InvalidParams));
        }
        let revision = section
            .snapshot
            .revision
            .checked_add(1)
            .ok_or_else(|| RpcError::new(ErrorCode::InternalError))?;
        let mut candidate = section.overrides.clone();
        for (key, patch) in params.patches {
            let field = fields(section.snapshot.section)
                .iter()
                .find(|field| field.key == key)
                .ok_or_else(|| {
                    RpcError::with_details(ErrorCode::InvalidParams, json!({"field": key}))
                })?;
            match patch {
                Patch::Override { value } => {
                    field.validate(&value)?;
                    candidate.insert(key, (value, revision));
                }
                Patch::Inherit {} | Patch::Release {} => {
                    candidate.remove(&key);
                }
            }
        }
        let desired = section.resolve(revision, &candidate);
        if section.snapshot.section == Section::Tiers {
            validate_tier_values(&desired)?;
        }
        section.overrides = candidate;
        section.snapshot.revision = revision;
        section.snapshot.desired_settings = desired;
        section.update_control();
        Ok(section.snapshot.clone())
    }

    pub(crate) fn action(&mut self, params: ActionParams) -> RpcResult<SectionSnapshot> {
        let section = &self.sections[&section_from_name(&params.section)?];
        let descriptor = section
            .snapshot
            .actions
            .iter()
            .find(|action| action.action_id == params.action_id);
        if let Some(reason) = descriptor
            .and_then(|action| {
                (!action.allowed).then_some(
                    action
                        .unavailable_reason
                        .as_deref()
                        .unwrap_or("action_unavailable"),
                )
            })
            .or_else(|| descriptor.is_none().then_some("unknown_action"))
        {
            return Err(unavailable(reason));
        }
        section.check_revision(params.expected_revision)?;
        let field = match params.action_id.as_str() {
            "tiers.set_enabled" | "keepAwake.set_enabled" => "enabled",
            "general.set_locale" => "locale",
            "general.set_tray_enabled" => "tray_icon_enabled",
            _ => return Err(unavailable("module_unimplemented")),
        };
        // Each supported action takes one named argument, with the same type and bounds as a patch.
        let mut args = params
            .params
            .as_object()
            .filter(|args| args.len() == 1)
            .cloned()
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
        let value = args
            .remove(field)
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
        self.patch(PatchParams {
            section: params.section,
            expected_revision: params.expected_revision,
            profile_id: None,
            patches: BTreeMap::from([(field.into(), Patch::Override { value })]),
        })
    }
}

fn section_from_name(name: &str) -> RpcResult<Section> {
    serde_json::from_value(Value::String(name.into()))
        .map_err(|_| RpcError::new(ErrorCode::UnknownSection))
}

fn unavailable(reason: &str) -> RpcError {
    RpcError::with_details(
        ErrorCode::ActionUnavailable,
        json!({"unavailable_reason": reason}),
    )
}

impl MockSection {
    fn new(section: Section, scenario: Scenario) -> Self {
        let reason = match (section, scenario) {
            (Section::Monitors | Section::Cpu | Section::Gpu | Section::Profiles, _) => {
                Some("module_unimplemented")
            }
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
        let scope = match section {
            Section::Status | Section::General | Section::KeepAwake => Scope::Session,
            _ => Scope::Machine,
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
            _ => json!({}),
        };
        observed["simulated"] = json!(true);
        observed["scenario"] = json!(scenario.code());
        let actions = match section {
            Section::Status => &["core.quit"][..],
            Section::Tiers => &[
                "tiers.set_enabled",
                "tiers.pause",
                "tiers.resume",
                "tiers.override_away",
                "tiers.override_drowsy",
                "tiers.override_release",
                "lease.release",
                "lease.release_all",
            ],
            Section::KeepAwake => &["keepAwake.set_enabled"],
            Section::General => &["general.set_locale", "general.set_tray_enabled"],
            Section::Monitors => &[
                "monitors.set_opt_in",
                "monitors.restore_now",
                "monitors.forget_record",
            ],
            _ => &[],
        };
        let actions = actions
            .iter()
            .map(|&action_id| {
                let implemented = matches!(
                    action_id,
                    "tiers.set_enabled"
                        | "keepAwake.set_enabled"
                        | "general.set_locale"
                        | "general.set_tray_enabled"
                );
                let unavailable = reason.or((!implemented).then_some("module_unimplemented"));
                Action {
                    action_id: action_id.into(),
                    allowed: unavailable.is_none(),
                    unavailable_reason: unavailable.map(str::to_owned),
                }
            })
            .collect();
        let revision = 1;
        let mut state = Self {
            scenario,
            snapshot: SectionSnapshot {
                section,
                revision,
                capability: Capability {
                    scope,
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
                actions,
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
        let values = fields(self.snapshot.section)
            .iter()
            .map(|field| {
                let (value, source_revision, source_profile_id) = match overrides.get(field.key) {
                    Some((value, revision)) => (value.clone(), *revision, "baseline"),
                    None => (field.default_value(), 0, "defaults"),
                };
                (
                    field.key.into(),
                    ResolvedValue {
                        value,
                        source_profile_id: source_profile_id.into(),
                        source_revision,
                        policy_layer: field.layer,
                        conflict_or_skip_reason: self
                            .snapshot
                            .capability
                            .unavailable_reason
                            .clone(),
                    },
                )
            })
            .collect();
        DesiredSettings {
            profile_id: "baseline".into(),
            revision,
            values,
        }
    }

    fn authorize(&self) -> RpcResult<()> {
        match &self.snapshot.capability.unavailable_reason {
            Some(reason) => Err(unavailable(reason)),
            None => Ok(()),
        }
    }

    fn check_revision(&self, expected: Option<u64>) -> RpcResult<()> {
        let current = self.snapshot.revision;
        if let Some(expected) = expected
            && expected != current
        {
            return Err(RpcError::with_details(
                ErrorCode::RevisionConflict,
                json!({"expected_revision": expected, "current_revision": current}),
            ));
        }
        Ok(())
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

enum Rule {
    Boolean,
    Locale,
    Integer {
        default: Option<u64>,
        min: u64,
        max: u64,
    },
    Decimal {
        default: f64,
        min: f64,
        max: f64,
    },
}

struct Field {
    key: &'static str,
    rule: Rule,
    layer: PolicyLayer,
}

const fn tier_integer(key: &'static str, default: Option<u64>, min: u64, max: u64) -> Field {
    Field {
        key,
        rule: Rule::Integer { default, min, max },
        layer: PolicyLayer::TierPolicy,
    }
}

const fn tier_decimal(key: &'static str, default: f64, min: f64, max: f64) -> Field {
    Field {
        key,
        rule: Rule::Decimal { default, min, max },
        layer: PolicyLayer::TierPolicy,
    }
}

fn fields(section: Section) -> &'static [Field] {
    match section {
        Section::General => &[
            Field {
                key: "locale",
                rule: Rule::Locale,
                layer: PolicyLayer::HardwareBaseline,
            },
            Field {
                key: "tray_icon_enabled",
                rule: Rule::Boolean,
                layer: PolicyLayer::HardwareBaseline,
            },
        ],
        Section::KeepAwake => &[Field {
            key: "enabled",
            rule: Rule::Boolean,
            layer: PolicyLayer::HardwareBaseline,
        }],
        Section::Tiers => {
            const {
                &[
                    Field {
                        key: "enabled",
                        rule: Rule::Boolean,
                        layer: PolicyLayer::TierPolicy,
                    },
                    tier_integer("away_idle_override_sec", None, 60, 7200),
                    tier_integer("drowsy_dwell_sec", Some(120), 30, 3600),
                    tier_integer("drowsy_enter_core_pct", Some(25), 5, 50),
                    tier_integer("drowsy_enter_total_pct", Some(10), 2, 40),
                    tier_integer("drowsy_exit_core_pct", Some(50), 20, 95),
                    tier_integer("drowsy_exit_total_pct", Some(20), 5, 80),
                    tier_decimal("drowsy_enter_busy_cores", 0.5, 0.1, 2.0),
                    tier_decimal("drowsy_exit_busy_cores", 0.8, 0.3, 4.0),
                    tier_integer("load_exit_confirm_samples", Some(2), 1, 5),
                    tier_integer("manual_override_ttl_sec", Some(1800), 300, 14400),
                ]
            }
        }
        _ => &[],
    }
}

impl Field {
    fn default_value(&self) -> Value {
        match self.rule {
            Rule::Boolean => json!(false),
            Rule::Locale => json!("system"),
            Rule::Integer { default, .. } => json!(default),
            Rule::Decimal { default, .. } => json!(default),
        }
    }

    fn validate(&self, value: &Value) -> RpcResult<()> {
        let bounds = match self.rule {
            Rule::Boolean if value.is_boolean() => return Ok(()),
            Rule::Boolean => json!({"allowed_values": [true, false]}),
            Rule::Locale if value.as_str().is_some_and(valid_locale) => return Ok(()),
            Rule::Locale => json!({"constraint": "system_or_language_tag"}),
            Rule::Integer { default, min, max } => {
                if (value.is_null() && default.is_none())
                    || value.as_u64().is_some_and(|n| (min..=max).contains(&n))
                {
                    return Ok(());
                }
                json!({"min": min, "max": max})
            }
            Rule::Decimal { min, max, .. } => {
                if value.as_f64().is_some_and(|n| (min..=max).contains(&n)) {
                    return Ok(());
                }
                json!({"min": min, "max": max})
            }
        };
        let mut details = bounds;
        details["field"] = json!(self.key);
        Err(RpcError::with_details(ErrorCode::OutOfBounds, details))
    }
}

fn valid_locale(locale: &str) -> bool {
    // Accept the language/script/region form used by shipped catalogs and display locales.
    if locale == "system" {
        return true;
    }
    let mut parts = locale.split('-').peekable();
    let alpha = |part: &str| part.bytes().all(|b| b.is_ascii_alphabetic());
    if !parts
        .next()
        .is_some_and(|part| (2..=3).contains(&part.len()) && alpha(part))
    {
        return false;
    }
    if parts
        .peek()
        .is_some_and(|part| part.len() == 4 && alpha(part))
    {
        parts.next();
    }
    parts.next().is_none_or(|part| {
        (part.len() == 2 && alpha(part))
            || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()))
    }) && parts.next().is_none()
}

const BUSY_CORE_GAP: f64 = 0.25;

/// Accept finite thresholds when the exit value is at least 0.25 busy cores
/// above the entry value, using the exact floating-point sum as the boundary.
pub fn valid_busy_core_hysteresis(enter: f64, exit: f64) -> bool {
    enter.is_finite() && exit.is_finite() && exit >= enter + BUSY_CORE_GAP
}

fn validate_tier_values(settings: &DesiredSettings) -> RpcResult<()> {
    let value = |field: &str| settings.values[field].value.as_f64().unwrap();
    let gap_error = |enter: &str, exit: &str, gap| {
        RpcError::with_details(
            ErrorCode::InvariantViolation,
            json!({"field": exit, "constraint": "exit_enter_gap", "enter_field": enter, "min": value(enter) + gap, "gap": gap}),
        )
    };
    for (enter, exit, gap) in [
        ("drowsy_enter_core_pct", "drowsy_exit_core_pct", 10.0),
        ("drowsy_enter_total_pct", "drowsy_exit_total_pct", 5.0),
    ] {
        if value(exit) < value(enter) + gap {
            return Err(gap_error(enter, exit, gap));
        }
    }
    let (enter, exit) = ("drowsy_enter_busy_cores", "drowsy_exit_busy_cores");
    if !valid_busy_core_hysteresis(value(enter), value(exit)) {
        return Err(gap_error(enter, exit, BUSY_CORE_GAP));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_core_hysteresis_uses_the_exact_boundary() {
        for enter in [0.1, 0.5, 2.0] {
            let boundary = enter + BUSY_CORE_GAP;
            assert!(!valid_busy_core_hysteresis(enter, boundary.next_down()));
            assert!(valid_busy_core_hysteresis(enter, boundary));
            assert!(valid_busy_core_hysteresis(enter, boundary.next_up()));
        }
    }

    #[test]
    fn busy_core_hysteresis_rejects_non_finite_values() {
        for non_finite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!valid_busy_core_hysteresis(non_finite, 0.75));
            assert!(!valid_busy_core_hysteresis(0.5, non_finite));
        }
    }
}
