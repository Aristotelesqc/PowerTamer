//! Compile-time build identity for the version command (ADR 0009).

#[cfg(test)]
mod identity;

#[allow(dead_code, reason = "Available for future build identity consumers")]
struct BuildInfo {
    semver: &'static str,
    label: &'static str,
    channel: &'static str,
    commit_sha: Option<&'static str>,
    commit_sha7: Option<&'static str>,
    merge_count: Option<&'static str>,
    dirty: &'static str,
    build_epoch: Option<&'static str>,
}

#[used]
#[cfg_attr(target_env = "msvc", unsafe(no_mangle))]
static POWERTAMER_BUILD_INFO: BuildInfo = BuildInfo {
    semver: env!("POWERTAMER_SEMVER"),
    label: env!("POWERTAMER_BUILD_LABEL"),
    channel: env!("POWERTAMER_BUILD_CHANNEL"),
    commit_sha: option_env!("POWERTAMER_COMMIT_SHA"),
    commit_sha7: option_env!("POWERTAMER_COMMIT_SHA7"),
    merge_count: option_env!("POWERTAMER_MERGE_COUNT"),
    dirty: env!("POWERTAMER_DIRTY"),
    build_epoch: option_env!("POWERTAMER_BUILD_EPOCH"),
};

pub(crate) fn version_line() -> String {
    let build = &POWERTAMER_BUILD_INFO;
    format_version(build.semver, build.label, build.channel)
}

/// Short build identity for the tray tooltip, such as `0.1.0-dev.134 (9465784)`.
pub(crate) fn tray_identity() -> String {
    let build = &POWERTAMER_BUILD_INFO;
    format_tray_identity(build.semver, build.commit_sha7)
}

fn format_tray_identity(semver: &str, commit_sha7: Option<&str>) -> String {
    let Some(commit) = commit_sha7 else {
        return semver.to_owned();
    };
    // Dev builds already carry the commit as SemVer build metadata; show it once.
    let base = semver
        .strip_suffix(commit)
        .and_then(|rest| rest.strip_suffix('+'))
        .unwrap_or(semver);
    format!("{base} ({commit})")
}

pub(crate) fn channel() -> &'static str {
    POWERTAMER_BUILD_INFO.channel
}

/// The SemVer string of this build, such as `0.1.0-dev.134+9465784`.
pub(crate) fn semver() -> &'static str {
    POWERTAMER_BUILD_INFO.semver
}

/// The build's display label, such as `v0.1.0-dev.42` (ADR 0009 §1).
pub(crate) fn label() -> &'static str {
    POWERTAMER_BUILD_INFO.label
}

/// The full 40-character lowercase Git commit SHA compiled into this build, if known.
pub(crate) fn commit_sha() -> Option<&'static str> {
    POWERTAMER_BUILD_INFO.commit_sha
}

fn format_version(semver: &str, label: &str, channel: &str) -> String {
    format!("powertamer {semver} ({label}, {channel})")
}

#[cfg(test)]
mod tests {
    use super::{format_version, identity::*};

    #[test]
    fn tray_identity_shows_the_commit_once() {
        use super::format_tray_identity as f;
        assert_eq!(
            f("0.1.0-dev.134+9465784", Some("9465784")),
            "0.1.0-dev.134 (9465784)"
        );
        assert_eq!(f("0.1.0", Some("9465784")), "0.1.0 (9465784)");
        assert_eq!(
            f("0.1.0-local+dirty", Some("9465784")),
            "0.1.0-local+dirty (9465784)"
        );
        assert_eq!(f("0.1.0-local", None), "0.1.0-local");
    }

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567\n1234567890\n";

    #[test]
    fn release_and_local_version_lines_match_the_adr() {
        let clean = GitIdentity::from_git(COMMIT, Some("42"), false).unwrap();
        let dirty = GitIdentity::from_git(COMMIT, Some("42"), true).unwrap();
        for (tag, git, expected) in [
            (
                Some("v0.1.0"),
                Some(&clean),
                "powertamer 0.1.0 (v0.1.0, stable)",
            ),
            (
                None,
                Some(&clean),
                "powertamer 0.1.0-local (v0.1.0-local, local)",
            ),
            (
                None,
                Some(&dirty),
                "powertamer 0.1.0-local+dirty (v0.1.0-local, local)",
            ),
            (None, None, "powertamer 0.1.0-local (v0.1.0-local, local)"),
        ] {
            let version = VersionIdentity::resolve("0.1.0", tag, git, None).unwrap();
            assert_eq!(
                format_version(&version.semver, &version.label, version.channel),
                expected
            );
            assert_eq!(version.dirty, git.is_some_and(|git| git.dirty));
        }
    }

    #[test]
    fn git_metadata_uses_the_commit_epoch_and_first_parent_count() {
        let first = GitIdentity::from_git(COMMIT, Some("42\n"), false).unwrap();
        let rebuild = GitIdentity::from_git(COMMIT, Some("42\n"), false).unwrap();
        assert_eq!(first, rebuild);
        assert_eq!(first.epoch, 1_234_567_890);
        assert_eq!(first.merge_count, Some(42));
        assert_eq!(&first.sha[..7], "0123456");
        let shallow = GitIdentity::from_git(COMMIT, None, false).unwrap();
        assert_eq!(shallow.epoch, first.epoch);
        assert_eq!(shallow.merge_count, None);
    }

    #[test]
    fn a_sealed_source_copy_takes_a_whole_identity_or_none() {
        let input = |value: &str| Some(value.to_owned());
        let commit = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            GitIdentity::from_source_inputs([None, None, None]),
            Ok(None)
        );
        assert_eq!(
            GitIdentity::from_source_inputs([input(commit), input("1234567890"), input("42")]),
            Ok(GitIdentity::from_git(COMMIT, Some("42"), false))
        );
        for inputs in [
            [input(commit), None, None],
            [input(commit), input("1234567890"), None],
            [None, input("1234567890"), input("42")],
            [input(""), input("1234567890"), input("42")],
            [input("0123456"), input("1234567890"), input("42")],
            [input(commit), input("today"), input("42")],
            [input(commit), input("1234567890"), input("")],
        ] {
            assert!(
                GitIdentity::from_source_inputs(inputs.clone()).is_err(),
                "{inputs:?}"
            );
        }
    }

    #[test]
    fn release_requires_a_matching_tag_and_complete_clean_git_metadata() {
        let clean = GitIdentity::from_git(COMMIT, Some("42"), false).unwrap();
        let dirty = GitIdentity::from_git(COMMIT, Some("42"), true).unwrap();
        let shallow = GitIdentity::from_git(COMMIT, None, false).unwrap();
        for (tag, git) in [
            ("v0.1.1", Some(&clean)),
            ("v0.1.0", Some(&dirty)),
            ("v0.1.0", Some(&shallow)),
            ("v0.1.0", None),
        ] {
            assert!(VersionIdentity::resolve("0.1.0", Some(tag), git, None).is_err());
        }
    }

    #[test]
    fn resolves_only_supported_channels_and_gates_mock() {
        let clean = GitIdentity::from_git(COMMIT, Some("42"), false).unwrap();
        for (channel, allows_mock) in [
            ("local", true),
            ("pr", true),
            ("dev", true),
            ("stable", false),
        ] {
            let version =
                VersionIdentity::resolve("0.1.0", None, Some(&clean), Some(channel)).unwrap();
            assert_eq!(version.channel, channel);
            assert_eq!(version.allows_mock(), allows_mock);
            let expected = if channel == "dev" {
                "0.1.0-dev.42+0123456"
            } else {
                "0.1.0-local"
            };
            assert_eq!(version.semver, expected);
        }
        let dev = VersionIdentity::resolve("0.1.0", None, Some(&clean), Some("dev")).unwrap();
        assert_eq!(dev.label, "v0.1.0-dev.42");
        let shallow = GitIdentity::from_git(COMMIT, None, false).unwrap();
        assert!(VersionIdentity::resolve("0.1.0", None, Some(&shallow), Some("dev")).is_err());
        assert!(VersionIdentity::resolve("0.1.0", None, None, Some("dev")).is_err());
        for channel in ["", "production", "Stable", "local "] {
            assert!(VersionIdentity::resolve("0.1.0", None, Some(&clean), Some(channel)).is_err());
        }
        assert!(VersionIdentity::resolve("0.1.0", None, None, Some("stable")).is_err());
    }

    #[test]
    fn dirty_checkouts_default_to_local_and_cannot_select_ci_channels() {
        let dirty = GitIdentity::from_git(COMMIT, Some("42"), true).unwrap();
        for channel in [None, Some("local")] {
            let version = VersionIdentity::resolve("0.1.0", None, Some(&dirty), channel).unwrap();
            assert_eq!(version.semver, "0.1.0-local+dirty");
            assert!(version.allows_mock());
        }
        for channel in ["pr", "dev", "stable"] {
            assert!(VersionIdentity::resolve("0.1.0", None, Some(&dirty), Some(channel)).is_err());
        }
    }

    #[test]
    fn tag_and_explicit_channel_must_agree() {
        let clean = GitIdentity::from_git(COMMIT, Some("42"), false).unwrap();
        for channel in ["local", "pr", "dev"] {
            assert!(
                VersionIdentity::resolve("0.1.0", Some("v0.1.0"), Some(&clean), Some(channel))
                    .is_err()
            );
        }
        let version =
            VersionIdentity::resolve("0.1.0", Some("v0.1.0"), Some(&clean), Some("stable"))
                .unwrap();
        assert_eq!(version.semver, "0.1.0");
        assert!(!version.allows_mock());
    }
}
