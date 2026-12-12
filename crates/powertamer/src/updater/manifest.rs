use super::semver::SemVer;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use std::collections::HashSet;

/// Language-neutral failure codes. Every failure leaves installed binaries and configuration
/// untouched (ADR 0009 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateError {
    SignatureInvalid,
    RollbackBlocked,
    /// Malformed manifest, or a channel, architecture, schema, floor or ceiling mismatch.
    ArchiveInvalid,
}

impl UpdateError {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::SignatureInvalid => "update_signature_invalid",
            Self::RollbackBlocked => "update_rollback_blocked",
            Self::ArchiveInvalid => "update_archive_invalid",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Channel {
    Stable,
    Dev,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    pub(crate) schema_version: u32,
    pub(crate) channel: Channel,
    pub(crate) arch: String,
    pub(crate) version: String,
    pub(crate) label: String,
    pub(crate) published_at_utc: String,
    pub(crate) archive: Archive,
    pub(crate) files: Vec<File>,
    pub(crate) min_supported_upgrade_from: String,
    pub(crate) elevated_helper_protocol_version: u32,
    pub(crate) schema_ceilings: SchemaCeilings,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Archive {
    pub(crate) filename: String,
    pub(crate) url: String,
    pub(crate) size_bytes: u64,
    pub(crate) sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct File {
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SchemaCeilings {
    pub(crate) config: u32,
    pub(crate) journal: u32,
}

/// Verifies the detached Minisign signature against the compiled-in key list. Must succeed
/// before any manifest field is read.
pub(crate) fn verify_signature(
    manifest: &[u8],
    signature: &str,
    trusted_keys: &[&str],
) -> Result<(), UpdateError> {
    let signature = Signature::decode(signature).map_err(|_| UpdateError::SignatureInvalid)?;
    for key in trusted_keys {
        let Ok(key) = PublicKey::from_base64(key) else {
            continue;
        };
        // Pre-hashed signatures only: legacy Ed25519 signatures are refused.
        if key.verify(manifest, &signature, false).is_ok() {
            return Ok(());
        }
    }
    Err(UpdateError::SignatureInvalid)
}

/// Verifies the signature, then parses and structurally validates the manifest for `channel`.
pub(crate) fn parse_verified(
    manifest: &[u8],
    signature: &str,
    trusted_keys: &[&str],
    channel: Channel,
) -> Result<Manifest, UpdateError> {
    verify_signature(manifest, signature, trusted_keys)?;
    let parsed: Manifest =
        serde_json::from_slice(manifest).map_err(|_| UpdateError::ArchiveInvalid)?;
    parsed.validate(channel)?;
    Ok(parsed)
}

impl Manifest {
    pub(crate) fn semver(&self) -> Option<SemVer> {
        SemVer::parse(&self.version)
    }

    fn validate(&self, channel: Channel) -> Result<(), UpdateError> {
        let ok = self.schema_version == 1
            && self.channel == channel
            && self.arch == "x64"
            && SemVer::parse(&self.version).is_some()
            && SemVer::parse(&self.min_supported_upgrade_from).is_some()
            && !self.label.is_empty()
            && valid_timestamp(&self.published_at_utc)
            && valid_file_name(&self.archive.filename)
            && self.archive.url.starts_with("https://")
            && self.archive.size_bytes > 0
            && valid_sha256(&self.archive.sha256)
            && !self.files.is_empty()
            && self.files_are_safe();
        if ok {
            Ok(())
        } else {
            Err(UpdateError::ArchiveInvalid)
        }
    }

    fn files_are_safe(&self) -> bool {
        let mut seen = HashSet::new();
        self.files.iter().all(|file| {
            valid_relative_path(&file.path)
                && valid_sha256(&file.sha256)
                && seen.insert(file.path.to_ascii_lowercase())
        })
    }
}

fn valid_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn valid_file_name(text: &str) -> bool {
    !text.is_empty() && valid_relative_path(text) && !text.contains('/')
}

/// Rejects rooted paths, drive or stream colons, backslashes, empty, `.` and `..` segments.
fn valid_relative_path(text: &str) -> bool {
    !text.is_empty()
        && !text.contains(['\\', ':', '\0'])
        && text
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && !part.ends_with('.'))
}

/// Strict `YYYY-MM-DDTHH:MM:SSZ`, so string order equals time order.
fn valid_timestamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 20
        && bytes.iter().enumerate().all(|(i, &b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        })
        && ("01".."13").contains(&&text[5..7])
        && ("01".."32").contains(&&text[8..10])
        && &text[11..13] < "24"
        && &text[14..16] < "60"
        && &text[17..19] < "61"
}

/// Persisted per-channel anti-replay state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) highest_accepted_version: Option<String>,
    pub(crate) highest_published_at_utc: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    UpToDate,
    Available,
}

/// Decides whether a verified manifest is an acceptable upgrade (ADR 0009 §3).
///
/// `confirmed_channel_switch` waives only the "not older than the running build" check, for an
/// explicit `Dev -> Stable` switch. It never waives the high-water marks, `stable_base_floor`
/// or schema ceilings.
pub(crate) fn decide(
    manifest: &Manifest,
    running: &SemVer,
    state: &State,
    stable_base_floor: &SemVer,
    supported_ceilings: (u32, u32),
    confirmed_channel_switch: bool,
) -> Result<Decision, UpdateError> {
    let candidate = manifest.semver().ok_or(UpdateError::ArchiveInvalid)?;
    let floor =
        SemVer::parse(&manifest.min_supported_upgrade_from).ok_or(UpdateError::ArchiveInvalid)?;
    if running < &floor {
        return Err(UpdateError::ArchiveInvalid);
    }
    if manifest.schema_ceilings.config > supported_ceilings.0
        || manifest.schema_ceilings.journal > supported_ceilings.1
    {
        return Err(UpdateError::ArchiveInvalid);
    }
    if manifest.channel == Channel::Stable && &candidate < stable_base_floor {
        return Err(UpdateError::RollbackBlocked);
    }
    if let Some(high) = state.highest_accepted_version.as_deref() {
        let high = SemVer::parse(high).ok_or(UpdateError::ArchiveInvalid)?;
        if candidate < high {
            return Err(UpdateError::RollbackBlocked);
        }
    }
    if let Some(high) = state.highest_published_at_utc.as_deref()
        && manifest.published_at_utc.as_str() < high
    {
        return Err(UpdateError::RollbackBlocked);
    }
    if &candidate < running && !confirmed_channel_switch {
        return Err(UpdateError::RollbackBlocked);
    }
    if &candidate > running || (confirmed_channel_switch && candidate != *running) {
        Ok(Decision::Available)
    } else {
        Ok(Decision::UpToDate)
    }
}

/// The three user-facing modes of ADR 0025 §1, mapped onto the ADR 0009 §3 policies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateMode {
    Automatic,
    Ask,
    Manual,
}

impl UpdateMode {
    pub(crate) fn policy(self) -> &'static str {
        match self {
            Self::Automatic => "auto_stage_and_apply",
            Self::Ask => "download_and_prompt",
            Self::Manual => "disabled",
        }
    }
}

/// Accepts an explicit, user-confirmed move to an older build (ADR 0025 §3).
///
/// Only the running-build check and the high-water marks are waived, and only for this target.
/// Signature and shape checks happened in [`parse_verified`]. The `stable_base_floor` and the
/// schema ceilings against the data already on disk are never waived, so an older build that
/// cannot read the config or journal is refused and nothing is converted.
pub(crate) fn decide_downgrade(
    manifest: &Manifest,
    running: &SemVer,
    stable_base_floor: &SemVer,
    on_disk_schemas: (u32, u32),
    user_confirmed: bool,
) -> Result<(), UpdateError> {
    if !user_confirmed {
        return Err(UpdateError::RollbackBlocked);
    }
    let candidate = manifest.semver().ok_or(UpdateError::ArchiveInvalid)?;
    if &candidate >= running {
        return Err(UpdateError::ArchiveInvalid);
    }
    if manifest.channel == Channel::Stable && &candidate < stable_base_floor {
        return Err(UpdateError::RollbackBlocked);
    }
    if manifest.schema_ceilings.config < on_disk_schemas.0
        || manifest.schema_ceilings.journal < on_disk_schemas.1
    {
        return Err(UpdateError::ArchiveInvalid);
    }
    Ok(())
}

/// Picks the retained build that ran before the current one, for the single "revert to
/// previous version" action. `previous` is the exact version string from the local install
/// record; `None` is returned when that build is not among the verified retained manifests.
pub(crate) fn revert_target<'a>(
    previous: Option<&str>,
    retained: &'a [Manifest],
) -> Option<&'a Manifest> {
    let previous = previous?;
    retained
        .iter()
        .find(|manifest| manifest.version == previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    const SIG: &str = "untrusted comment: signature from minisign secret key
RUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=
trusted comment: timestamp:1633700835\tfile:test\tprehashed
wLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";
    const OTHER_KEY: &str = "RWQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn signature_must_match_a_trusted_key_and_the_bytes() {
        assert_eq!(verify_signature(b"test", SIG, &[KEY]), Ok(()));
        assert_eq!(verify_signature(b"test", SIG, &[OTHER_KEY, KEY]), Ok(()));
        for (bytes, keys) in [
            (&b"tampered"[..], &[KEY][..]),
            (b"test", &[OTHER_KEY][..]),
            (b"test", &[][..]),
        ] {
            assert_eq!(
                verify_signature(bytes, SIG, keys),
                Err(UpdateError::SignatureInvalid)
            );
        }
        assert_eq!(
            verify_signature(b"test", "garbage", &[KEY]),
            Err(UpdateError::SignatureInvalid)
        );
    }

    fn json(channel: &str, version: &str) -> String {
        format!(
            r#"{{"schema_version":1,"channel":"{channel}","arch":"x64","version":"{version}",
"label":"v0.1.0-dev.5","published_at_utc":"2026-12-12T00:00:00Z",
"archive":{{"filename":"powertamer-x64.zip","url":"https://github.com/x/y/releases/download/t/powertamer-x64.zip","size_bytes":10,"sha256":"{h}"}},
"files":[{{"path":"powertamer.exe","size_bytes":5,"sha256":"{h}"}},{{"path":"powertamer-ui.exe","size_bytes":5,"sha256":"{h}"}}],
"min_supported_upgrade_from":"0.1.0-dev.1","elevated_helper_protocol_version":1,
"schema_ceilings":{{"config":1,"journal":1}}}}"#,
            h = "a".repeat(64)
        )
    }

    fn parse(text: &str, channel: Channel) -> Result<Manifest, UpdateError> {
        let manifest: Manifest =
            serde_json::from_str(text).map_err(|_| UpdateError::ArchiveInvalid)?;
        manifest.validate(channel).map(|()| manifest)
    }

    #[test]
    fn accepts_a_well_formed_manifest_for_its_channel_only() {
        assert!(parse(&json("dev", "0.1.0-dev.5+abc1234"), Channel::Dev).is_ok());
        assert_eq!(
            parse(&json("dev", "0.1.0-dev.5+abc1234"), Channel::Stable).err(),
            Some(UpdateError::ArchiveInvalid)
        );
    }

    #[test]
    fn rejects_unsafe_or_malformed_manifests() {
        let good = json("dev", "0.1.0-dev.5+abc1234");
        for bad in [
            good.replace("\"x64\"", "\"arm64\""),
            good.replace("\"schema_version\":1", "\"schema_version\":2"),
            good.replace("powertamer.exe", "../powertamer.exe"),
            good.replace("powertamer.exe", "C:/powertamer.exe"),
            good.replace("powertamer.exe", "powertamer.exe:stream"),
            good.replace("powertamer-ui.exe", "POWERTAMER.EXE"),
            good.replace("https://", "http://"),
            good.replace("2026-12-12T00:00:00Z", "2026-12-12 00:00:00"),
            good.replace(&"a".repeat(64), &"A".repeat(64)),
            good.replace("\"label\"", "\"extra\":1,\"label\""),
            good.replace("0.1.0-dev.5+abc1234", "not-a-version"),
        ] {
            assert_eq!(
                parse(&bad, Channel::Dev).err(),
                Some(UpdateError::ArchiveInvalid),
                "{bad}"
            );
        }
    }

    fn manifest(channel: &str, version: &str) -> Manifest {
        let channel_enum = if channel == "stable" {
            Channel::Stable
        } else {
            Channel::Dev
        };
        parse(&json(channel, version), channel_enum).unwrap()
    }

    fn sv(text: &str) -> SemVer {
        SemVer::parse(text).unwrap()
    }

    fn run(
        manifest: &Manifest,
        running: &str,
        state: &State,
        switch: bool,
    ) -> Result<Decision, UpdateError> {
        decide(manifest, &sv(running), state, &sv("0.1.0"), (1, 1), switch)
    }

    #[test]
    fn offers_newer_builds_and_ignores_the_same_one() {
        let m = manifest("dev", "0.1.0-dev.5+abc1234");
        let none = State::default();
        assert_eq!(
            run(&m, "0.1.0-dev.4+aaaaaaa", &none, false),
            Ok(Decision::Available)
        );
        assert_eq!(
            run(&m, "0.1.0-dev.5+bbbbbbb", &none, false),
            Ok(Decision::UpToDate)
        );
    }

    #[test]
    fn blocks_rollback_and_replay() {
        let m = manifest("dev", "0.1.0-dev.5+abc1234");
        assert_eq!(
            run(&m, "0.1.0-dev.9+aaaaaaa", &State::default(), false),
            Err(UpdateError::RollbackBlocked)
        );
        let high_version = State {
            highest_accepted_version: Some("0.1.0-dev.7".into()),
            ..State::default()
        };
        assert_eq!(
            run(&m, "0.1.0-dev.4+aaaaaaa", &high_version, false),
            Err(UpdateError::RollbackBlocked)
        );
        let later = State {
            highest_published_at_utc: Some("2026-12-13T00:00:00Z".into()),
            ..State::default()
        };
        assert_eq!(
            run(&m, "0.1.0-dev.4+aaaaaaa", &later, false),
            Err(UpdateError::RollbackBlocked)
        );
    }

    #[test]
    fn enforces_floor_and_schema_ceilings() {
        let m = manifest("dev", "0.1.0-dev.5+abc1234");
        assert_eq!(
            run(&m, "0.0.9", &State::default(), false),
            Err(UpdateError::ArchiveInvalid)
        );
        assert_eq!(
            decide(
                &m,
                &sv("0.1.0-dev.4"),
                &State::default(),
                &sv("0.1.0"),
                (0, 1),
                false
            ),
            Err(UpdateError::ArchiveInvalid)
        );
    }

    #[test]
    fn confirmed_switch_to_stable_waives_only_the_running_build_check() {
        let stable = manifest("stable", "0.1.0");
        assert_eq!(
            run(&stable, "0.2.0-dev.3+aaaaaaa", &State::default(), false),
            Err(UpdateError::RollbackBlocked)
        );
        assert_eq!(
            run(&stable, "0.2.0-dev.3+aaaaaaa", &State::default(), true),
            Ok(Decision::Available)
        );
        let high = State {
            highest_accepted_version: Some("0.2.0".into()),
            ..State::default()
        };
        assert_eq!(
            run(&stable, "0.2.0-dev.3+aaaaaaa", &high, true),
            Err(UpdateError::RollbackBlocked)
        );
        let below_base = manifest("stable", "0.1.0");
        assert_eq!(
            decide(
                &below_base,
                &sv("0.2.0-dev.3"),
                &State::default(),
                &sv("0.1.5"),
                (1, 1),
                true
            ),
            Err(UpdateError::RollbackBlocked)
        );
    }

    #[test]
    fn downgrade_needs_confirmation_an_older_target_and_readable_data() {
        let older = manifest("dev", "0.1.0-dev.5+abc1234");
        let running = sv("0.1.0-dev.9+ccccccc");
        let floor = sv("0.1.0");
        assert_eq!(
            decide_downgrade(&older, &running, &floor, (1, 1), true),
            Ok(())
        );
        assert_eq!(
            decide_downgrade(&older, &running, &floor, (1, 1), false),
            Err(UpdateError::RollbackBlocked)
        );
        assert_eq!(
            decide_downgrade(&older, &sv("0.1.0-dev.5+zzzzzzz"), &floor, (1, 1), true),
            Err(UpdateError::ArchiveInvalid)
        );
        // On-disk journal schema 2 is newer than this build's ceiling of 1.
        assert_eq!(
            decide_downgrade(&older, &running, &floor, (1, 2), true),
            Err(UpdateError::ArchiveInvalid)
        );
    }

    #[test]
    fn downgrade_never_goes_below_the_stable_floor() {
        let stable = manifest("stable", "0.1.0");
        assert_eq!(
            decide_downgrade(&stable, &sv("0.3.0"), &sv("0.2.0"), (1, 1), true),
            Err(UpdateError::RollbackBlocked)
        );
    }

    #[test]
    fn revert_target_is_the_exact_previous_build_if_retained() {
        let retained = [
            manifest("dev", "0.1.0-dev.5+abc1234"),
            manifest("dev", "0.1.0-dev.6+def5678"),
        ];
        assert_eq!(
            revert_target(Some("0.1.0-dev.5+abc1234"), &retained).map(|m| m.version.as_str()),
            Some("0.1.0-dev.5+abc1234")
        );
        assert!(revert_target(Some("0.1.0-dev.4+0000000"), &retained).is_none());
        assert!(revert_target(None, &retained).is_none());
    }

    #[test]
    fn modes_map_to_the_adr_0009_policies() {
        assert_eq!(UpdateMode::Automatic.policy(), "auto_stage_and_apply");
        assert_eq!(UpdateMode::Ask.policy(), "download_and_prompt");
        assert_eq!(UpdateMode::Manual.policy(), "disabled");
    }
}
