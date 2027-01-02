//! `pt-build`: builds PowerTamer from a sealed copy of a commit that is already merged.
//!
//! First slice of the Build Manager of ADR 0029 §2 (#297), for `install.ps1 -FromSource`
//! (ADR 0029 §5, ADR 0044). Two steps, with a person's approval between them:
//!
//! 1. `prepare` copies the commit into a sealed folder, without running any of its code, and prints
//!    what a person approves: the commit, the digest of the copy, and the build recipe.
//! 2. `compile` takes those three values back, checks that nothing changed, builds, and leaves the
//!    executables with a manifest.
//!
//! It never installs, starts or stops PowerTamer, never elevates, and leaves no process behind.
//! See `tools/pt-build/README.md`.

mod cache;
mod compile;
mod failure;
mod git;
mod job;
mod package;
#[cfg(windows)]
#[allow(
    dead_code,
    reason = "Only the Known Folder helpers are used by the builder"
)]
#[path = "../../../crates/powertamer/src/paths.rs"]
mod paths;
mod prepare;
mod recipe;
#[path = "../../../crates/powertamer/src/updater/sha256.rs"]
#[allow(dead_code, reason = "Shared with the updater, which uses all of it")]
mod sha256;
mod source;
mod tools;
#[cfg(windows)]
#[path = "../../../crates/powertamer/src/updater/virtualization.rs"]
mod virtualization;

use failure::{BuildResult, Failure};

use std::process::ExitCode;

/// Every failure is a refusal that says what to do; nothing here is recovered by the caller.
type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "\
Usage:
  pt-build prepare (--commit <full SHA | checkout> | --newest dev) [--installed <full SHA>]
  pt-build compile --commit <full SHA> --source-digest <SHA-256> --recipe-digest <SHA-256>

Only commits already merged into dev or main of Aristotelesqc/PowerTamer are accepted.
The result is printed as JSON on standard output, and the progress on standard error.";

#[derive(Debug, PartialEq, Eq)]
enum Request {
    Prepare {
        target: Target,
        installed: Option<String>,
    },
    Compile(compile::Approval),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Target {
    NewestDev,
    Checkout,
    Commit(String),
}

fn main() -> ExitCode {
    let request = match parse(std::env::args().skip(1)) {
        Ok(request) => request,
        Err(reason) => {
            eprintln!("pt-build: {reason}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = execute(request);
    match result {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("pt-build: {reason}");
            reason.exit_code()
        }
    }
}

fn execute(request: Request) -> BuildResult<String> {
    // Neither path may open the build cache or spawn a tool until the roots are verified.
    let root = cache::checked_root()?;
    job::end_children_with_this_process()?;
    match request {
        Request::Prepare { target, installed } => prepare::run(&root, target, installed.as_deref()),
        Request::Compile(approval) => compile::run(&root, &approval),
    }
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Request> {
    let command = args.next().ok_or("a command is required")?;
    let names: &[&str] = match command.as_str() {
        "prepare" => &["--commit", "--newest", "--installed"],
        "compile" => &["--commit", "--source-digest", "--recipe-digest"],
        _ => return Err(format!("unknown command {command:?}")),
    };
    let mut values = [None, None, None];
    while let Some(name) = args.next() {
        let index = names
            .iter()
            .position(|known| *known == name)
            .ok_or_else(|| format!("unknown option {name:?}"))?;
        let value = args
            .next()
            .ok_or_else(|| format!("{name} needs a value"))?
            .to_ascii_lowercase();
        // A short SHA is never an identity (ADR 0029 §2).
        let length = if matches!(name.as_str(), "--commit" | "--installed") {
            40
        } else {
            64
        };
        let selector = command == "prepare"
            && matches!(
                (name.as_str(), value.as_str()),
                ("--commit", "checkout") | ("--newest", "dev")
            );
        if name == "--newest" && !selector {
            return Err("--newest accepts only dev".into());
        }
        if !selector
            && (value.len() != length || !value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(format!("{name} needs {length} hexadecimal characters"));
        }
        if values[index].replace(value).is_some() {
            return Err(format!("{name} is given twice"));
        }
    }
    let [commit, second, third] = values;
    if command == "prepare" {
        let target = match (commit, second) {
            (None, Some(_)) => Target::NewestDev,
            (Some(value), None) if value == "checkout" => Target::Checkout,
            (Some(value), None) => Target::Commit(value),
            _ => return Err("specify exactly one of --commit or --newest".into()),
        };
        return Ok(Request::Prepare {
            target,
            installed: third,
        });
    }
    Ok(Request::Compile(compile::Approval {
        commit: commit.ok_or("--commit is required")?,
        source_digest: second.ok_or("--source-digest is required")?,
        recipe_digest: third.ok_or("--recipe-digest is required")?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Request> {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn only_full_identities_are_accepted() {
        let commit = "a".repeat(40);
        let digest = "b".repeat(64);
        assert_eq!(
            parsed(&["prepare", "--commit", &commit.to_uppercase()]),
            Ok(Request::Prepare {
                target: Target::Commit(commit.clone()),
                installed: None
            })
        );
        for (option, value, target) in [
            ("--newest", "dev", Target::NewestDev),
            ("--commit", "checkout", Target::Checkout),
        ] {
            assert_eq!(
                parsed(&["prepare", "--installed", &commit, option, value]),
                Ok(Request::Prepare {
                    target,
                    installed: Some(commit.clone())
                })
            );
        }
        let compile = [
            "compile",
            "--recipe-digest",
            &digest,
            "--commit",
            &commit,
            "--source-digest",
            &digest,
        ];
        assert_eq!(
            parsed(&compile),
            Ok(Request::Compile(compile::Approval {
                commit: commit.clone(),
                source_digest: digest.clone(),
                recipe_digest: digest.clone(),
            }))
        );
        for args in [
            &[][..],
            &["install"],
            &["prepare"],
            &["prepare", "--commit", &commit, "--newest", "dev"],
            &["prepare", "--newest", "main"],
            &["prepare", "--newest", "dev", "--installed", &commit[..7]],
            &["prepare", "--newest", "dev", "--newest", "dev"],
            &[
                "compile",
                "--commit",
                "checkout",
                "--source-digest",
                &digest,
                "--recipe-digest",
                &digest,
            ],
            &["prepare", "--commit"],
            &["prepare", "--commit", "dev"],
            &["prepare", "--commit", &commit[..7]],
            &["prepare", "--commit", &commit, "--commit", &commit],
            &["prepare", "--commit", &commit, "--source-digest", &digest],
            &["compile", "--commit", &commit],
            &["compile", "--commit", &commit, "--source-digest", &digest],
        ] {
            assert!(parsed(args).is_err(), "{args:?}");
        }
    }
}
