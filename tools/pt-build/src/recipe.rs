//! How a sealed copy is built: the tools with their versions, and every input that is not in the
//! copy itself (ADR 0029 §2). A person approves its digest together with the source.

use crate::cache::failed;
use crate::source::{Listing, new_hasher};
use crate::tools::{self, Tools};
use crate::{BuildResult, Failure, Result, git::Identity, sha256};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Raise it whenever `compile` builds differently.
const RECIPE_VERSION: u32 = 2;
const TARGET: &str = "x86_64-pc-windows-msvc";
const LOCKFILES: [&str; 3] = [
    "Cargo.lock",
    "apps/ui/src-tauri/Cargo.lock",
    "apps/ui/pnpm-lock.yaml",
];
/// The build script that reads the explicit identity, and the name it must know.
const IDENTITY_READER: &str = "crates/powertamer/src/build_info/environment.rs";
const IDENTITY_INPUT: &str = "POWERTAMER_SOURCE_COMMIT";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    recipe_version: u32,
    /// The commit with its date and count, which the build embeds.
    pub(crate) identity: Identity,
    /// The merged commit that `pt-build` itself was built from.
    tool_commit: String,
    target: String,
    profile: String,
    channel: String,
    /// The versions the commit asks for.
    pinned: Pinned,
    rustc: String,
    cargo: String,
    node: String,
    pnpm: String,
    msvc: String,
    windows_sdk: String,
    lockfiles: BTreeMap<String, String>,
    /// Cargo and npm settings of this account, and Cargo settings of the folders above the copy, by
    /// place.
    settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pinned {
    rust: String,
    node: String,
    pnpm: String,
}

impl Recipe {
    /// Reads the sealed copy and asks each tool for its version. The tools run in `cache`, never
    /// in the copy, whose files could change what they do.
    pub(crate) fn resolve(
        tools: &Tools,
        source: &Path,
        listing: &Listing,
        cache: &Path,
        identity: &Identity,
        tool_commit: &str,
    ) -> BuildResult<Self> {
        let text = |path: &str| {
            listing.sha256(path)?;
            let path = source.join(path);
            fs::read_to_string(&path).map_err(|error| failed("read", &path, &error))
        };
        if !text(IDENTITY_READER)?.contains(IDENTITY_INPUT) {
            return Err(
                "this commit is too old: a copy of it cannot carry its own commit number".into(),
            );
        }
        let pinned = Pinned {
            rust: pinned_rust(&text("rust-toolchain.toml")?)?,
            node: pinned_node(&text(".node-version")?)?,
            pnpm: pinned_pnpm(&text("apps/ui/package.json")?)?,
        };
        let ask = |name: &str, argument: &str| -> BuildResult<String> {
            let mut command = tools.command(name, cache)?;
            settle(&mut command, &pinned.rust).arg(argument);
            tools::output(command)
        };
        let rustc = ask("rustc", "-vV")?;
        require_rust(&rustc, &pinned.rust)?;
        let node = ask("node", "--version")?;
        require_major("Node.js", &pinned.node, &node)?;
        let pnpm = ask("pnpm", "--version").map_err(|error| match error {
            blocked @ Failure::Blocked(_) => blocked,
            other => Failure::Refused(format!(
                "{other}\nWith Corepack, choose a default version first: corepack install --global pnpm@{}",
                pinned.pnpm
            )),
        })?;
        require_major("pnpm", &pinned.pnpm, &pnpm)?;
        let mut lockfiles = BTreeMap::new();
        for path in LOCKFILES {
            lockfiles.insert(path.to_owned(), listing.sha256(path)?.to_owned());
        }
        Ok(Self {
            recipe_version: RECIPE_VERSION,
            identity: identity.clone(),
            tool_commit: tool_commit.to_owned(),
            target: TARGET.to_owned(),
            profile: "release".to_owned(),
            channel: "local".to_owned(),
            cargo: ask("cargo", "--version")?,
            pinned,
            rustc,
            node,
            pnpm,
            msvc: msvc(tools, cache)?,
            windows_sdk: windows_sdk()?,
            lockfiles,
            settings: settings(tools, source, cache)?,
        })
    }

    pub(crate) fn digest(&self) -> Result<String> {
        let json = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        let mut hasher = new_hasher()?;
        hasher.update(&json);
        Ok(sha256::to_hex(&hasher.finish()))
    }

    /// Asks Node.js and pnpm for their versions again, in the folder where they build: a version
    /// manager can choose another one there. Call it on a verified copy, since they read its files.
    pub(crate) fn require_same_in(&self, tools: &Tools, folder: &Path) -> BuildResult<()> {
        for (name, expected) in [("node", &self.node), ("pnpm", &self.pnpm)] {
            let mut command = tools.command(name, folder)?;
            settle(&mut command, &self.pinned.rust).arg("--version");
            let found = tools::output(command)?;
            if found != *expected {
                return Err(format!(
                    "{name} is {expected} elsewhere and {found} for PowerTamer. Make {found} the default version, then run prepare again."
                )
                .into());
            }
        }
        Ok(())
    }

    /// A build command in `folder`, with the variables this recipe stands for and nothing else.
    pub(crate) fn command(
        &self,
        tools: &Tools,
        name: &str,
        folder: &Path,
        target: &Path,
    ) -> Result<Command> {
        let identity = &self.identity;
        let mut command = tools.command(name, folder)?;
        settle(&mut command, &self.pinned.rust)
            .env("CARGO_TARGET_DIR", target)
            .env("CARGO_INCREMENTAL", "0")
            .env("CI", "true")
            .env("POWERTAMER_BUILD_CHANNEL", &self.channel)
            .env(IDENTITY_INPUT, &identity.commit)
            .env("POWERTAMER_SOURCE_EPOCH", identity.epoch.to_string())
            .env("POWERTAMER_SOURCE_MERGES", identity.merges.to_string());
        Ok(command)
    }
}

/// Keeps rustup, Corepack and pnpm from choosing or downloading another version by themselves.
fn settle<'a>(command: &'a mut Command, rust: &str) -> &'a mut Command {
    command
        .env("RUSTUP_TOOLCHAIN", rust)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env("COREPACK_ENABLE_PROJECT_SPEC", "0")
        .env("COREPACK_ENABLE_NETWORK", "0")
        .env("npm_config_manage_package_manager_versions", "false")
}

fn version(text: &str, count: usize) -> Option<&str> {
    let parts: Vec<_> = text.split('.').collect();
    let number = |part: &&str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (parts.len() == count && parts.iter().all(number)).then_some(text)
}

fn pinned_rust(toolchain: &str) -> Result<String> {
    toolchain
        .lines()
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == "channel")
        .and_then(|(_, value)| version(value.trim().trim_matches('"'), 3))
        .map(str::to_owned)
        .ok_or_else(|| "rust-toolchain.toml does not name one Rust version".into())
}

fn pinned_node(text: &str) -> Result<String> {
    version(text.trim(), 3)
        .map(str::to_owned)
        .ok_or_else(|| ".node-version does not name one Node.js version".into())
}

fn pinned_pnpm(package: &str) -> Result<String> {
    serde_json::from_str::<serde_json::Value>(package)
        .ok()
        .and_then(|package| {
            let manager = package.get("packageManager")?.as_str()?;
            version(manager.strip_prefix("pnpm@")?, 3).map(str::to_owned)
        })
        .ok_or_else(|| "apps/ui/package.json does not name one pnpm version".into())
}

fn require_rust(rustc: &str, pinned: &str) -> Result<()> {
    let field = |name: &str| {
        rustc
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
    };
    if field("release") != Some(pinned) {
        return Err(format!(
            "Rust {pinned} is needed. Install it with: rustup toolchain install {pinned}"
        ));
    }
    if field("host") != Some(TARGET) {
        return Err(format!("the Rust toolchain must be the {TARGET} one"));
    }
    Ok(())
}

/// The exact version is in the recipe that a person approves. Another major version is refused.
fn require_major(name: &str, pinned: &str, found: &str) -> Result<()> {
    let major = |text: &str| {
        text.trim_start_matches('v')
            .split('.')
            .next()
            .map(str::to_owned)
    };
    if major(pinned) == major(found) {
        Ok(())
    } else {
        Err(format!(
            "{name} {pinned} is needed, and {found} was found. Install that version, then run this again."
        ))
    }
}

/// Cargo and pnpm also read settings outside the copy, and they can change the result.
fn settings(tools: &Tools, source: &Path, cache: &Path) -> BuildResult<BTreeMap<String, String>> {
    let mut found = BTreeMap::new();
    for (variable, file) in [
        ("USERPROFILE", ".npmrc"),
        ("LOCALAPPDATA", "pnpm/config/rc"),
        ("LOCALAPPDATA", "pnpm/config/config.yaml"),
        ("APPDATA", "npm/etc/npmrc"),
    ] {
        if let Some(folder) = std::env::var_os(variable) {
            let path = Path::new(&folder).join(file);
            if path.is_file() {
                found.insert(format!("npm/{file}"), hash(&path)?);
            }
        }
    }
    // The global settings of npm are beside Node.js.
    let mut node = tools.command("node", cache)?;
    node.args(["-p", "process.execPath"]);
    let path = PathBuf::from(tools::output(node)?)
        .with_file_name("etc")
        .join("npmrc");
    if path.is_file() {
        found.insert("npm/node/etc/npmrc".into(), hash(&path)?);
    }
    let home = tools::resolve_cargo_home(
        std::env::var_os("CARGO_HOME").as_deref(),
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).as_deref(),
    )?;
    let above = source
        .ancestors()
        .skip(1)
        .enumerate()
        .map(|(level, folder)| (format!("above-{}", level + 1), folder.join(".cargo")));
    for (place, folder) in std::iter::once(("home".to_owned(), home)).chain(above) {
        for name in ["config", "config.toml"] {
            let path = folder.join(name);
            if path.is_file() {
                let text =
                    fs::read_to_string(&path).map_err(|error| failed("read", &path, &error))?;
                if includes_files(&text) {
                    return Err(format!(
                        "{} includes other files, which the approval would not cover",
                        path.display()
                    )
                    .into());
                }
                found.insert(format!("cargo/{place}/{name}"), hash(&path)?);
            }
        }
    }
    Ok(found)
}

fn hash(path: &Path) -> Result<String> {
    sha256::file_size_and_sha256(path)
        .map(|(_, hash)| hash)
        .map_err(|error| failed("read", path, &error))
}

/// Whether Cargo settings may name other files (`include`) or use backslash escapes inside a
/// quoted key, which could spell `include` in TOML. Says yes too often rather than not enough:
/// any key that starts with `include` or escapes a basic-string key segment counts.
fn includes_files(settings: &str) -> bool {
    // Cargo skips a byte order mark, which Windows PowerShell writes.
    settings
        .trim_start_matches('\u{feff}')
        .lines()
        .any(key_includes_or_escapes)
}

fn key_includes_or_escapes(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return false;
    }
    if let Some(after_open) = trimmed.strip_prefix('[') {
        let (double, mut rest) = match after_open.strip_prefix('[') {
            Some(rest) => (true, rest),
            None => (false, after_open),
        };
        let mut suspect = false;
        let mut first = true;
        loop {
            rest = rest.trim_start();
            let Some((segment, has_escape, after_seg)) = parse_key_segment(rest) else {
                return false;
            };
            suspect |= has_escape || (first && segment.starts_with("include"));
            first = false;
            rest = after_seg.trim_start();
            if let Some(after_dot) = rest.strip_prefix('.') {
                rest = after_dot;
            } else {
                break;
            }
        }
        let closing = if double { "]]" } else { "]" };
        let Some(after_close) = rest.strip_prefix(closing) else {
            return false;
        };
        let after_close = after_close.trim_start();
        return suspect && (after_close.is_empty() || after_close.starts_with('#'));
    }
    let mut rest = trimmed;
    let mut suspect = false;
    let mut first = true;
    loop {
        rest = rest.trim_start();
        let Some((segment, has_escape, after_seg)) = parse_key_segment(rest) else {
            return false;
        };
        suspect |= has_escape || (first && segment.starts_with("include"));
        first = false;
        rest = after_seg.trim_start();
        if let Some(after_dot) = rest.strip_prefix('.') {
            rest = after_dot;
        } else {
            return suspect && rest.starts_with('=');
        }
    }
}

/// Parses one TOML key segment (`bare`, `"basic"`, or `'literal'`). Returns the unquoted text,
/// whether a basic string contained a backslash escape, and the remaining slice.
fn parse_key_segment(input: &str) -> Option<(&str, bool, &str)> {
    if let Some(inner) = input.strip_prefix('"') {
        let mut has_escape = false;
        let mut chars = inner.char_indices();
        while let Some((index, ch)) = chars.next() {
            match ch {
                '\\' => {
                    has_escape = true;
                    let _ = chars.next();
                }
                '"' => return Some((&inner[..index], has_escape, &inner[index + 1..])),
                _ => {}
            }
        }
        None
    } else if let Some(inner) = input.strip_prefix('\'') {
        let end = inner.find('\'')?;
        Some((&inner[..end], false, &inner[end + 1..]))
    } else {
        let end = input
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
            .unwrap_or(input.len());
        (end > 0).then_some((&input[..end], false, &input[end..]))
    }
}

#[cfg(windows)]
fn program_files_x86() -> Result<PathBuf> {
    std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .ok_or_else(|| "ProgramFiles(x86) is not set".into())
}

/// The version of the newest Visual Studio C++ tools, the ones that rustc links with.
#[cfg(windows)]
fn msvc(_tools: &Tools, _cache: &Path) -> BuildResult<String> {
    const MISSING: &str =
        "the Visual Studio C++ build tools were not found. Install them, then run this again.";
    let installer = program_files_x86()?.join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    let mut vswhere = Command::new(installer);
    vswhere
        .args([
            "-latest",
            "-products",
            "*",
            "-utf8",
            "-property",
            "installationPath",
        ])
        .args([
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        ]);
    let folder = match tools::output(vswhere) {
        Ok(folder) => folder,
        Err(blocked @ Failure::Blocked(_)) => return Err(blocked),
        Err(_) => return Err(MISSING.into()),
    };
    if folder.is_empty() {
        return Err(MISSING.into());
    }
    let path = Path::new(&folder).join(r"VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt");
    fs::read_to_string(&path)
        .map(|text| text.trim().to_owned())
        .map_err(|error| failed("read", &path, &error).into())
}

/// The newest Windows SDK that has the x64 libraries.
#[cfg(windows)]
fn windows_sdk() -> Result<String> {
    let folder = program_files_x86()?.join(r"Windows Kits\10\Lib");
    let number = |name: &str| -> Option<Vec<u32>> {
        name.split('.').map(|part| part.parse().ok()).collect()
    };
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join(r"um\x64\kernel32.lib").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| Some((number(&name)?, name)))
        .max()
        .map(|(_, name)| name)
        .ok_or_else(|| "the Windows SDK was not found. Install it, then run this again.".into())
}

#[cfg(not(windows))]
fn msvc(_tools: &Tools, _cache: &Path) -> BuildResult<String> {
    Err("PowerTamer is only built on Windows".into())
}

#[cfg(not(windows))]
fn windows_sdk() -> Result<String> {
    Err("PowerTamer is only built on Windows".into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample(identity: Identity) -> Recipe {
        Recipe {
            recipe_version: RECIPE_VERSION,
            identity,
            tool_commit: "2".repeat(40),
            target: TARGET.into(),
            profile: "release".into(),
            channel: "local".into(),
            pinned: Pinned {
                rust: "1.100.0".into(),
                node: "26.12.1".into(),
                pnpm: "10.28.0".into(),
            },
            rustc: "rustc 1.100.0".into(),
            cargo: "cargo 1.100.0".into(),
            node: "v26.12.1".into(),
            pnpm: "10.28.0".into(),
            msvc: "14.50.1".into(),
            windows_sdk: "10.0.26100.0".into(),
            lockfiles: BTreeMap::new(),
            settings: BTreeMap::new(),
        }
    }

    #[test]
    fn versions_come_from_the_files_of_the_commit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
        assert!(pinned_rust(&read("rust-toolchain.toml")).is_ok());
        assert!(pinned_node(&read(".node-version")).is_ok());
        assert!(pinned_pnpm(&read("apps/ui/package.json")).is_ok());
        assert!(read(IDENTITY_READER).contains(IDENTITY_INPUT));
        for path in LOCKFILES {
            assert!(root.join(path).is_file(), "{path}");
        }

        for text in [
            "",
            "channel = \"stable\"",
            "channel = \"1.100\"",
            "channel = \"+x\"",
        ] {
            assert!(pinned_rust(text).is_err(), "{text}");
        }
        assert!(pinned_node("lts/*").is_err());
        for text in ["", "{}", r#"{"packageManager":"npm@10.0.0"}"#] {
            assert!(pinned_pnpm(text).is_err(), "{text}");
        }
    }

    #[test]
    fn another_toolchain_is_refused() {
        let good = "rustc 1.100.0 (abc)\nhost: x86_64-pc-windows-msvc\nrelease: 1.100.0";
        assert!(require_rust(good, "1.100.0").is_ok());
        assert!(require_rust(good, "1.101.0").is_err());
        assert!(require_rust(&good.replace("msvc", "gnu"), "1.100.0").is_err());
        assert!(require_major("Node.js", "26.12.1", "v26.1.0").is_ok());
        assert!(require_major("Node.js", "26.12.1", "v24.12.1").is_err());
        assert!(require_major("pnpm", "10.28.0", "").is_err());
    }

    #[test]
    fn cargo_settings_that_include_files_are_found() {
        for text in [
            "include = \"other.toml\"",
            "[net]\nretry = 2\n  include=[\"a\"]",
            "\"include\" = \"a\"",
            "'include' = \"a\"",
            "[[include]]\npath = \"a\"",
            "\u{feff}include = [\"a\"]",
            r#""\u0069nclude" = "extra.toml""#,
            r#""\U00000069nclude" = ["extra.toml"]"#,
            r#"foo."\u0069nclude" = "extra.toml""#,
            r#"["\u0069nclude"]"#,
            r#"[["\u0069nclude"]]"#,
            r#""a\"include" = "extra.toml""#,
            r#""\u0069nclude" = "extra.toml" # comment"#,
        ] {
            assert!(includes_files(text), "{text}");
        }
        for valid in [
            "[build]\njobs = 4 # include\n",
            "[build]\njobs = 4 # \"\\u0069nclude\" = \"a\"\n",
            "[target.x86_64-pc-windows-msvc]\nlinker = \"C:\\\\tools\\\\link.exe\"\n",
            "[build]\nrustflags = [\n  \"-C\",\n  \"link-arg=/LIBPATH:C:\\\\tools\\\\lib\",\n  \"link-arg=-L=C:\\\\tools\",\n]\n",
            "[target.'cfg(all(windows))']\nrustflags = [\"-C\", \"link-arg=/OPT:REF\"]\n",
        ] {
            assert!(!includes_files(valid), "{valid}");
        }
    }

    #[test]
    fn the_digest_changes_with_any_input() {
        let sample = || {
            sample(Identity {
                commit: "1".repeat(40),
                epoch: 1,
                merges: 1,
            })
        };
        let digest = sample().digest().unwrap();
        let mut linker = sample();
        linker.msvc = "14.50.2".into();
        let mut settings = sample();
        settings
            .settings
            .insert("cargo/home/config.toml".into(), "0".into());
        let mut tool = sample();
        tool.tool_commit = "3".repeat(40);
        let mut date = sample();
        date.identity.epoch = 2;
        for changed in [linker, settings, tool, date] {
            assert_ne!(changed.digest().unwrap(), digest);
        }
        let json = serde_json::to_string(&sample()).unwrap();
        let read: Recipe = serde_json::from_str(&json).unwrap();
        assert_eq!(read.digest().unwrap(), digest);
    }
}
