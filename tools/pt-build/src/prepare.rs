//! First step: seals a merged commit and says what a person approves. Runs no code of the commit.

use crate::Result;
use crate::cache::{Cache, failed};
use crate::git::Git;
use crate::package::Compatibility;
use crate::recipe::Recipe;
use crate::source::Listing;
use crate::tools::Tools;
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

/// What a person approves, before any code of the commit runs (ADR 0044 §2).
#[derive(Serialize)]
struct Proposal<'a> {
    commit: &'a str,
    source_digest: String,
    recipe_digest: String,
    recipe: &'a Recipe,
}

/// Refuses to work for a tool whose code cannot be named.
pub(crate) fn own_commit() -> Result<&'static str> {
    OWN_COMMIT
        .ok_or_else(|| "this pt-build does not come from a clean checkout. Build it again.".into())
}

pub(crate) fn run(commit: &str) -> Result<String> {
    let tool_commit = own_commit()?;
    let cache = Cache::open(&Cache::default_root()?)?;
    let tools = Tools::new(cache.root())?;
    let repository = std::env::current_dir().map_err(|error| error.to_string())?;
    let git = Git::new(&tools, &repository);
    git.require_full_history()?;
    git.fetch_merged_branches()?;
    // The tool runs with the person's rights, so it must be merged code too (ADR 0044 §1).
    git.require_merged(tool_commit, "pt-build itself")?;
    git.require_merged(commit, "commit")?;
    seal(&cache, &tools, &git, commit, tool_commit)
}

/// Everything after the check that the commit is merged.
pub(crate) fn seal(
    cache: &Cache,
    tools: &Tools,
    git: &Git,
    commit: &str,
    tool_commit: &str,
) -> Result<String> {
    let identity = git.identity(commit)?;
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
    to_json(&Proposal {
        commit,
        source_digest: prepared.source.digest()?,
        recipe_digest: prepared.recipe.digest()?,
        recipe: &prepared.recipe,
    })
}

pub(crate) fn to_json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string_pretty(value).map_err(|error| error.to_string())
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    fs::write(path, to_json(value)?).map_err(|error| failed("write", path, &error))
}
