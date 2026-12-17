//! Shared section schema and validation for the mock and resident backends.

use std::collections::BTreeMap;

use powertamer_contracts::*;
use serde_json::{Value, json};

pub(crate) type RpcResult<T> = Result<T, RpcError>;
pub(crate) type Overrides = BTreeMap<String, (Value, u64)>;
pub(crate) const TRAY_VISIBILITY_UNAVAILABLE: &str = "tray_visibility_unimplemented";
pub(crate) const LOCALE_SCOPE: &str = "all_surfaces";

pub(crate) fn authorize_patch(
    section: Section,
    patches: &BTreeMap<String, Patch>,
) -> RpcResult<()> {
    if section == Section::General && patches.contains_key("tray_icon_enabled") {
        return Err(unavailable(TRAY_VISIBILITY_UNAVAILABLE));
    }
    Ok(())
}

pub(crate) fn list_sections(params: ListParams) -> RpcResult<Vec<Section>> {
    Ok(match params.sections {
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
    })
}

pub(crate) fn section_from_name(name: &str) -> RpcResult<Section> {
    serde_json::from_value(Value::String(name.into()))
        .map_err(|_| RpcError::new(ErrorCode::UnknownSection))
}

pub(crate) fn unavailable(reason: &str) -> RpcError {
    RpcError::with_details(
        ErrorCode::ActionUnavailable,
        json!({"unavailable_reason": reason}),
    )
}

pub(crate) fn scope(section: Section) -> Scope {
    match section {
        Section::Status | Section::General | Section::KeepAwake | Section::Lighting => {
            Scope::Session
        }
        _ => Scope::Machine,
    }
}

pub(crate) fn actions(section: Section, reason: Option<&str>) -> Vec<Action> {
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
        Section::General => &[
            "general.set_locale",
            "general.set_tray_enabled",
            "general.set_theme",
        ],
        Section::Monitors => &[
            "monitors.set_layout_scale",
            "monitors.set_layout_anchor",
            "monitors.set_opt_in",
            "monitors.restore_now",
            "monitors.forget_record",
        ],
        Section::Lighting => &["lighting.refresh", "lighting.retry", "lighting.capture"],
        _ => &[],
    };
    actions
        .iter()
        .map(|&action_id| {
            let implemented = matches!(
                action_id,
                "tiers.set_enabled"
                    | "keepAwake.set_enabled"
                    | "general.set_locale"
                    | "general.set_theme"
                    | "monitors.set_layout_scale"
                    | "monitors.set_layout_anchor"
                    | "lighting.refresh"
                    | "lighting.retry"
                    | "lighting.capture"
            );
            let unavailable = if action_id == "general.set_tray_enabled" {
                Some(TRAY_VISIBILITY_UNAVAILABLE)
            } else {
                reason.or((!implemented).then_some("module_unimplemented"))
            };
            Action {
                action_id: action_id.into(),
                allowed: unavailable.is_none(),
                unavailable_reason: unavailable.map(str::to_owned),
            }
        })
        .collect()
}

pub(crate) fn action_patch(
    snapshot: &SectionSnapshot,
    params: ActionParams,
) -> RpcResult<PatchParams> {
    let descriptor = snapshot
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
    check_revision(snapshot.revision, params.expected_revision)?;
    let field = match params.action_id.as_str() {
        "tiers.set_enabled" | "keepAwake.set_enabled" => "enabled",
        "general.set_locale" => "locale",
        "general.set_theme" => "theme",
        "monitors.set_layout_scale" => "layout_scale",
        "monitors.set_layout_anchor" => "layout_anchor",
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
    Ok(PatchParams {
        section: params.section,
        expected_revision: params.expected_revision,
        profile_id: None,
        patches: BTreeMap::from([(field.into(), Patch::Override { value })]),
    })
}

pub(crate) fn apply_patch(
    section: Section,
    patches: BTreeMap<String, Patch>,
    profile_id: Option<String>,
    revision: u64,
    candidate: &mut Overrides,
) -> RpcResult<()> {
    if patches.is_empty() || profile_id.as_deref().is_some_and(|id| id != "baseline") {
        return Err(RpcError::new(ErrorCode::InvalidParams));
    }
    let before =
        (section == Section::Lighting).then(|| resolve(section, revision, candidate, None));
    for (key, patch) in patches {
        let field = fields(section)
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
    if section == Section::Tiers {
        validate_tier_values(&resolve(section, revision, candidate, None))?;
    }
    if let Some(before) = before {
        validate_lighting_values(&before, &resolve(section, revision, candidate, None))?;
    }
    Ok(())
}

pub(crate) fn check_revision(current: u64, expected: Option<u64>) -> RpcResult<()> {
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

pub(crate) fn resolve(
    section: Section,
    revision: u64,
    overrides: &Overrides,
    unavailable_reason: Option<&str>,
) -> DesiredSettings {
    let values = fields(section)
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
                    conflict_or_skip_reason: if field.key == "tray_icon_enabled" {
                        Some(TRAY_VISIBILITY_UNAVAILABLE.into())
                    } else {
                        unavailable_reason.map(str::to_owned)
                    },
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

enum Rule {
    Boolean,
    Locale,
    Theme,
    /// How the Monitors page draws the layout: real size, or pixels as Windows Settings does.
    LayoutScale,
    /// Which edge of neighbouring monitors stays aligned in real size when Windows shows no exact
    /// alignment: start (top, or left when stacked vertically), center or end (bottom, or right).
    LayoutAnchor,
    /// An OpenRGB profile name chosen by the user. Empty means not chosen (ADR 0032 section 2).
    ProfileName,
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
            Field {
                key: "theme",
                rule: Rule::Theme,
                layer: PolicyLayer::HardwareBaseline,
            },
        ],
        Section::Monitors => &[
            Field {
                key: "layout_scale",
                rule: Rule::LayoutScale,
                layer: PolicyLayer::HardwareBaseline,
            },
            Field {
                key: "layout_anchor",
                rule: Rule::LayoutAnchor,
                layer: PolicyLayer::HardwareBaseline,
            },
        ],
        Section::Lighting => &[
            Field {
                key: "enabled",
                rule: Rule::Boolean,
                layer: PolicyLayer::HardwareBaseline,
            },
            Field {
                key: "base_profile",
                rule: Rule::ProfileName,
                layer: PolicyLayer::HardwareBaseline,
            },
            Field {
                key: "display_off_profile",
                rule: Rule::ProfileName,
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
            Rule::Boolean => json!(self.key == "tray_icon_enabled"),
            Rule::Locale | Rule::Theme => json!("system"),
            Rule::LayoutScale => json!("physical"),
            Rule::LayoutAnchor => json!("start"),
            Rule::ProfileName => json!(""),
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
            Rule::Theme
                if value
                    .as_str()
                    .is_some_and(|v| matches!(v, "system" | "light" | "dark")) =>
            {
                return Ok(());
            }
            Rule::Theme => json!({"allowed_values": ["system", "light", "dark"]}),
            Rule::LayoutScale
                if value
                    .as_str()
                    .is_some_and(|v| matches!(v, "physical" | "windows")) =>
            {
                return Ok(());
            }
            Rule::LayoutScale => json!({"allowed_values": ["physical", "windows"]}),
            Rule::LayoutAnchor
                if value
                    .as_str()
                    .is_some_and(|v| matches!(v, "start" | "center" | "end")) =>
            {
                return Ok(());
            }
            Rule::LayoutAnchor => json!({"allowed_values": ["start", "center", "end"]}),
            Rule::ProfileName
                if value.as_str().is_some_and(|name| {
                    name.is_empty() || crate::lighting::client::valid_profile_name(name)
                }) =>
            {
                return Ok(());
            }
            Rule::ProfileName => json!({"constraint": "profile_name", "max_bytes": 255}),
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

/// Lighting control needs a base profile to restore the lighting (ADR 0032 section 2), and that
/// profile stays fixed while the integration is on, as on the Lighting page: the owed restore
/// is journaled against it.
fn validate_lighting_values(before: &DesiredSettings, settings: &DesiredSettings) -> RpcResult<()> {
    let enabled = |settings: &DesiredSettings| settings.values["enabled"].value == json!(true);
    let base = |settings: &DesiredSettings| settings.values["base_profile"].value.clone();
    if enabled(settings) && base(settings).as_str().unwrap_or("").is_empty() {
        return Err(RpcError::with_details(
            ErrorCode::InvariantViolation,
            json!({"field": "base_profile", "constraint": "base_profile_required"}),
        ));
    }
    if enabled(before) && enabled(settings) && base(before) != base(settings) {
        return Err(RpcError::with_details(
            ErrorCode::InvariantViolation,
            json!({"field": "base_profile", "constraint": "base_profile_locked_while_enabled"}),
        ));
    }
    Ok(())
}

use crate::tiers::settings::{BUSY_CORE_GAP, valid_busy_core_hysteresis};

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

    fn patch(pairs: &[(&str, Value)]) -> BTreeMap<String, Patch> {
        pairs
            .iter()
            .map(|(key, value)| {
                (
                    (*key).to_owned(),
                    Patch::Override {
                        value: value.clone(),
                    },
                )
            })
            .collect()
    }

    fn constraint(result: RpcResult<()>) -> Option<Value> {
        result
            .err()
            .and_then(|error| error.details)
            .map(|details| details["constraint"].clone())
    }

    #[test]
    fn lighting_base_profile_is_locked_while_enabled() {
        let mut overrides = Overrides::new();
        let on = patch(&[("enabled", json!(true)), ("base_profile", json!("Jour"))]);
        apply_patch(Section::Lighting, on, None, 1, &mut overrides).unwrap();

        let mut changed = overrides.clone();
        let other = patch(&[("base_profile", json!("Autre"))]);
        assert_eq!(
            constraint(apply_patch(Section::Lighting, other, None, 2, &mut changed)),
            Some(json!("base_profile_locked_while_enabled"))
        );

        let off_and_change = patch(&[("enabled", json!(false)), ("base_profile", json!("Autre"))]);
        apply_patch(Section::Lighting, off_and_change, None, 2, &mut overrides).unwrap();
        let same = patch(&[("enabled", json!(true))]);
        apply_patch(Section::Lighting, same, None, 3, &mut overrides).unwrap();
    }
}
