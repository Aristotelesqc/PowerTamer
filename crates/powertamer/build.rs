#[path = "src/build_info/identity.rs"]
mod identity;

use identity::{GitIdentity, VersionIdentity};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const RELEASE_TAG: &str = "POWERTAMER_RELEASE_TAG";

fn main() {
    println!("cargo:rerun-if-env-changed={RELEASE_TAG}");
    println!("cargo:rerun-if-changed=powertamer.manifest");
    for path in ["build.rs", "src/build_info/identity.rs"] {
        watch(Path::new(path));
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.parent().unwrap().parent().unwrap();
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
    let release_tag = env::var_os(RELEASE_TAG);
    let version = VersionIdentity::resolve(
        env!("CARGO_PKG_VERSION"),
        release_tag.as_deref().map(|tag| tag.to_str().unwrap()),
        git.as_ref(),
    )
    .unwrap_or_else(|reason| panic!("Invalid PowerTamer release build: {reason}"));

    println!("cargo:rustc-env=POWERTAMER_SEMVER={}", version.semver);
    println!("cargo:rustc-env=POWERTAMER_BUILD_LABEL={}", version.label);
    println!(
        "cargo:rustc-env=POWERTAMER_BUILD_CHANNEL={}",
        version.channel
    );
    println!("cargo:rustc-env=POWERTAMER_DIRTY={}", version.dirty);
    if let Some(git) = git {
        println!("cargo:rustc-env=POWERTAMER_COMMIT_SHA={}", git.sha);
        println!("cargo:rustc-env=POWERTAMER_COMMIT_SHA7={}", &git.sha[..7]);
        println!("cargo:rustc-env=POWERTAMER_BUILD_EPOCH={}", git.epoch);
        if let Some(count) = git.merge_count {
            println!("cargo:rustc-env=POWERTAMER_MERGE_COUNT={count}");
        }
    }

    // Keep the metadata record in the PE even when only the CLI fields are read.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let prefix = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
            "_"
        } else {
            ""
        };
        println!("cargo:rustc-link-arg-bin=powertamer=/INCLUDE:{prefix}POWERTAMER_BUILD_INFO");

        if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let manifest = manifest_dir.join("powertamer.manifest");
            println!("cargo:rustc-link-arg-bin=powertamer=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg-bin=powertamer=/MANIFESTUAC:NO");
            println!(
                "cargo:rustc-link-arg-bin=powertamer=/MANIFESTINPUT:{}",
                manifest.display()
            );
        }
    }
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

fn watch(path: &Path) {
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
