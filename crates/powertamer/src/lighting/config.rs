//! Lighting settings stored in `lighting.json` (ADR 0032 section 2).
//!
//! No profile name is built in. Every name comes from the user's choice.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::client::{DEFAULT_PORT, valid_profile_name};

pub const SCHEMA_VERSION: u32 = 1;
const MAX_RULES: usize = 16;

/// Closed trigger set (ADR 0032 section 3). Only `display_off` is wired in the first slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    DisplayOff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub trigger: Trigger,
    pub profile: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightingConfig {
    pub schema_version: u32,
    pub enabled: bool,
    /// Advanced setting (ADR 0032 §11, #382): absent means the default port.
    #[serde(default = "default_port")]
    pub port: u16,
    pub base_profile: Option<String>,
    pub rules: Vec<Rule>,
}

const fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for LightingConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            enabled: false,
            port: DEFAULT_PORT,
            base_profile: None,
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    Unreadable,
    Malformed,
    Invalid(&'static str),
}

impl LightingConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(ConfigError::Invalid("schema_version"));
        }
        if self.port == 0 {
            return Err(ConfigError::Invalid("port"));
        }
        if self.rules.len() > MAX_RULES {
            return Err(ConfigError::Invalid("too_many_rules"));
        }
        if self
            .base_profile
            .as_deref()
            .is_some_and(|name| !valid_profile_name(name))
        {
            return Err(ConfigError::Invalid("base_profile"));
        }
        for (index, rule) in self.rules.iter().enumerate() {
            if !valid_profile_name(&rule.profile) {
                return Err(ConfigError::Invalid("rule_profile"));
            }
            if self.rules[..index]
                .iter()
                .any(|earlier| earlier.trigger == rule.trigger)
            {
                return Err(ConfigError::Invalid("duplicate_trigger"));
            }
        }
        if self.enabled && self.base_profile.is_none() {
            return Err(ConfigError::Invalid("base_profile_required"));
        }
        Ok(())
    }

    /// Parses and validates a settings document.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self = serde_json::from_str(text).map_err(|_| ConfigError::Malformed)?;
        config.validate()?;
        Ok(config)
    }

    /// A missing file means "off". An unreadable or invalid file also means "off" and is
    /// reported to the caller; the integration never guesses.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(ConfigError::Unreadable),
        }
    }
}

pub fn config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("lighting.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_off_with_no_names() {
        let config = LightingConfig::default();
        assert!(!config.enabled && config.base_profile.is_none() && config.rules.is_empty());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn a_missing_port_means_the_default_port() {
        let text = r#"{"schema_version":1,"enabled":false,"base_profile":null,"rules":[]}"#;
        assert_eq!(LightingConfig::parse(text).unwrap().port, DEFAULT_PORT);
    }

    #[test]
    fn enabled_requires_a_base_profile() {
        let text =
            r#"{"schema_version":1,"enabled":true,"port":6742,"base_profile":null,"rules":[]}"#;
        assert_eq!(
            LightingConfig::parse(text),
            Err(ConfigError::Invalid("base_profile_required"))
        );
    }

    #[test]
    fn parses_a_display_off_rule() {
        let text = r#"{"schema_version":1,"enabled":true,"port":6742,"base_profile":"Jour",
            "rules":[{"trigger":"display_off","profile":"Nuit"}]}"#;
        let config = LightingConfig::parse(text).unwrap();
        assert_eq!(config.rules[0].trigger, Trigger::DisplayOff);
    }

    #[test]
    fn rejects_unknown_fields_triggers_and_duplicates() {
        assert!(LightingConfig::parse(r#"{"host":"10.0.0.2"}"#).is_err());
        let unknown = r#"{"schema_version":1,"enabled":false,"port":6742,"base_profile":null,
            "rules":[{"trigger":"tier_drowsy","profile":"x"}]}"#;
        assert!(LightingConfig::parse(unknown).is_err());
        let dup = r#"{"schema_version":1,"enabled":false,"port":6742,"base_profile":null,
            "rules":[{"trigger":"display_off","profile":"a"},{"trigger":"display_off","profile":"b"}]}"#;
        assert_eq!(
            LightingConfig::parse(dup),
            Err(ConfigError::Invalid("duplicate_trigger"))
        );
    }

    #[test]
    fn missing_file_is_default() {
        let path = std::env::temp_dir().join("pt-lighting-missing-xyz/lighting.json");
        assert_eq!(LightingConfig::load(&path), Ok(LightingConfig::default()));
    }
}
