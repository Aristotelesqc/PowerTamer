//! Finds the build tools, and runs them with a known environment.

use crate::Result;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The only variables a tool inherits. Everything else could change the build without showing in
/// the recipe: `RUSTFLAGS`, `CARGO_*`, `npm_config_*`, `NODE_OPTIONS`, `POWERTAMER_*`, `GIT_*`, or
/// what a Visual Studio prompt sets.
const INHERITED: &[&str] = &[
    "ALLUSERSPROFILE",
    "APPDATA",
    "CommonProgramFiles",
    "CommonProgramFiles(x86)",
    "CommonProgramW6432",
    "ComSpec",
    "HOME",
    "HOMEDRIVE",
    "HOMEPATH",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "LOCALAPPDATA",
    "NO_PROXY",
    "NUMBER_OF_PROCESSORS",
    "OS",
    "PATHEXT",
    "PNPM_HOME",
    "PROCESSOR_ARCHITECTURE",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "RUSTUP_HOME",
    "SystemDrive",
    "SystemRoot",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "windir",
];

/// Validates a `CARGO_HOME` value. Empty or unset means Cargo's default folder.
pub(crate) fn checked_cargo_home(value: Option<&OsStr>) -> Result<Option<PathBuf>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err("CARGO_HOME must be an absolute path".into());
    }
    Ok(Some(path))
}

/// Validates `CARGO_HOME` and falls back to the user's `.cargo` folder when unset or empty.
pub(crate) fn resolve_cargo_home(
    value: Option<&OsStr>,
    profile: Option<&OsStr>,
) -> Result<PathBuf> {
    if let Some(path) = checked_cargo_home(value)? {
        return Ok(path);
    }
    let profile_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let Some(profile) = profile.filter(|profile| !profile.is_empty()) else {
        return Err(format!(
            "{profile_var} is not set or empty; set {profile_var} or CARGO_HOME to an absolute path"
        ));
    };
    let path = PathBuf::from(profile);
    if !path.is_absolute() {
        return Err(format!(
            "{profile_var} must be an absolute path; set {profile_var} or CARGO_HOME to an absolute path"
        ));
    }
    Ok(path.join(".cargo"))
}

fn normalized_components(path: &Path) -> Vec<String> {
    path.components()
        .map(|component| {
            let text = component.as_os_str().to_string_lossy();
            if cfg!(windows) {
                text.replace('/', "\\").to_lowercase()
            } else {
                text.into_owned()
            }
        })
        .collect()
}

fn is_same_or_inside(entry: &Path, root: &Path) -> bool {
    let entry = normalized_components(entry);
    let root = normalized_components(root);
    !root.is_empty() && entry.starts_with(&root)
}

/// Where the tools come from: the caller's `PATH`, without the entries that a sealed copy or the
/// current folder could answer for (ADR 0029 §2).
pub(crate) struct Tools {
    path: OsString,
    cargo_home: Option<PathBuf>,
}

impl Tools {
    pub(crate) fn new(cache: &Path) -> Result<Self> {
        let path = env::var_os("PATH").ok_or("PATH is not set")?;
        let cargo_home = checked_cargo_home(env::var_os("CARGO_HOME").as_deref())?;
        let mut tools = Self::with_path(&path, cache)?;
        tools.cargo_home = cargo_home;
        Ok(tools)
    }

    fn with_path(path: &OsString, cache: &Path) -> Result<Self> {
        let entries = env::split_paths(path)
            .filter(|entry| entry.is_absolute() && !is_same_or_inside(entry, cache));
        let path =
            env::join_paths(entries).map_err(|error| format!("PATH is unusable: {error}"))?;
        Ok(Self {
            path,
            cargo_home: None,
        })
    }

    /// The first `name` on the filtered `PATH`, by its full path.
    fn find(&self, name: &str) -> Option<PathBuf> {
        let extensions: &[&str] = if cfg!(windows) {
            &[".exe", ".cmd"]
        } else {
            &[""]
        };
        env::split_paths(&self.path)
            .flat_map(|folder| {
                extensions
                    .iter()
                    .map(move |extension| folder.join(format!("{name}{extension}")))
            })
            .find(|file| file.is_file())
    }

    /// A command for `name` in `folder`, with only the inherited variables and the ones the caller
    /// adds. Nothing is installed when a tool is missing.
    pub(crate) fn command(&self, name: &str, folder: &Path) -> Result<Command> {
        let program = self.find(name).ok_or_else(|| {
            format!("{name} was not found on PATH. Install it, then run this again.")
        })?;
        Ok(self.command_at(&program, folder))
    }

    /// The same for a program that was not looked up, such as the core that was just built.
    pub(crate) fn command_at(&self, program: &Path, folder: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .envs(
                INHERITED
                    .iter()
                    .filter_map(|name| Some((name, env::var_os(name)?))),
            )
            .env("PATH", &self.path)
            .current_dir(folder)
            .stdin(Stdio::null());
        if let Some(cargo_home) = &self.cargo_home {
            command.env("CARGO_HOME", cargo_home);
        }
        command
    }
}

/// Runs `command` and returns its standard output, trimmed.
pub(crate) fn output(mut command: Command) -> Result<String> {
    let name = display(&command);
    let output = command
        .output()
        .map_err(|error| format!("{name} could not run: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{name} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map(|text| text.trim().to_owned())
        .map_err(|_| format!("{name} did not answer in UTF-8"))
}

/// Runs `command` with everything it prints on our standard error, which keeps standard output
/// for the result.
pub(crate) fn run(mut command: Command) -> Result<()> {
    let name = display(&command);
    eprintln!("pt-build: running {name}");
    let status = command
        .stdout(std::io::stderr())
        .status()
        .map_err(|error| format!("{name} could not run: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name} failed ({status})"))
    }
}

fn display(command: &Command) -> String {
    let program = Path::new(command.get_program())
        .file_stem()
        .unwrap_or_default();
    std::iter::once(program)
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_entries_a_candidate_controls_are_dropped() {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        let cache = Path::new(root).join("Cache");
        let sibling_digit = Path::new(root).join("Cache2").join("bin");
        let sibling_suffix = Path::new(root).join("Cache-other").join("bin");
        let trusted = Path::new(root).join("trusted");
        let mut raw = vec![
            PathBuf::from("."),
            PathBuf::from("bin"),
            cache.clone(),
            cache.join("s").join("bin"),
        ];
        if cfg!(windows) {
            raw.push(PathBuf::from("C:/Cache/s/bin"));
        }
        raw.extend([
            sibling_digit.clone(),
            sibling_suffix.clone(),
            trusted.clone(),
        ]);
        let path = env::join_paths(raw).unwrap();
        let tools = Tools::with_path(&path, &cache).unwrap();
        assert_eq!(
            env::split_paths(&tools.path).collect::<Vec<_>>(),
            vec![sibling_digit, sibling_suffix, trusted]
        );
    }

    #[test]
    fn build_flags_are_never_inherited() {
        for name in INHERITED {
            let name = name.to_ascii_uppercase();
            assert!(!name.starts_with("RUSTC") && !name.ends_with("FLAGS"));
            assert!(!name.starts_with("POWERTAMER") && !name.starts_with("GIT_"));
            assert!(!name.starts_with("NPM_") && !name.starts_with("NODE_"));
            assert!(!name.starts_with("CARGO_"));
        }
    }

    #[test]
    fn cargo_home_is_validated_and_empty_is_stripped() {
        let profile = if cfg!(windows) {
            r"C:\Users\example"
        } else {
            "/home/example"
        };
        let custom = if cfg!(windows) {
            r"D:\cargo-home"
        } else {
            "/opt/cargo-home"
        };
        let default_home = PathBuf::from(profile).join(".cargo");

        // Unset or empty falls back to the profile default and is omitted from child env.
        for value in [None, Some(OsStr::new(""))] {
            assert_eq!(checked_cargo_home(value).unwrap(), None);
            assert_eq!(
                resolve_cargo_home(value, Some(OsStr::new(profile))).unwrap(),
                default_home
            );
        }

        // Missing, empty, or relative profile dir is rejected when CARGO_HOME is unset or empty.
        let profile_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let missing_err = Err(format!(
            "{profile_var} is not set or empty; set {profile_var} or CARGO_HOME to an absolute path"
        ));
        let relative_err = Err(format!(
            "{profile_var} must be an absolute path; set {profile_var} or CARGO_HOME to an absolute path"
        ));
        for value in [None, Some(OsStr::new(""))] {
            assert_eq!(resolve_cargo_home(value, None), missing_err);
            assert_eq!(resolve_cargo_home(value, Some(OsStr::new(""))), missing_err);
            for relative in ["profile", "./profile", "a/b"] {
                assert_eq!(
                    resolve_cargo_home(value, Some(OsStr::new(relative))),
                    relative_err
                );
            }
        }

        // Relative non-empty path is rejected.
        for relative in ["cargo", "./cargo", "a/b"] {
            assert_eq!(
                checked_cargo_home(Some(OsStr::new(relative))),
                Err("CARGO_HOME must be an absolute path".into())
            );
            assert_eq!(
                resolve_cargo_home(Some(OsStr::new(relative)), Some(OsStr::new(profile))),
                Err("CARGO_HOME must be an absolute path".into())
            );
        }

        // Absolute non-empty path is accepted and forwarded (even without a profile dir).
        let custom_path = PathBuf::from(custom);
        assert_eq!(
            checked_cargo_home(Some(OsStr::new(custom))).unwrap(),
            Some(custom_path.clone())
        );
        assert_eq!(
            resolve_cargo_home(Some(OsStr::new(custom)), Some(OsStr::new(profile))).unwrap(),
            custom_path
        );
        assert_eq!(
            resolve_cargo_home(Some(OsStr::new(custom)), None).unwrap(),
            custom_path
        );

        let cache = Path::new(if cfg!(windows) { r"C:\Cache" } else { "/cache" });
        let tools_empty = Tools::with_path(&OsString::new(), cache).unwrap();
        let command_empty = tools_empty.command_at(Path::new("cargo"), cache);
        assert!(
            command_empty
                .get_envs()
                .all(|(key, _)| key != OsStr::new("CARGO_HOME"))
        );

        let tools_custom = Tools {
            cargo_home: Some(custom_path.clone()),
            ..tools_empty
        };
        let command_custom = tools_custom.command_at(Path::new("cargo"), cache);
        assert_eq!(
            command_custom
                .get_envs()
                .find(|(key, _)| *key == OsStr::new("CARGO_HOME"))
                .and_then(|(_, value)| value),
            Some(custom_path.as_os_str())
        );
    }
}
