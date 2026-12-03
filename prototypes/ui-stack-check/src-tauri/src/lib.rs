mod accent;
mod i18n;
mod telemetry;
mod webview_check;

use accent::{AccentRamp, AccentWatcher, read_accent_ramp, watch_accent_changes};
use fluent_bundle::FluentArgs;
use i18n::I18nCatalogs;
use serde::Serialize;
use std::sync::Mutex;
use tauri::ipc::Channel;
use tauri::{Manager, State};
use telemetry::{TelemetrySample, TelemetryState};
use webview_check::{WebViewStatus, check_runtime_webview};

struct AppState {
    catalogs: I18nCatalogs,
    backdrop: &'static str,
    _accent_watcher: Mutex<Option<AccentWatcher>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BootstrapState {
    accent: AccentRamp,
    backdrop: &'static str,
    webview: WebViewStatus,
    rust_formatted_status: String,
}

fn format_rust_banner(catalogs: &I18nCatalogs, locale: Option<&str>, sample_count: u64) -> String {
    let normalized = I18nCatalogs::normalize_locale(locale);
    let mut args = FluentArgs::new();
    args.set("locale", normalized);
    args.set("count", sample_count as i64);
    catalogs.format(Some(normalized), "status-rust-banner", Some(&args))
}

#[tauri::command]
fn get_bootstrap_state(locale: Option<String>, state: State<'_, AppState>) -> BootstrapState {
    let locale_ref = locale.as_deref();
    BootstrapState {
        accent: read_accent_ramp(),
        backdrop: state.backdrop,
        webview: check_runtime_webview(&state.catalogs, locale_ref),
        rust_formatted_status: format_rust_banner(&state.catalogs, locale_ref, 0),
    }
}

#[tauri::command]
fn get_rust_status(locale: String, sample_count: u64, state: State<'_, AppState>) -> String {
    format_rust_banner(&state.catalogs, Some(&locale), sample_count)
}

#[tauri::command]
fn subscribe_telemetry(
    on_event: Channel<TelemetrySample>,
    telemetry: State<'_, TelemetryState>,
) -> u64 {
    telemetry.start_stream(on_event)
}

#[tauri::command]
fn set_telemetry_paused(paused: bool, telemetry: State<'_, TelemetryState>) {
    telemetry.set_paused(paused);
}

#[tauri::command]
fn stop_telemetry(subscription_id: u64, telemetry: State<'_, TelemetryState>) -> bool {
    telemetry.stop_stream_if_current(subscription_id)
}

#[tauri::command]
fn exit_on_show_failure(app: tauri::AppHandle) {
    app.exit(1);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(TelemetryState::new())
        .setup(|app| {
            let main_window = app
                .get_webview_window("main")
                .expect("main window defined in tauri.conf.json");

            #[cfg(target_os = "windows")]
            let backdrop = match window_vibrancy::apply_mica(&main_window, None) {
                Ok(()) => "mica",
                Err(_) => "solid",
            };
            #[cfg(not(target_os = "windows"))]
            let backdrop = {
                let _ = &main_window;
                "solid"
            };

            let watcher = watch_accent_changes(app.handle().clone());

            app.manage(AppState {
                catalogs: I18nCatalogs::new(),
                backdrop,
                _accent_watcher: Mutex::new(watcher),
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            get_rust_status,
            subscribe_telemetry,
            set_telemetry_paused,
            stop_telemetry,
            exit_on_show_failure,
        ])
        .run(tauri::generate_context!())
        .expect("error while running powertamer-ui-stack-check");
}
