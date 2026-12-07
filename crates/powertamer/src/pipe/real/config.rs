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
use crate::journal::store::{AtomicReplaceError, temp_path_for, write_atomic_replace_file_tracked};
use crate::section_settings::{Overrides, apply_patch};

pub(super) type Values = BTreeMap<String, Value>;
pub(super) const WRITABLE: [Section; 3] = [Section::General, Section::KeepAwake, Section::Tiers];

pub(crate) struct Config {
    dir: PathBuf,
    lane: Arc<Semaphore>,
    startup_keep_awake: OnceLock<io::Result<Option<bool>>>,
    // The core shares this lease with the pipe worker, including an in-flight commit at shutdown.
    _resident: Arc<dyn ConfigLockLease>,
    #[cfg(test)]
    test_lock: Option<Box<dyn ConfigLock>>,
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
            startup_keep_awake: OnceLock::new(),
            _resident: resident,
            #[cfg(test)]
            test_lock: None,
        }
    }

    pub(crate) fn try_write(&self) -> Option<OwnedSemaphorePermit> {
        self.lane.clone().try_acquire_owned().ok()
    }

    pub(crate) fn startup_keep_awake(&self) -> Result<Option<bool>, &io::Error> {
        self.startup_keep_awake
            .get_or_init(|| {
                crate::keep_awake::config::load_preference(&self.path(Section::KeepAwake))
            })
            .as_ref()
            .copied()
    }

    pub(super) fn load_startup(&self, section: Section) -> Result<Values, ()> {
        if section == Section::KeepAwake {
            return self
                .startup_keep_awake()
                .map(keep_awake_values)
                .map_err(|_| ());
        }
        self.load(section).map_err(|_| ())
    }

    pub(crate) fn set_keep_awake(&self, enabled: bool) -> io::Result<bool> {
        let _lease = self.lock_live(Section::KeepAwake)?;
        self.load(Section::KeepAwake)?;
        self.save(Section::KeepAwake, keep_awake_values(Some(enabled)), || {
            Ok(())
        })?;
        Ok(enabled)
    }

    #[cfg(test)]
    pub(super) fn replace_live_lock(&mut self, lock: Box<dyn ConfigLock>) {
        self.test_lock = Some(lock);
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

    fn path(&self, section: Section) -> PathBuf {
        match section {
            Section::General => self.dir.join("general.json"),
            Section::KeepAwake => crate::paths::keep_awake_config_path(&self.dir),
            Section::Tiers => self.dir.join("tiers.json"),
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
