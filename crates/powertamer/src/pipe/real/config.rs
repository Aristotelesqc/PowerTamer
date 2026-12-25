//! Disk-backed baseline settings. Callers run this adapter off the pipe executor.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use powertamer_contracts::{Patch, Section, decode_payload};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::gate::{ConfigLock, ConfigLockLease, GateError, win32::Win32ConfigLock};
use crate::i18n::LocalePreference;
use crate::journal::store::{AtomicReplaceError, temp_path_for, write_atomic_replace_file_tracked};
use crate::section_settings::{Overrides, apply_patch, known_general_field};

pub(super) type Values = BTreeMap<String, Value>;
pub(super) const WRITABLE: [Section; 5] = [
    Section::General,
    Section::KeepAwake,
    Section::Tiers,
    Section::Monitors,
    Section::Lighting,
];

pub(crate) struct Config {
    dir: PathBuf,
    lane: Arc<Semaphore>,
    startup_general: OnceLock<io::Result<Values>>,
    startup_keep_awake: OnceLock<io::Result<Option<bool>>>,
    // The core shares this lease with the pipe worker, including an in-flight commit at shutdown.
    _resident: Arc<dyn ConfigLockLease>,
    #[cfg(test)]
    test_lock: Option<Box<dyn ConfigLock>>,
    #[cfg(test)]
    test_replace: Option<fn(&std::path::Path) -> io::Result<()>>,
}

pub(super) enum SaveError {
    BeforeReplace(io::Error),
    Replace {
        error: io::Error,
        read_back: Option<Values>,
    },
}

#[derive(Debug)]
pub(crate) struct KeepAwakeSave {
    pub(crate) enabled: bool,
    pub(crate) recovered_error: Option<io::Error>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config").finish_non_exhaustive()
    }
}

const MAX_SETTINGS_BYTES: u64 = 16 * 1024;

/// The format of every section file, `lighting.json` and `monitors-view.json` included.
pub(crate) const SECTION_SCHEMA_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: u32,
    settings: Values,
}

impl Config {
    pub(crate) fn new(dir: PathBuf, resident: Arc<dyn ConfigLockLease>) -> Self {
        Self {
            dir,
            lane: Arc::new(Semaphore::new(1)),
            startup_general: OnceLock::new(),
            startup_keep_awake: OnceLock::new(),
            _resident: resident,
            #[cfg(test)]
            test_lock: None,
            #[cfg(test)]
            test_replace: None,
        }
    }

    pub(crate) fn try_write(&self) -> Option<OwnedSemaphorePermit> {
        self.lane.clone().try_acquire_owned().ok()
    }

    /// Lighting settings at core start. Missing settings mean "off"; the caller logs an
    /// unreadable file and starts off.
    pub(crate) fn startup_lighting(&self) -> io::Result<crate::lighting::config::LightingConfig> {
        self.load(Section::Lighting)
            .map(|values| crate::lighting::config::LightingConfig::from_values(&values))
    }

    pub(crate) fn startup_keep_awake(&self) -> Result<Option<bool>, &io::Error> {
        self.startup_keep_awake
            .get_or_init(|| {
                crate::keep_awake::config::load_preference(&self.path(Section::KeepAwake))
            })
            .as_ref()
            .copied()
    }

    fn startup_general(&self) -> Result<&Values, &io::Error> {
        self.startup_general
            .get_or_init(|| self.load(Section::General))
            .as_ref()
    }

    pub(crate) fn startup_locale(&self) -> LocalePreference {
        LocalePreference::from_saved(
            self.startup_general()
                .ok()
                .and_then(|settings| settings.get("locale"))
                .and_then(Value::as_str),
        )
    }

    pub(crate) fn startup_compatible(&self) -> bool {
        Section::ACTIVE
            .into_iter()
            .filter(|section| *section != Section::Status)
            .all(|section| self.load_startup(section).is_ok())
    }

    pub(super) fn load_startup(&self, section: Section) -> Result<Values, ()> {
        match section {
            Section::General => self.startup_general().cloned().map_err(|_| ()),
            Section::KeepAwake => self
                .startup_keep_awake()
                .map(keep_awake_values)
                .map_err(|_| ()),
            _ => self.load(section).map_err(|_| ()),
        }
    }

    pub(crate) fn set_keep_awake(&self, enabled: bool) -> io::Result<KeepAwakeSave> {
        let _lease = self.lock_live(Section::KeepAwake)?;
        let previous = self.load(Section::KeepAwake)?;
        let recovered_error = self
            .save_verified(
                Section::KeepAwake,
                &previous,
                keep_awake_values(Some(enabled)),
                || Ok(()),
            )
            .map_err(|error| match error {
                SaveError::BeforeReplace(error) | SaveError::Replace { error, .. } => error,
            })?;
        Ok(KeepAwakeSave {
            enabled,
            recovered_error,
        })
    }

    #[cfg(test)]
    pub(super) fn replace_live_lock(&mut self, lock: Box<dyn ConfigLock>) {
        self.test_lock = Some(lock);
    }

    #[cfg(test)]
    pub(super) fn replace_for_test(&mut self, replace: fn(&std::path::Path) -> io::Result<()>) {
        self.test_replace = Some(replace);
    }

    pub(super) fn load(&self, section: Section) -> io::Result<Values> {
        let path = self.path(section);
        if section == Section::KeepAwake {
            return crate::keep_awake::config::load_preference(&path).map(keep_awake_values);
        }
        self.read_document(section).map(|(settings, _)| settings)
    }

    // Keep the original bytes for merging extensions under the live write lease.
    fn read_document(&self, section: Section) -> io::Result<(Values, Vec<u8>)> {
        let file = match File::open(self.path(section)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok((Values::new(), Vec::new()));
            }
            Err(error) => return Err(error),
        };
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid_settings_config");
        let mut bytes = Vec::new();
        file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(invalid());
        }
        let mut value = decode_payload(&bytes).map_err(|_| invalid())?;
        if section == Section::General {
            // Only the on-disk General document may contain future fields. Never pass them
            // to the patch validator, snapshots or the effective configuration.
            let root = value.as_object_mut().ok_or_else(invalid)?;
            root.retain(|key, _| matches!(key.as_str(), "schema_version" | "settings"));
            if let Some(settings) = root.get_mut("settings") {
                settings
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .retain(|key, _| known_general_field(key));
            }
        }
        let mut document: Document = serde_json::from_value(value).map_err(|_| invalid())?;
        if document.schema_version != SECTION_SCHEMA_VERSION {
            return Err(invalid());
        }
        if !document.settings.is_empty() {
            let patches = document
                .settings
                .iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        Patch::Override {
                            value: value.clone(),
                        },
                    )
                })
                .collect();
            apply_patch(section, patches, None, 1, &mut Overrides::new()).map_err(|_| invalid())?;
        }
        if section == Section::General {
            // Read files written before tray visibility was refused without honoring the override.
            document.settings.remove("tray_icon_enabled");
        }
        Ok((document.settings, bytes))
    }

    pub(super) fn lock_live(&self, section: Section) -> io::Result<Box<dyn ConfigLockLease>> {
        let lock = Win32ConfigLock::new(self.path(section).with_extension("lock"));
        #[cfg(test)]
        let lock = self.test_lock.as_deref().unwrap_or(&lock);
        lock.try_acquire_exclusive().map_err(|error| match error {
            GateError::AlreadyHeld => io::Error::from(io::ErrorKind::WouldBlock),
            GateError::IoError { code } => io::Error::from_raw_os_error(code as i32),
        })
    }

    pub(super) fn save(
        &self,
        section: Section,
        settings: Values,
        before_replace: impl FnOnce() -> io::Result<()>,
    ) -> Result<(), AtomicReplaceError> {
        let path = self.path(section);
        #[cfg(test)]
        if let Some(replace) = self.test_replace {
            before_replace().map_err(AtomicReplaceError::BeforeReplace)?;
            return replace(&path).map_err(AtomicReplaceError::Replace);
        }
        if section == Section::KeepAwake {
            let preference = settings.get("enabled").and_then(Value::as_bool);
            return crate::keep_awake::config::save_preference(&path, preference, before_replace);
        }
        let bytes = if section == Section::General {
            let (_, source) = self
                .read_document(section)
                .map_err(AtomicReplaceError::BeforeReplace)?;
            encode_general(&source, settings).map_err(AtomicReplaceError::BeforeReplace)?
        } else {
            serde_json::to_vec(&Document {
                schema_version: SECTION_SCHEMA_VERSION,
                settings,
            })
            .map_err(|error| AtomicReplaceError::BeforeReplace(error.into()))?
        };
        write_atomic_replace_file_tracked(&path, &temp_path_for(&path), &bytes, before_replace)
    }

    /// The caller holds the live lease through both replacement and read-back.
    pub(super) fn save_verified(
        &self,
        section: Section,
        previous: &Values,
        settings: Values,
        before_replace: impl FnOnce() -> io::Result<()>,
    ) -> Result<Option<io::Error>, SaveError> {
        match self.save(section, settings.clone(), before_replace) {
            Ok(()) => Ok(None),
            Err(AtomicReplaceError::BeforeReplace(error)) => Err(SaveError::BeforeReplace(error)),
            Err(AtomicReplaceError::Replace(error)) => {
                let read_back = self.load(section).ok();
                // An unchanged value cannot establish whether replacement took effect.
                if &settings != previous && read_back.as_ref() == Some(&settings) {
                    Ok(Some(error))
                } else {
                    Err(SaveError::Replace { error, read_back })
                }
            }
        }
    }

    fn path(&self, section: Section) -> PathBuf {
        match section {
            Section::General => self.dir.join("general.json"),
            Section::KeepAwake => crate::paths::keep_awake_config_path(&self.dir),
            Section::Tiers => self.dir.join("tiers.json"),
            // Not `monitors.json`: that file holds the hardware opt-ins under the core's lease.
            Section::Monitors => crate::paths::monitors_view_config_path(&self.dir),
            Section::Lighting => self.dir.join("lighting.json"),
            _ => unreachable!("only writable sections have a config file"),
        }
    }
}

// An older build must preserve the exact JSON of values it cannot interpret, including
// numbers that would lose precision on a round trip through serde_json::Value.
fn encode_general(source: &[u8], settings: Values) -> io::Result<Vec<u8>> {
    use serde_json::value::{RawValue, to_raw_value};
    type Members = BTreeMap<String, Box<RawValue>>;
    let mut root: Members = if source.is_empty() {
        BTreeMap::from([(
            "schema_version".into(),
            to_raw_value(&SECTION_SCHEMA_VERSION)?,
        )])
    } else {
        serde_json::from_slice(source)?
    };
    let mut merged: Members = match root.remove("settings") {
        Some(raw) => serde_json::from_str(raw.get())?,
        None => Members::new(),
    };
    merged.retain(|key, _| !known_general_field(key));
    for (key, value) in settings {
        merged.insert(key, to_raw_value(&value)?);
    }
    root.insert("settings".into(), to_raw_value(&merged)?);
    let bytes = serde_json::to_vec(&root)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "settings_too_large",
        ));
    }
    Ok(bytes)
}

fn keep_awake_values(preference: Option<bool>) -> Values {
    preference
        .into_iter()
        .map(|enabled| ("enabled".into(), json!(enabled)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestLease;
    impl ConfigLockLease for TestLease {}

    struct GeneralFile(Config);

    impl GeneralFile {
        fn new(contents: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "powertamer-general-{}",
                crate::pipe::windows_pipe::new_instance_id().unwrap()
            ));
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("general.json"), contents).unwrap();
            Self(Config::new(dir, Arc::new(TestLease)))
        }
    }

    impl Drop for GeneralFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.path(Section::General));
            let _ = std::fs::remove_dir(&self.0.dir);
        }
    }

    #[test]
    fn general_extensions_survive_edit_and_reset_without_becoming_settings() {
        let extra = r#"{"large":1234567890123456789012345,"flags":[true,null]}"#;
        let file = GeneralFile::new(&format!(
            r#"{{"schema_version":1,"later":{extra},"settings":{{"future":{extra},"theme":"light","tray_icon_enabled":false}}}}"#
        ));
        let config = &file.0;
        let general = Section::General;
        assert_eq!(
            config.load_startup(general).unwrap(),
            Values::from([("theme".into(), json!("light"))])
        );
        let _lease = config.lock_live(general).unwrap();
        for next in [
            Values::from([("theme".into(), json!("dark"))]),
            Values::new(),
        ] {
            let before = config.load(general).unwrap();
            assert!(matches!(
                config.save_verified(general, &before, next.clone(), || Ok(())),
                Ok(None)
            ));
            assert_eq!(config.load(general).unwrap(), next);
            let written = std::fs::read_to_string(config.path(general)).unwrap();
            assert!(written.contains(&format!(r#""future":{extra}"#)));
            assert!(written.contains(&format!(r#""later":{extra}"#)));
            assert!(!written.contains("tray_icon_enabled"));
        }
    }

    #[test]
    fn general_extensions_cannot_be_patched_or_force_an_unreadable_save() {
        let settings = BTreeMap::from([("future".into(), Patch::Override { value: json!(true) })]);
        assert!(apply_patch(Section::General, settings, None, 1, &mut Overrides::new()).is_err());
        let mut source = r#"{"schema_version":1,"settings":{"future":""}}"#.to_owned();
        let end = source.len() - 3;
        source.insert_str(end, &"x".repeat(MAX_SETTINGS_BYTES as usize - source.len()));
        let file = GeneralFile::new(&source);
        let config = &file.0;
        let general = Section::General;
        let _lease = config.lock_live(general).unwrap();
        assert!(config.load(general).unwrap().is_empty());
        let theme = Values::from([("theme".into(), json!("dark"))]);
        assert!(config.save(general, theme, || Ok(())).is_err());
        assert_eq!(
            std::fs::read_to_string(config.path(general)).unwrap(),
            source
        );
    }

    #[test]
    fn general_extensions_do_not_mask_corruption_or_allow_overwriting_newer_documents() {
        for invalid in [
            r#"{"schema_version":2,"settings":{"future":1}}"#,
            r#"{"schema_version":1,"settings":{"future":true,"theme":"rainbow"}}"#,
            r#"{"schema_version":1,"settings":{"future":1,"future":2}}"#,
            r#"{"schema_version":1,"settings":null}"#,
        ] {
            let file = GeneralFile::new(invalid);
            let config = &file.0;
            assert!(config.load(Section::General).is_err());
            assert!(
                config
                    .save(Section::General, Values::new(), || Ok(()))
                    .is_err()
            );
            assert_eq!(
                std::fs::read_to_string(config.path(Section::General)).unwrap(),
                invalid
            );
        }
    }
}
