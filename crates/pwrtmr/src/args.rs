use powertamer_contracts::{MockPipeTag, MockProfile, Section};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Command {
    Help,
    Version,
    Status,
    Quit,
    Start,
    /// The section, then the settings to show, or none for all of them.
    Get(Vec<String>),
    /// The action, then its parameters.
    Action(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    MissingCommand,
    MissingArg,
    InvalidArg,
    UnknownArg,
    ConflictingArgs,
    UnknownAction,
}

impl ParseError {
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingCommand | Self::MissingArg => "missing_arg",
            Self::InvalidArg => "invalid_arg",
            Self::UnknownArg => "unknown_arg",
            Self::ConflictingArgs => "conflicting_args",
            Self::UnknownAction => "unknown_action",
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
    /// What to ask of the core, except for the commands that send no request.
    pub request: Option<(&'static str, Value)>,
}

/// Reads `<key>=<text>` or `<key>:=<json>` (ADR 0035 §8).
fn parameter(raw: &str) -> Result<(&str, Value), ParseError> {
    let (key, text) = raw.split_once('=').ok_or(ParseError::InvalidArg)?;
    let (key, value) = match key.strip_suffix(':') {
        Some(key) => (
            key,
            serde_json::from_str(text).map_err(|_| ParseError::InvalidArg)?,
        ),
        None => (key, json!(text)),
    };
    if key.is_empty() {
        return Err(ParseError::InvalidArg);
    }
    Ok((key, value))
}

pub fn parse(args: &[String], stable: bool) -> Result<Options, ParseError> {
    let mut args = args.iter().map(String::as_str);
    let mut command = None;
    let mut format = None;
    let mut timeout = None;
    let mut tag = None;
    let mut profile = None;
    let mut params = json!({});
    let mut expected_revision = None;
    let mut no_wait = false;
    let mut help = false;
    while let Some(arg) = args.next() {
        if !arg.starts_with("--")
            && let Some(Command::Get(words) | Command::Action(words)) = &mut command
        {
            words.push(arg.to_owned());
            continue;
        }
        match arg {
            "quit" | "status" | "start" | "get" | "action" | "--version" => {
                if command.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                command = Some(match arg {
                    "quit" => Command::Quit,
                    "status" => Command::Status,
                    "start" => Command::Start,
                    "get" => Command::Get(Vec::new()),
                    "action" => Command::Action(Vec::new()),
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
            "--expect-revision" => {
                if expected_revision.is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                let raw = args.next().ok_or(ParseError::MissingArg)?;
                expected_revision = Some(raw.parse::<u64>().map_err(|_| ParseError::InvalidArg)?);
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
    let mut command = if help {
        Command::Help
    } else {
        command.ok_or(ParseError::MissingCommand)?
    };
    if command != Command::Help
        && (no_wait && !matches!(command, Command::Quit | Command::Start)
            || params != json!({}) && command != Command::Quit
            || expected_revision.is_some() && !matches!(command, Command::Action(_)))
    {
        return Err(ParseError::ConflictingArgs);
    }
    let request = match &command {
        Command::Help | Command::Version | Command::Start => None,
        Command::Status => Some(("section.get", json!({"section":"status"}))),
        Command::Get(words) => {
            let section = words.first().ok_or(ParseError::MissingArg)?;
            Some(("section.get", json!({"section":section})))
        }
        Command::Quit => Some((
            "section.action",
            json!({"section":"status","action_id":"core.quit","params":params}),
        )),
        Command::Action(words) => {
            let (action_id, parameters) = words.split_first().ok_or(ParseError::MissingArg)?;
            let section = Section::of_action(action_id).ok_or(ParseError::UnknownAction)?;
            for raw in parameters {
                let (key, value) = parameter(raw)?;
                if params.get(key).is_some() {
                    return Err(ParseError::ConflictingArgs);
                }
                params[key] = value;
            }
            let mut request = json!({"section":section,"action_id":action_id,"params":params});
            if let Some(revision) = expected_revision {
                request["expected_revision"] = json!(revision);
            }
            Some(("section.action", request))
        }
    };
    // The same request as `quit`, so the same wait and the same answer.
    if matches!(&command, Command::Action(words) if words[0] == "core.quit") {
        command = Command::Quit;
    }
    let seconds = timeout.unwrap_or(if command == Command::Quit { 30 } else { 15 });
    Ok(Options {
        command,
        json: format.unwrap_or(false),
        timeout: Duration::from_secs(seconds),
        mock: tag.map(|t| (t, profile.unwrap_or_default())),
        no_wait,
        request,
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
            ("status general", ParseError::UnknownArg),
            ("start --require-clean", ParseError::ConflictingArgs),
            ("get", ParseError::MissingArg),
            ("get general --no-wait", ParseError::ConflictingArgs),
            (
                "get general --expect-revision 1",
                ParseError::ConflictingArgs,
            ),
            ("action", ParseError::MissingArg),
            ("action nothing", ParseError::UnknownAction),
            ("action general.set_theme theme", ParseError::InvalidArg),
            ("action general.set_theme =dark", ParseError::InvalidArg),
            (
                "action general.set_theme theme:=dark",
                ParseError::InvalidArg,
            ),
            ("action a.b --expect-revision x", ParseError::InvalidArg),
            (
                "action general.set_theme theme=dark theme=light",
                ParseError::ConflictingArgs,
            ),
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
        assert_eq!(
            plain.request,
            Some((
                "section.action",
                json!({"section":"status","action_id":"core.quit","params":{}})
            ))
        );
        assert_eq!(plain.timeout.as_secs(), 30);
        assert!(!plain.json);
        let installer = parse(
            &args("--kv quit --installer-stop --require-clean --timeout 5"),
            false,
        )
        .unwrap();
        assert_eq!(
            installer.request.unwrap().1["params"],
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
    #[test]
    fn generic_verbs_take_words_and_build_one_request() {
        let get = parse(&args("get --json status quit"), false).unwrap();
        assert_eq!(
            get.request,
            Some(("section.get", json!({"section":"status"})))
        );
        assert_eq!(get.command, Command::Get(args("status quit")));
        assert!(get.json);
        let action = parse(
            &args(r#"action updates.check_now a=1 b:=1 c:={"d":null} e= --expect-revision 7"#),
            false,
        )
        .unwrap();
        assert_eq!(
            action.request,
            Some((
                "section.action",
                json!({
                    "section":"general",
                    "action_id":"updates.check_now",
                    "params":{"a":"1","b":1,"c":{"d":null},"e":""},
                    "expected_revision":7
                })
            ))
        );
        let quit = parse(&args("action core.quit require_clean:=true"), false).unwrap();
        let same = parse(&args("quit --require-clean"), false).unwrap();
        assert_eq!((quit.command, quit.request), (same.command, same.request));
        assert_eq!(quit.timeout, same.timeout);
        assert_eq!(
            parse(&args("start --no-wait"), false).unwrap().request,
            None
        );
    }
}
