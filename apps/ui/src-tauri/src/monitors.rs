//! Window-side helpers of the Monitors page: a label on each monitor (Identify) and Windows display settings.
//!
//! Both act on this desktop session only and change no setting. Monitor data comes from the core section;
//! Windows outputs are matched here by GDI device name, so the page never sends screen coordinates.

use std::collections::HashSet;
use std::ptr::null;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::Shell;
use serde::Deserialize;
use tauri::{
    AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tokio::sync::Mutex;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const LABEL_PREFIX: &str = "identify-";
/// Each press gets fresh window labels, so a late timer never closes a newer label.
static PRESSES: AtomicU64 = AtomicU64::new(0);
/// Serializes Identify presses so one never closes or interleaves with another's labels.
static ADMISSION: Mutex<()> = Mutex::const_new(());
const MAX_MONITORS: usize = 16;
const MAX_LABEL_CHARS: usize = 128;
const SHOWN_FOR: Duration = Duration::from_secs(3);
/// Label size and margin in device-independent pixels, scaled by each monitor's DPI.
const LABEL_SIZE: (f64, f64) = (360.0, 140.0);
const LABEL_MARGIN: f64 = 48.0;

#[derive(Deserialize)]
pub(crate) struct IdentifyTarget {
    display_name: String,
    label: String,
}

fn close_labels(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(LABEL_PREFIX) {
            let _ = window.destroy();
        }
    }
}

fn destroy_all(windows: &[WebviewWindow]) {
    for window in windows {
        let _ = window.destroy();
    }
}

/// Real desktop effects are refused in the simulated launch, whatever the page shows (ADR 0022).
fn ensure_real(shell: &Shell) -> Result<(), &'static str> {
    #[cfg(powertamer_mock)]
    if shell.mock_launch {
        return Err("UI_ACTION_UNAVAILABLE_IN_MOCK");
    }
    let _ = shell;
    Ok(())
}

/// Creates, places and shows one label. The window is pushed to `created` before any later step can fail,
/// so the caller can destroy every window made so far.
fn show_label(
    app: &AppHandle,
    press: u64,
    index: usize,
    target: &IdentifyTarget,
    output: &Monitor,
    created: &mut Vec<WebviewWindow>,
) -> Result<(), &'static str> {
    let scale = output.scale_factor();
    let position = output.position();
    let label = serde_json::to_string(&target.label).map_err(|_| "UI_IDENTIFY_INVALID")?;
    let window = WebviewWindowBuilder::new(
        app,
        format!("{LABEL_PREFIX}{press}-{index}"),
        WebviewUrl::App("identify.html".into()),
    )
    .title(&target.label)
    .initialization_script(format!("window.__PT_IDENTIFY_LABEL__ = {label};"))
    .decorations(false)
    .resizable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(false)
    .visible(false)
    .build()
    .map_err(|_| "UI_IDENTIFY_FAILED")?;
    created.push(window.clone());
    // Physical units avoid a DPI conversion against the wrong monitor.
    let margin = (LABEL_MARGIN * scale).round() as i32;
    window
        .set_position(PhysicalPosition::new(
            position.x + margin,
            position.y + margin,
        ))
        .map_err(|_| "UI_IDENTIFY_FAILED")?;
    // Never larger than the output, minus the margin on both sides.
    let screen = output.size();
    let room = |side: u32| side.saturating_sub(2 * margin.max(0) as u32).max(1);
    window
        .set_size(PhysicalSize::new(
            ((LABEL_SIZE.0 * scale).round() as u32).min(room(screen.width)),
            ((LABEL_SIZE.1 * scale).round() as u32).min(room(screen.height)),
        ))
        .map_err(|_| "UI_IDENTIFY_FAILED")?;
    window.show().map_err(|_| "UI_IDENTIFY_FAILED")
}

/// Shows each label on its monitor for a few seconds. Outputs Windows no longer lists are skipped; if none
/// is listed, or any label fails, every label made so far is destroyed and the command fails.
// Windows deadlocks when a synchronous command creates a window, so this command is async.
#[tauri::command]
pub(crate) async fn identify_monitors(
    app: AppHandle,
    shell: State<'_, Shell>,
    monitors: Vec<IdentifyTarget>,
) -> Result<(), &'static str> {
    ensure_real(&shell)?;
    let mut names = HashSet::new();
    if monitors.len() > MAX_MONITORS
        || monitors.iter().any(|target| {
            target.label.chars().count() > MAX_LABEL_CHARS
                || target.display_name.chars().count() > MAX_LABEL_CHARS
                || !names.insert(target.display_name.as_str())
        })
    {
        return Err("UI_IDENTIFY_INVALID");
    }
    // One Identify at a time: closing the old labels and creating the new ones must not interleave.
    let _admission = ADMISSION.lock().await;
    let outputs = app
        .available_monitors()
        .map_err(|_| "UI_IDENTIFY_UNAVAILABLE")?;
    close_labels(&app);
    let press = PRESSES.fetch_add(1, Ordering::Relaxed);
    let mut created = Vec::new();
    for (index, target) in monitors.iter().enumerate() {
        let Some(output) = outputs.iter().find(|output| {
            output
                .name()
                .is_some_and(|name| *name == target.display_name)
        }) else {
            continue;
        };
        if let Err(error) = show_label(&app, press, index, target, output, &mut created) {
            destroy_all(&created);
            return Err(error);
        }
    }
    if created.is_empty() {
        return Err("UI_IDENTIFY_NO_TARGET");
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOWN_FOR).await;
        destroy_all(&created);
    });
    Ok(())
}

/// Opens Settings > System > Display, which holds what PowerTamer does not show (HDR, colour, scale).
#[tauri::command]
pub(crate) fn open_display_settings(shell: State<'_, Shell>) -> Result<(), &'static str> {
    ensure_real(&shell)?;
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let uri: Vec<u16> = "ms-settings:display\0".encode_utf16().collect();
    // SAFETY: Both strings are NUL-terminated and outlive the call; the other pointers may be null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            uri.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW reports success with a value greater than 32.
    if result as isize > 32 {
        Ok(())
    } else {
        Err("UI_DISPLAY_SETTINGS_FAILED")
    }
}
