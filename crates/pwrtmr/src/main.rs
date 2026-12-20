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
use serde_json::{Value, json};
use std::io::Write;
use std::process::ExitCode;

fn help(french: bool) -> String {
    use fluent_bundle::{FluentBundle, FluentResource};
    let (lang, source) = if french {
        ("fr", include_str!("../../../locales/fr/pwrtmr.ftl"))
    } else {
        ("en", include_str!("../../../locales/en/pwrtmr.ftl"))
    };
    let mut bundle = FluentBundle::new(vec![
        lang.parse::<unic_langid::LanguageIdentifier>().unwrap(),
    ]);
    bundle
        .add_resource(FluentResource::try_new(source.to_owned()).unwrap())
        .unwrap();
    let msg = bundle.get_message("pwrtmr-help").unwrap();
    bundle
        .format_pattern(msg.value().unwrap(), None, &mut vec![])
        .into_owned()
}

fn french() -> bool {
    #[cfg(windows)]
    {
        // SAFETY: no arguments. The low ten bits are the primary language ID.
        let lang = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        lang & 0x3ff == 0x0c
    }
    #[cfg(not(windows))]
    false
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
    let quit = options.command == Command::Quit;
    let is_version = options.command == Command::Version;
    let core = install.join("powertamer.exe");
    let pipe = |timeout| {
        transport::run(
            &core,
            &target,
            quit.then(|| options.params.clone()),
            options.no_wait,
            is_version,
            timeout,
        )
    };
    if matches!(target, PipeTarget::Real) && !is_version {
        return offline::dispatch(quit, options.timeout, pipe, |budget| {
            offline::status(&core, budget)
        });
    }
    match pipe(options.timeout) {
        Ok((welcome, _)) if is_version => text(format!(
            "{}\n{}",
            version("pwrtmr"),
            welcome["core_version"]
                .as_str()
                .unwrap()
                .split('@')
                .next()
                .unwrap()
        )),
        Ok((_, frame)) => output::response(frame, quit),
        Err(Error::Offline) if matches!(target, PipeTarget::Mock(..)) => {
            Output(10, json!({"status":"not_running"}))
        }
        Err(Error::Offline) if is_version => text(version("pwrtmr")),
        Err(error) => transport_error(error),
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
        Error::Peer => failure("peer_check_failed", &Value::Null),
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
    let (json, result) = match decoded {
        None => (fallback_json, failure("invalid_arg", &Value::Null)),
        Some(args) => match args::parse(&args, env!("POWERTAMER_BUILD_CHANNEL") == "stable") {
            Err(err) => {
                if err == ParseError::MissingCommand {
                    let _ = writeln!(std::io::stderr().lock(), "{}", help(french()));
                }
                (fallback_json, failure(err.code(), &Value::Null))
            }
            Ok(options) if options.command == Command::Help => (options.json, text(help(french()))),
            Ok(options) => {
                let json = options.json;
                (json, online(options))
            }
        },
    };
    if writeln!(std::io::stdout().lock(), "{}", result.render(json)).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(result.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_catalogs_explain_the_quit_controls() {
        for french in [false, true] {
            let help = super::help(french);
            for flag in [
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
}
