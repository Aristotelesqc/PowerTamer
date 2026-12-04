//! Per-instance monitor opt-in configuration store (`monitors.json`).

use crate::journal::codec::{
    CodecError, JsonValue, parse_json_document, req_bool, req_non_empty_str, req_u64,
};
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::log::{FieldValue, Logger, push_json_string};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io;
use std::path::Path;

/// Current `monitors.json` schema version.
pub const MONITORS_CONFIG_SCHEMA_VERSION: u64 = 1;

/// Single persisted per-instance monitor configuration entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInstanceConfig {
    pub resource_id: String,
    pub opted_in: bool,
    pub wake_at_lock_screen: bool,
}

/// Error returned when strictly loading an existing `monitors.json` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLoadError {
    Io(i32),
    Corrupt(CodecError),
}

impl ConfigLoadError {
    /// Returns a snake_case diagnostic reason code.
    pub const fn reason_code(&self) -> &'static str {
        match self {
            Self::Io(_) => "config_read_failed",
            Self::Corrupt(_) => "config_corrupt",
        }
    }
}

/// In-memory view of `monitors.json` keyed case-insensitively by `resource_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonitorsConfig {
    instances: HashMap<String, MonitorInstanceConfig>,
    load_failed: bool,
}

impl MonitorsConfig {
    /// An unavailable config cannot establish that a fallback target is an unknown instance.
    #[cfg(windows)]
    pub fn instance_identities_known(&self) -> bool {
        !self.load_failed
    }

    fn key(resource_id: &str) -> String {
        resource_id.to_ascii_uppercase()
    }

    /// Returns the number of configured monitor instances.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// Looks up settings for `resource_id` case-insensitively.
    pub fn get(
        &self,
        resource_id: &str,
    ) -> Option<crate::monitors::policy::MonitorInstanceSettings> {
        self.instances.get(&Self::key(resource_id)).map(|entry| {
            crate::monitors::policy::MonitorInstanceSettings {
                opted_in: entry.opted_in,
                wake_at_lock_screen: entry.wake_at_lock_screen,
            }
        })
    }

    /// Returns stored settings for `resource_id` or the safe fail-closed default (`opted_in: false`).
    pub fn settings_or_default(
        &self,
        resource_id: &str,
    ) -> crate::monitors::policy::MonitorInstanceSettings {
        self.get(resource_id).unwrap_or_default()
    }

    /// Inserts or updates settings for `resource_id` case-insensitively.
    pub fn set(
        &mut self,
        resource_id: &str,
        settings: crate::monitors::policy::MonitorInstanceSettings,
    ) {
        self.instances.insert(
            Self::key(resource_id),
            MonitorInstanceConfig {
                resource_id: resource_id.to_string(),
                opted_in: settings.opted_in,
                wake_at_lock_screen: settings.wake_at_lock_screen,
            },
        );
    }

    /// Iterates over all configured instances `(resource_id, settings)`.
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (&str, crate::monitors::policy::MonitorInstanceSettings)> {
        self.instances.values().map(|entry| {
            (
                entry.resource_id.as_str(),
                crate::monitors::policy::MonitorInstanceSettings {
                    opted_in: entry.opted_in,
                    wake_at_lock_screen: entry.wake_at_lock_screen,
                },
            )
        })
    }

    /// Loads `monitors.json` strictly: missing file yields empty config, while unreadable or
    /// corrupt files return `Err(ConfigLoadError)`.
    pub fn load_strict(path: &Path) -> Result<Self, ConfigLoadError> {
        match std::fs::read_to_string(path) {
            Ok(text) => parse_monitors_config(&text).map_err(ConfigLoadError::Corrupt),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(ConfigLoadError::Io(err.raw_os_error().unwrap_or(-1))),
        }
    }

    /// Loads `monitors.json` failing closed to an empty map (`opted_in: false`) on any error,
    /// optionally logging `monitor_config_load_failed` / `monitor_config_corrupt` at `error`.
    pub fn load_fail_closed(path: &Path, logger: Option<&Logger>) -> Self {
        match Self::load_strict(path) {
            Ok(cfg) => cfg,
            Err(ConfigLoadError::Io(os_err)) => {
                if let Some(log) = logger {
                    log.error(
                        "monitor_config_load_failed",
                        &[("os_error", FieldValue::I64(i64::from(os_err)))],
                    );
                }
                Self {
                    load_failed: true,
                    ..Self::default()
                }
            }
            Err(ConfigLoadError::Corrupt(codec_err)) => {
                if let Some(log) = logger {
                    log.error(
                        "monitor_config_corrupt",
                        &[("reason", FieldValue::Str(codec_err.as_str()))],
                    );
                }
                Self {
                    load_failed: true,
                    ..Self::default()
                }
            }
        }
    }

    /// Persists `monitors.json` atomically (`<path>.tmp` + `sync_all` + durable replace).
    ///
    /// Callers performing read-modify-write updates hold the exclusive `ConfigLock` (`monitors.lock`)
    /// across `load_strict`, mutation, and `save` so concurrent edits never clobber one another.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = temp_path_for(path);
        let json = serialize_monitors_config(self);
        write_atomic_replace_file(path, &tmp, json.as_bytes())
    }
}

/// Serializes `config` into deterministic compact JSON matching schema v1.
pub fn serialize_monitors_config(config: &MonitorsConfig) -> String {
    let mut ordered: Vec<&MonitorInstanceConfig> = config.instances.values().collect();
    ordered.sort_by_key(|a| a.resource_id.to_ascii_uppercase());

    let mut out = String::with_capacity(48 + ordered.len() * 160);
    out.push_str("{\"schema_version\":");
    let _ = write!(out, "{MONITORS_CONFIG_SCHEMA_VERSION}");
    out.push_str(",\"instances\":[");
    for (idx, inst) in ordered.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"resource_id\":");
        push_json_string(&mut out, &inst.resource_id);
        out.push_str(",\"opted_in\":");
        out.push_str(if inst.opted_in { "true" } else { "false" });
        out.push_str(",\"wake_at_lock_screen\":");
        out.push_str(if inst.wake_at_lock_screen {
            "true"
        } else {
            "false"
        });
        out.push('}');
    }
    out.push_str("]}");
    out
}

/// Parses and validates a `monitors.json` v1 document.
pub fn parse_monitors_config(input: &str) -> Result<MonitorsConfig, CodecError> {
    let root = parse_json_document(input)?;
    let JsonValue::Object(obj) = root else {
        return Err(CodecError::Corrupt("root_not_object"));
    };

    let schema_version = match obj.get("schema_version") {
        Some(JsonValue::Uint(v)) => *v,
        Some(_) => return Err(CodecError::Corrupt("invalid_schema_version")),
        None => return Err(CodecError::Corrupt("missing_schema_version")),
    };
    if schema_version != MONITORS_CONFIG_SCHEMA_VERSION {
        return Err(CodecError::UnsupportedVersion(schema_version));
    }

    let raw_instances = match obj.get("instances") {
        Some(JsonValue::Array(arr)) => arr,
        Some(_) => return Err(CodecError::Corrupt("instances_not_array")),
        None => return Err(CodecError::Corrupt("missing_instances")),
    };

    let mut config = MonitorsConfig::default();
    for item in raw_instances {
        let JsonValue::Object(map) = item else {
            return Err(CodecError::Corrupt("instance_not_object"));
        };
        let resource_id = req_non_empty_str(map, "resource_id")?;
        let opted_in = req_bool(map, "opted_in")?;
        let wake_at_lock_screen = req_bool(map, "wake_at_lock_screen")?;
        let key = MonitorsConfig::key(&resource_id);
        if config.instances.contains_key(&key) {
            return Err(CodecError::Corrupt("duplicate_resource_id"));
        }
        config.instances.insert(
            key,
            MonitorInstanceConfig {
                resource_id,
                opted_in,
                wake_at_lock_screen,
            },
        );
    }

    // Validate `req_u64` linkage is utilized cleanly; check version consistency above.
    let _ = req_u64(&obj, "schema_version")?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::policy::MonitorInstanceSettings;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    const MON_A: &str =
        r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
    const MON_B: &str =
        r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

    fn temp_test_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "powertamer-monitor-config-{name}-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn round_trips_monitors_config_and_matches_resource_id_case_insensitively() {
        let dir = temp_test_dir("roundtrip");
        let path = dir.join("monitors.json");

        let mut cfg = MonitorsConfig::default();
        cfg.set(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        cfg.set(
            MON_B,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: false,
            },
        );
        // Updating with lowercase resource_id replaces the same case-insensitive entry.
        cfg.set(
            &MON_B.to_ascii_lowercase(),
            MonitorInstanceSettings {
                opted_in: false,
                wake_at_lock_screen: false,
            },
        );
        assert_eq!(cfg.len(), 2);

        cfg.save(&path).expect("save config");
        assert!(!temp_path_for(&path).exists());

        let loaded = MonitorsConfig::load_fail_closed(&path, None);
        assert_eq!(
            loaded.settings_or_default(MON_A),
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            }
        );
        assert_eq!(
            loaded.settings_or_default(&MON_A.to_ascii_lowercase()),
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            }
        );
        assert_eq!(
            loaded.settings_or_default(MON_B),
            MonitorInstanceSettings {
                opted_in: false,
                wake_at_lock_screen: false,
            }
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_corrupt_unsupported_and_unreadable_configs_fail_closed() {
        let dir = temp_test_dir("fail_closed");
        let logger = Logger::open(&dir).expect("open logger");

        // 1. Missing file -> empty map, no error logged.
        let missing_path = dir.join("missing.json");
        let missing = MonitorsConfig::load_fail_closed(&missing_path, Some(&logger));
        assert_eq!(missing.len(), 0);
        assert!(!missing.settings_or_default(MON_A).opted_in);

        // 2. Corrupt JSON -> empty map + monitor_config_corrupt logged.
        let corrupt_path = dir.join("corrupt.json");
        std::fs::write(&corrupt_path, "{broken_json").expect("write corrupt");
        let corrupt = MonitorsConfig::load_fail_closed(&corrupt_path, Some(&logger));
        assert_eq!(corrupt.len(), 0);
        assert!(matches!(
            MonitorsConfig::load_strict(&corrupt_path),
            Err(ConfigLoadError::Corrupt(_))
        ));

        // 3. Unsupported schema version -> empty map + monitor_config_corrupt logged.
        let unsupported_path = dir.join("unsupported.json");
        std::fs::write(&unsupported_path, r#"{"schema_version":2,"instances":[]}"#)
            .expect("write unsupported");
        let unsupported = MonitorsConfig::load_fail_closed(&unsupported_path, Some(&logger));
        assert_eq!(unsupported.len(), 0);
        assert_eq!(
            MonitorsConfig::load_strict(&unsupported_path),
            Err(ConfigLoadError::Corrupt(CodecError::UnsupportedVersion(2)))
        );

        // 4. Unreadable path (directory) -> empty map + monitor_config_load_failed logged.
        let unreadable_path = dir.join("unreadable_dir");
        std::fs::create_dir_all(&unreadable_path).expect("create dir");
        let unreadable = MonitorsConfig::load_fail_closed(&unreadable_path, Some(&logger));
        assert_eq!(unreadable.len(), 0);
        assert!(matches!(
            MonitorsConfig::load_strict(&unreadable_path),
            Err(ConfigLoadError::Io(_))
        ));

        logger.flush();
        drop(logger);
        let log_txt = std::fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(log_txt.contains(r#""event":"monitor_config_corrupt""#));
        assert!(log_txt.contains(r#""event":"monitor_config_load_failed""#));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
