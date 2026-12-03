#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod startup;
mod webview;

use std::io;
use std::process::ExitCode;

use serde::Serialize;
use startup::Startup;
use tauri::{App, Manager, State, WebviewWindow, WebviewWindowBuilder};

#[derive(Clone, Serialize)]
struct ShellState {
    language: String,
    mica: bool,
}

#[tauri::command]
fn get_shell_state(state: State<'_, ShellState>) -> ShellState {
    state.inner().clone()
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
) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .ok_or_else(|| io::Error::other("main window missing from Tauri configuration"))?;
    let window = WebviewWindowBuilder::from_config(app, config)?.build()?;
    window.set_title(title)?;
    let mica = window_vibrancy::apply_mica(&window, None).is_ok();
    app.manage(ShellState { language, mica });
    Ok(())
}

fn show_startup_error(catalog: &i18n::Catalog, title: &str, code: &str) {
    eprintln!("{code}");
    let mut args = fluent_bundle::FluentArgs::new();
    args.set("code", code);
    webview::show_error(title, &catalog.format("ui-startup-failed", Some(&args)));
}

fn main() -> ExitCode {
    let language = i18n::display_language();
    let catalog = i18n::Catalog::new(&language);
    let title = catalog.format("ui-window-title", None);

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
            if let Err(error) = setup_window(app, window_language, &window_title) {
                eprintln!("UI_WINDOW_SETUP_FAILED: {error}");
                app.state::<Startup>()
                    .finish(|| Err("UI_WINDOW_SETUP_FAILED"));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_shell_state, finish_startup])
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
