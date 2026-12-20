use powertamer_contracts::{MockPipeTag, MockProfile};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Command {
    Help,
    Version,
    Status,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    MissingCommand,
    MissingArg,
    InvalidArg,
    UnknownArg,
    ConflictingArgs,
}

impl ParseError {
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingCommand | Self::MissingArg => "missing_arg",
            Self::InvalidArg => "invalid_arg",
            Self::UnknownArg => "unknown_arg",
            Self::ConflictingArgs => "conflicting_args",
        }
    }
}

#[derive(Debug)]
pub struct Options {
    pub command: Command,
    pub json: bool,
    pub timeout: Duration,
    pub mock: Option<(MockPipeTag, MockProfile)>,
    pub no_wait: bool,
    pub params: Value,
}

pub fn parse(args: &[String], stable: bool) -> Result<Options, ParseError> {
    let mut args = args.iter().map(String::as_str);
    let mut command = None;
    let mut format = None;
    let mut timeout = None;
    let mut tag = None;
    let mut profile = None;
    let mut params = json!({});
    let mut no_wait = false;
    let mut help = false;
    while let Some(arg) = args.next() {
        match arg {
            "quit" | "status" | "--version" => {
                if command.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                command = Some(match arg {
                    "quit" => Command::Quit,
                    "status" => Command::Status,
                    _ => Command::Version,
                });
            }
            "--help" => {
                if help {
                    return Err(ParseError::ConflictingArgs);
                }
                help = true;
            }
            "--kv" | "--json" => {
                if format.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                format = Some(arg == "--json");
            }
            "--timeout" => {
                if timeout.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                let raw = args.next().ok_or(ParseError::MissingArg)?;
                let seconds = raw.parse::<u32>().map_err(|_| ParseError::InvalidArg)?;
                if seconds == 0 {
                    return Err(ParseError::InvalidArg);
                }
                timeout = Some(u64::from(seconds));
            }
            "--mock-pipe" if !stable => {
                if tag.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                let raw = args.next().ok_or(ParseError::MissingArg)?;
                tag = Some(MockPipeTag::parse(raw).map_err(|_| ParseError::InvalidArg)?);
            }
            "--mock-profile" if !stable => {
                if profile.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                let raw = args.next().ok_or(ParseError::MissingArg)?;
                profile = Some(MockProfile::parse(raw).map_err(|_| ParseError::InvalidArg)?);
            }
            "--no-wait" => {
                if no_wait {
                    return Err(ParseError::ConflictingArgs);
                }
                no_wait = true;
            }
            "--require-clean" => {
                if params.get("require_clean").is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                params["require_clean"] = json!(true);
            }
            "--installer-stop" => {
                if params.get("installer_stop").is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                params["installer_stop"] = json!(true);
            }
            _ => return Err(ParseError::UnknownArg),
        }
    }
    if tag.is_none() && profile.is_some() {
        return Err(ParseError::InvalidArg);
    }
    let command = if help {
        Command::Help
    } else {
        command.ok_or(ParseError::MissingCommand)?
    };
    if !matches!(command, Command::Quit | Command::Help) && (no_wait || params != json!({})) {
        return Err(ParseError::ConflictingArgs);
    }
    let seconds = timeout.unwrap_or(if command == Command::Quit { 30 } else { 15 });
    Ok(Options {
        command,
        json: format.unwrap_or(false),
        timeout: Duration::from_secs(seconds),
        mock: tag.map(|t| (t, profile.unwrap_or_default())),
        no_wait,
        params,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }
    #[test]
    fn rejects_ambiguous_or_unisolated_commands() {
        for (input, expected) in [
            ("", ParseError::MissingCommand),
            ("--json", ParseError::MissingCommand),
            ("quit status", ParseError::ConflictingArgs),
            ("status --installer-stop", ParseError::ConflictingArgs),
            ("quit --json --kv", ParseError::ConflictingArgs),
            ("quit --no-wait --no-wait", ParseError::ConflictingArgs),
            ("quit --timeout 5 --timeout 6", ParseError::ConflictingArgs),
            ("quit --timeout", ParseError::MissingArg),
            ("quit --mock-pipe", ParseError::MissingArg),
            ("quit --mock-profile", ParseError::MissingArg),
            ("quit --timeout 0", ParseError::InvalidArg),
            ("quit --timeout -1", ParseError::InvalidArg),
            ("quit --mock-profile exploratory", ParseError::InvalidArg),
            ("quit --mock-pipe **", ParseError::InvalidArg),
            ("unknown", ParseError::UnknownArg),
        ] {
            assert_eq!(parse(&args(input), false).unwrap_err(), expected, "{input}");
        }
        assert_eq!(
            parse(&args("quit --mock-pipe test"), true).unwrap_err(),
            ParseError::UnknownArg
        );
    }
    #[test]
    fn quit_intent_is_explicit() {
        let plain = parse(&args("quit"), false).unwrap();
        assert_eq!(plain.params, json!({}));
        assert_eq!(plain.timeout.as_secs(), 30);
        assert!(!plain.json);
        let installer = parse(
            &args("--kv quit --installer-stop --require-clean --timeout 5"),
            false,
        )
        .unwrap();
        assert_eq!(
            installer.params,
            json!({"require_clean":true,"installer_stop":true})
        );
        assert_eq!(installer.timeout.as_secs(), 5);
        assert!(!installer.json);
        let json_status = parse(&args("--json status"), false).unwrap();
        assert!(json_status.json);
        assert_eq!(
            parse(&args("quit --help"), false).unwrap().command,
            Command::Help
        );
    }
}
