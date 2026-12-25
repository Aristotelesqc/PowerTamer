//! Second step, after a person approved the exact source and recipe: builds the sealed copy.

use crate::Result;
use crate::cache::{Cache, failed};
use crate::package::{self, Compatibility};
use crate::prepare::{Prepared, own_commit};
use crate::recipe::Recipe;
use crate::tools::{self, Tools};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// The values a person approved, passed back by the caller (ADR 0044 §2).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Approval {
    pub(crate) commit: String,
    pub(crate) source_digest: String,
    pub(crate) recipe_digest: String,
}

pub(crate) fn run(approval: &Approval) -> Result<String> {
    let tool_commit = own_commit()?;
    let cache = Cache::open(&Cache::default_root()?)?;
    let tools = Tools::new(cache.root())?;
    build(&cache, &tools, approval, tool_commit)
}

pub(crate) fn build(
    cache: &Cache,
    tools: &Tools,
    approval: &Approval,
    tool_commit: &str,
) -> Result<String> {
    let prepared = approved(cache, approval)?;
    // Last look before any code of the commit runs. The recipe also names this tool, which `prepare`
    // found merged.
    let source = cache.source();
    let recipe = Recipe::resolve(
        tools,
        &source,
        &prepared.source,
        cache.root(),
        &prepared.recipe.identity,
        tool_commit,
    )?;
    if recipe != prepared.recipe {
        return Err(
            "a build tool, a setting or pt-build itself changed since the approval. Run prepare again."
                .into(),
        );
    }
    prepared.source.verify(&source).map_err(|reason| {
        format!(
            "{reason}. If an earlier build failed, run prepare again: the approval still holds while the digests are the same."
        )
    })?;

    let target = cache.target();
    let release = target.join("release");
    let interface = source.join("apps").join("ui");
    recipe.require_same_in(tools, &interface)?;
    // A `pnpm-workspace.yaml` in a folder above would otherwise take over, also in the `pnpm build`
    // that Tauri starts.
    let command = |name: &str, folder: &Path, args: &[&str]| {
        let mut command = recipe.command(tools, name, folder, &target)?;
        command
            .args(args)
            .env("NPM_CONFIG_WORKSPACE_DIR", &interface);
        tools::run(command)
    };
    command("pnpm", &interface, &["install", "--frozen-lockfile"])?;
    command(
        "cargo",
        &source,
        &[
            "build",
            "--locked",
            "--release",
            "-p",
            "powertamer",
            "-p",
            "pwrtmr",
        ],
    )?;
    command(
        "pnpm",
        &interface,
        &["exec", "tauri", "build", "--no-bundle", "--", "--locked"],
    )?;
    // The build must not have edited the source it was approved for.
    prepared.source.verify_unchanged(&source)?;

    let version = require_identity(tools, &release, &recipe.identity.commit)?;
    let compatibility = Compatibility::read(&source, &prepared.source)?;
    let finished = package::store(cache, &release, &version, &prepared, &compatibility)?;
    // The package holds all that is needed; the copy and its build files take gigabytes.
    if let Err(reason) = cache.clear_build() {
        eprintln!("pt-build: the build files stay until the next build: {reason}");
    }
    Ok(finished)
}

/// Loads what `prepare` left, and refuses it unless it is exactly what was approved.
fn approved(cache: &Cache, approval: &Approval) -> Result<Prepared> {
    let path = cache.prepared();
    let text = fs::read_to_string(&path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => "nothing is prepared. Run prepare first.".to_owned(),
        _ => failed("read", &path, &error),
    })?;
    let prepared: Prepared = serde_json::from_str(&text)
        .map_err(|_| "the prepared build is unreadable. Run prepare again.")?;
    let found = Approval {
        commit: prepared.recipe.identity.commit.clone(),
        source_digest: prepared.source.digest()?,
        recipe_digest: prepared.recipe.digest()?,
    };
    if found == *approval {
        Ok(prepared)
    } else {
        Err("the prepared build is not the approved one. Run prepare again.".into())
    }
}

/// Checks that the core and `pwrtmr` carry the approved commit and call themselves the same local
/// build, and returns its version. The window has the same identity inputs, but only shows a short
/// commit.
fn require_identity(tools: &Tools, release: &Path, commit: &str) -> Result<String> {
    let identify = |name: &str| {
        let program = release.join(name);
        let content = fs::read(&program).map_err(|error| failed("read", &program, &error))?;
        if !content
            .windows(commit.len())
            .any(|part| part == commit.as_bytes())
        {
            return Err(format!("{name} does not carry commit {commit}"));
        }
        let mut command = tools.command_at(&program, release);
        command.arg("--version");
        tools::output(command)
    };
    let core = identify(package::CORE)?;
    let client = identify(package::CLIENT)?;
    let version = local_version("powertamer", &core)
        .ok_or_else(|| format!("unexpected build identity: {core}"))?;
    if local_version("pwrtmr", &client) != Some(version) {
        return Err(format!(
            "pwrtmr is not the same build as the core: {client}"
        ));
    }
    Ok(version.to_owned())
}

fn local_version<'a>(program: &str, line: &'a str) -> Option<&'a str> {
    let (version, rest) = line
        .strip_prefix(program)?
        .strip_prefix(' ')?
        .split_once(' ')?;
    let base = version.strip_suffix("-local")?;
    (rest == format!("(v{base}-local, local)")).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::tests::TempDir;

    use crate::git::tests::Repository;
    use crate::prepare::{seal, write_json};
    use crate::recipe::tests::sample;
    use crate::source::Listing;

    #[test]
    fn only_a_clean_local_build_is_packaged() {
        assert_eq!(
            local_version("powertamer", "powertamer 0.1.0-local (v0.1.0-local, local)"),
            Some("0.1.0-local")
        );
        assert_eq!(
            local_version("pwrtmr", "pwrtmr 0.1.0-local (v0.1.0-local, local)"),
            Some("0.1.0-local")
        );
        for line in [
            "powertamer 0.1.0 (v0.1.0, stable)",
            "powertamer 0.1.0-dev.42+0123456 (v0.1.0-dev.42, dev)",
            "powertamer 0.1.0-local+dirty (v0.1.0-local, local)",
            "powertamer 0.1.0-local (v0.1.0-local, pr)",
            "pwrtmr 0.1.0-local (v0.1.0-local, local)",
            "",
        ] {
            assert_eq!(local_version("powertamer", line), None, "{line}");
        }
    }

    #[test]
    fn a_build_needs_the_exact_approval() {
        let repository = Repository::new("approval");
        let commit = repository.commit(&[("a", b"1")]);
        let cache = Cache::open(&repository.dir.0.join("cache")).unwrap();
        let source = Listing::seal(&repository.reader(), &commit, &cache.source()).unwrap();
        let recipe = sample(repository.reader().identity(&commit).unwrap());
        let prepared = Prepared { source, recipe };
        let approval = |commit: &str, source: &str, recipe: &str| Approval {
            commit: commit.to_owned(),
            source_digest: source.to_owned(),
            recipe_digest: recipe.to_owned(),
        };
        let source = prepared.source.digest().unwrap();
        let recipe = prepared.recipe.digest().unwrap();
        let good = approval(&commit, &source, &recipe);
        assert!(approved(&cache, &good).is_err(), "nothing is prepared yet");

        write_json(&cache.prepared(), &prepared).unwrap();
        assert!(approved(&cache, &good).is_ok());
        let other = "0".repeat(64);
        for wrong in [
            approval(&other[..40], &source, &recipe),
            approval(&commit, &other, &recipe),
            approval(&commit, &source, &other),
        ] {
            assert!(approved(&cache, &wrong).is_err());
        }
        // An edited record no longer gives the approved digest.
        let text = fs::read_to_string(cache.prepared()).unwrap();
        fs::write(cache.prepared(), text.replace("14.50.1", "14.50.2")).unwrap();
        assert!(approved(&cache, &good).is_err());
    }

    #[test]
    fn storing_replaces_the_last_package() {
        let dir = TempDir::new("package");
        let cache = Cache::open(&dir.0).unwrap();
        let built = dir.0.join("built");
        fs::create_dir(&built).unwrap();
        let repository = Repository::new("package-source");
        let commit = repository.commit(&[(
            "crates/powertamer/compatibility.json",
            br#"{"schema_ceilings":{"config":3,"journal":2},"source_install":1}"#,
        )]);
        let prepared = Prepared {
            source: Listing::seal(&repository.reader(), &commit, &cache.source()).unwrap(),
            recipe: sample(repository.reader().identity(&commit).unwrap()),
        };
        let compatibility = Compatibility::read(&cache.source(), &prepared.source).unwrap();
        let store = |content: &str| {
            for (_, name) in package::FILES {
                fs::write(built.join(name), content).unwrap();
            }
            let json =
                package::store(&cache, &built, "0.1.0-local", &prepared, &compatibility).unwrap();
            serde_json::from_str::<serde_json::Value>(&json).unwrap()
        };
        let first = store("first");
        let second = store("second");
        assert_ne!(first["package_digest"], second["package_digest"]);
        let folders: Vec<_> = fs::read_dir(cache.packages())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(folders, [Path::new(second["folder"].as_str().unwrap())]);
        let manifest = fs::read_to_string(folders[0].join("manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(manifest["channel"], "local");
        assert_eq!(manifest["commit"], commit.as_str());
        assert_eq!(manifest["files"][1]["path"], "powertamer-ui.exe");
        assert_eq!(manifest["files"][1]["size_bytes"], 6);
        assert_eq!(manifest["files"][2]["path"], "cli/pwrtmr.exe");
        assert!(folders[0].join("cli/pwrtmr.exe").is_file());
        assert_eq!(
            manifest["schema_ceilings"],
            serde_json::json!({ "config": 3, "journal": 2 })
        );
        assert_eq!(manifest["source_install"], 1);
    }

    #[test]
    fn a_commit_must_say_what_it_can_read() {
        let repository = Repository::new("compatibility");
        let dir = TempDir::new("compatibility-cache");
        let read = |files: &[(&str, &[u8])]| {
            let commit = repository.commit(files);
            let copy = dir.0.join(&commit);
            let listing = Listing::seal(&repository.reader(), &commit, &copy).unwrap();
            Compatibility::read(&copy, &listing)
        };
        let path = "crates/powertamer/compatibility.json";
        assert!(read(&[("a", b"1")]).unwrap_err().contains("too old"));
        let unreadable: [&[u8]; 4] = [
            b"",
            br#"{"schema_ceilings":{"config":1},"source_install":0}"#,
            br#"{"schema_ceilings":{"config":1,"journal":1},"source_install":-1}"#,
            br#"{"schema_ceilings":{"config":1,"journal":1},"source_install":0,"later":1}"#,
        ];
        for text in unreadable {
            assert!(read(&[(path, text)]).is_err());
        }
        assert!(
            read(&[(
                path,
                br#"{"schema_ceilings":{"config":1,"journal":1},"source_install":0}"#
            )])
            .is_ok()
        );
    }

    /// The whole path on the checked-out commit, apart from the check that it is merged. Slow, and
    /// needs the network, so only the `Source build` workflow runs it.
    #[test]
    #[ignore = "Builds PowerTamer; run by the Source build workflow"]
    fn end_to_end() {
        let root = std::path::PathBuf::from(
            std::env::var_os("PT_BUILD_TEST_CACHE").expect("PT_BUILD_TEST_CACHE names a folder"),
        );
        let cache = Cache::open(&root).unwrap();
        let tools = Tools::new(cache.root()).unwrap();
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let git = crate::git::Git::new(&tools, &checkout);
        let commit = {
            let mut command = tools.command("git", &checkout).unwrap();
            command.args(["rev-parse", "HEAD"]);
            tools::output(command).unwrap()
        };
        let proposal = seal(&cache, &tools, &git, &commit, &commit).unwrap();
        eprintln!("{proposal}");
        let proposal: serde_json::Value = serde_json::from_str(&proposal).unwrap();
        let value = |name: &str| proposal[name].as_str().unwrap().to_owned();
        let approval = Approval {
            commit: value("commit"),
            source_digest: value("source_digest"),
            recipe_digest: value("recipe_digest"),
        };
        // Another version of the tool does not inherit the approval.
        assert!(build(&cache, &tools, &approval, &"0".repeat(40)).is_err());
        let finished = build(&cache, &tools, &approval, &commit).unwrap();
        eprintln!("{finished}");
        let finished: serde_json::Value = serde_json::from_str(&finished).unwrap();
        let folder = Path::new(finished["folder"].as_str().unwrap());
        let manifest = fs::read_to_string(folder.join("manifest.json")).unwrap();
        eprintln!("{manifest}");
        for (path, _) in package::FILES {
            assert!(folder.join(path).is_file());
        }
        assert!(!cache.source().exists() && !cache.prepared().exists());
        // One approval builds once.
        assert!(build(&cache, &tools, &approval, &commit).is_err());
    }
}
