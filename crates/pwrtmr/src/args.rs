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

#[derive(Debug)]
pub struct Options {
    pub command: Command,

    pub timeout: Duration,
    pub mock: Option<(MockPipeTag, MockProfile)>,
    pub no_wait: bool,
    pub params: Value,
}

pub fn parse(args: &[String], stable: bool) -> Option<Options> {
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
            "quit" if command.is_none() => command = Some(Command::Quit),
            "status" if command.is_none() => command = Some(Command::Status),
            "--version" if command.is_none() => command = Some(Command::Version),
            "--help" if !help => help = true,
            "--kv" | "--json" if format.is_none() => format = Some(arg == "--json"),
            "--timeout" if timeout.is_none() => {
                let seconds = args.next()?.parse::<u32>().ok()?;
                if seconds == 0 {
                    return None;
                }
                timeout = Some(u64::from(seconds));
            }
            "--mock-pipe" if !stable && tag.is_none() => {
                tag = Some(MockPipeTag::parse(args.next()?).ok()?)
            }
            "--mock-profile" if !stable && profile.is_none() => {
                profile = Some(MockProfile::parse(args.next()?).ok()?)
            }
            "--no-wait" if !no_wait => no_wait = true,
            "--require-clean" if params.get("require_clean").is_none() => {
                params["require_clean"] = json!(true)
            }
            "--installer-stop" if params.get("installer_stop").is_none() => {
                params["installer_stop"] = json!(true)
            }
            _ => return None,
        }
    }
    if (tag.is_none() && profile.is_some())
        || (command != Some(Command::Quit) && (no_wait || params != json!({})))
    {
        return None;
    }
    let command = if help { Command::Help } else { command? };
    let seconds = timeout.unwrap_or(if command == Command::Quit { 30 } else { 15 });
    Some(Options {
        command,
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
        for bad in [
            "",
            "quit status",
            "status --installer-stop",
            "quit --timeout 0",
            "quit --timeout -1",
            "quit --mock-profile exploratory",
            "quit --mock-pipe **",
            "quit --json --kv",
            "quit --no-wait --no-wait",
            "quit --mock-pipe",
        ] {
            assert!(parse(&args(bad), false).is_none(), "{bad}");
        }
        assert!(parse(&args("quit --mock-pipe test"), true).is_none());
    }
    #[test]
    fn quit_intent_is_explicit() {
        let plain = parse(&args("quit"), false).unwrap();
        assert_eq!(plain.params, json!({}));
        assert_eq!(plain.timeout.as_secs(), 30);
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
        assert_eq!(
            parse(&args("quit --help"), false).unwrap().command,
            Command::Help
        );
    }
}
