//! Build identity rules shared by the core, Tauri host and version tests.

#[derive(Debug, PartialEq, Eq)]
pub(super) struct GitIdentity {
    pub(super) sha: String,
    pub(super) epoch: i64,
    pub(super) merge_count: Option<u64>,
    pub(super) dirty: bool,
}

impl GitIdentity {
    pub(super) fn from_git(commit: &str, merge_count: Option<&str>, dirty: bool) -> Option<Self> {
        let (sha, epoch) = commit.trim_end().split_once('\n')?;
        let sha = sha.trim_end();
        if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            sha: sha.to_ascii_lowercase(),
            epoch: epoch.trim().parse().ok()?,
            merge_count: match merge_count {
                Some(count) => Some(count.trim().parse().ok()?),
                None => None,
            },
            dirty,
        })
    }

    /// The identity `pt-build` passes for a sealed source copy: commit, commit time and
    /// first-parent count. All three or none: a partial identity fails the build instead of being
    /// lost (ADR 0029 §2).
    pub(super) fn from_source_inputs(
        inputs: [Option<String>; 3],
    ) -> Result<Option<Self>, &'static str> {
        let [commit, epoch, merges] = match inputs {
            [None, None, None] => return Ok(None),
            [Some(commit), Some(epoch), Some(merges)] => [commit, epoch, merges],
            _ => return Err("the source identity is incomplete"),
        };
        Self::from_git(&format!("{commit}\n{epoch}"), Some(&merges), false)
            .map(Some)
            .ok_or("the source identity is malformed")
    }
}

pub(super) struct VersionIdentity {
    pub(super) semver: String,
    pub(super) label: String,
    pub(super) channel: &'static str,
    pub(super) dirty: bool,
}

impl VersionIdentity {
    pub(super) fn resolve(
        version: &str,
        release_tag: Option<&str>,
        git: Option<&GitIdentity>,
        channel: Option<&str>,
    ) -> Result<Self, &'static str> {
        let channel = match channel {
            None if release_tag.is_some() => "stable",
            None | Some("local") => "local",
            Some("pr") => "pr",
            Some("dev") => "dev",
            Some("stable") => "stable",
            Some(_) => return Err("unknown POWERTAMER_BUILD_CHANNEL"),
        };

        let dirty = git.is_some_and(|git| git.dirty);
        if let Some(tag) = release_tag {
            if channel != "stable" {
                return Err("POWERTAMER_RELEASE_TAG requires the stable build channel");
            }
            if tag.strip_prefix('v') != Some(version) {
                return Err("tag does not match the Cargo package version");
            }
            if !git.is_some_and(|git| git.merge_count.is_some()) {
                return Err("a Git checkout with full history is required");
            }
            if dirty {
                return Err("the working tree has tracked changes");
            }
            return Ok(Self {
                semver: version.to_owned(),
                label: tag.to_owned(),
                channel,
                dirty,
            });
        }

        if channel == "stable" && git.is_none() {
            return Err("the stable build channel requires Git metadata");
        }
        if channel != "local" && dirty {
            return Err("the working tree has tracked changes");
        }

        if channel == "dev" {
            // ADR 0021 §2: untagged CI builds of `dev` sort below the eventual release.
            let git = git.ok_or("the dev build channel requires Git metadata")?;
            let merges = git
                .merge_count
                .ok_or("the dev build channel requires full Git history")?;
            return Ok(Self {
                semver: format!("{version}-dev.{merges}+{}", &git.sha[..7]),
                label: format!("v{version}-dev.{merges}"),
                channel,
                dirty,
            });
        }

        let suffix = if dirty { "+dirty" } else { "" };
        Ok(Self {
            semver: format!("{version}-local{suffix}"),
            label: format!("v{version}-local"),
            channel,
            dirty,
        })
    }

    pub(super) fn allows_mock(&self) -> bool {
        matches!(self.channel, "local" | "pr" | "dev")
    }
}
