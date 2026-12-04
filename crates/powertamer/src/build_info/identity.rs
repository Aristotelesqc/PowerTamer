//! Build identity rules shared by the build script and the version tests.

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
    ) -> Result<Self, &'static str> {
        let dirty = git.is_some_and(|git| git.dirty);
        if let Some(tag) = release_tag {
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
                channel: "stable",
                dirty,
            });
        }

        let suffix = if dirty { "+dirty" } else { "" };
        Ok(Self {
            semver: format!("{version}-local{suffix}"),
            label: format!("v{version}-local"),
            channel: "local",
            dirty,
        })
    }
}
