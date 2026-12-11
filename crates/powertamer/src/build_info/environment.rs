//! Cargo build inputs and channel gate shared by the core and Tauri host.

use super::identity::{GitIdentity, VersionIdentity};
use std::env;
use std::path::Path;
use std::process::Command;

const RELEASE_TAG: &str = "POWERTAMER_RELEASE_TAG";
const BUILD_CHANNEL: &str = "POWERTAMER_BUILD_CHANNEL";

pub(super) fn resolve(
    root: &Path,
    package_version: &str,
) -> (VersionIdentity, Option<GitIdentity>) {
    println!("cargo:rerun-if-env-changed={RELEASE_TAG}");
    println!("cargo:rerun-if-env-changed={BUILD_CHANNEL}");
    // A source archive inside another repository must not inherit that repository's identity.
    let dot_git = root.join(".git");
    let git = if dot_git.exists() {
        if dot_git.is_file() {
            watch(&dot_git);
        }
        let git = read_git_identity(root);
        if git.is_none() {
            println!(
                "cargo:warning=Git metadata is unavailable. Check that Git supports --no-lazy-fetch and can read this checkout."
            );
        }
        git
    } else {
        None
    };
    let release_tag = read_input(RELEASE_TAG);
    let channel = read_input(BUILD_CHANNEL);
    let version = VersionIdentity::resolve(
        package_version,
        release_tag.as_deref(),
        git.as_ref(),
        channel.as_deref(),
    )
    .unwrap_or_else(|reason| panic!("Invalid PowerTamer release build: {reason}"));

    // An untagged stable check exercises the gate with local version provenance.
    if version.channel == "stable"
        && release_tag.is_none()
        && env::var("PROFILE").as_deref() != Ok("debug")
    {
        panic!(
            "Invalid PowerTamer release build: stable release builds require POWERTAMER_RELEASE_TAG"
        );
    }
    println!("cargo:rustc-check-cfg=cfg(powertamer_mock)");
    if version.allows_mock() {
        println!("cargo:rustc-cfg=powertamer_mock");
    }
    println!(
        "cargo:rustc-env=POWERTAMER_BUILD_CHANNEL={}",
        version.channel
    );
    (version, git)
}

fn read_input(name: &str) -> Option<String> {
    env::var_os(name).map(|value| {
        value
            .into_string()
            .unwrap_or_else(|_| panic!("Invalid UTF-8 in {name}"))
    })
}

fn read_git_identity(root: &Path) -> Option<GitIdentity> {
    watch_git_inputs(root);
    let commit = git(
        root,
        &[
            "log",
            "-1",
            "--no-show-signature",
            "--format=%H%n%ct",
            "HEAD",
        ],
    )?;
    let dirty = !git(root, &["status", "--porcelain", "--untracked-files=no"])?.is_empty();
    let merge_count = match git(root, &["rev-parse", "--is-shallow-repository"])?.trim() {
        "false" => Some(git(
            root,
            &["rev-list", "--first-parent", "--count", "HEAD"],
        )?),
        "true" => None,
        _ => return None,
    };
    GitIdentity::from_git(&commit, merge_count.as_deref(), dirty)
}

fn watch_git_inputs(root: &Path) {
    // HEAD, its ref and the index cover commits, checkouts and staged changes in linked worktrees.
    let mut args = vec!["rev-parse", "--path-format=absolute"];
    for name in ["HEAD", "logs/HEAD", "index", "packed-refs", "shallow"] {
        args.extend(["--git-path", name]);
    }
    let head_ref = git(root, &["symbolic-ref", "--quiet", "HEAD"]);
    if let Some(head_ref) = &head_ref {
        args.extend(["--git-path", head_ref.trim()]);
    }
    if let Some(paths) = git(root, &args) {
        for path in paths.lines().map(Path::new).filter(|path| path.exists()) {
            watch(path);
        }
    }
    // Unstaged edits can change dirty even outside this crate.
    if let Some(files) = git(root, &["ls-files", "-z"]) {
        for path in files
            .split_terminator('\0')
            .map(|file| root.join(file))
            .filter(|path| path.exists())
        {
            watch(&path);
        }
    }
}

pub(super) fn watch(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "--no-optional-locks",
            "--no-lazy-fetch",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(())?;
    String::from_utf8(output.stdout).ok()
}
