#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod webview;

use std::io;
use std::process::ExitCode;

use serde::Serialize;
use tauri::{Manager, State};

#[derive(Clone, Serialize)]
struct ShellState {
    language: String,
    mica: bool,
}

#[tauri::command]
fn get_shell_state(state: State<'_, ShellState>) -> ShellState {
    state.inner().clone()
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

    let result = tauri::Builder::default()
        .setup(move |app| {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| io::Error::other("main window missing from Tauri configuration"))?;
            window.set_title(&title)?;
            let mica = window_vibrancy::apply_mica(&window, None).is_ok();
            app.manage(ShellState { language, mica });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_shell_state])
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("UI_STARTUP_FAILED: {error}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
