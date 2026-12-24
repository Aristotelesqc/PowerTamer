//! Finds the build tools, and runs them with a known environment.

use crate::Result;
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The only variables a tool inherits. Everything else could change the build without showing in
/// the recipe: `RUSTFLAGS`, `CARGO_*`, `npm_config_*`, `NODE_OPTIONS`, `POWERTAMER_*`, `GIT_*`, or
/// what a Visual Studio prompt sets.
const INHERITED: &[&str] = &[
    "ALLUSERSPROFILE",
    "APPDATA",
    "CARGO_HOME",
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

/// Where the tools come from: the caller's `PATH`, without the entries that a sealed copy or the
/// current folder could answer for (ADR 0029 §2).
pub(crate) struct Tools {
    path: OsString,
}

impl Tools {
    pub(crate) fn new(cache: &Path) -> Result<Self> {
        let path = env::var_os("PATH").ok_or("PATH is not set")?;
        Self::with_path(&path, cache)
    }

    fn with_path(path: &OsString, cache: &Path) -> Result<Self> {
        let cache = cache.to_string_lossy().to_lowercase();
        let entries = env::split_paths(path).filter(|entry| {
            entry.is_absolute() && !entry.to_string_lossy().to_lowercase().starts_with(&cache)
        });
        let path =
            env::join_paths(entries).map_err(|error| format!("PATH is unusable: {error}"))?;
        Ok(Self { path })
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
        let trusted = Path::new(root).join("trusted");
        let path = env::join_paths([
            PathBuf::from("."),
            PathBuf::from("bin"),
            cache.join("s").join("bin"),
            trusted.clone(),
        ])
        .unwrap();
        let tools = Tools::with_path(&path, &cache).unwrap();
        assert_eq!(
            env::split_paths(&tools.path).collect::<Vec<_>>(),
            vec![trusted]
        );
    }

    #[test]
    fn build_flags_are_never_inherited() {
        for name in INHERITED {
            let name = name.to_ascii_uppercase();
            assert!(!name.starts_with("RUSTC") && !name.ends_with("FLAGS"));
            assert!(!name.starts_with("POWERTAMER") && !name.starts_with("GIT_"));
            assert!(!name.starts_with("NPM_") && !name.starts_with("NODE_"));
            assert!(!name.starts_with("CARGO_") || name == "CARGO_HOME");
        }
    }
}
