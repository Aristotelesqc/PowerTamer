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
    // One broken message does not take the others away.
    let resource = FluentResource::try_new(source.to_owned()).unwrap_or_else(|(kept, _)| kept);
    let _ = bundle.add_resource(resource);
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
                    let _ = writeln!(std::io::stderr().lock(), "{}", help(windows_catalog()));
                }
                (fallback_json, failure(err.code(), &Value::Null))
            }
            Ok(options) if options.command == Command::Help => {
                (options.json, text(help(windows_catalog())))
            }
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
    fn help_falls_back_to_english_then_to_its_key() {
        let english = ("en", "pwrtmr-help = Usage");
        for (source, expected) in [
            ("pwrtmr-help = Utilisation", "Utilisation"),
            ("other = Autre", "Usage"),
            ("", "Usage"),
            ("pwrtmr-help = { $missing }", "Usage"),
            ("pwrtmr-help = {", "Usage"),
        ] {
            assert_eq!(super::help_from([("fr", source), english]), expected);
        }
        assert_eq!(super::help_from([("fr", ""), ("en", "")]), "pwrtmr-help");
    }

    #[test]
    fn every_catalog_explains_the_quit_controls() {
        for catalog in super::Catalog::all() {
            let help = super::help(catalog);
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
