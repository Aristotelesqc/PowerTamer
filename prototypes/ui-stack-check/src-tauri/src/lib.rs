mod accent;
mod i18n;
mod self_check;
mod telemetry;
mod webview_check;

use accent::{AccentRamp, AccentWatcher, read_accent_ramp, watch_accent_changes};
use fluent_bundle::FluentArgs;
use i18n::I18nCatalogs;
use self_check::SelfCheck;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow, WebviewWindowBuilder};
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
fn get_bootstrap_state(
    locale: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> BootstrapState {
    let locale_ref = locale.as_deref();
    let native_accent = read_accent_ramp();
    let accent = native_accent.as_ref().cloned().unwrap_or_default();
    if let Some(check) = app.try_state::<SelfCheck>() {
        check.update(|m| m.accent = Some(native_accent));
    }
    BootstrapState {
        accent,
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
    let code = app
        .try_state::<SelfCheck>()
        .map_or(1, |check| check.finish("show_error", None));
    app.exit(code);
}

fn apply_backdrop(window: &WebviewWindow) -> Result<(), String> {
    #[cfg(windows)]
    return window_vibrancy::apply_mica(window, None).map_err(|error| error.to_string());
    #[cfg(not(windows))]
    {
        let _ = window;
        Err("Mica requires Windows".to_owned())
    }
}

fn setup(app: &mut tauri::App) -> tauri::Result<()> {
    let catalogs = I18nCatalogs::new();
    let check = app.try_state::<SelfCheck>();
    let main_window = if let Some(check) = &check {
        let webview = check_runtime_webview(&catalogs, Some("en"));
        let fluent = catalogs.check_catalogs();
        check.update(|m| {
            m.webview = Some(webview);
            m.fluent = fluent;
        });
        let config = &app.config().app.windows[0];
        let start = Instant::now();
        let window = WebviewWindowBuilder::from_config(app, config)?.build()?;
        check.window_created(&window, start, Instant::now());
        window
    } else {
        app.get_webview_window("main")
            .expect("main window defined in tauri.conf.json")
    };
    let mica = apply_backdrop(&main_window);
    let backdrop = if mica.is_ok() { "mica" } else { "solid" };
    if let Some(check) = &check {
        check.update(|m| {
            m.window.mica_applied = Some(mica.is_ok());
            m.window.mica_error = mica.err();
        });
    }
    let watcher = watch_accent_changes(app.handle().clone());
    if let Some(check) = &check {
        check.update(|m| m.accent_watcher_registered = Some(watcher.is_some()));
    }
    app.manage(AppState {
        catalogs,
        backdrop,
        _accent_watcher: Mutex::new(watcher),
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut args = std::env::args_os().skip(1);
    let check = if args.next().is_some_and(|arg| arg == "--self-check") {
        let Some(path) = args
            .next()
            .filter(|path| !path.is_empty() && args.next().is_none())
        else {
            eprintln!("Usage: powertamer-ui-stack-check.exe --self-check <report.json>");
            std::process::exit(1);
        };
        Some(SelfCheck::new(PathBuf::from(path)))
    } else {
        None
    };

    let mut context = tauri::generate_context!();
    let mut builder = tauri::Builder::default()
        .manage(TelemetryState::new())
        .setup(|app| {
            if let Err(error) = setup(app) {
                if let Some(check) = app.try_state::<SelfCheck>() {
                    std::process::exit(check.finish("startup_error", Some(error.to_string())));
                }
                return Err(error.into());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            get_rust_status,
            subscribe_telemetry,
            set_telemetry_paused,
            stop_telemetry,
            exit_on_show_failure,
            self_check::record_self_check,
            self_check::show_self_check_window,
        ]);
    if let Some(check) = check {
        context.config_mut().app.windows[0].create = false;
        builder = builder
            .manage(check.clone())
            .append_invoke_initialization_script(include_str!("self_check_init.js"));
        let code = match builder.build(context) {
            Ok(app) => {
                app.run_return(|_, _| {});
                check.finish("window_closed", None)
            }
            Err(error) => check.finish("startup_error", Some(error.to_string())),
        };
        std::process::exit(code);
    }
    builder
        .run(context)
        .expect("error while running powertamer-ui-stack-check");
}
