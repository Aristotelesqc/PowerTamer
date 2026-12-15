//! Window-side helpers of the Monitors page: a label on each monitor (Identify) and Windows display settings.
//!
//! Both act on this desktop session only and change no setting. Monitor data comes from the core section;
//! Windows outputs are matched here by GDI device name, so the page never sends screen coordinates.

use std::ptr::null;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const LABEL_PREFIX: &str = "identify-";
/// Each press gets fresh window labels, so a late timer never closes a newer label.
static PRESSES: AtomicU64 = AtomicU64::new(0);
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

/// Shows each label on its monitor for a few seconds. Outputs Windows no longer lists are skipped.
// Windows deadlocks when a synchronous command creates a window, so this command is async.
#[tauri::command]
pub(crate) async fn identify_monitors(
    app: AppHandle,
    monitors: Vec<IdentifyTarget>,
) -> Result<(), &'static str> {
    if monitors.len() > MAX_MONITORS
        || monitors
            .iter()
            .any(|target| target.label.chars().count() > MAX_LABEL_CHARS)
    {
        return Err("UI_IDENTIFY_INVALID");
    }
    let outputs = app
        .available_monitors()
        .map_err(|_| "UI_IDENTIFY_UNAVAILABLE")?;
    close_labels(&app);
    let press = PRESSES.fetch_add(1, Ordering::Relaxed);
    let mut shown = Vec::new();
    for (index, target) in monitors.iter().enumerate() {
        let Some(output) = outputs.iter().find(|output| {
            output
                .name()
                .is_some_and(|name| *name == target.display_name)
        }) else {
            continue;
        };
        let scale = output.scale_factor();
        let position = output.position();
        let label = serde_json::to_string(&target.label).map_err(|_| "UI_IDENTIFY_INVALID")?;
        let window = WebviewWindowBuilder::new(
            &app,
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
        // Physical units avoid a DPI conversion against the wrong monitor.
        let margin = (LABEL_MARGIN * scale).round() as i32;
        let _ = window.set_position(PhysicalPosition::new(
            position.x + margin,
            position.y + margin,
        ));
        let _ = window.set_size(PhysicalSize::new(
            (LABEL_SIZE.0 * scale).round() as u32,
            (LABEL_SIZE.1 * scale).round() as u32,
        ));
        let _ = window.show();
        shown.push(window);
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOWN_FOR).await;
        for window in shown {
            let _ = window.destroy();
        }
    });
    Ok(())
}

/// Opens Settings > System > Display, which holds what PowerTamer does not show (HDR, colour, scale).
#[tauri::command]
pub(crate) fn open_display_settings() -> Result<(), &'static str> {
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
