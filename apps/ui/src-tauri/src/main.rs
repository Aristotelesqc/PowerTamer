#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accent;
mod core_pipe;
mod i18n;
mod startup;
mod webview;

use accent::{AccentRamp, AccentSettings};
use powertamer_contracts::windows_pipe::PipeTarget;
#[cfg(powertamer_mock)]
use powertamer_contracts::windows_pipe::{self, MockPipeTag};
use std::ffi::OsString;
use std::io;
#[cfg(powertamer_mock)]
use std::path::PathBuf;
use std::process::ExitCode;

use serde::Serialize;
use startup::Startup;
use tauri::{App, Manager, State, WebviewWindow, WebviewWindowBuilder};

struct Shell {
    language: String,
    mica: bool,
    #[cfg(powertamer_mock)]
    mock_launch: bool,
    accent: Option<AccentSettings>,
}

#[derive(Serialize)]
struct ShellState {
    language: String,
    mica: bool,
    #[cfg(powertamer_mock)]
    mock_launch: bool,
    accent: Option<AccentRamp>,
}

#[tauri::command]
fn get_shell_state(shell: State<'_, Shell>) -> ShellState {
    ShellState {
        language: shell.language.clone(),
        mica: shell.mica,
        #[cfg(powertamer_mock)]
        mock_launch: shell.mock_launch,
        accent: shell
            .accent
            .as_ref()
            .and_then(|settings| match settings.read() {
                Ok(ramp) => Some(ramp),
                Err(error) => {
                    eprintln!("UI_ACCENT_READ_FAILED: {error}");
                    None
                }
            }),
    }
}

#[tauri::command]
fn finish_startup(window: WebviewWindow, startup: State<'_, Startup>, mounted: bool) {
    startup.finish(|| {
        if !mounted {
            return Err("UI_FRONTEND_START_FAILED");
        }
        window.show().map_err(|error| {
            eprintln!("UI_WINDOW_SHOW_FAILED: {error}");
            "UI_WINDOW_SHOW_FAILED"
        })
    });
}

fn setup_window(
    app: &App,
    language: String,
    title: &str,
    #[cfg(powertamer_mock)] mock_profile: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .ok_or_else(|| io::Error::other("main window missing from Tauri configuration"))?;
    let builder = WebviewWindowBuilder::from_config(app, config)?;
    #[cfg(powertamer_mock)]
    let mock_launch = mock_profile.is_some();
    #[cfg(powertamer_mock)]
    let builder = if let Some(profile) = mock_profile {
        builder.data_directory(app.path().app_local_data_dir()?.join(profile))
    } else {
        builder
    };
    let window = builder.build()?;
    window.set_title(title)?;
    let mica = window_vibrancy::apply_mica(&window, None).is_ok();
    let accent = match AccentSettings::new(app.handle().clone()) {
        Ok(settings) => Some(settings),
        Err(error) => {
            eprintln!("UI_ACCENT_SETTINGS_UNAVAILABLE: {error}");
            None
        }
    };
    app.manage(Shell {
        language,
        mica,
        #[cfg(powertamer_mock)]
        mock_launch,
        accent,
    });
    Ok(())
}

fn show_startup_error(catalog: &i18n::Catalog, title: &str, code: &str) {
    eprintln!("{code}");
    let mut args = fluent_bundle::FluentArgs::new();
    args.set("code", code);
    webview::show_error(title, &catalog.format("ui-startup-failed", Some(&args)));
}

fn parse_pipe_target(mut args: impl Iterator<Item = OsString>) -> Result<PipeTarget, &'static str> {
    let Some(first) = args.next() else {
        return Ok(PipeTarget::Real);
    };
    #[cfg(not(powertamer_mock))]
    {
        let _ = first;
        Err("UI_UNEXPECTED_ARGUMENT")
    }
    #[cfg(powertamer_mock)]
    {
        let Some(flag) = first.to_str() else {
            return Err("UI_UNEXPECTED_ARGUMENT");
        };
        let value;
        let tag = if flag == "--mock-pipe" {
            value = args.next().ok_or("UI_INVALID_MOCK_PIPE_TAG")?;
            value.to_str().ok_or("UI_INVALID_MOCK_PIPE_TAG")?
        } else {
            flag.strip_prefix("--mock-pipe=")
                .ok_or("UI_UNEXPECTED_ARGUMENT")?
        };
        let tag = MockPipeTag::parse(tag).map_err(|_| "UI_INVALID_MOCK_PIPE_TAG")?;
        if let Some(extra) = args.next() {
            if extra == "--mock-pipe"
                || extra
                    .to_str()
                    .is_some_and(|arg| arg.starts_with("--mock-pipe="))
            {
                return Err("UI_DUPLICATE_MOCK_PIPE");
            }
            return Err("UI_UNEXPECTED_ARGUMENT");
        }
        Ok(PipeTarget::Mock(tag))
    }
}

#[cfg(powertamer_mock)]
fn mock_profile(tag: &MockPipeTag, session: Option<u32>) -> Result<PathBuf, &'static str> {
    let session = session.ok_or("UI_SESSION_ID_UNAVAILABLE")?;
    // Prefix the tag so Windows device names such as CON are valid directory names.
    Ok(PathBuf::from("webview-mock")
        .join(format!("s{session}"))
        .join(format!("tag-{}", tag.as_str())))
}

fn main() -> ExitCode {
    let language = i18n::display_language();
    let catalog = i18n::Catalog::new(&language);
    let title = catalog.format("ui-window-title", None);

    let target = match parse_pipe_target(std::env::args_os().skip(1)) {
        Ok(target) => target,
        Err(code) => {
            show_startup_error(&catalog, &title, code);
            return ExitCode::FAILURE;
        }
    };
    #[cfg(powertamer_mock)]
    let profile = match &target {
        PipeTarget::Real => None,
        PipeTarget::Mock(tag) => match mock_profile(tag, windows_pipe::session_id()) {
            Ok(directory) => Some(directory),
            Err(code) => {
                show_startup_error(&catalog, &title, code);
                return ExitCode::FAILURE;
            }
        },
    };

    #[cfg(powertamer_mock)]
    let title = if profile.is_some() {
        catalog.format("ui-window-title-simulated", None)
    } else {
        title
    };

    // Check before Tauri creates a window so the error can be shown without WebView2.
    if !tauri::webview_version().is_ok_and(|version| webview::is_supported(&version)) {
        let mut args = fluent_bundle::FluentArgs::new();
        let minimum = webview::MINIMUM.map(|part| part.to_string()).join(".");
        args.set("minimum", minimum);
        webview::show_error(
            &title,
            &catalog.format("ui-webview-unsupported", Some(&args)),
        );
        return ExitCode::FAILURE;
    }

    let (startup, result) = Startup::new();
    let window_language = language.clone();
    let window_title = title.clone();
    let app = tauri::Builder::default()
        .manage(startup.clone())
        .setup(move |app| {
            app.manage(core_pipe::Bridge::start(app.handle().clone(), target));
            if let Err(error) = setup_window(
                app,
                window_language,
                &window_title,
                #[cfg(powertamer_mock)]
                profile,
            ) {
                eprintln!("UI_WINDOW_SETUP_FAILED: {error}");
                app.state::<Startup>()
                    .finish(|| Err("UI_WINDOW_SETUP_FAILED"));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_shell_state,
            finish_startup,
            core_pipe::section_list,
            core_pipe::section_get,
            core_pipe::section_patch
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("UI_SETUP_FAILED: {error}");
            show_startup_error(&catalog, &title, "UI_SETUP_FAILED");
            return ExitCode::FAILURE;
        }
    };

    let dialog_title = title.clone();
    if let Err(error) = startup.watch(result, move |code| {
        show_startup_error(&i18n::Catalog::new(&language), &dialog_title, code);
        // The event loop can be stuck waiting for WebView2 during startup.
        std::process::exit(1);
    }) {
        eprintln!("UI_STARTUP_WATCH_FAILED: {error}");
        show_startup_error(&catalog, &title, "UI_STARTUP_WATCH_FAILED");
        return ExitCode::FAILURE;
    }

    app.run(|_, _| {});
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(flags: &[&str]) -> Result<PipeTarget, &'static str> {
        parse_pipe_target(flags.iter().map(OsString::from))
    }

    #[test]
    fn settings_defaults_to_real_and_rejects_unexpected_arguments() {
        assert_eq!(parse(&[]), Ok(PipeTarget::Real));
        assert_eq!(parse(&["--unexpected"]), Err("UI_UNEXPECTED_ARGUMENT"));
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn settings_mock_target_is_canonical_and_rejects_invalid_or_duplicate_options() {
        let target = PipeTarget::Mock(MockPipeTag::parse("tag-a").unwrap());
        assert_eq!(parse(&["--mock-pipe=TAG-A"]), Ok(target.clone()));
        assert_eq!(parse(&["--mock-pipe", "TAG-A"]), Ok(target));
        for flag in [
            "--mock-pipe",
            "--mock-pipe=",
            "--mock-pipe=a.b",
            "--mock-pipe=é",
        ] {
            assert_eq!(parse(&[flag]), Err("UI_INVALID_MOCK_PIPE_TAG"));
        }
        assert_eq!(
            parse(&["--mock-pipe=TAG-A", "--mock-pipe", "tag-a"]),
            Err("UI_DUPLICATE_MOCK_PIPE")
        );
        assert_eq!(
            parse(&["--mock-pipe=ui", "extra"]),
            Err("UI_UNEXPECTED_ARGUMENT")
        );
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn mock_profiles_are_scoped_by_session_and_canonical_tag() {
        let uppercase = MockPipeTag::parse("TAG-A").unwrap();
        let lowercase = MockPipeTag::parse("tag-a").unwrap();
        let other = MockPipeTag::parse("CON").unwrap();
        let profile = mock_profile(&uppercase, Some(42)).unwrap();
        assert_eq!(profile, PathBuf::from(r"webview-mock\s42\tag-tag-a"));
        assert_eq!(mock_profile(&lowercase, Some(42)).unwrap(), profile);
        assert_ne!(mock_profile(&lowercase, Some(43)).unwrap(), profile);
        assert_eq!(
            mock_profile(&other, Some(42)).unwrap(),
            PathBuf::from(r"webview-mock\s42\tag-con")
        );
        assert_eq!(
            mock_profile(&uppercase, None),
            Err("UI_SESSION_ID_UNAVAILABLE")
        );
    }

    #[cfg(not(powertamer_mock))]
    #[test]
    fn stable_settings_rejects_mock_targets() {
        assert_eq!(parse(&["--mock-pipe=TAG-A"]), Err("UI_UNEXPECTED_ARGUMENT"));
        assert_eq!(
            parse(&["--mock-pipe", "TAG-A"]),
            Err("UI_UNEXPECTED_ARGUMENT")
        );
    }
}
