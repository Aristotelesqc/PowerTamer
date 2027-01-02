//! First step: seals a merged commit and says what a person approves. Runs no code of the commit.

use crate::cache::{Cache, failed};
use crate::git::{DEV_BRANCH, Git, Relation, format_utc_iso};
use crate::package::Compatibility;
use crate::recipe::Recipe;
use crate::source::Listing;
use crate::tools::Tools;
use crate::{BuildResult, Result, Target};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// The commit that this program was built from, unless its checkout had edits.
const OWN_COMMIT: Option<&str> = option_env!("PT_BUILD_COMMIT");

/// What `prepare` leaves for `compile`. It grants nothing: `compile` needs the approved values from
/// its caller, and checks all of this against them.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Prepared {
    pub(crate) source: Listing,
    pub(crate) recipe: Recipe,
}

/// Informational metadata about the target commit, excluded from `source_digest` and `recipe_digest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct CommitInfo {
    title: String,
    date: String,
}

/// What a person approves, before any code of the commit runs (ADR 0044 §2).
///
/// `commit_info`, `relation_to_installed`, `dev_commit` and `tool_behind_dev` are informational
/// fields for the person; none of them enters `source_digest` or `recipe_digest`.
#[derive(Serialize)]
struct Proposal<'a> {
    commit: &'a str,
    source_digest: String,
    recipe_digest: String,
    recipe: &'a Recipe,
    commit_info: CommitInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    relation_to_installed: Option<Relation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dev_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_behind_dev: Option<bool>,
}

/// Informational context resolved during `prepare` (excluded from digests).
struct Info {
    title: String,
    relation_to_installed: Option<Relation>,
    dev_commit: Option<String>,
    tool_behind_dev: Option<bool>,
}

/// Refuses to work for a tool whose code cannot be named.
pub(crate) fn own_commit() -> Result<&'static str> {
    OWN_COMMIT
        .ok_or_else(|| "this pt-build does not come from a clean checkout. Build it again.".into())
}

pub(crate) fn run(root: &Path, target: Target, installed: Option<&str>) -> BuildResult<String> {
    let tool_commit = own_commit()?;
    let cache = Cache::open(root)?;
    let tools = Tools::new(cache.root())?;
    let repository = std::env::current_dir().map_err(|error| error.to_string())?;
    let git = Git::new(&tools, &repository);
    prepare_from(&cache, &tools, &git, target, installed, tool_commit)
}

pub(crate) fn resolve_checked(
    git: &Git,
    target: Target,
    installed: Option<&str>,
    tool_commit: &str,
) -> BuildResult<(String, Option<Relation>, String, bool)> {
    git.require_full_history()?;
    git.fetch_merged_branches()?;
    // The tool runs with the person's rights, so it must be merged code too (ADR 0044 §1).
    git.require_merged(tool_commit, "pt-build itself")?;
    let dev_commit = git.resolve_commit(DEV_BRANCH)?;
    let commit = match target {
        Target::NewestDev => dev_commit.clone(),
        Target::Checkout => git.resolve_commit("HEAD")?,
        Target::Commit(sha) => sha,
    };
    git.require_merged(&commit, "commit")?;
    let relation_to_installed = installed
        .map(|installed_sha| git.relation(&commit, installed_sha))
        .transpose()?;
    let tool_behind_dev = git.is_strict_ancestor(tool_commit, &dev_commit)?;
    Ok((commit, relation_to_installed, dev_commit, tool_behind_dev))
}

fn prepare_from(
    cache: &Cache,
    tools: &Tools,
    git: &Git,
    target: Target,
    installed: Option<&str>,
    tool_commit: &str,
) -> BuildResult<String> {
    let (commit, relation_to_installed, dev_commit, tool_behind_dev) =
        resolve_checked(git, target, installed, tool_commit)?;
    let title = git.commit_title(&commit)?;
    let info = Info {
        title,
        relation_to_installed,
        dev_commit: Some(dev_commit),
        tool_behind_dev: Some(tool_behind_dev),
    };
    seal_with_info(cache, tools, git, &commit, tool_commit, info)
}

/// Everything after the check that the commit is merged.
#[cfg(test)]
pub(crate) fn seal(
    cache: &Cache,
    tools: &Tools,
    git: &Git,
    commit: &str,
    tool_commit: &str,
) -> BuildResult<String> {
    let title = git.commit_title(commit)?;
    seal_with_info(
        cache,
        tools,
        git,
        commit,
        tool_commit,
        Info {
            title,
            relation_to_installed: None,
            dev_commit: None,
            tool_behind_dev: None,
        },
    )
}

fn seal_with_info(
    cache: &Cache,
    tools: &Tools,
    git: &Git,
    commit: &str,
    tool_commit: &str,
    info: Info,
) -> BuildResult<String> {
    let identity = git.identity(commit)?;
    let date = format_utc_iso(identity.epoch);
    eprintln!("pt-build: commit {commit} ({date}) {}", info.title);
    if let Some(relation) = info.relation_to_installed {
        let label = match relation {
            Relation::Same => "same",
            Relation::Newer => "newer",
            Relation::Older => "older",
            Relation::Diverged => "on another line",
            Relation::Unknown => "unknown (installed commit not found in this checkout)",
        };
        eprintln!("pt-build: relative to installed: {label}");
    }
    if info.tool_behind_dev == Some(true)
        && let Some(dev_commit) = &info.dev_commit
    {
        eprintln!(
            "pt-build: pt-build ({tool_commit}) is behind dev ({dev_commit}). Update this checkout when convenient."
        );
    }
    cache.clear_build()?;
    eprintln!("pt-build: copying {commit}");
    let source = Listing::seal(git, commit, &cache.source())?;
    // Read again for the package. Here, a commit without it is refused before anyone approves it.
    Compatibility::read(&cache.source(), &source)?;
    let recipe = Recipe::resolve(
        tools,
        &cache.source(),
        &source,
        cache.root(),
        &identity,
        tool_commit,
    )?;
    let prepared = Prepared { source, recipe };
    write_json(&cache.prepared(), &prepared)?;
    let proposal = Proposal {
        commit,
        source_digest: prepared.source.digest()?,
        recipe_digest: prepared.recipe.digest()?,
        recipe: &prepared.recipe,
        commit_info: CommitInfo {
            title: info.title,
            date,
        },
        relation_to_installed: info.relation_to_installed,
        dev_commit: info.dev_commit,
        tool_behind_dev: info.tool_behind_dev,
    };
    Ok(to_json(&proposal)?)
}

pub(crate) fn to_json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string_pretty(value).map_err(|error| error.to_string())
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    fs::write(path, to_json(value)?).map_err(|error| failed("write", path, &error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repository;
    use crate::recipe::tests::sample;

    #[test]
    fn resolve_checked_supports_newest_dev_checkout_relation_and_tool_behind_dev() {
        let remote = Repository::new("prepare-remote");
        let base = remote.commit(&[("a", b"1")]);
        remote.git(&["branch", "dev", &base]);
        let second = remote.commit(&[("a", b"2")]);
        remote.git(&["branch", "-f", "dev", &second]);
        let bare = remote.dir.0.join("remote.git");
        remote.git(&[
            "clone",
            "--quiet",
            "--bare",
            remote.path().to_str().unwrap(),
            bare.to_str().unwrap(),
        ]);

        let client = Repository::new("prepare-client");
        client.git(&[
            "fetch",
            "--quiet",
            bare.to_str().unwrap(),
            "main:refs/heads/fetched",
        ]);
        client.git(&["checkout", "--quiet", "-b", "work", &base]);
        let git = Git::with_upstream(&client.tools, &client.path(), bare.to_str().unwrap());

        // `--newest dev` resolves `second`, detects tool `base` is behind `dev`, and `base` -> `second` is Newer.
        let (target, rel, dev, behind) =
            resolve_checked(&git, Target::NewestDev, Some(&base), &base).unwrap();
        assert_eq!(target, second);
        assert_eq!(rel, Some(Relation::Newer));
        assert_eq!(dev, second);
        assert!(behind);

        // `--commit checkout` resolves HEAD (`base`), Older than `second`, tool `base` behind `dev`.
        let (target, rel, dev, behind) =
            resolve_checked(&git, Target::Checkout, Some(&second), &base).unwrap();
        assert_eq!(target, base);
        assert_eq!(rel, Some(Relation::Older));
        assert_eq!(dev, second);
        assert!(behind);

        // Tool already at `dev` -> `behind` is false; installed == target -> Same.
        let (target, rel, _dev, behind) =
            resolve_checked(&git, Target::NewestDev, Some(&second), &second).unwrap();
        assert_eq!(target, second);
        assert_eq!(rel, Some(Relation::Same));
        assert!(!behind);

        // Unmerged commit and unmerged tool are both refused.
        let unmerged = client.commit(&[("u", b"1")]);
        assert!(resolve_checked(&git, Target::Commit(unmerged.clone()), None, &second).is_err());
        assert!(resolve_checked(&git, Target::NewestDev, None, &unmerged).is_err());
    }

    #[test]
    fn informational_fields_are_excluded_from_digests() {
        let repo = Repository::new("proposal-digests");
        let commit = repo.commit(&[("a", b"1")]);
        let cache = Cache::open(&repo.dir.0.join("cache")).unwrap();
        let source = Listing::seal(&repo.reader(), &commit, &cache.source()).unwrap();
        let recipe = sample(repo.reader().identity(&commit).unwrap());
        let prepared = Prepared { source, recipe };
        let base_source = prepared.source.digest().unwrap();
        let base_recipe = prepared.recipe.digest().unwrap();

        let make = |title: &str, relation: Option<Relation>, behind: Option<bool>| {
            let proposal = Proposal {
                commit: &commit,
                source_digest: prepared.source.digest().unwrap(),
                recipe_digest: prepared.recipe.digest().unwrap(),
                recipe: &prepared.recipe,
                commit_info: CommitInfo {
                    title: title.to_owned(),
                    date: "2027-01-02T06:00:00Z".to_owned(),
                },
                relation_to_installed: relation,
                dev_commit: behind.map(|_| "1".repeat(40)),
                tool_behind_dev: behind,
            };
            serde_json::from_str::<serde_json::Value>(&to_json(&proposal).unwrap()).unwrap()
        };

        let first = make("Title A", Some(Relation::Newer), Some(true));
        let second = make("Title B", Some(Relation::Older), Some(false));
        assert_eq!(first["source_digest"], base_source);
        assert_eq!(second["source_digest"], base_source);
        assert_eq!(first["recipe_digest"], base_recipe);
        assert_eq!(second["recipe_digest"], base_recipe);
        assert_eq!(first["commit_info"]["title"], "Title A");
        assert_eq!(second["commit_info"]["title"], "Title B");
        assert_eq!(first["relation_to_installed"], "newer");
        assert_eq!(second["relation_to_installed"], "older");
        assert_eq!(first["tool_behind_dev"], true);
        assert_eq!(second["tool_behind_dev"], false);

        // `Prepared` persisted for `compile` contains neither informational field.
        let persisted =
            serde_json::from_str::<serde_json::Value>(&to_json(&prepared).unwrap()).unwrap();
        assert!(persisted.get("commit_info").is_none());
        assert!(persisted.get("relation_to_installed").is_none());
        assert!(persisted.get("tool_behind_dev").is_none());
        assert!(persisted.get("dev_commit").is_none());
    }
}
