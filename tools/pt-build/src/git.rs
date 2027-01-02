//! Reads commits from the trusted checkout. Nothing here checks files out or runs hooks, filters
//! or any other code that a commit brings.

use crate::tools::{self, Tools};
use crate::{BuildResult, Failure, Result, failure};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// The only repository whose merged commits may be built for an installed copy (ADR 0044 §1).
const UPSTREAM: &str = "https://github.com/Aristotelesqc/PowerTamer.git";
/// Where the fetched branches are kept, apart from the refs a person works with.
const BRANCHES: [&str; 2] = ["refs/pt-build/dev", "refs/pt-build/main"];
pub(crate) const DEV_BRANCH: &str = BRANCHES[0];

/// How a target commit compares to the installed commit in the repository's history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Relation {
    Same,
    Newer,
    Older,
    Diverged,
    Unknown,
}

pub(crate) struct Git<'a> {
    tools: &'a Tools,
    repository: PathBuf,
    upstream: String,
}

/// What a sealed copy loses with its `.git` folder.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    pub(crate) commit: String,
    pub(crate) epoch: i64,
    pub(crate) merges: u64,
}

/// One file of a commit, as `git ls-tree` lists it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TreeEntry {
    pub(crate) mode: String,
    pub(crate) object: String,
    pub(crate) size: u64,
    pub(crate) path: String,
}

impl<'a> Git<'a> {
    pub(crate) fn new(tools: &'a Tools, repository: &Path) -> Self {
        Self {
            tools,
            repository: repository.to_owned(),
            upstream: UPSTREAM.to_owned(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_upstream(tools: &'a Tools, repository: &Path, upstream: &str) -> Self {
        Self {
            tools,
            repository: repository.to_owned(),
            upstream: upstream.to_owned(),
        }
    }

    fn command(&self, args: &[&str]) -> BuildResult<Command> {
        let mut command = self.tools.command("git", &self.repository)?;
        command
            // A replaced object would show another tree under an approved SHA.
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            // So would a graft, which gives a commit other parents.
            .env("GIT_GRAFT_FILE", "/dev/null")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .arg("--no-optional-locks")
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(["-c", "credential.helper="])
            .args(["-c", "maintenance.auto=false"])
            // The longest rule wins, so a general rule for github.com does not apply.
            .args([
                "-c",
                &format!("url.{}.insteadOf={}", self.upstream, self.upstream),
            ])
            .args(args);
        Ok(command)
    }

    fn read(&self, args: &[&str]) -> BuildResult<String> {
        tools::output(self.command(args)?)
    }

    /// An incomplete history would call a merged commit unmerged, and count it wrong.
    pub(crate) fn require_full_history(&self) -> BuildResult<()> {
        if self.read(&["rev-parse", "--is-shallow-repository"])? == "false" {
            Ok(())
        } else {
            Err("this checkout has no full history. Run git fetch --unshallow.".into())
        }
    }

    /// Updates the known state of `dev` and `main`, from the public repository only.
    pub(crate) fn fetch_merged_branches(&self) -> BuildResult<()> {
        if self.read(&["ls-remote", "--get-url", &self.upstream])? != self.upstream {
            return Err(
                "a Git setting (url.*.insteadOf) sends GitHub addresses elsewhere. Nothing was built."
                    .into(),
            );
        }
        let mut args = vec![
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            self.upstream.as_str(),
        ];
        let refspecs = BRANCHES.map(|name| {
            let branch = name.rsplit('/').next().unwrap_or_default();
            format!("+refs/heads/{branch}:{name}")
        });
        args.extend(refspecs.iter().map(String::as_str));
        self.read(&args).map(|_| ()).map_err(|error| match error {
            blocked @ Failure::Blocked(_) => blocked,
            other => Failure::Refused(format!(
                "the merged commits could not be read from GitHub. Nothing was built. {other}"
            )),
        })
    }

    /// Resolves a ref or revision name to its full 40-character commit SHA.
    pub(crate) fn resolve_commit(&self, reference: &str) -> BuildResult<String> {
        let sha = self.read(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{reference}^{{commit}}"),
        ])?;
        if sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(sha.to_ascii_lowercase())
        } else {
            Err(format!("git gave an unexpected commit id for {reference}").into())
        }
    }

    /// Returns `true` when `ancestor` is an ancestor of (or equal to) `descendant`.
    pub(crate) fn is_ancestor(&self, ancestor: &str, descendant: &str) -> BuildResult<bool> {
        let status = self
            .command(&["merge-base", "--is-ancestor", ancestor, descendant])?
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|error| failure::spawn_error("git", &error))?;
        match status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            other => {
                if let Some(label) = failure::blocked_exit_code(other) {
                    return Err(Failure::Blocked(format!("git: {label}")));
                }
                Err(Failure::Refused(format!(
                    "git merge-base --is-ancestor failed ({status})"
                )))
            }
        }
    }

    /// Returns `true` when `ancestor` is strictly behind `descendant` (not equal).
    pub(crate) fn is_strict_ancestor(&self, ancestor: &str, descendant: &str) -> BuildResult<bool> {
        if ancestor == descendant {
            return Ok(false);
        }
        self.is_ancestor(ancestor, descendant)
    }

    /// Compares `target` against `installed` in history.
    pub(crate) fn relation(&self, target: &str, installed: &str) -> BuildResult<Relation> {
        if target == installed {
            return Ok(Relation::Same);
        }
        match self.resolve_commit(installed) {
            Ok(_) => {}
            Err(blocked @ Failure::Blocked(_)) => return Err(blocked),
            Err(_) => return Ok(Relation::Unknown),
        }
        if self.is_ancestor(installed, target)? {
            Ok(Relation::Newer)
        } else if self.is_ancestor(target, installed)? {
            Ok(Relation::Older)
        } else {
            Ok(Relation::Diverged)
        }
    }

    /// Refuses a commit that is in neither `dev` nor `main`. Call `fetch_merged_branches` first.
    pub(crate) fn require_merged(&self, commit: &str, what: &str) -> BuildResult<()> {
        for branch in BRANCHES {
            if self.is_ancestor(commit, branch)? {
                return Ok(());
            }
        }
        Err(
            format!("{what} {commit} is not merged into dev or main of Aristotelesqc/PowerTamer")
                .into(),
        )
    }

    /// The identity that the build cannot read by itself in a copy without `.git`.
    pub(crate) fn identity(&self, commit: &str) -> BuildResult<Identity> {
        let exact = self.read(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{commit}^{{commit}}"),
        ]);
        if let Err(blocked @ Failure::Blocked(_)) = exact {
            return Err(blocked);
        }
        if exact.as_deref() != Ok(commit) {
            return Err(format!("{commit} is not a commit of this checkout").into());
        }
        let number = |text: String, what: &str| -> BuildResult<i64> {
            text.parse()
                .map_err(|_| format!("git gave an unreadable {what} for {commit}").into())
        };
        let epoch = self.read(&[
            "show",
            "--no-patch",
            "--no-show-signature",
            "--format=%ct",
            commit,
        ])?;
        let merges = self.read(&["rev-list", "--first-parent", "--count", commit])?;
        Ok(Identity {
            commit: commit.to_owned(),
            epoch: number(epoch, "date")?,
            merges: number(merges, "commit count")? as u64,
        })
    }

    /// The single-line subject of `commit`, for display only (never part of any digest).
    pub(crate) fn commit_title(&self, commit: &str) -> BuildResult<String> {
        self.read(&[
            "show",
            "--no-patch",
            "--no-show-signature",
            "--format=%s",
            commit,
        ])
    }

    /// Every file of `commit`, whatever the sparse checkout or the attributes say.
    pub(crate) fn tree(&self, commit: &str) -> BuildResult<Vec<TreeEntry>> {
        let args = ["ls-tree", "-r", "-z", "--long", "--full-tree", commit];
        self.read(&args)?
            .split_terminator('\0')
            .map(|line| {
                parse_entry(line).ok_or_else(|| format!("unexpected tree entry {line:?}").into())
            })
            .collect()
    }

    /// Reads files as the commit stores them: no line ending or filter conversion.
    pub(crate) fn objects(&self) -> BuildResult<Objects> {
        let mut child = self
            .command(&["cat-file", "--batch"])?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| failure::spawn_error("git", &error))?;
        let input = child.stdin.take().expect("piped");
        let output = BufReader::new(child.stdout.take().expect("piped"));
        Ok(Objects {
            child,
            input,
            output,
        })
    }
}

/// Formats a Unix epoch timestamp (seconds) as UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
pub(crate) fn format_utc_iso(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let secs_of_day = epoch.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = y + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn parse_entry(line: &str) -> Option<TreeEntry> {
    let (meta, path) = line.split_once('\t')?;
    let mut fields = meta.split_ascii_whitespace();
    let (mode, _kind, object, size) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    Some(TreeEntry {
        mode: mode.to_owned(),
        object: object.to_owned(),
        // A submodule has no size; its mode is refused later, with its path.
        size: if size == "-" { 0 } else { size.parse().ok()? },
        path: path.to_owned(),
    })
}

/// One `git cat-file --batch` process.
pub(crate) struct Objects {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Objects {
    pub(crate) fn read(&mut self, entry: &TreeEntry) -> Result<Vec<u8>> {
        let failed = |error: std::io::Error| format!("{} could not be read: {error}", entry.path);
        writeln!(self.input, "{}", entry.object).map_err(failed)?;
        self.input.flush().map_err(failed)?;
        let mut header = String::new();
        self.output.read_line(&mut header).map_err(failed)?;
        if header.trim_end() != format!("{} blob {}", entry.object, entry.size) {
            return Err(format!("{} is not the file the commit names", entry.path));
        }
        // The size was checked against the limits when the tree was read.
        let mut content = vec![0; entry.size as usize + 1];
        self.output.read_exact(&mut content).map_err(failed)?;
        content.pop();
        Ok(content)
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cache::tests::TempDir;
    use std::fs;

    /// A repository with one commit on `main` per call of `commit`.
    pub(crate) struct Repository {
        pub(crate) dir: TempDir,
        pub(crate) tools: Tools,
    }

    impl Repository {
        pub(crate) fn new(name: &str) -> Self {
            let dir = TempDir::new(name);
            let tools = Tools::new(&dir.0.join("cache")).unwrap();
            let repository = Self { dir, tools };
            fs::create_dir(repository.path()).unwrap();
            repository.git(&["init", "--quiet", "--initial-branch=main"]);
            repository
        }

        pub(crate) fn path(&self) -> PathBuf {
            self.dir.0.join("repository")
        }

        pub(crate) fn git(&self, args: &[&str]) -> String {
            let mut command = self.tools.command("git", &self.path()).unwrap();
            command
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(["-c", "core.autocrlf=false", "-c", "commit.gpgSign=false"])
                .args(args);
            tools::output(command).unwrap()
        }

        pub(crate) fn commit(&self, files: &[(&str, &[u8])]) -> String {
            for (path, content) in files {
                let path = self.path().join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, content).unwrap();
            }
            self.git(&["add", "--all"]);
            self.git(&["commit", "--quiet", "--allow-empty", "-m", "Test"]);
            self.git(&["rev-parse", "HEAD"])
        }

        pub(crate) fn reader(&self) -> Git<'_> {
            Git::new(&self.tools, &self.path())
        }
    }

    #[test]
    fn only_a_commit_of_dev_or_main_counts_as_merged() {
        let repository = Repository::new("merged");
        let first = repository.commit(&[("a", b"1")]);
        let merged = repository.commit(&[("a", b"2")]);
        repository.git(&["update-ref", BRANCHES[0], &merged]);
        repository.git(&["update-ref", BRANCHES[1], &first]);
        let pull_request = repository.commit(&[("a", b"3")]);
        let git = repository.reader();
        assert!(git.require_merged(&first, "commit").is_ok());
        assert!(git.require_merged(&merged, "commit").is_ok());
        assert!(git.require_merged(&pull_request, "commit").is_err());
        assert!(git.require_merged(&"0".repeat(40), "commit").is_err());
        // A tag or a tree is not a commit, even when Git could resolve it to one.
        let tree = repository.git(&["rev-parse", "HEAD^{tree}"]);
        assert!(git.identity(&tree).is_err());
    }

    #[test]
    fn identity_counts_the_first_parents() {
        let repository = Repository::new("identity");
        repository.commit(&[("a", b"1")]);
        let commit = repository.commit(&[("a", b"2")]);
        let identity = repository.reader().identity(&commit).unwrap();
        assert_eq!(identity.commit, commit);
        assert_eq!(identity.merges, 2);
        assert!(identity.epoch > 1_700_000_000);
    }

    #[test]
    fn a_graft_does_not_make_a_commit_merged() {
        let repository = Repository::new("graft");
        let merged = repository.commit(&[("a", b"1")]);
        repository.git(&["update-ref", BRANCHES[0], &merged]);
        repository.git(&["update-ref", BRANCHES[1], &merged]);
        repository.git(&["checkout", "--quiet", "--orphan", "other"]);
        let other = repository.commit(&[("a", b"2")]);
        fs::create_dir_all(repository.path().join(".git/info")).unwrap();
        fs::write(
            repository.path().join(".git/info/grafts"),
            format!("{merged} {other}\n"),
        )
        .unwrap();
        let git = repository.reader();
        assert!(git.require_merged(&other, "commit").is_err());
        assert!(git.require_merged(&merged, "commit").is_ok());
    }

    #[test]
    fn another_address_for_the_repository_is_refused() {
        let repository = Repository::new("address");
        let git = repository.reader();
        let address = || git.read(&["ls-remote", "--get-url", UPSTREAM]).unwrap();
        assert_eq!(address(), UPSTREAM);
        // A general rule, such as HTTPS to SSH, does not apply here.
        repository.git(&[
            "config",
            "url.git@github.com:.insteadOf",
            "https://github.com/",
        ]);
        assert_eq!(address(), UPSTREAM);
        // A rule for this very address does, and is refused before anything is fetched.
        repository.git(&[
            "config",
            "url.https://example.invalid/x.git.insteadOf",
            UPSTREAM,
        ]);
        assert_ne!(address(), UPSTREAM);
        assert!(git.fetch_merged_branches().is_err());
    }

    #[test]
    fn a_shallow_checkout_is_named() {
        let repository = Repository::new("shallow");
        let commit = repository.commit(&[("a", b"1")]);
        assert!(repository.reader().require_full_history().is_ok());
        fs::write(
            repository.path().join(".git/shallow"),
            format!("{commit}\n"),
        )
        .unwrap();
        assert!(repository.reader().require_full_history().is_err());
    }

    #[test]
    fn a_replaced_commit_is_read_as_it_was_approved() {
        let repository = Repository::new("replaced");
        let approved = repository.commit(&[("a", b"approved")]);
        let other = repository.commit(&[("a", b"other")]);
        repository.git(&["replace", &approved, &other]);
        let git = repository.reader();
        let tree = git.tree(&approved).unwrap();
        assert_eq!(git.objects().unwrap().read(&tree[0]).unwrap(), b"approved");
    }

    #[test]
    fn utc_iso_formatting_matches_known_dates() {
        assert_eq!(format_utc_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_iso(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(format_utc_iso(1_798_761_600), "2027-01-01T00:00:00Z");
    }

    #[test]
    fn relation_and_strict_ancestor_cover_all_cases() {
        let repository = Repository::new("relation");
        let first = repository.commit(&[("a", b"1")]);
        let second = repository.commit(&[("a", b"2")]);
        repository.git(&["checkout", "--quiet", "-b", "side", &first]);
        let side = repository.commit(&[("b", b"side")]);
        let git = repository.reader();

        assert_eq!(git.relation(&second, &second).unwrap(), Relation::Same);
        assert_eq!(git.relation(&second, &first).unwrap(), Relation::Newer);
        assert_eq!(git.relation(&first, &second).unwrap(), Relation::Older);
        assert_eq!(git.relation(&second, &side).unwrap(), Relation::Diverged);
        assert_eq!(
            git.relation(&second, &"f".repeat(40)).unwrap(),
            Relation::Unknown
        );

        assert!(git.is_strict_ancestor(&first, &second).unwrap());
        assert!(!git.is_strict_ancestor(&second, &second).unwrap());
        assert!(!git.is_strict_ancestor(&second, &first).unwrap());
        assert!(!git.is_strict_ancestor(&side, &second).unwrap());

        // A fatal merge-base error (exit 128 on an unknown object) must error, not report false.
        let missing = "f".repeat(40);
        assert!(matches!(
            git.is_ancestor(&missing, &second),
            Err(Failure::Refused(_))
        ));
        assert!(matches!(
            git.is_strict_ancestor(&missing, &second),
            Err(Failure::Refused(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn relation_propagates_blocked_failure_from_git() {
        let dir = TempDir::new("relation-blocked");
        let fake_bin = dir.0.join("bin");
        fs::create_dir_all(&fake_bin).unwrap();
        fs::write(
            fake_bin.join("git.cmd"),
            "@echo off\r\necho error: could not execute process (os error 4551) 1>&2\r\nexit /b 101\r\n",
        )
        .unwrap();
        let path_env = std::ffi::OsString::from(&fake_bin);
        let tools = Tools::new_with_path_for_test(&path_env, &dir.0.join("cache"));
        let git = Git::new(&tools, &dir.0);
        let err = git.relation(&"a".repeat(40), &"b".repeat(40)).unwrap_err();
        assert!(matches!(err, Failure::Blocked(_)), "{err}");
    }

    #[test]
    fn fetch_merged_branches_resolves_dev_from_bare_remote() {
        let bare = Repository::new("bare-remote");
        let first = bare.commit(&[("a", b"1")]);
        bare.git(&["branch", "dev", &first]);
        let bare_repo = bare.dir.0.join("remote.git");
        bare.git(&[
            "clone",
            "--quiet",
            "--bare",
            bare.path().to_str().unwrap(),
            bare_repo.to_str().unwrap(),
        ]);

        // Verify fetching `dev` from the bare remote populates `refs/pt-build/dev`.
        let local = Repository::new("fetch-client");
        local.git(&[
            "fetch",
            "--quiet",
            bare_repo.to_str().unwrap(),
            "main:refs/heads/fetched",
        ]);
        local.git(&["checkout", "--quiet", "fetched"]);
        let git = Git::with_upstream(&local.tools, &local.path(), bare_repo.to_str().unwrap());
        git.fetch_merged_branches().unwrap();
        assert_eq!(git.resolve_commit(DEV_BRANCH).unwrap(), first);
        assert_eq!(git.commit_title(&first).unwrap(), "Test");
    }
}
