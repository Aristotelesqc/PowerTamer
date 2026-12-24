#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accent;
mod core_pipe;
#[cfg(powertamer_mock)]
mod exploration;
mod i18n;
#[cfg(powertamer_mock)]
mod mock_icon;
mod monitors;
mod single_instance;
mod startup;
mod update_lock;
mod webview;

use accent::{AccentRamp, AccentSettings};
use powertamer_contracts::windows_pipe::PipeTarget;
#[cfg(powertamer_mock)]
use powertamer_contracts::windows_pipe::{MockPipeTag, MockProfile};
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
    #[cfg(powertamer_mock)]
    mock_profile: Option<&'static str>,
    accent: Option<AccentSettings>,
}

/// Identity of this build, resolved at compile time (ADR 0009).
#[derive(Serialize)]
struct BuildInfo {
    version: &'static str,
    commit: Option<&'static str>,
    channel: &'static str,
    dirty: bool,
}

const BUILD_INFO: BuildInfo = BuildInfo {
    version: env!("POWERTAMER_SEMVER"),
    commit: option_env!("POWERTAMER_COMMIT_SHA7"),
    channel: env!("POWERTAMER_BUILD_CHANNEL"),
    dirty: matches!(env!("POWERTAMER_DIRTY").as_bytes(), b"true"),
};

#[derive(Serialize)]
struct ShellState {
    build: BuildInfo,
    language: String,
    mica: bool,
    #[cfg(powertamer_mock)]
    mock_launch: bool,
    #[cfg(powertamer_mock)]
    mock_profile: Option<&'static str>,
    accent: Option<AccentRamp>,
}

#[tauri::command]
fn get_shell_state(shell: State<'_, Shell>) -> ShellState {
    ShellState {
        build: BUILD_INFO,
        language: shell.language.clone(),
        mica: shell.mica,
        #[cfg(powertamer_mock)]
        mock_launch: shell.mock_launch,
        #[cfg(powertamer_mock)]
        mock_profile: shell.mock_profile,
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
    instance_lock: std::sync::Arc<std::sync::Mutex<Option<single_instance::InstanceLock>>>,
    #[cfg(powertamer_mock)] mock_profile: Option<(PathBuf, MockProfile)>,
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
    let launch_profile = mock_profile.as_ref().map(|(_, profile)| profile.as_str());
    #[cfg(powertamer_mock)]
    let builder = if let Some((directory, _)) = mock_profile {
        builder.data_directory(app.path().app_local_data_dir()?.join(directory))
    } else {
        builder
    };
    let window = builder.build()?;
    window.set_title(title)?;
    #[cfg(powertamer_mock)]
    if mock_launch {
        mock_icon::apply(app, &window)?;
    }
    if let Ok(hwnd) = window.hwnd()
        && let Ok(mut guard) = instance_lock.lock()
        && let Some(lock) = guard.as_mut()
    {
        lock.register_window(hwnd.0 as windows_sys::Win32::Foundation::HWND);
    }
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
        #[cfg(powertamer_mock)]
        mock_profile: launch_profile,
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

fn parse_pipe_target(args: impl Iterator<Item = OsString>) -> Result<PipeTarget, &'static str> {
    #[cfg(not(powertamer_mock))]
    {
        // A release build accepts no launch option, so mock selection cannot be requested.
        let mut args = args;
        if args.next().is_some() {
            return Err("UI_UNEXPECTED_ARGUMENT");
        }
        Ok(PipeTarget::Real)
    }
    #[cfg(powertamer_mock)]
    {
        let mut args = args.peekable();
        if args.peek().is_none() {
            return Ok(PipeTarget::Real);
        }
        let mut tag = None;
        let mut profile = None;
        while let Some(flag) = args.next() {
            let flag = flag.to_str().ok_or("UI_UNEXPECTED_ARGUMENT")?;
            if flag == "--mock-pipe" || flag.starts_with("--mock-pipe=") {
                if tag.is_some() {
                    return Err("UI_DUPLICATE_MOCK_PIPE");
                }
                let value = if flag == "--mock-pipe" {
                    args.next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("UI_INVALID_MOCK_PIPE_TAG")?
                } else {
                    flag["--mock-pipe=".len()..].to_owned()
                };
                tag = Some(MockPipeTag::parse(&value).map_err(|_| "UI_INVALID_MOCK_PIPE_TAG")?);
            } else if flag == "--mock-profile" || flag.starts_with("--mock-profile=") {
                if profile.is_some() {
                    return Err("UI_DUPLICATE_MOCK_PROFILE");
                }
                let value = if flag == "--mock-profile" {
                    args.next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("UI_INVALID_MOCK_PROFILE")?
                } else {
                    flag["--mock-profile=".len()..].to_owned()
                };
                profile = Some(MockProfile::parse(&value).map_err(|_| "UI_INVALID_MOCK_PROFILE")?);
            } else {
                return Err("UI_UNEXPECTED_ARGUMENT");
            }
        }
        // The profile only selects the purpose of a mock target; a real launch has none.
        let tag = tag.ok_or("UI_MOCK_PROFILE_REQUIRES_MOCK")?;
        // An omitted profile means conformance and is still verified in the handshake.
        Ok(PipeTarget::Mock(tag, profile.unwrap_or_default()))
    }
}

#[cfg(powertamer_mock)]
fn mock_profile(
    tag: &MockPipeTag,
    profile: MockProfile,
    session: Option<u32>,
) -> Result<PathBuf, &'static str> {
    let session = session.ok_or("UI_SESSION_ID_UNAVAILABLE")?;
    // Prefix the tag so Windows device names such as CON are valid directory names. The profile
    // scopes WebView2 storage so a different profile never reuses another's cache (ADR 0022).
    Ok(PathBuf::from("webview-mock")
        .join(format!("s{session}"))
        .join(format!("tag-{}", tag.as_str()))
        .join(format!("profile-{}", profile.as_str())))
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
    let session = powertamer_contracts::windows_pipe::session_id();
    let instance_key = match single_instance::instance_key(&target, session) {
        Ok(key) => key,
        Err(code) => {
            show_startup_error(&catalog, &title, code);
            return ExitCode::FAILURE;
        }
    };
    #[cfg(powertamer_mock)]
    let profile = match &target {
        PipeTarget::Real => None,
        PipeTarget::Mock(tag, launch_profile) => {
            match mock_profile(tag, *launch_profile, session) {
                Ok(directory) => Some((directory, *launch_profile)),
                Err(code) => {
                    show_startup_error(&catalog, &title, code);
                    return ExitCode::FAILURE;
                }
            }
        }
    };

    #[cfg(powertamer_mock)]
    let title = if profile.is_some() {
        catalog.format("ui-window-title-simulated", None)
    } else {
        title
    };

    #[cfg(powertamer_mock)]
    if profile.is_some()
        && let Err(status) = mock_icon::set_app_id(&instance_key)
    {
        eprintln!("UI_MOCK_APP_ID_FAILED: {status:#010x}");
        show_startup_error(&catalog, &title, "UI_MOCK_APP_ID_FAILED");
        return ExitCode::FAILURE;
    }

    let update_lease = match update_lock::acquire_if_installed() {
        Ok(lease) => lease,
        Err(update_lock::LockError::Held) => {
            eprintln!("UI_UPDATE_IN_PROGRESS");
            return ExitCode::SUCCESS;
        }
        Err(update_lock::LockError::Io(code)) => {
            eprintln!("UI_UPDATE_LOCK_FAILED: {code}");
            return ExitCode::FAILURE;
        }
    };

    let instance_lock = match single_instance::acquire(&instance_key) {
        Ok(single_instance::AcquireResult::Owner(lock)) => {
            std::sync::Arc::new(std::sync::Mutex::new(Some(lock)))
        }
        Ok(single_instance::AcquireResult::AlreadyRunning) => return ExitCode::SUCCESS,
        Err(code) => {
            show_startup_error(&catalog, &title, code);
            return ExitCode::FAILURE;
        }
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
    let setup_lock = std::sync::Arc::clone(&instance_lock);
    let builder = tauri::Builder::default()
        .manage(startup.clone())
        .setup(move |app| {
            #[cfg(powertamer_mock)]
            let launch_profile = target.expected_profile();
            let bridge = core_pipe::Bridge::start(app.handle().clone(), target);
            #[cfg(powertamer_mock)]
            app.manage(exploration::Exploration::new(
                launch_profile,
                bridge.epoch(),
            ));
            app.manage(bridge);
            if let Err(error) = setup_window(
                app,
                window_language,
                &window_title,
                setup_lock,
                #[cfg(powertamer_mock)]
                profile,
            ) {
                eprintln!("UI_WINDOW_SETUP_FAILED: {error}");
                app.state::<Startup>()
                    .finish(|| Err("UI_WINDOW_SETUP_FAILED"));
            }
            Ok(())
        });
    // Exploration commands exist only in mock-capable builds (ADR 0022). The assembled `stable`
    // bundle has neither the commands nor their capability.
    #[cfg(powertamer_mock)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        get_shell_state,
        finish_startup,
        core_pipe::section_list,
        core_pipe::section_get,
        core_pipe::section_patch,
        monitors::identify_monitors,
        monitors::open_display_settings,
        core_pipe::section_action,
        exploration::exploration_admission,
        exploration::exploration_get,
        exploration::exploration_set
    ]);
    #[cfg(not(powertamer_mock))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        get_shell_state,
        finish_startup,
        core_pipe::section_list,
        core_pipe::section_get,
        core_pipe::section_patch,
        monitors::identify_monitors,
        monitors::open_display_settings,
        core_pipe::section_action
    ]);
    let app = builder.build(tauri::generate_context!());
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
    drop(instance_lock);
    drop(update_lease);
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
        let target = PipeTarget::Mock(
            MockPipeTag::parse("tag-a").unwrap(),
            MockProfile::Conformance,
        );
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
    fn settings_mock_profile_is_typed_defaults_to_conformance_and_fails_closed() {
        let tag = || MockPipeTag::parse("tag-a").unwrap();
        for (flags, profile) in [
            (
                &["--mock-pipe=TAG-A", "--mock-profile=exploratory"][..],
                MockProfile::Exploratory,
            ),
            (
                &["--mock-profile", "exploratory", "--mock-pipe", "TAG-A"],
                MockProfile::Exploratory,
            ),
            (
                &["--mock-pipe=TAG-A", "--mock-profile=conformance"],
                MockProfile::Conformance,
            ),
            (&["--mock-pipe=TAG-A"], MockProfile::Conformance),
        ] {
            assert_eq!(
                parse(flags),
                Ok(PipeTarget::Mock(tag(), profile)),
                "{flags:?}"
            );
        }
        for (flags, error) in [
            (
                &["--mock-pipe=TAG-A", "--mock-profile=other"][..],
                "UI_INVALID_MOCK_PROFILE",
            ),
            (
                &["--mock-pipe=TAG-A", "--mock-profile="],
                "UI_INVALID_MOCK_PROFILE",
            ),
            (
                &["--mock-pipe=TAG-A", "--mock-profile"],
                "UI_INVALID_MOCK_PROFILE",
            ),
            (
                &["--mock-pipe=TAG-A", "--mock-profile=Exploratory"],
                "UI_INVALID_MOCK_PROFILE",
            ),
            (
                &[
                    "--mock-pipe=TAG-A",
                    "--mock-profile=exploratory",
                    "--mock-profile=exploratory",
                ],
                "UI_DUPLICATE_MOCK_PROFILE",
            ),
            (
                &["--mock-profile=exploratory"],
                "UI_MOCK_PROFILE_REQUIRES_MOCK",
            ),
        ] {
            assert_eq!(parse(flags), Err(error), "{flags:?}");
        }
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn mock_profiles_are_scoped_by_session_tag_and_mock_profile() {
        let uppercase = MockPipeTag::parse("TAG-A").unwrap();
        let lowercase = MockPipeTag::parse("tag-a").unwrap();
        let other = MockPipeTag::parse("CON").unwrap();
        let conformance = MockProfile::Conformance;
        let profile = mock_profile(&uppercase, conformance, Some(42)).unwrap();
        assert_eq!(
            profile,
            PathBuf::from(r"webview-mock\s42\tag-tag-a\profile-conformance")
        );
        assert_eq!(
            mock_profile(&lowercase, conformance, Some(42)).unwrap(),
            profile
        );
        assert_ne!(
            mock_profile(&lowercase, conformance, Some(43)).unwrap(),
            profile
        );
        // A different profile never reuses another profile's WebView2 data.
        assert_ne!(
            mock_profile(&lowercase, MockProfile::Exploratory, Some(42)).unwrap(),
            profile
        );
        assert_eq!(
            mock_profile(&other, conformance, Some(42)).unwrap(),
            PathBuf::from(r"webview-mock\s42\tag-con\profile-conformance")
        );
        assert_eq!(
            mock_profile(&uppercase, conformance, None),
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
        assert_eq!(
            parse(&["--mock-profile=exploratory"]),
            Err("UI_UNEXPECTED_ARGUMENT")
        );
    }
}
