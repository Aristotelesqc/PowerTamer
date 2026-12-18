//! The updater's persisted state, `%LOCALAPPDATA%\PowerTamer\updates\state.json`.
//!
//! It keeps the per-channel anti-replay high-water marks (ADR 0009 §3) and the time of the last
//! completed check. A missing file is a first run. A file that cannot be read back fails closed:
//! the marks are never silently reset, because a reset would let a replayed older manifest pass.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::manifest::{Channel, Manifest, State, valid_timestamp};
use super::semver::SemVer;
use crate::journal::store::{temp_path_for, write_atomic_replace_file};

/// The only schema this build reads and writes.
pub(crate) const SCHEMA_VERSION: u32 = 1;

/// `updates\` under the data directory; it also holds `update.lock`, `update-tx.json` and
/// `staged\` (ADR 0009 §3).
pub(crate) fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

pub(crate) fn state_path(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("state.json")
}

/// Why the persisted state could not be read or written.
#[derive(Debug)]
pub(crate) enum StoreError {
    Io(io::Error),
    /// Not JSON, a missing field, or a value that is not a SemVer or a UTC timestamp.
    Malformed,
    /// Written by a build with a schema this one does not know.
    UnsupportedSchema(u32),
}

/// Both keys must be present, `null` included: a file that leaves a mark out is malformed, not
/// a file without marks, so a truncated or hand-edited file never resets anti-replay.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ChannelMarks {
    #[serde(deserialize_with = "present")]
    highest_accepted_version: Option<String>,
    #[serde(deserialize_with = "present")]
    highest_published_at_utc: Option<String>,
}

/// Deserializes an `Option` whose key is required. Without it serde treats a missing
/// `Option` field as `None`.
fn present<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

impl ChannelMarks {
    fn is_valid(&self) -> bool {
        self.highest_accepted_version
            .as_deref()
            .is_none_or(|version| SemVer::parse(version).is_some())
            && self
                .highest_published_at_utc
                .as_deref()
                .is_none_or(valid_timestamp)
    }
}

impl From<ChannelMarks> for State {
    fn from(marks: ChannelMarks) -> Self {
        Self {
            highest_accepted_version: marks.highest_accepted_version,
            highest_published_at_utc: marks.highest_published_at_utc,
        }
    }
}

impl From<&State> for ChannelMarks {
    fn from(state: &State) -> Self {
        Self {
            highest_accepted_version: state.highest_accepted_version.clone(),
            highest_published_at_utc: state.highest_published_at_utc.clone(),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Channels {
    stable: ChannelMarks,
    dev: ChannelMarks,
}

/// Fields that a later schema 1 build adds are ignored, so an older build can still read the
/// file after a downgrade.
#[derive(Debug, Serialize, Deserialize)]
struct StoredState {
    schema_version: u32,
    #[serde(deserialize_with = "present")]
    last_checked_at_utc: Option<String>,
    channels: Channels,
}

/// What `state.json` holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct PersistedState {
    pub(crate) last_checked_at_utc: Option<String>,
    stable: State,
    dev: State,
}

impl PersistedState {
    pub(crate) fn channel(&self, channel: Channel) -> &State {
        match channel {
            Channel::Stable => &self.stable,
            Channel::Dev => &self.dev,
        }
    }

    fn channel_mut(&mut self, channel: Channel) -> &mut State {
        match channel {
            Channel::Stable => &mut self.stable,
            Channel::Dev => &mut self.dev,
        }
    }

    /// Raises the marks of the manifest's own channel after it was verified and staged.
    pub(crate) fn accept(&mut self, manifest: &Manifest) {
        self.channel_mut(manifest.channel).accept(manifest);
    }

    /// Whether every value is one `load` reads back: SemVer versions and strict UTC times.
    fn is_valid(&self) -> bool {
        self.last_checked_at_utc
            .as_deref()
            .is_none_or(valid_timestamp)
            && ChannelMarks::from(&self.stable).is_valid()
            && ChannelMarks::from(&self.dev).is_valid()
    }

    fn from_json(bytes: &[u8]) -> Result<Self, StoreError> {
        let version: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| StoreError::Malformed)?;
        match version
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
        {
            Some(1) => {}
            Some(other) => {
                return Err(StoreError::UnsupportedSchema(
                    u32::try_from(other).unwrap_or(u32::MAX),
                ));
            }
            None => return Err(StoreError::Malformed),
        }
        let stored: StoredState =
            serde_json::from_value(version).map_err(|_| StoreError::Malformed)?;
        let state = Self {
            last_checked_at_utc: stored.last_checked_at_utc,
            stable: stored.channels.stable.into(),
            dev: stored.channels.dev.into(),
        };
        if state.is_valid() {
            Ok(state)
        } else {
            Err(StoreError::Malformed)
        }
    }

    fn to_json(&self) -> String {
        let stored = StoredState {
            schema_version: SCHEMA_VERSION,
            last_checked_at_utc: self.last_checked_at_utc.clone(),
            channels: Channels {
                stable: (&self.stable).into(),
                dev: (&self.dev).into(),
            },
        };
        let mut text =
            serde_json::to_string_pretty(&stored).expect("updater state always serializes");
        text.push('\n');
        text
    }
}

/// Reads `state.json`. A missing file (or `updates\` folder) is a first run and yields the
/// defaults; anything unreadable is an error that the caller must not paper over.
pub(crate) fn load(path: &Path) -> Result<PersistedState, StoreError> {
    match std::fs::read(path) {
        Ok(bytes) => PersistedState::from_json(&bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(PersistedState::default()),
        Err(error) => Err(StoreError::Io(error)),
    }
}

/// Writes `state.json` through a durable temp-file replace, creating `updates\` if needed.
/// A value that `load` would refuse is not written, so a bad value cannot lock every later
/// start out of its own file.
pub(crate) fn save(path: &Path, state: &PersistedState) -> Result<(), StoreError> {
    if !state.is_valid() {
        return Err(StoreError::Malformed);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(StoreError::Io)?;
    }
    write_atomic_replace_file(path, &temp_path_for(path), state.to_json().as_bytes())
        .map_err(StoreError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-updater-store-{name}-{}-{unique}",
                std::process::id()
            ));
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample() -> PersistedState {
        let mut state = PersistedState {
            last_checked_at_utc: Some("2026-12-18T12:00:00Z".to_owned()),
            ..PersistedState::default()
        };
        *state.channel_mut(Channel::Dev) = State {
            highest_accepted_version: Some("0.1.0-dev.6+def5678".to_owned()),
            highest_published_at_utc: Some("2026-12-13T00:00:00Z".to_owned()),
        };
        state
    }

    #[test]
    fn paths_live_under_updates() {
        let data = Path::new("data");
        assert_eq!(updates_dir(data), data.join("updates"));
        assert_eq!(state_path(data), data.join("updates").join("state.json"));
    }

    #[test]
    fn a_missing_file_is_a_first_run() {
        let dir = TempDir::new("missing");
        assert_eq!(
            load(&state_path(&dir.0)).unwrap(),
            PersistedState::default()
        );
    }

    #[test]
    fn saves_and_loads_back_the_same_state() {
        let dir = TempDir::new("round-trip");
        let path = state_path(&dir.0);
        save(&path, &sample()).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, sample());
        assert_eq!(
            loaded
                .channel(Channel::Dev)
                .highest_accepted_version
                .as_deref(),
            Some("0.1.0-dev.6+def5678")
        );
        assert_eq!(loaded.channel(Channel::Stable), &State::default());
        assert!(!temp_path_for(&path).exists());
    }

    #[test]
    fn writes_the_documented_shape() {
        let value: serde_json::Value = serde_json::from_str(&sample().to_json()).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "schema_version": 1,
                "last_checked_at_utc": "2026-12-18T12:00:00Z",
                "channels": {
                    "stable": {"highest_accepted_version": null, "highest_published_at_utc": null},
                    "dev": {
                        "highest_accepted_version": "0.1.0-dev.6+def5678",
                        "highest_published_at_utc": "2026-12-13T00:00:00Z"
                    }
                }
            })
        );
    }

    #[test]
    fn ignores_fields_it_does_not_know() {
        let text = sample().to_json().replacen(
            "\"schema_version\": 1,",
            "\"schema_version\": 1, \"later\": true,",
            1,
        );
        assert_eq!(
            PersistedState::from_json(text.as_bytes()).unwrap(),
            sample()
        );
    }

    #[test]
    fn fails_closed_on_anything_it_cannot_trust() {
        let good = sample().to_json();
        for bad in [
            String::new(),
            "not json".to_owned(),
            "{}".to_owned(),
            good.replace("\"channels\"", "\"other\""),
            good.replace("0.1.0-dev.6+def5678", "not-a-version"),
            good.replace("2026-12-13T00:00:00Z", "yesterday"),
            good.replace("2026-12-18T12:00:00Z", "2026-12-18 12:00:00"),
            good.replace("\"schema_version\": 1", "\"schema_version\": \"1\""),
            r#"{"schema_version":1,"last_checked_at_utc":null,"channels":{"stable":{},"dev":{}}}"#
                .to_owned(),
            r#"{"schema_version":1,"channels":{"stable":{"highest_accepted_version":null,"highest_published_at_utc":null},"dev":{"highest_accepted_version":null,"highest_published_at_utc":null}}}"#
                .to_owned(),
        ] {
            assert!(
                matches!(
                    PersistedState::from_json(bad.as_bytes()),
                    Err(StoreError::Malformed)
                ),
                "{bad}"
            );
        }
        let newer = good.replace("\"schema_version\": 1", "\"schema_version\": 2");
        assert!(matches!(
            PersistedState::from_json(newer.as_bytes()),
            Err(StoreError::UnsupportedSchema(2))
        ));
    }

    #[test]
    fn explicit_nulls_are_an_empty_state() {
        let text = PersistedState::default().to_json();
        assert_eq!(
            PersistedState::from_json(text.as_bytes()).unwrap(),
            PersistedState::default()
        );
    }

    #[test]
    fn refuses_to_save_what_it_could_not_read_back() {
        let dir = TempDir::new("invalid-save");
        let path = state_path(&dir.0);
        let mut state = sample();
        state.last_checked_at_utc = Some("2026-12-18T12:00:00.5Z".to_owned());
        assert!(matches!(save(&path, &state), Err(StoreError::Malformed)));
        assert!(!path.exists());
    }

    #[test]
    fn accepting_raises_only_the_manifest_channel() {
        let text = r#"{"schema_version":1,"channel":"stable","arch":"x64","version":"0.2.0",
"label":"v0.2.0","published_at_utc":"2026-12-14T00:00:00Z",
"archive":{"filename":"powertamer-x64.zip","url":"https://github.com/x/y/releases/download/t/powertamer-x64.zip","size_bytes":10,"sha256":"HASH"},
"files":[{"path":"powertamer.exe","size_bytes":5,"sha256":"HASH"}],
"min_supported_upgrade_from":"0.1.0","elevated_helper_protocol_version":1,
"schema_ceilings":{"config":1,"journal":1}}"#
            .replace("HASH", &"a".repeat(64));
        let manifest: Manifest = serde_json::from_str(&text).unwrap();
        let mut state = sample();
        state.accept(&manifest);
        assert_eq!(
            state
                .channel(Channel::Stable)
                .highest_accepted_version
                .as_deref(),
            Some("0.2.0")
        );
        assert_eq!(state.channel(Channel::Dev), sample().channel(Channel::Dev));
    }

    #[test]
    fn a_corrupt_file_on_disk_is_an_error_not_a_reset() {
        let dir = TempDir::new("corrupt");
        let path = state_path(&dir.0);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{\"schema_version\": 1").unwrap();
        assert!(matches!(load(&path), Err(StoreError::Malformed)));
    }
}
