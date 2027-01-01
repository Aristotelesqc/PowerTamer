//! The updater's persisted state, `%LOCALAPPDATA%\PowerTamer\updates\state.json`.
//!
//! It keeps the per-channel anti-replay high-water marks (ADR 0009 §3) and the time of the last
//! completed check. A missing file is a first run. A file that cannot be read back fails closed:
//! the marks are never silently reset, because a reset would let a replayed older manifest pass.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::manifest::{Channel, Manifest, State, UpdateError, valid_sha256, valid_timestamp};
use super::semver::SemVer;
use super::source_package::{self, ExpectedSourceIdentity};
use crate::clock::{Clock, SystemClock};
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::quit::Outcome;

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

/// A build recorded as `previous` in `updates\state.json` (ADR 0025 §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredBuildRef {
    pub(crate) version: String,
    pub(crate) label: String,
    pub(crate) channel: String,
}

impl StoredBuildRef {
    fn is_valid(&self) -> bool {
        SemVer::parse(&self.version).is_some()
            && !self.label.is_empty()
            && matches!(self.channel.as_str(), "stable" | "dev")
    }
}

/// How the stop ended when it was not clean, with the field names of a quit reply. Kept as text,
/// so that an older build can still read a word that a later one adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredQuitOutcome {
    pub(crate) restoration: String,
    pub(crate) unresolved_records: u64,
    pub(crate) workers_in_flight: u64,
    pub(crate) ui_exited: bool,
}

impl StoredQuitOutcome {
    pub(crate) fn from_outcome(outcome: Outcome) -> Option<Self> {
        serde_json::to_value(outcome)
            .and_then(serde_json::from_value)
            .ok()
    }
}

/// A snake_case word that a program compares, never a sentence or a path.
fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Persisted result of the most recent source install attempt (ADR 0044 §1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredSourceInstallResult {
    pub(crate) outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<String>,
    pub(crate) commit: String,
    pub(crate) source_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) package_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<String>,
    /// Present only with the reason `restoration_not_clean` (ADR 0044 §4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) quit_outcome: Option<StoredQuitOutcome>,
    pub(crate) completed_at_utc: String,
}

impl StoredSourceInstallResult {
    /// A refusal that ends now. `package` is the version and the digest, once both are known.
    pub(crate) fn refused(
        expected: &ExpectedSourceIdentity,
        package: Option<(&str, &str)>,
        error: UpdateError,
        reason: Option<&str>,
    ) -> Self {
        let now = SystemClock::new().now_utc_rfc3339();
        Self {
            outcome: "refused".to_owned(),
            version: package.map(|(version, _)| version.to_owned()),
            commit: expected.commit.clone(),
            source_digest: expected.source_digest.clone(),
            package_digest: package.map(|(_, digest)| digest.to_owned()),
            error_code: Some(error.code().to_owned()),
            reason: reason.map(str::to_owned),
            quit_outcome: None,
            completed_at_utc: format!("{}Z", &now[..19]),
        }
    }

    fn is_valid(&self) -> bool {
        let outcome_ok = matches!(
            self.outcome.as_str(),
            "committed" | "rolled_back" | "failed" | "refused"
        );
        let identities_present =
            self.outcome == "refused" || (self.version.is_some() && self.package_digest.is_some());
        let version_ok = self
            .version
            .as_deref()
            .is_none_or(|version| SemVer::parse(version).is_some());
        let package_digest_ok = self.package_digest.as_deref().is_none_or(valid_sha256);
        let reason_ok = self.reason.as_deref().is_none_or(is_token);
        let quit_outcome_ok = self
            .quit_outcome
            .as_ref()
            .is_none_or(|quit| is_token(&quit.restoration));
        outcome_ok
            && identities_present
            && version_ok
            && source_package::valid_sha40(&self.commit)
            && valid_sha256(&self.source_digest)
            && package_digest_ok
            && self
                .error_code
                .as_deref()
                .is_none_or(|code| !code.is_empty())
            && reason_ok
            && quit_outcome_ok
            && valid_timestamp(&self.completed_at_utc)
    }
}

/// Fields that a later schema 1 build adds are ignored, so an older build can still read the
/// file after a downgrade.
#[derive(Debug, Serialize, Deserialize)]
struct StoredState {
    schema_version: u32,
    #[serde(deserialize_with = "present")]
    last_checked_at_utc: Option<String>,
    channels: Channels,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<StoredBuildRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed_auto_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed_source_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_source_install: Option<StoredSourceInstallResult>,
}

/// What `state.json` holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct PersistedState {
    pub(crate) last_checked_at_utc: Option<String>,
    stable: State,
    dev: State,
    /// The build that ran immediately before the current one (ADR 0025 §3).
    pub(crate) previous: Option<StoredBuildRef>,
    /// Target version whose startup check failed and rolled back, suppressing auto-apply retry
    /// loops (ADR 0009 §3 step 5).
    pub(crate) failed_auto_version: Option<String>,
    /// Source package digest (`manifest.json` SHA-256) whose first start failed and rolled back
    /// (ADR 0044 §1). Keyed by digest so other local builds sharing the same version are never
    /// blocked.
    pub(crate) failed_source_digest: Option<String>,
    /// Readable result of the most recent source install attempt (ADR 0044 §1).
    pub(crate) last_source_install: Option<StoredSourceInstallResult>,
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
            && self.previous.as_ref().is_none_or(StoredBuildRef::is_valid)
            && self
                .failed_auto_version
                .as_deref()
                .is_none_or(|version| SemVer::parse(version).is_some())
            && self
                .failed_source_digest
                .as_deref()
                .is_none_or(valid_sha256)
            && self
                .last_source_install
                .as_ref()
                .is_none_or(StoredSourceInstallResult::is_valid)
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
            previous: stored.previous,
            failed_auto_version: stored.failed_auto_version,
            failed_source_digest: stored.failed_source_digest,
            last_source_install: stored.last_source_install,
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
            previous: self.previous.clone(),
            failed_auto_version: self.failed_auto_version.clone(),
            failed_source_digest: self.failed_source_digest.clone(),
            last_source_install: self.last_source_install.clone(),
        };
        let mut text =
            serde_json::to_string_pretty(&stored).expect("updater state always serializes");
        text.push('\n');
        text
    }
}

/// Records a source install result and keeps everything else in `state.json`. The caller holds
/// `staging.lock` and `update.lock`, so this never takes them: a second `begin_mutation` would
/// fail. Best effort, as the answer does not depend on it.
pub(crate) fn save_source_result(data_dir: &Path, result: &StoredSourceInstallResult) {
    let path = state_path(data_dir);
    if let Ok(mut persisted) = load(&path) {
        persisted.last_source_install = Some(result.clone());
        let _ = save(&path, &persisted);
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

    #[test]
    fn round_trips_previous_and_failed_auto_version_and_rejects_malformed() {
        let dir = TempDir::new("extended");
        let path = state_path(&dir.0);
        let mut state = sample();
        state.previous = Some(StoredBuildRef {
            version: "0.1.0-dev.5+abc1234".into(),
            label: "v0.1.0-dev.5".into(),
            channel: "dev".into(),
        });
        state.failed_auto_version = Some("0.1.0-dev.7+0123456".into());
        save(&path, &state).unwrap();
        assert_eq!(load(&path).unwrap(), state);

        let mut bad_prev = sample();
        bad_prev.previous = Some(StoredBuildRef {
            version: "not-semver".into(),
            label: "v".into(),
            channel: "dev".into(),
        });
        assert!(matches!(save(&path, &bad_prev), Err(StoreError::Malformed)));

        let mut bad_chan = sample();
        bad_chan.previous = Some(StoredBuildRef {
            version: "0.1.0".into(),
            label: "v0.1.0".into(),
            channel: "local".into(),
        });
        assert!(matches!(save(&path, &bad_chan), Err(StoreError::Malformed)));

        let mut bad_failed = sample();
        bad_failed.failed_auto_version = Some("bad".into());
        assert!(matches!(
            save(&path, &bad_failed),
            Err(StoreError::Malformed)
        ));
    }

    #[test]
    fn round_trips_source_install_fields_and_rejects_malformed() {
        let dir = TempDir::new("source-fields");
        let path = state_path(&dir.0);
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let digest = "a".repeat(64);
        let pkg = "b".repeat(64);
        let mut state = sample();
        state.failed_source_digest = Some(pkg.clone());
        state.last_source_install = Some(StoredSourceInstallResult {
            outcome: "rolled_back".into(),
            version: Some("0.1.0-local".into()),
            commit: commit.into(),
            source_digest: digest.clone(),
            package_digest: Some(pkg.clone()),
            error_code: Some("update_rollback_triggered".into()),
            reason: None,
            quit_outcome: None,
            completed_at_utc: "2026-12-26T22:00:00Z".into(),
        });
        save(&path, &state).unwrap();
        assert_eq!(load(&path).unwrap(), state);

        // Early refusals may omit version and package_digest and carry a structured reason.
        let mut early_refusal = sample();
        early_refusal.last_source_install = Some(StoredSourceInstallResult {
            outcome: "refused".into(),
            version: None,
            commit: commit.into(),
            source_digest: digest.clone(),
            package_digest: None,
            error_code: Some("update_archive_invalid".into()),
            reason: Some("unsupported_source_install".into()),
            quit_outcome: None,
            completed_at_utc: "2026-12-26T22:05:00Z".into(),
        });
        save(&path, &early_refusal).unwrap();
        assert_eq!(load(&path).unwrap(), early_refusal);

        // A stop that was not clean says how it ended. An older file has no such field.
        let mut not_clean = early_refusal.clone();
        let last = not_clean.last_source_install.as_mut().unwrap();
        last.reason = Some("restoration_not_clean".into());
        last.quit_outcome = StoredQuitOutcome::from_outcome(Outcome {
            restoration: crate::quit::Restoration::RestoredUnverified,
            unresolved_records: 2,
            workers_in_flight: 1,
            ui_exited: false,
        });
        assert_eq!(
            last.quit_outcome,
            Some(StoredQuitOutcome {
                restoration: "restored_unverified".into(),
                unresolved_records: 2,
                workers_in_flight: 1,
                ui_exited: false,
            })
        );
        save(&path, &not_clean).unwrap();
        assert_eq!(load(&path).unwrap(), not_clean);
        let mut bad_stop = not_clean;
        let last = bad_stop.last_source_install.as_mut().unwrap();
        last.quit_outcome.as_mut().unwrap().restoration = "Not A Token".into();
        assert!(matches!(save(&path, &bad_stop), Err(StoreError::Malformed)));

        let mut bad_non_refusal = state.clone();
        bad_non_refusal
            .last_source_install
            .as_mut()
            .unwrap()
            .version = None;
        assert!(matches!(
            save(&path, &bad_non_refusal),
            Err(StoreError::Malformed)
        ));

        let mut bad_reason = state.clone();
        bad_reason.last_source_install.as_mut().unwrap().reason = Some("Bad-Reason".into());
        assert!(matches!(
            save(&path, &bad_reason),
            Err(StoreError::Malformed)
        ));

        let mut bad_digest = sample();
        bad_digest.failed_source_digest = Some("short".into());
        assert!(matches!(
            save(&path, &bad_digest),
            Err(StoreError::Malformed)
        ));

        let mut bad_outcome = state.clone();
        bad_outcome.last_source_install.as_mut().unwrap().outcome = "unknown".into();
        assert!(matches!(
            save(&path, &bad_outcome),
            Err(StoreError::Malformed)
        ));

        let mut bad_commit = state;
        bad_commit.last_source_install.as_mut().unwrap().commit = "012345".into();
        assert!(matches!(
            save(&path, &bad_commit),
            Err(StoreError::Malformed)
        ));
    }
}
