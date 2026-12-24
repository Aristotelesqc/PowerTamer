#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod build_info;
mod cli;
mod clock;
#[allow(dead_code, reason = "wired to the event loop with #239")]
mod collection;
mod core;
mod events;
mod gate;
mod i18n;
mod journal;
#[cfg(any(windows, test))]
mod keep_awake;
mod lighting;
mod log;
#[cfg(all(windows, any(powertamer_mock, test)))]
mod mock;
#[cfg(all(windows, powertamer_mock))]
mod mock_gate;
#[cfg(all(windows, powertamer_mock))]
mod mock_launcher;
#[cfg(any(powertamer_mock, test))]
#[allow(
    dead_code,
    reason = "isolated test scenarios until the real core serves telemetry (#397)"
)]
mod mock_telemetry;
#[cfg(all(windows, powertamer_mock))]
mod mock_tray;
mod monitors;
mod paths;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod platform;
mod quit;
#[cfg(windows)]
mod request;
#[cfg(windows)]
mod section_settings;
#[cfg(windows)]
mod singleton;
#[allow(dead_code, reason = "the pure tier engine is wired in a later slice")]
mod tiers;
#[cfg(any(windows, test))]
mod tray;
#[cfg(windows)]
mod ui_launcher;
#[allow(dead_code, reason = "Consumed by the updater service in a later slice")]
mod updater;
mod workers;

use autostart::Action as AutostartAction;
use cli::ForgetTarget;
#[cfg(powertamer_mock)]
use powertamer_contracts::{MockPipeTag, MockProfile};
use std::path::PathBuf;
use std::process::ExitCode;

/// Internal startup flags passed by the update supervisor (ADR 0009 §3 step 5).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct UpdateStartup {
    pub(crate) verify_tx_id: Option<String>,
    pub(crate) ready_handle: Option<usize>,
    pub(crate) commit_handle: Option<usize>,
    pub(crate) rolled_back: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Run {
        log_dir: Option<PathBuf>,
        journal_dir: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        background: bool,
        update: UpdateStartup,
    },
    Version,
    Help,
    #[cfg(powertamer_mock)]
    Mock {
        tag: MockPipeTag,
        profile: MockProfile,
        tray: bool,
        states: Vec<(String, String)>,
    },
    ListMonitors {
        config_dir: Option<PathBuf>,
    },
    OptIn {
        resource_id: String,
        wake_at_lock: Option<bool>,
        config_dir: Option<PathBuf>,
    },
    OptOut {
        resource_id: String,
        wake_at_lock: Option<bool>,
        config_dir: Option<PathBuf>,
    },
    KeepAwake {
        enabled: bool,
        config_dir: Option<PathBuf>,
    },
    RestoreOwned {
        journal_dir: Option<PathBuf>,
    },
    Autostart(AutostartAction),
    Uninstall {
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
    MissingConfigDir,
    MissingForgetTarget,
    MissingOptInTarget,
    MissingOptOutTarget,
    MissingWakeAtLock,
    InvalidWakeAtLock(String),
    #[cfg(powertamer_mock)]
    InvalidMockState,
    #[cfg(powertamer_mock)]
    InvalidMockPipeTag,
    #[cfg(powertamer_mock)]
    DuplicateMockPipe,
    #[cfg(powertamer_mock)]
    InvalidMockProfile,
    #[cfg(powertamer_mock)]
    DuplicateMockProfile,
    #[cfg(powertamer_mock)]
    MockProfileRequiresMock,
    #[cfg(powertamer_mock)]
    MockPipeRequiresMock,
    #[cfg(powertamer_mock)]
    MockTrayRequiresMock,
    #[cfg(powertamer_mock)]
    DuplicateMockTray,
    MissingKeepAwake,
    InvalidKeepAwake(String),
    MissingAutostart,
    InvalidAutostart(String),
    ConflictingActions,
    UnknownArg(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RequestedMode {
    Run,
    RunBackground,
    Version,
    Help,
    #[cfg(powertamer_mock)]
    Mock,
    ListMonitors,
    OptIn(String),
    OptOut(String),
    KeepAwake(bool),
    RestoreOwned,
    Autostart(AutostartAction),
    Uninstall,
    Forget(ForgetTarget),
}

fn parse_bool_flag(raw: &str) -> Result<bool, CliError> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(CliError::InvalidWakeAtLock(other.to_string())),
    }
}

fn parse_keep_awake(raw: &str) -> Result<RequestedMode, CliError> {
    match raw {
        "on" => Ok(RequestedMode::KeepAwake(true)),
        "off" => Ok(RequestedMode::KeepAwake(false)),
        "" => Err(CliError::MissingKeepAwake),
        other => Err(CliError::InvalidKeepAwake(other.to_owned())),
    }
}

fn parse_autostart(raw: &str) -> Result<RequestedMode, CliError> {
    let action = match raw {
        "on" => AutostartAction::On,
        "off" => AutostartAction::Off,
        "status" => AutostartAction::Status,
        "" => return Err(CliError::MissingAutostart),
        other => return Err(CliError::InvalidAutostart(other.to_owned())),
    };
    Ok(RequestedMode::Autostart(action))
}

fn parse_args<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let _program = iter.next();
    let mut log_dir = None;
    let mut journal_dir = None;
    let mut config_dir = None;
    let mut wake_at_lock = None;
    let mut update_verify_tx: Option<String> = None;
    let mut ready_handle: Option<usize> = None;
    let mut commit_handle: Option<usize> = None;
    let mut update_rolled_back = false;
    #[cfg(powertamer_mock)]
    let mut mock_tag = None;
    #[cfg(powertamer_mock)]
    let mut mock_profile: Option<MockProfile> = None;
    #[cfg(powertamer_mock)]
    let mut mock_tray = false;
    #[cfg(powertamer_mock)]
    let mut mock_states = Vec::new();
    let mut mode: Option<RequestedMode> = None;

    while let Some(arg) = iter.next() {
        #[cfg(powertamer_mock)]
        {
            if arg == "--mock" {
                set_mode(&mut mode, RequestedMode::Mock)?;
                continue;
            }
            if arg == "--tray" {
                if mock_tray {
                    return Err(CliError::DuplicateMockTray);
                }
                mock_tray = true;
                continue;
            }
            if let Some(value) = arg.strip_prefix("--mock-state=") {
                let (section, scenario) =
                    value.split_once('=').ok_or(CliError::InvalidMockState)?;
                mock_states.push((section.into(), scenario.into()));
                continue;
            }
            let profile = if arg == "--mock-profile" {
                Some(iter.next().ok_or(CliError::InvalidMockProfile)?)
            } else {
                arg.strip_prefix("--mock-profile=").map(str::to_owned)
            };
            if let Some(profile) = profile {
                if mock_profile.is_some() {
                    return Err(CliError::DuplicateMockProfile);
                }
                mock_profile =
                    Some(MockProfile::parse(&profile).map_err(|_| CliError::InvalidMockProfile)?);
                continue;
            }
            let tag = if arg == "--mock-pipe" {
                Some(iter.next().ok_or(CliError::InvalidMockPipeTag)?)
            } else {
                arg.strip_prefix("--mock-pipe=").map(str::to_owned)
            };
            if let Some(tag) = tag {
                if mock_tag.is_some() {
                    return Err(CliError::DuplicateMockPipe);
                }
                mock_tag =
                    Some(MockPipeTag::parse(&tag).map_err(|_| CliError::InvalidMockPipeTag)?);
                continue;
            }
        }
        if arg == "--version" {
            set_mode(&mut mode, RequestedMode::Version)?;
        } else if arg == "--help" {
            set_mode(&mut mode, RequestedMode::Help)?;
        } else if arg == "--background" {
            // The resident path is silent on a duplicate launch. Keep this mode
            // distinct from bare launches so #347 can activate Settings on manual starts only.
            set_mode(&mut mode, RequestedMode::RunBackground)?;
        } else if arg == "--update-verify" {
            let value = iter
                .next()
                .ok_or_else(|| CliError::UnknownArg("--update-verify".into()))?;
            if value.is_empty() || update_verify_tx.is_some() {
                return Err(CliError::ConflictingActions);
            }
            update_verify_tx = Some(value);
        } else if arg == "--ready-handle" {
            let value = iter
                .next()
                .ok_or_else(|| CliError::UnknownArg("--ready-handle".into()))?;
            let parsed = value
                .parse::<usize>()
                .ok()
                .filter(|&v| v != 0)
                .ok_or_else(|| CliError::UnknownArg(format!("--ready-handle={value}")))?;
            if ready_handle.is_some() {
                return Err(CliError::ConflictingActions);
            }
            ready_handle = Some(parsed);
        } else if arg == "--commit-handle" {
            let value = iter
                .next()
                .ok_or_else(|| CliError::UnknownArg("--commit-handle".into()))?;
            let parsed = value
                .parse::<usize>()
                .ok()
                .filter(|&v| v != 0)
                .ok_or_else(|| CliError::UnknownArg(format!("--commit-handle={value}")))?;
            if commit_handle.is_some() {
                return Err(CliError::ConflictingActions);
            }
            commit_handle = Some(parsed);
        } else if arg == "--update-rolled-back" {
            if update_rolled_back {
                return Err(CliError::ConflictingActions);
            }
            update_rolled_back = true;
        } else if arg == "--list-monitors" {
            set_mode(&mut mode, RequestedMode::ListMonitors)?;
        } else if arg == "--restore-owned" {
            set_mode(&mut mode, RequestedMode::RestoreOwned)?;
        } else if arg == "--uninstall" {
            set_mode(&mut mode, RequestedMode::Uninstall)?;
        } else if arg == "--autostart" {
            let value = iter.next().ok_or(CliError::MissingAutostart)?;
            set_mode(&mut mode, parse_autostart(&value)?)?;
        } else if let Some(value) = arg.strip_prefix("--autostart=") {
            set_mode(&mut mode, parse_autostart(value)?)?;
        } else if arg == "--keep-awake" {
            let value = iter.next().ok_or(CliError::MissingKeepAwake)?;
            set_mode(&mut mode, parse_keep_awake(&value)?)?;
        } else if let Some(value) = arg.strip_prefix("--keep-awake=") {
            set_mode(&mut mode, parse_keep_awake(value)?)?;
        } else if arg == "--opt-in" {
            let value = iter.next().ok_or(CliError::MissingOptInTarget)?;
            if value.is_empty() {
                return Err(CliError::MissingOptInTarget);
            }
            set_mode(&mut mode, RequestedMode::OptIn(value))?;
        } else if let Some(value) = arg.strip_prefix("--opt-in=") {
            if value.is_empty() {
                return Err(CliError::MissingOptInTarget);
            }
            set_mode(&mut mode, RequestedMode::OptIn(value.to_string()))?;
        } else if arg == "--opt-out" {
            let value = iter.next().ok_or(CliError::MissingOptOutTarget)?;
            if value.is_empty() {
                return Err(CliError::MissingOptOutTarget);
            }
            set_mode(&mut mode, RequestedMode::OptOut(value))?;
        } else if let Some(value) = arg.strip_prefix("--opt-out=") {
            if value.is_empty() {
                return Err(CliError::MissingOptOutTarget);
            }
            set_mode(&mut mode, RequestedMode::OptOut(value.to_string()))?;
        } else if arg == "--wake-at-lock" {
            let value = iter.next().ok_or(CliError::MissingWakeAtLock)?;
            if value.is_empty() {
                return Err(CliError::MissingWakeAtLock);
            }
            wake_at_lock = Some(parse_bool_flag(&value)?);
        } else if let Some(value) = arg.strip_prefix("--wake-at-lock=") {
            if value.is_empty() {
                return Err(CliError::MissingWakeAtLock);
            }
            wake_at_lock = Some(parse_bool_flag(value)?);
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
        } else if arg == "--config-dir" {
            let value = iter.next().ok_or(CliError::MissingConfigDir)?;
            if value.is_empty() {
                return Err(CliError::MissingConfigDir);
            }
            config_dir = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--config-dir=") {
            if value.is_empty() {
                return Err(CliError::MissingConfigDir);
            }
            config_dir = Some(PathBuf::from(value));
        } else {
            return Err(CliError::UnknownArg(arg));
        }
    }

    let chosen = mode.unwrap_or(RequestedMode::Run);
    #[cfg(powertamer_mock)]
    {
        if mock_tag.is_some() && chosen != RequestedMode::Mock {
            return Err(CliError::MockPipeRequiresMock);
        }
        if mock_profile.is_some() && chosen != RequestedMode::Mock {
            return Err(CliError::MockProfileRequiresMock);
        }
        if mock_tray && chosen != RequestedMode::Mock {
            return Err(CliError::MockTrayRequiresMock);
        }
        if (!mock_states.is_empty() && chosen != RequestedMode::Mock)
            || (chosen == RequestedMode::Mock && (log_dir.is_some() || journal_dir.is_some()))
        {
            return Err(CliError::ConflictingActions);
        }
    }
    if (matches!(chosen, RequestedMode::Autostart(_) | RequestedMode::Help)
        && journal_dir.is_some())
        || (matches!(
            chosen,
            RequestedMode::Autostart(_) | RequestedMode::Uninstall | RequestedMode::Help
        ) && log_dir.is_some())
    {
        return Err(CliError::ConflictingActions);
    }
    if wake_at_lock.is_some()
        && !matches!(chosen, RequestedMode::OptIn(_) | RequestedMode::OptOut(_))
    {
        return Err(CliError::ConflictingActions);
    }
    if config_dir.is_some()
        && !matches!(
            chosen,
            RequestedMode::Run
                | RequestedMode::RunBackground
                | RequestedMode::ListMonitors
                | RequestedMode::OptIn(_)
                | RequestedMode::OptOut(_)
                | RequestedMode::KeepAwake(_)
        )
    {
        return Err(CliError::ConflictingActions);
    }

    let verify_flags = (
        update_verify_tx.is_some(),
        ready_handle.is_some(),
        commit_handle.is_some(),
    );
    if !matches!(verify_flags, (true, true, true) | (false, false, false))
        || (ready_handle.is_some() && ready_handle == commit_handle)
    {
        return Err(CliError::ConflictingActions);
    }
    if (update_verify_tx.is_some() || update_rolled_back)
        && !matches!(chosen, RequestedMode::Run | RequestedMode::RunBackground)
    {
        return Err(CliError::ConflictingActions);
    }
    match chosen {
        RequestedMode::Run => Ok(CliAction::Run {
            log_dir,
            journal_dir,
            config_dir,
            background: false,
            update: UpdateStartup {
                verify_tx_id: update_verify_tx,
                ready_handle,
                commit_handle,
                rolled_back: update_rolled_back,
            },
        }),
        RequestedMode::RunBackground => Ok(CliAction::Run {
            log_dir,
            journal_dir,
            config_dir,
            background: true,
            update: UpdateStartup {
                verify_tx_id: update_verify_tx,
                ready_handle,
                commit_handle,
                rolled_back: update_rolled_back,
            },
        }),
        RequestedMode::Version => Ok(CliAction::Version),
        RequestedMode::Help => Ok(CliAction::Help),
        #[cfg(powertamer_mock)]
        RequestedMode::Mock => Ok(CliAction::Mock {
            tag: mock_tag.unwrap_or_default(),
            // An omitted profile means conformance; the handshake still verifies it.
            profile: mock_profile.unwrap_or_default(),
            tray: mock_tray,
            states: mock_states,
        }),
        RequestedMode::ListMonitors => Ok(CliAction::ListMonitors { config_dir }),
        RequestedMode::OptIn(resource_id) => Ok(CliAction::OptIn {
            resource_id,
            wake_at_lock,
            config_dir,
        }),
        RequestedMode::OptOut(resource_id) => Ok(CliAction::OptOut {
            resource_id,
            wake_at_lock,
            config_dir,
        }),
        RequestedMode::KeepAwake(enabled) => Ok(CliAction::KeepAwake {
            enabled,
            config_dir,
        }),
        RequestedMode::RestoreOwned => Ok(CliAction::RestoreOwned { journal_dir }),
        RequestedMode::Autostart(action) => Ok(CliAction::Autostart(action)),
        RequestedMode::Uninstall => Ok(CliAction::Uninstall { journal_dir }),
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
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--request")
    {
        return request::run();
    }
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--update-supervisor")
    {
        return updater::install::run_supervisor_from_args();
    }
    #[cfg(all(windows, not(target_env = "msvc")))]
    // SAFETY: No windows have been created. MSVC builds set this through the manifest instead.
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
        };
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    match parse_args(std::env::args()) {
        Ok(CliAction::Run {
            log_dir,
            journal_dir,
            config_dir,
            background: _,
            update,
        }) => run_platform(log_dir, journal_dir, config_dir, update),
        other => {
            attach_parent_console();
            match other {
                Ok(CliAction::Version) => {
                    cli::write_stdout_lines(&[build_info::version_line()]);
                    ExitCode::SUCCESS
                }
                Ok(CliAction::Help) => {
                    #[cfg(windows)]
                    let language = i18n::windows_ui_language();
                    #[cfg(not(windows))]
                    let language: Option<String> = None;
                    cli::write_stdout_lines(&[i18n::cli_help(language.as_deref())]);
                    ExitCode::SUCCESS
                }
                #[cfg(powertamer_mock)]
                Ok(CliAction::Mock {
                    tag,
                    profile,
                    tray,
                    states,
                }) => run_mock(tag, profile, tray, states),
                Ok(CliAction::ListMonitors { config_dir }) => cli::run_list_monitors(config_dir),
                Ok(CliAction::OptIn {
                    resource_id,
                    wake_at_lock,
                    config_dir,
                }) => cli::run_opt_in(resource_id, wake_at_lock, config_dir),
                Ok(CliAction::OptOut {
                    resource_id,
                    wake_at_lock,
                    config_dir,
                }) => cli::run_opt_out(resource_id, wake_at_lock, config_dir),
                Ok(CliAction::KeepAwake {
                    enabled,
                    config_dir,
                }) => cli::run_keep_awake(enabled, config_dir),
                Ok(CliAction::RestoreOwned { journal_dir }) => cli::run_restore_owned(journal_dir),
                Ok(CliAction::Autostart(action)) => cli::run_autostart(action),
                Ok(CliAction::Uninstall { journal_dir }) => cli::run_uninstall(journal_dir),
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
                Err(CliError::MissingConfigDir) => {
                    cli::write_stderr_line("powertamer: missing_arg: --config-dir");
                    ExitCode::from(2)
                }
                Err(CliError::MissingForgetTarget) => {
                    cli::write_stderr_line("powertamer: missing_arg: --forget");
                    ExitCode::from(2)
                }
                Err(CliError::MissingOptInTarget) => {
                    cli::write_stderr_line("powertamer: missing_arg: --opt-in");
                    ExitCode::from(2)
                }
                Err(CliError::MissingOptOutTarget) => {
                    cli::write_stderr_line("powertamer: missing_arg: --opt-out");
                    ExitCode::from(2)
                }
                Err(CliError::MissingWakeAtLock) => {
                    cli::write_stderr_line("powertamer: missing_arg: --wake-at-lock");
                    ExitCode::from(2)
                }
                Err(CliError::InvalidWakeAtLock(val)) => {
                    cli::write_stderr_line(&format!(
                        "powertamer: invalid_arg: --wake-at-lock={val}"
                    ));
                    ExitCode::from(2)
                }
                #[cfg(powertamer_mock)]
                Err(CliError::InvalidMockState) => mock_cli_error("invalid_mock_state"),
                #[cfg(powertamer_mock)]
                Err(CliError::InvalidMockPipeTag) => mock_cli_error("invalid_mock_pipe_tag"),
                #[cfg(powertamer_mock)]
                Err(CliError::DuplicateMockPipe) => mock_cli_error("duplicate_mock_pipe"),
                #[cfg(powertamer_mock)]
                Err(CliError::MockPipeRequiresMock) => mock_cli_error("mock_pipe_requires_mock"),
                #[cfg(powertamer_mock)]
                Err(CliError::InvalidMockProfile) => mock_cli_error("invalid_mock_profile"),
                #[cfg(powertamer_mock)]
                Err(CliError::DuplicateMockProfile) => mock_cli_error("duplicate_mock_profile"),
                #[cfg(powertamer_mock)]
                Err(CliError::MockProfileRequiresMock) => {
                    mock_cli_error("mock_profile_requires_mock")
                }
                #[cfg(powertamer_mock)]
                Err(CliError::MockTrayRequiresMock) => mock_cli_error("mock_tray_requires_mock"),
                #[cfg(powertamer_mock)]
                Err(CliError::DuplicateMockTray) => mock_cli_error("duplicate_mock_tray"),
                Err(CliError::MissingKeepAwake) => {
                    cli::write_stderr_line("powertamer: missing_arg: --keep-awake");
                    ExitCode::from(2)
                }
                Err(CliError::InvalidKeepAwake(val)) => {
                    cli::write_stderr_line(&format!("powertamer: invalid_arg: --keep-awake={val}"));
                    ExitCode::from(2)
                }
                Err(CliError::MissingAutostart) => {
                    cli::write_stderr_line("powertamer: missing_arg: --autostart");
                    ExitCode::from(2)
                }
                Err(CliError::InvalidAutostart(val)) => {
                    cli::write_stderr_line(&format!("powertamer: invalid_arg: --autostart={val}"));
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

#[cfg(powertamer_mock)]
fn mock_cli_error(code: &str) -> ExitCode {
    cli::write_stderr_line(&format!(r#"{{"origin":"mock","error_code":"{code}"}}"#));
    ExitCode::from(2)
}

#[cfg(all(windows, powertamer_mock))]
fn run_mock(
    tag: MockPipeTag,
    profile: MockProfile,
    tray: bool,
    states: Vec<(String, String)>,
) -> ExitCode {
    let scenarios = states
        .into_iter()
        .try_fold(mock::Scenarios::new(), |mut map, (key, value)| {
            let section = serde_json::from_value(serde_json::Value::String(key)).ok()?;
            let scenario = serde_json::from_value(serde_json::Value::String(value)).ok()?;
            map.insert(section, scenario).is_none().then_some(map)
        });
    let Some(scenarios) = scenarios else {
        return mock_cli_error("invalid_mock_state");
    };
    // An installed mock runs from the files an update replaces, so it holds the shared lock for
    // its whole life, taken before anything answers on its pipe (ADR 0028 §4, ADR 0038 §2).
    let _install_lease = match updater::startup::acquire_installed_shared() {
        Ok(lease) => lease,
        Err(updater::lock::LockError::Held) => {
            cli::write_stderr_line(r#"{"origin":"mock","error_code":"update_in_progress"}"#);
            return ExitCode::FAILURE;
        }
        Err(updater::lock::LockError::Io { code }) => {
            cli::write_stderr_line(
                &serde_json::json!({
                    "origin": "mock", "error_code": "update_lock_failed", "os_code": code,
                })
                .to_string(),
            );
            return ExitCode::FAILURE;
        }
    };
    let result = if tray {
        mock_tray::run(scenarios, tag, profile)
    } else {
        pipe::run(scenarios, tag, profile)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(pipe::MockPipeError::MissingSession) => {
            cli::write_stderr_line(r#"{"origin":"mock","error_code":"session_id_unavailable"}"#);
            ExitCode::FAILURE
        }
        Err(pipe::MockPipeError::Io(error)) => {
            cli::write_stderr_line(
                &serde_json::json!({
                    "origin": "mock", "error_code": "pipe_failed", "os_code": error.raw_os_error(),
                })
                .to_string(),
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(all(not(windows), powertamer_mock))]
fn run_mock(
    _tag: MockPipeTag,
    _profile: MockProfile,
    _tray: bool,
    _states: Vec<(String, String)>,
) -> ExitCode {
    cli::write_stderr_line(r#"{"origin":"mock","error_code":"unsupported_platform"}"#);
    ExitCode::FAILURE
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
fn run_platform(
    log_dir: Option<PathBuf>,
    journal_dir: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    update: UpdateStartup,
) -> ExitCode {
    core::run(log_dir, journal_dir, config_dir, update)
}

#[cfg(not(windows))]
fn run_platform(
    _log_dir: Option<PathBuf>,
    _journal_dir: Option<PathBuf>,
    _config_dir: Option<PathBuf>,
    _update: UpdateStartup,
) -> ExitCode {
    cli::write_stderr_line("powertamer requires Windows");
    ExitCode::from(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn mock_pipe_option_is_canonical_and_independent_of_order() {
        for flags in [
            ["--mock", "--mock-pipe=TAG-A", "--mock-state=tiers=conflict"],
            ["--mock-pipe=TAG-A", "--mock-state=tiers=conflict", "--mock"],
        ] {
            assert_eq!(
                parse_args(std::iter::once("powertamer".into()).chain(args(&flags))),
                Ok(CliAction::Mock {
                    tag: MockPipeTag::parse("tag-a").unwrap(),
                    profile: MockProfile::Conformance,
                    tray: false,
                    states: vec![("tiers".into(), "conflict".into())],
                }),
            );
        }
        assert_eq!(
            parse_args(args(&["powertamer", "--mock-pipe", "TAG-A", "--mock"])),
            Ok(CliAction::Mock {
                tag: MockPipeTag::parse("tag-a").unwrap(),
                profile: MockProfile::Conformance,
                tray: false,
                states: vec![],
            }),
        );
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn mock_profile_is_explicit_typed_and_defaults_to_conformance() {
        for (flags, profile) in [
            (
                &["--mock", "--mock-profile=exploratory"][..],
                MockProfile::Exploratory,
            ),
            (
                &["--mock", "--mock-profile", "exploratory"],
                MockProfile::Exploratory,
            ),
            (
                &["--mock-profile=conformance", "--mock"],
                MockProfile::Conformance,
            ),
            (&["--mock"], MockProfile::Conformance),
        ] {
            assert_eq!(
                parse_args(std::iter::once("powertamer".into()).chain(args(flags))),
                Ok(CliAction::Mock {
                    tag: MockPipeTag::default(),
                    profile,
                    tray: false,
                    states: vec![],
                }),
            );
        }
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn rejects_unknown_repeated_missing_and_real_mode_mock_profiles() {
        for (flags, error) in [
            (
                &["--mock", "--mock-profile=other"][..],
                CliError::InvalidMockProfile,
            ),
            (&["--mock", "--mock-profile="], CliError::InvalidMockProfile),
            (&["--mock", "--mock-profile"], CliError::InvalidMockProfile),
            (
                &["--mock", "--mock-profile=Exploratory"],
                CliError::InvalidMockProfile,
            ),
            (
                &[
                    "--mock",
                    "--mock-profile=exploratory",
                    "--mock-profile",
                    "conformance",
                ],
                CliError::DuplicateMockProfile,
            ),
            (
                &[
                    "--mock",
                    "--mock-profile=conformance",
                    "--mock-profile=conformance",
                ],
                CliError::DuplicateMockProfile,
            ),
            (
                &["--mock-profile=exploratory"],
                CliError::MockProfileRequiresMock,
            ),
        ] {
            assert_eq!(
                parse_args(std::iter::once("powertamer".into()).chain(args(flags))),
                Err(error),
            );
        }
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn rejects_invalid_duplicate_and_unpaired_mock_pipe_options() {
        for (flags, error) in [
            (&["--mock-pipe=ui"][..], CliError::MockPipeRequiresMock),
            (&["--mock", "--mock-pipe"], CliError::InvalidMockPipeTag),
            (&["--mock", "--mock-pipe="], CliError::InvalidMockPipeTag),
            (&["--mock", "--mock-pipe=a/b"], CliError::InvalidMockPipeTag),
            (
                &["--mock-pipe=TAG-A", "--mock-pipe", "tag-a", "--mock"],
                CliError::DuplicateMockPipe,
            ),
        ] {
            assert_eq!(
                parse_args(std::iter::once("powertamer".into()).chain(args(flags))),
                Err(error),
            );
        }
    }

    #[cfg(not(powertamer_mock))]
    #[test]
    fn stable_cli_treats_mock_options_as_unknown() {
        for flag in [
            "--mock",
            "--tray",
            "--mock-pipe",
            "--mock-pipe=ui",
            "--mock-profile=exploratory",
            "--mock-state=tiers=conflict",
        ] {
            assert_eq!(
                parse_args(args(&["powertamer", flag])),
                Err(CliError::UnknownArg(flag.into()))
            );
        }
    }

    #[test]
    fn parses_help_as_an_exclusive_cli_action() {
        assert_eq!(
            parse_args(args(&["powertamer", "--help"])),
            Ok(CliAction::Help)
        );
        for flag in [
            "--version",
            "--log-dir=logs",
            "--journal-dir=journal",
            "--config-dir=config",
        ] {
            assert_eq!(
                parse_args(args(&["powertamer", "--help", flag])),
                Err(CliError::ConflictingActions)
            );
        }
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn parses_mock_with_ordered_states_and_rejects_other_actions() {
        assert_eq!(
            parse_args(args(&["powertamer", "--mock"])),
            Ok(CliAction::Mock {
                tag: MockPipeTag::default(),
                profile: MockProfile::Conformance,
                tray: false,
                states: vec![],
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--mock", "--tray"])),
            Ok(CliAction::Mock {
                tag: MockPipeTag::default(),
                profile: MockProfile::Conformance,
                tray: true,
                states: vec![],
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--tray"])),
            Err(CliError::MockTrayRequiresMock)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--mock", "--tray", "--tray"])),
            Err(CliError::DuplicateMockTray)
        );
        let expected = Ok(CliAction::Mock {
            tag: MockPipeTag::default(),
            profile: MockProfile::Conformance,
            tray: false,
            states: vec![
                ("tiers".into(), "conflict".into()),
                ("status".into(), "unknown".into()),
            ],
        });
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--mock",
                "--mock-state=tiers=conflict",
                "--mock-state=status=unknown",
            ])),
            expected
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--mock-state=tiers=conflict",
                "--mock-state=status=unknown",
                "--mock",
            ])),
            expected
        );
        for value in ["--mock-state=tiers", "--mock-state="] {
            assert_eq!(
                parse_args(args(&["powertamer", "--mock", value])),
                Err(CliError::InvalidMockState)
            );
        }
        for extra in [
            &["--mock-state=tiers=conflict"][..],
            &["--help", "--mock-state=tiers=conflict"][..],
            &["--mock", "--help"][..],
            &["--mock", "--version"][..],
            &["--mock", "--list-monitors"][..],
            &["--mock", "--log-dir=logs"][..],
            &["--mock", "--journal-dir=journal"][..],
            &["--mock", "--config-dir=config"][..],
            &["--mock", "--wake-at-lock=true"][..],
        ] {
            let mut argv = vec!["powertamer"];
            argv.extend_from_slice(extra);
            assert_eq!(
                parse_args(args(&argv)),
                Err(CliError::ConflictingActions),
                "{extra:?}"
            );
        }
    }

    #[test]
    fn parses_autostart_and_uninstall_as_exclusive_cli_actions() {
        for (value, action) in [
            ("on", AutostartAction::On),
            ("off", AutostartAction::Off),
            ("status", AutostartAction::Status),
        ] {
            assert_eq!(
                parse_args(args(&["powertamer", "--autostart", value])),
                Ok(CliAction::Autostart(action))
            );
        }
        assert_eq!(
            parse_args(args(&["powertamer", "--autostart"])),
            Err(CliError::MissingAutostart)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--autostart=enable"])),
            Err(CliError::InvalidAutostart("enable".into()))
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--uninstall",
                "--journal-dir=journal"
            ])),
            Ok(CliAction::Uninstall {
                journal_dir: Some(PathBuf::from("journal"))
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--autostart=off", "--uninstall"])),
            Err(CliError::ConflictingActions)
        );
    }

    #[test]
    fn parses_keep_awake_as_an_exclusive_offline_action() {
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--keep-awake",
                "on",
                "--config-dir=cfg"
            ])),
            Ok(CliAction::KeepAwake {
                enabled: true,
                config_dir: Some(PathBuf::from("cfg"))
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--keep-awake=off"])),
            Ok(CliAction::KeepAwake {
                enabled: false,
                config_dir: None
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--keep-awake"])),
            Err(CliError::MissingKeepAwake)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--keep-awake", "yes"])),
            Err(CliError::InvalidKeepAwake("yes".to_owned()))
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--keep-awake=on", "--opt-in=mon"])),
            Err(CliError::ConflictingActions)
        );
    }

    #[test]
    fn background_only_starts_the_resident() {
        assert_eq!(
            parse_args(args(&["powertamer", "--background"])),
            Ok(CliAction::Run {
                log_dir: None,
                journal_dir: None,
                config_dir: None,
                background: true,
                update: UpdateStartup::default(),
            })
        );
        for action in [
            "--background",
            "--version",
            "--uninstall",
            "--restore-owned",
        ] {
            assert_eq!(
                parse_args(args(&["powertamer", "--background", action])),
                Err(CliError::ConflictingActions)
            );
        }
        assert!(parse_args(args(&["powertamer", "--background=on"])).is_err());
    }

    #[test]
    fn parses_internal_update_startup_flags_and_rejects_conflicts() {
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--background",
                "--update-verify",
                "tx-1",
                "--ready-handle",
                "42",
                "--commit-handle",
                "43"
            ])),
            Ok(CliAction::Run {
                log_dir: None,
                journal_dir: None,
                config_dir: None,
                background: true,
                update: UpdateStartup {
                    verify_tx_id: Some("tx-1".into()),
                    ready_handle: Some(42),
                    commit_handle: Some(43),
                    rolled_back: false,
                },
            })
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--background",
                "--update-rolled-back"
            ])),
            Ok(CliAction::Run {
                log_dir: None,
                journal_dir: None,
                config_dir: None,
                background: true,
                update: UpdateStartup {
                    verify_tx_id: None,
                    ready_handle: None,
                    commit_handle: None,
                    rolled_back: true,
                },
            })
        );
        for incomplete in [
            vec!["powertamer", "--update-verify", "tx-1"],
            vec!["powertamer", "--ready-handle", "42"],
            vec!["powertamer", "--commit-handle", "43"],
            vec![
                "powertamer",
                "--update-verify",
                "tx-1",
                "--ready-handle",
                "42",
            ],
            vec![
                "powertamer",
                "--update-verify",
                "tx-1",
                "--commit-handle",
                "43",
            ],
            vec![
                "powertamer",
                "--ready-handle",
                "42",
                "--commit-handle",
                "43",
            ],
            vec![
                "powertamer",
                "--update-verify",
                "tx-1",
                "--ready-handle",
                "42",
                "--commit-handle",
                "42",
            ],
            vec![
                "powertamer",
                "--update-verify",
                "tx-1",
                "--ready-handle",
                "42",
                "--commit-handle",
                "43",
                "--commit-handle",
                "44",
            ],
        ] {
            assert_eq!(
                parse_args(args(&incomplete)),
                Err(CliError::ConflictingActions),
                "{incomplete:?}"
            );
        }
        assert_eq!(
            parse_args(args(&["powertamer", "--version", "--update-rolled-back"])),
            Err(CliError::ConflictingActions)
        );
        assert!(parse_args(args(&["powertamer", "--ready-handle", "0"])).is_err());
        assert!(parse_args(args(&["powertamer", "--commit-handle", "0"])).is_err());
    }

    #[test]
    fn parses_default_run() {
        assert_eq!(
            parse_args(args(&["powertamer"])),
            Ok(CliAction::Run {
                log_dir: None,
                journal_dir: None,
                config_dir: None,
                background: false,
                update: UpdateStartup::default(),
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
    fn parses_log_journal_and_config_dir_variants() {
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--log-dir",
                "logs",
                "--journal-dir=journal",
                "--config-dir=cfg"
            ])),
            Ok(CliAction::Run {
                log_dir: Some(PathBuf::from("logs")),
                journal_dir: Some(PathBuf::from("journal")),
                config_dir: Some(PathBuf::from("cfg")),
                background: false,
                update: UpdateStartup::default(),
            })
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--log-dir=logs"])),
            Ok(CliAction::Run {
                log_dir: Some(PathBuf::from("logs")),
                journal_dir: None,
                config_dir: None,
                background: false,
                update: UpdateStartup::default(),
            })
        );
    }

    #[test]
    fn parses_monitor_opt_and_recovery_flags() {
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--list-monitors",
                "--config-dir",
                "cfg"
            ])),
            Ok(CliAction::ListMonitors {
                config_dir: Some(PathBuf::from("cfg")),
            })
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--opt-in",
                "mon-1",
                "--wake-at-lock",
                "false",
                "--config-dir=cfg"
            ])),
            Ok(CliAction::OptIn {
                resource_id: "mon-1".to_string(),
                wake_at_lock: Some(false),
                config_dir: Some(PathBuf::from("cfg")),
            })
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--opt-out=mon-2",
                "--wake-at-lock=true"
            ])),
            Ok(CliAction::OptOut {
                resource_id: "mon-2".to_string(),
                wake_at_lock: Some(true),
                config_dir: None,
            })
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
            parse_args(args(&["powertamer", "--config-dir"])),
            Err(CliError::MissingConfigDir)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--forget"])),
            Err(CliError::MissingForgetTarget)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--opt-in"])),
            Err(CliError::MissingOptInTarget)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--opt-out="])),
            Err(CliError::MissingOptOutTarget)
        );
        assert_eq!(
            parse_args(args(&[
                "powertamer",
                "--opt-in=mon",
                "--wake-at-lock=maybe"
            ])),
            Err(CliError::InvalidWakeAtLock("maybe".to_string()))
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--wake-at-lock=true"])),
            Err(CliError::ConflictingActions)
        );
        assert_eq!(
            parse_args(args(&["powertamer", "--version", "--config-dir=cfg"])),
            Err(CliError::ConflictingActions)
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
