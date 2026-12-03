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

fn format_version(semver: &str, label: &str, channel: &str) -> String {
    format!("powertamer {semver} ({label}, {channel})")
}

#[cfg(test)]
mod tests {
    use super::{format_version, identity::*};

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
            let version = VersionIdentity::resolve("0.1.0", tag, git).unwrap();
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
            assert!(VersionIdentity::resolve("0.1.0", Some(tag), git).is_err());
        }
    }
}
