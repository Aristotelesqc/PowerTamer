#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cli;
mod clock;
mod core;
mod events;
mod gate;
mod journal;
mod log;
mod monitors;
mod paths;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod singleton;
mod workers;

use cli::ForgetTarget;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Run {
        log_dir: Option<PathBuf>,
        journal_dir: Option<PathBuf>,
    },
    Version,
    ListMonitors,
    RestoreOwned {
        journal_dir: Option<PathBuf>,
    },
    Forget {
        target: ForgetTarget,
        journal_dir: Option<PathBuf>,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum CliError {
    MissingLogDir,
    MissingJournalDir,
    MissingForgetTarget,
    ConflictingActions,
    UnknownArg(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RequestedMode {
    Run,
    Version,
    ListMonitors,
    RestoreOwned,
    Forget(ForgetTarget),
}

fn parse_args<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let _program = iter.next();
    let mut log_dir = None;
    let mut journal_dir = None;
    let mut mode: Option<RequestedMode> = None;

    while let Some(arg) = iter.next() {
        if arg == "--version" {
            set_mode(&mut mode, RequestedMode::Version)?;
        } else if arg == "--list-monitors" {
            set_mode(&mut mode, RequestedMode::ListMonitors)?;
        } else if arg == "--restore-owned" {
            set_mode(&mut mode, RequestedMode::RestoreOwned)?;
        } else if arg == "--forget" {
            let value = iter.next().ok_or(CliError::MissingForgetTarget)?;
            if value.is_empty() {
                return Err(CliError::MissingForgetTarget);
            }
            set_mode(
                &mut mode,
                RequestedMode::Forget(ForgetTarget::parse(&value)),
            )?;
        } else if let Some(value) = arg.strip_prefix("--forget=") {
            if value.is_empty() {
                return Err(CliError::MissingForgetTarget);
            }
            set_mode(&mut mode, RequestedMode::Forget(ForgetTarget::parse(value)))?;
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
        } else if arg == "--journal-dir" {
            let value = iter.next().ok_or(CliError::MissingJournalDir)?;
            if value.is_empty() {
                return Err(CliError::MissingJournalDir);
            }
            journal_dir = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--journal-dir=") {
            if value.is_empty() {
                return Err(CliError::MissingJournalDir);
            }
            journal_dir = Some(PathBuf::from(value));
        } else {
            return Err(CliError::UnknownArg(arg));
        }
    }

    match mode.unwrap_or(RequestedMode::Run) {
        RequestedMode::Run => Ok(CliAction::Run {
            log_dir,
            journal_dir,
        }),
        RequestedMode::Version => Ok(CliAction::Version),
        RequestedMode::ListMonitors => Ok(CliAction::ListMonitors),
        RequestedMode::RestoreOwned => Ok(CliAction::RestoreOwned { journal_dir }),
        RequestedMode::Forget(target) => Ok(CliAction::Forget {
            target,
            journal_dir,
        }),
    }
}

fn set_mode(slot: &mut Option<RequestedMode>, next: RequestedMode) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::ConflictingActions);
    }
    *slot = Some(next);
    Ok(())
}

fn main() -> ExitCode {
    match parse_args(std::env::args()) {
        Ok(CliAction::Run {
            log_dir,
            journal_dir,
        }) => run_platform(log_dir, journal_dir),
        other => {
            attach_parent_console();
            match other {
                Ok(CliAction::Version) => {
                    cli::write_stdout_lines(&[format!("powertamer {}", env!("CARGO_PKG_VERSION"))]);
                    ExitCode::SUCCESS
                }
                Ok(CliAction::ListMonitors) => cli::run_list_monitors(),
                Ok(CliAction::RestoreOwned { journal_dir }) => cli::run_restore_owned(journal_dir),
                Ok(CliAction::Forget {
                    target,
                    journal_dir,
                }) => cli::run_forget(target, journal_dir),
                Ok(CliAction::Run { .. }) => unreachable!(),
                Err(CliError::MissingLogDir) => {
                    cli::write_stderr_line("powertamer: missing_arg: --log-dir");
                    ExitCode::from(2)
                }
                Err(CliError::MissingJournalDir) => {
                    cli::write_stderr_line("powertamer: missing_arg: --journal-dir");
                    ExitCode::from(2)
                }
                Err(CliError::MissingForgetTarget) => {
                    cli::write_stderr_line("powertamer: missing_arg: --forget");
                    ExitCode::from(2)
                }
                Err(CliError::ConflictingActions) => {
                    cli::write_stderr_line("powertamer: conflicting_args");
                    ExitCode::from(2)
                }
                Err(CliError::UnknownArg(arg)) => {
                    cli::write_stderr_line(&format!("powertamer: unknown_arg: {arg}"));
                    ExitCode::from(2)
                }
            }
        }
    }
}

#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

    // SAFETY: Attaching to the parent process's console has no preconditions; failure when
    // no parent console exists (e.g., launched from Explorer or a service) is ignored.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(not(windows))]
fn attach_parent_console() {}

#[cfg(windows)]
fn run_platform(log_dir: Option<PathBuf>, journal_dir: Option<PathBuf>) -> ExitCode {
    core::run(log_dir, journal_dir)
}

#[cfg(not(windows))]
fn run_platform(_log_dir: Option<PathBuf>, _journal_dir: Option<PathBuf>) -> ExitCode {
    cli::write_stderr_line("powertamer requires Windows");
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
            Ok(CliAction::Run {
                log_dir: None,
                journal_dir: None,
            })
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
    fn parses_log_and_journal_dir_variants() {
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--log-dir",
                "logs",
                "--journal-dir=journal"
            ])),
            Ok(CliAction::Run {
                log_dir: Some(PathBuf::from("logs")),
                journal_dir: Some(PathBuf::from("journal")),
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir=logs"])),
            Ok(CliAction::Run {
                log_dir: Some(PathBuf::from("logs")),
                journal_dir: None,
            })
        );
    }

    #[test]
    fn parses_monitor_and_recovery_flags() {
        assert_eq!(
            parse_args(args(&["powertamer", "--list-monitors"])),
            Ok(CliAction::ListMonitors)
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--restore-owned",
                "--journal-dir",
                "jdir"
            ])),
            Ok(CliAction::RestoreOwned {
                journal_dir: Some(PathBuf::from("jdir")),
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--forget", "all"])),
            Ok(CliAction::Forget {
                target: ForgetTarget::All,
                journal_dir: None,
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--forget=rec-123"])),
            Ok(CliAction::Forget {
                target: ForgetTarget::RecordId("rec-123".to_string()),
                journal_dir: None,
            })
        );
    }

    #[test]
    fn rejects_invalid_and_conflicting_args() {
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir"])),
            Err(CliError::MissingLogDir)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir="])),
            Err(CliError::MissingLogDir)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--journal-dir"])),
            Err(CliError::MissingJournalDir)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--forget"])),
            Err(CliError::MissingForgetTarget)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--list-monitors", "--restore-owned"])),
            Err(CliError::ConflictingActions)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--bogus"])),
            Err(CliError::UnknownArg("--bogus".to_string()))
        );
    }
}
