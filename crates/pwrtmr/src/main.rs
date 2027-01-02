mod args;
#[cfg(windows)]
mod launch;
#[cfg(windows)]
mod offline;
mod output;
#[cfg(windows)]
mod transport;

use args::{Command, Options, ParseError};
use output::{Output, failure};
use powertamer_contracts::catalog_files;
use powertamer_contracts::language::{Catalog, CatalogFiles};
use serde_json::{Value, json};
use std::io::Write;
use std::process::ExitCode;

const HELP: &str = "pwrtmr-help";

fn help(catalog: Catalog) -> String {
    const FILES: CatalogFiles = catalog_files!("pwrtmr.ftl");
    help_from([catalog, Catalog::ENGLISH].map(|catalog| (catalog.tag(), catalog.text(&FILES))))
}

/// The help of the first catalog that has a usable one, then the key (ADR 0010).
fn help_from<'a>(catalogs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    catalogs
        .into_iter()
        .find_map(|(tag, source)| render(HELP, tag, source))
        .unwrap_or_else(|| HELP.to_owned())
}

fn render(key: &str, tag: &str, source: &str) -> Option<String> {
    use fluent_bundle::{FluentBundle, FluentResource};
    let mut bundle = FluentBundle::new(vec![tag.parse::<unic_langid::LanguageIdentifier>().ok()?]);
    bundle
        .add_resource(FluentResource::try_new(source.to_owned()).ok()?)
        .ok()?;
    let mut errors = Vec::new();
    let text = bundle.format_pattern(bundle.get_message(key)?.value()?, None, &mut errors);
    errors.is_empty().then(|| text.into_owned())
}

/// The language that the core and the window follow.
fn windows_catalog() -> Catalog {
    #[cfg(windows)]
    let tag = powertamer_contracts::language::windows_ui_language();
    #[cfg(not(windows))]
    let tag: Option<String> = None;
    Catalog::or_english(tag.as_deref())
}

fn text(value: String) -> Output {
    Output(0, json!({"status":"ok","result":{"text":value}}))
}

fn version(name: &str) -> String {
    format!(
        "{name} {} ({}, {})",
        env!("POWERTAMER_SEMVER"),
        env!("POWERTAMER_BUILD_LABEL"),
        env!("POWERTAMER_BUILD_CHANNEL")
    )
}

#[cfg(windows)]
fn online(options: Options) -> Output {
    use powertamer_contracts::windows_pipe::PipeTarget;
    use transport::Error;
    let Ok(exe) = std::env::current_exe() else {
        return failure("os_error", &Value::Null);
    };
    let Some(dir) = exe.parent() else {
        return failure("os_error", &Value::Null);
    };
    let install = if dir
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("cli"))
    {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let target = match options.mock {
        Some((tag, profile)) => PipeTarget::Mock(tag, profile),
        None => PipeTarget::Real,
    };
    let core = install.join("powertamer.exe");
    let call = transport::Call {
        request: options.request,
        quit: options.command == Command::Quit,
        no_wait: options.no_wait,
    };
    let pipe = |timeout| transport::run(&core, &target, &call, timeout);
    let not_running = || Output(10, json!({"status":"not_running"}));
    if options.command == Command::Version {
        return version_from_pipe(
            matches!(target, PipeTarget::Mock(..)),
            pipe(options.timeout),
        );
    }
    let mut launched = None;
    let answer = if matches!(target, PipeTarget::Mock(..)) {
        // A mock is alone: neither the real core nor the saved settings stand in for it.
        pipe(options.timeout)
            .map(|(_, frame)| frame)
            .map_err(|error| match error {
                Error::Offline => not_running(),
                error => transport_error(error),
            })
    } else if options.command == Command::Status {
        status_from_pipe(options.timeout, pipe, |budget| {
            offline::status(&core, budget)
        })
    } else {
        offline::dispatch(
            options.timeout,
            pipe,
            |budget| {
                let ask =
                    |method: &str, params: &Value| offline::ask(&core, method, params, budget);
                match (&options.command, &call.request) {
                    (Command::Start, _) => match launch::start(&core) {
                        Ok(process) => {
                            launched = Some(process);
                            options
                                .no_wait
                                .then(|| Output(0, json!({"status":"started"})))
                        }
                        Err(error) => Some(transport_error(error)),
                    },
                    (command @ Command::Get(_), Some((method, params))) => Some(
                        ask(method, params)
                            .map_or_else(|output| output, |result| output::answer(result, command)),
                    ),
                    (Command::Action(_), Some((method, params))) => match ask(method, params) {
                        // It is starting or stopping, so ask it again.
                        Err(output) if output.1["reason"] == "core_not_answering" => None,
                        Err(output) => Some(output),
                        Ok(_) => Some(failure("invalid_frame", &Value::Null)),
                    },
                    (command, _) => match offline::status(&core, budget) {
                        Err(output) => Some(output),
                        Ok(running) if *command == Command::Status => Some(Output(
                            0,
                            json!({"status":"ok","result":{"running":running,"source":"saved"}}),
                        )),
                        Ok(true) => None,
                        Ok(false) => Some(Output(0, json!({"status":"not_running"}))),
                    },
                }
            },
            match options.command {
                Command::Start => transport_error(Error::Timeout("starting")),
                Command::Action(_) => failure("core_not_answering", &Value::Null),
                _ => transport_error(Error::Timeout("connecting")),
            },
        )
    };
    let mut output = match answer {
        Err(output) => output,
        Ok(_) if options.command == Command::Start => {
            // The core that this command launched ends at once when another one came first.
            if launched.as_ref().is_some_and(launch::running) {
                Output(
                    0,
                    json!({"status":"started","result":{"core_version":env!("POWERTAMER_SEMVER")}}),
                )
            } else {
                Output(0, json!({"status":"already_running"}))
            }
        }
        Ok(frame) => output::response(frame, &options.command),
    };
    // Both ways to answer checked that `powertamer.exe` and this program are the same build.
    if options.command == Command::Status && output.0 == 0 {
        output.1["result"]["commit"] = json!(option_env!("POWERTAMER_COMMIT_SHA"));
    }
    output
}

#[cfg(windows)]
fn version_from_pipe(is_mock: bool, outcome: Result<(Value, Value), transport::Error>) -> Output {
    use transport::Error;
    match outcome {
        Ok((welcome, _)) => text(format!(
            "{}\n{}",
            version("pwrtmr"),
            welcome["core_version"]
                .as_str()
                .unwrap()
                .split('@')
                .next()
                .unwrap()
        )),
        Err(Error::Offline) if is_mock => Output(10, json!({"status":"not_running"})),
        Err(Error::Offline) => text(version("pwrtmr")),
        Err(Error::PeerOtherFolder) if !is_mock => text(version("pwrtmr")),
        Err(error) => transport_error(error),
    }
}

#[cfg(windows)]
fn status_from_pipe(
    timeout: std::time::Duration,
    mut pipe: impl FnMut(std::time::Duration) -> Result<(Value, Value), transport::Error>,
    offline: impl FnOnce(std::time::Duration) -> Result<bool, Output>,
) -> Result<Value, Output> {
    use transport::Error;
    let until = std::time::Instant::now() + timeout;
    let remaining = || until.saturating_duration_since(std::time::Instant::now());
    match pipe(remaining()) {
        Ok((_, frame)) => Ok(frame),
        Err(Error::Offline | Error::PeerOtherFolder) => {
            let left = remaining();
            if left.is_zero() {
                return Err(transport_error(Error::Timeout("connecting")));
            }
            Err(match offline(left) {
                Err(output) => output,
                Ok(running) => Output(
                    0,
                    json!({"status":"ok","result":{"running":running,"source":"saved"}}),
                ),
            })
        }
        Err(error) => Err(transport_error(error)),
    }
}

#[cfg(windows)]
fn transport_error(error: transport::Error) -> Output {
    use transport::Error;
    match error {
        Error::Offline => failure("core_not_answering", &Value::Null),
        Error::Timeout(stage) => Output(12, json!({"status":"timeout","details":{"stage":stage}})),
        Error::LostAfterExit => Output(
            3,
            json!({"status":"stopped","result":{"restoration":"unknown"}}),
        ),
        Error::Unanswered => failure("degraded", &json!({"write_outcome":"uncertain"})),
        Error::JobNoBreakaway => failure("job_no_breakaway", &Value::Null),
        Error::Peer | Error::PeerOtherFolder => failure("peer_check_failed", &Value::Null),
        Error::Version => failure("version_mismatch", &Value::Null),
        Error::Failed => failure("os_error", &Value::Null),
    }
}

#[cfg(not(windows))]
fn online(options: Options) -> Output {
    if options.command == Command::Version {
        text(version("pwrtmr"))
    } else {
        failure("os_error", &Value::Null)
    }
}

fn main() -> ExitCode {
    let raw: Vec<_> = std::env::args_os().skip(1).collect();
    let fallback_json =
        raw.iter().any(|arg| arg == "--json") && !raw.iter().any(|arg| arg == "--kv");
    let decoded: Option<Vec<_>> = raw.into_iter().map(|arg| arg.into_string().ok()).collect();
    let mut settings = false;
    let (json, result) = match decoded {
        None => (fallback_json, failure("invalid_arg", &Value::Null)),
        Some(args) => match args::parse(&args, env!("POWERTAMER_BUILD_CHANNEL") == "stable") {
            Err(err) => {
                if err == ParseError::MissingCommand {
                    let _ = writeln!(std::io::stderr().lock(), "{}", help(windows_catalog()));
                }
                (fallback_json, failure(err.code(), &Value::Null))
            }
            Ok(options) if options.command == Command::Help => {
                (options.json, text(help(windows_catalog())))
            }
            Ok(options) => {
                let json = options.json;
                settings = matches!(options.command, Command::Get(_));
                (json, online(options))
            }
        },
    };
    if writeln!(
        std::io::stdout().lock(),
        "{}",
        result.render(json, settings)
    )
    .is_err()
    {
        return ExitCode::FAILURE;
    }
    ExitCode::from(result.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn help_falls_back_to_english_then_to_its_key() {
        let english = ("en", "pwrtmr-help = Usage");
        for (source, expected) in [
            ("pwrtmr-help = Utilisation", "Utilisation"),
            ("other = Autre", "Usage"),
            ("", "Usage"),
            ("pwrtmr-help = { $missing }", "Usage"),
            ("pwrtmr-help =\n    Utilisation\n--quit", "Usage"),
        ] {
            assert_eq!(super::help_from([("fr", source), english]), expected);
        }
        assert_eq!(super::help_from([("fr", ""), ("en", "")]), "pwrtmr-help");
    }

    #[test]
    fn every_catalog_explains_the_commands() {
        for catalog in super::Catalog::all() {
            let help = super::help(catalog);
            for flag in [
                "pwrtmr status",
                "pwrtmr start",
                "pwrtmr quit",
                "pwrtmr get",
                "pwrtmr action",
                "--expect-revision",
                "--timeout",
                "--no-wait",
                "--require-clean",
                "--json",
                "--kv",
                "--version",
            ] {
                assert!(help.contains(flag))
            }
            assert!(!help.contains("--installer-stop"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn foreign_folder_core_reports_installed_identity_only_for_real_version_and_status() {
        use super::{
            status_from_pipe, transport::Error, transport_error, version, version_from_pipe,
        };
        use std::time::Duration;

        // Real `--version` with a foreign-folder core prints only pwrtmr's own version.
        let real_ver = version_from_pipe(false, Err(Error::PeerOtherFolder));
        assert_eq!(real_ver.0, 0);
        assert_eq!(real_ver.1["result"]["text"], version("pwrtmr"));

        // Mock `--version` and any non-folder peer failure still return peer_check_failed (13).
        let mock_ver = version_from_pipe(true, Err(Error::PeerOtherFolder));
        assert_eq!(mock_ver.0, 13);
        assert_eq!(mock_ver.1["reason"], "peer_check_failed");
        let bad_peer_ver = version_from_pipe(false, Err(Error::Peer));
        assert_eq!(bad_peer_ver.0, 13);
        assert_eq!(bad_peer_ver.1["reason"], "peer_check_failed");

        // Real `status` with a foreign-folder core falls back to the local standalone check.
        let mut asked = false;
        let out = status_from_pipe(
            Duration::from_secs(5),
            |_| Err(Error::PeerOtherFolder),
            |_| {
                asked = true;
                Ok(true)
            },
        )
        .unwrap_err();
        assert!(asked);
        assert_eq!(out.0, 0);
        assert_eq!(out.1["result"]["running"], true);
        assert_eq!(out.1["result"]["source"], "saved");

        // Other peer failures never fall back.
        let out = status_from_pipe(
            Duration::from_secs(5),
            |_| Err(Error::Peer),
            |_| panic!("must not fall back on non-folder peer failure"),
        )
        .unwrap_err();
        assert_eq!(out.0, 13);
        assert_eq!(out.1["reason"], "peer_check_failed");

        // Other live commands still map PeerOtherFolder to peer_check_failed (13).
        let other_cmd = transport_error(Error::PeerOtherFolder);
        assert_eq!(other_cmd.0, 13);
        assert_eq!(other_cmd.1["reason"], "peer_check_failed");
    }
}
