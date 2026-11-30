#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod core;
mod events;
mod log;
mod paths;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod singleton;

use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Run { log_dir: Option<PathBuf> },
    Version,
}

#[derive(Debug, PartialEq, Eq)]
enum CliError {
    MissingLogDir,
    UnknownArg(String),
}

fn parse_args<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let _program = iter.next();
    let mut log_dir = None;

    while let Some(arg) = iter.next() {
        if arg == "--version" {
            return Ok(CliAction::Version);
        } else if arg == "--log-dir" {
            let value = iter.next().ok_or(CliError::MissingLogDir)?;
            if value.is_empty() {
                return Err(CliError::MissingLogDir);
            }
            log_dir = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--log-dir=") {
            if value.is_empty() {
                return Err(CliError::MissingLogDir);
            }
            log_dir = Some(PathBuf::from(value));
        } else {
            return Err(CliError::UnknownArg(arg));
        }
    }

    Ok(CliAction::Run { log_dir })
}

fn main() -> ExitCode {
    match parse_args(std::env::args()) {
        Ok(CliAction::Version) => {
            println!("powertamer {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(CliAction::Run { log_dir }) => run_platform(log_dir),
        Err(CliError::MissingLogDir) => {
            eprintln!("powertamer: missing_arg: --log-dir");
            ExitCode::from(2)
        }
        Err(CliError::UnknownArg(arg)) => {
            eprintln!("powertamer: unknown_arg: {arg}");
            ExitCode::from(2)
        }
    }
}

#[cfg(windows)]
fn run_platform(log_dir: Option<PathBuf>) -> ExitCode {
    core::run(log_dir)
}

#[cfg(not(windows))]
fn run_platform(_log_dir: Option<PathBuf>) -> ExitCode {
    eprintln!("powertamer requires Windows");
    ExitCode::from(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_default_run() {
        assert_eq!(
            parse_args(args(&["powertamer"])),
            Ok(CliAction::Run { log_dir: None })
        );
    }

    #[test]
    fn parses_version_flag() {
        assert_eq!(
            parse_args(args(&["powertamer", "--version"])),
            Ok(CliAction::Version)
        );
    }

    #[test]
    fn parses_log_dir_variants() {
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir", "logs"])),
            Ok(CliAction::Run {
                log_dir: Some(PathBuf::from("logs")),
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir=logs"])),
            Ok(CliAction::Run {
                log_dir: Some(PathBuf::from("logs")),
            })
        );
    }

    #[test]
    fn rejects_invalid_args() {
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir"])),
            Err(CliError::MissingLogDir)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir="])),
            Err(CliError::MissingLogDir)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--bogus"])),
            Err(CliError::UnknownArg("--bogus".to_string()))
        );
    }
}
