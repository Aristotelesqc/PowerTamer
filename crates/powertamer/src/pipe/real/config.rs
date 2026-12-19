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
use crate::section_settings::{Overrides, apply_patch};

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
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Values::new()),
            Err(error) => return Err(error),
        };
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid_settings_config");
        const MAX_SETTINGS_BYTES: u64 = 16 * 1024;
        let mut bytes = Vec::new();
        file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(invalid());
        }
        let value = decode_payload(&bytes).map_err(|_| invalid())?;
        let mut document: Document = serde_json::from_value(value).map_err(|_| invalid())?;
        if document.schema_version != 1 {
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
        Ok(document.settings)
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
        let bytes = serde_json::to_vec(&Document {
            schema_version: 1,
            settings,
        })
        .map_err(|error| AtomicReplaceError::BeforeReplace(error.into()))?;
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

fn keep_awake_values(preference: Option<bool>) -> Values {
    preference
        .into_iter()
        .map(|enabled| ("enabled".into(), json!(enabled)))
        .collect()
}
