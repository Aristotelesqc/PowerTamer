//! Lighting settings (ADR 0032 section 2). They are stored by the section settings machinery in
//! `lighting.json` (`enabled`, `base_profile`, `display_off_profile`).
//!
//! No profile name is built in. Every name comes from the user's choice. An empty name means
//! "not chosen".

use std::collections::BTreeMap;

use serde_json::Value;

use super::client::{DEFAULT_PORT, valid_profile_name};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightingConfig {
    pub enabled: bool,
    /// SDK port. An advanced setting with this default (ADR 0032 §11, #382); it stays the
    /// default until the advanced settings registry can set it.
    pub port: u16,
    pub base_profile: Option<String>,
    /// Profile to load while the console display state is off (ADR 0032 §4).
    pub display_off_profile: Option<String>,
}

impl Default for LightingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_PORT,
            base_profile: None,
            display_off_profile: None,
        }
    }
}

fn name(values: &BTreeMap<String, Value>, key: &str) -> Option<String> {
    values
        .get(key)
        .and_then(Value::as_str)
        .filter(|name| valid_profile_name(name))
        .map(str::to_owned)
}

impl LightingConfig {
    /// Builds the configuration from stored section values. Anything missing or invalid is off
    /// or unchosen; the integration never guesses.
    pub fn from_values(values: &BTreeMap<String, Value>) -> Self {
        let base_profile = name(values, "base_profile");
        Self {
            enabled: values.get("enabled").and_then(Value::as_bool) == Some(true)
                && base_profile.is_some(),
            port: DEFAULT_PORT,
            base_profile,
            display_off_profile: name(values, "display_off_profile"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn values(value: Value) -> BTreeMap<String, Value> {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn nothing_stored_means_off_with_no_names() {
        let config = LightingConfig::from_values(&BTreeMap::new());
        assert_eq!(config, LightingConfig::default());
        assert!(!config.enabled);
    }

    #[test]
    fn enabled_needs_a_base_profile() {
        let config =
            LightingConfig::from_values(&values(json!({"enabled": true, "base_profile": ""})));
        assert!(!config.enabled);
        let config = LightingConfig::from_values(&values(json!({
            "enabled": true, "base_profile": "Jour", "display_off_profile": "Nuit"
        })));
        assert!(config.enabled);
        assert_eq!(config.display_off_profile.as_deref(), Some("Nuit"));
    }

    #[test]
    fn invalid_names_are_unchosen() {
        let config = LightingConfig::from_values(&values(json!({"base_profile": "a\u{0}b"})));
        assert_eq!(config.base_profile, None);
    }
}
