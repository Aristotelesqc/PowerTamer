//! Launch and foreground-focus helpers for the sibling `powertamer-ui.exe` window.

use crate::log::{FieldValue, Logger};
use powertamer_contracts::windows_pipe::{self, PipeTarget};
#[cfg(powertamer_mock)]
use powertamer_contracts::{MockPipeTag, MockProfile};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
#[cfg(powertamer_mock)]
use windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetPropW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

pub(crate) fn sibling_ui_exe(current_exe: &Path) -> PathBuf {
    current_exe.with_file_name("powertamer-ui.exe")
}

#[cfg(powertamer_mock)]
pub(crate) fn sibling_ui_args(tag: &MockPipeTag, profile: MockProfile) -> [String; 2] {
    [
        format!("--mock-pipe={}", tag.as_str()),
        format!("--mock-profile={}", profile.as_str()),
    ]
}

fn window_prop_name(target: &PipeTarget, session: Option<u32>) -> Option<Vec<u16>> {
    let key = windows_pipe::ui_instance_key(target, session).ok()?;
    Some(
        OsStr::new(&format!("{key}.Hwnd"))
            .encode_wide()
            .chain([0])
            .collect(),
    )
}

/// Grants foreground activation right to a newly spawned UI child process.
pub(crate) fn allow_foreground_for_child(child: &Child) {
    // SAFETY: Best-effort Win32 grant for the spawned child PID so it can focus cleanly.
    unsafe { AllowSetForegroundWindow(child.id()) };
}

/// Grants foreground activation right for async background-spawned mock UI processes.
#[cfg(powertamer_mock)]
pub(crate) fn allow_any_foreground() {
    // SAFETY: Invoked only during user-initiated tray mock launch so background-spawned UI can focus.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Focuses an already-open sibling `powertamer-ui.exe` window matching `target`, verifying its image path.
pub(crate) fn try_focus_existing_window(target: &PipeTarget, expected_ui_exe: &Path) -> bool {
    let Some(prop_name) = window_prop_name(target, windows_pipe::session_id()) else {
        return false;
    };
    let Ok(expected_canonical) = expected_ui_exe.canonicalize() else {
        return false;
    };
    let mut search = SearchState {
        prop_name: prop_name.as_ptr(),
        expected_canonical: &expected_canonical,
        found: std::ptr::null_mut(),
        found_pid: 0,
    };
    // SAFETY: `enum_proc` reads `SearchState` synchronously during `EnumWindows`.
    unsafe { EnumWindows(Some(enum_proc), (&raw mut search) as LPARAM) };
    if search.found.is_null() {
        return false;
    }
    // SAFETY: `search.found` is a visible top-level window verified by `enum_proc`.
    unsafe {
        if search.found_pid != 0 {
            AllowSetForegroundWindow(search.found_pid);
        }
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found);
    }
    true
}

struct SearchState<'a> {
    prop_name: *const u16,
    expected_canonical: &'a Path,
    found: HWND,
    found_pid: u32,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    let state = unsafe { &mut *(lparam as *mut SearchState<'_>) };
    // SAFETY: `state.prop_name` is nul-terminated UTF-16 throughout `EnumWindows`.
    let marker = unsafe { GetPropW(hwnd, state.prop_name) };
    // SAFETY: `hwnd` is the current top-level candidate window.
    if marker.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` receives the owning process ID for `hwnd`.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 || !process_matches_exe(pid, state.expected_canonical) {
        return 1;
    }
    state.found = hwnd;
    state.found_pid = pid;
    0
}

fn process_matches_exe(pid: u32, expected_canonical: &Path) -> bool {
    // SAFETY: Requests query-only handle to verify owning executable path before focusing.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }
    // SAFETY: `process` was returned by `OpenProcess` and is uniquely owned here.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut buffer = vec![0u16; 4096];
    let mut len = buffer.len() as u32;
    // SAFETY: `buffer` has room for `len` UTF-16 code units.
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut len)
    } == 0
    {
        return false;
    }
    let image = String::from_utf16_lossy(&buffer[..len as usize]);
    Path::new(&image)
        .canonicalize()
        .is_ok_and(|actual| actual == expected_canonical)
}

/// How long a just-spawned UI process may take to show its window. Clicks in this window are
/// ignored instead of spawning a second executable.
const STARTUP_GRACE: Duration = Duration::from_secs(10);

/// A UI process this core spawned and that may not have shown its window yet.
struct Pending {
    key: String,
    child: Child,
    started: Instant,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

/// Whether a launch for the same instance key is still starting.
fn starting(pending: &mut Vec<Pending>, key: &str, now: Instant) -> bool {
    pending.retain_mut(|entry| {
        now.duration_since(entry.started) < STARTUP_GRACE
            && matches!(entry.child.try_wait(), Ok(None))
    });
    pending.iter().any(|entry| entry.key == key)
}

fn launch_ui(
    target: &PipeTarget,
    args: &[String],
    log_event: &'static str,
    logger: &Logger,
) -> Result<(), &'static str> {
    let Ok(current_exe) = std::env::current_exe() else {
        logger.warn(log_event, &[("reason", FieldValue::Str("current_exe"))]);
        return Err("tray-status-ui-launch-failed");
    };
    let ui_exe = sibling_ui_exe(&current_exe);
    if !ui_exe.is_file() {
        logger.warn(
            log_event,
            &[("reason", FieldValue::Str("missing_sibling_exe"))],
        );
        return Err("tray-status-ui-launch-failed");
    }
    if try_focus_existing_window(target, &ui_exe) {
        return Ok(());
    }
    // A repeated click (double-click) while the first launch is still starting spawns nothing.
    let key = windows_pipe::ui_instance_key(target, windows_pipe::session_id()).unwrap_or_default();
    let mut pending = PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if starting(&mut pending, &key, Instant::now()) {
        return Ok(());
    }
    match Command::new(ui_exe)
        .args(args)
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
    {
        Ok(child) => {
            allow_foreground_for_child(&child);
            pending.push(Pending {
                key,
                child,
                started: Instant::now(),
            });
            Ok(())
        }
        Err(err) => {
            logger.warn(
                log_event,
                &[
                    ("reason", FieldValue::Str("spawn")),
                    (
                        "os_code",
                        FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(0))),
                    ),
                ],
            );
            Err("tray-status-ui-launch-failed")
        }
    }
}

/// Focuses an existing real UI window or spawns sibling `powertamer-ui.exe`.
pub(crate) fn launch_real_ui(logger: &Logger) -> Result<(), &'static str> {
    launch_ui(&PipeTarget::Real, &[], "ui_launch_failed", logger)
}

/// Focuses an existing isolated mock UI window or spawns sibling `powertamer-ui.exe` for it.
#[cfg(powertamer_mock)]
pub(crate) fn launch_mock_ui(
    tag: &MockPipeTag,
    profile: MockProfile,
    logger: &Logger,
) -> Result<(), &'static str> {
    let target = PipeTarget::Mock(tag.clone(), profile);
    let args = sibling_ui_args(tag, profile);
    launch_ui(&target, &args, "mock_ui_launch_failed", logger)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sleeper() -> Child {
        Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1 >NUL"])
            .spawn()
            .unwrap()
    }

    #[test]
    fn a_repeated_click_while_the_ui_is_starting_is_ignored() {
        let now = Instant::now();
        let child = sleeper();
        let pid = child.id();
        let mut pending = vec![Pending {
            key: "k".into(),
            child,
            started: now,
        }];
        assert!(starting(&mut pending, "k", now));
        assert!(!starting(&mut pending, "other", now));
        // The grace period ends, so a later click may spawn (the UI then focuses itself).
        assert!(!starting(&mut pending, "k", now + STARTUP_GRACE));
        assert!(pending.is_empty());
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .output();
    }

    #[test]
    fn an_exited_ui_no_longer_blocks_a_new_launch() {
        let mut done = Command::new("cmd").args(["/C", "exit 0"]).spawn().unwrap();
        done.wait().unwrap();
        let now = Instant::now();
        let mut pending = vec![Pending {
            key: "k".into(),
            child: done,
            started: now,
        }];
        assert!(!starting(&mut pending, "k", now));
    }

    #[test]
    fn builds_sibling_ui_executable_path_and_window_property_names() {
        assert_eq!(
            sibling_ui_exe(Path::new(r"C:\Program Files\PowerTamer\powertamer.exe")),
            PathBuf::from(r"C:\Program Files\PowerTamer\powertamer-ui.exe")
        );
        let prop = window_prop_name(&PipeTarget::Real, Some(12)).unwrap();
        let expected: Vec<u16> = "PowerTamer.UI.Real.s12.Hwnd"
            .encode_utf16()
            .chain([0])
            .collect();
        assert_eq!(prop, expected);

        #[cfg(powertamer_mock)]
        {
            let tag = MockPipeTag::parse("preview-a").unwrap();
            assert_eq!(
                sibling_ui_args(&tag, MockProfile::Exploratory),
                [
                    "--mock-pipe=preview-a".to_string(),
                    "--mock-profile=exploratory".to_string(),
                ]
            );
            let mock_prop =
                window_prop_name(&PipeTarget::Mock(tag, MockProfile::Exploratory), Some(12))
                    .unwrap();
            let expected_mock: Vec<u16> = "PowerTamer.UI.Mock.s12.preview-a.exploratory.Hwnd"
                .encode_utf16()
                .chain([0])
                .collect();
            assert_eq!(mock_prop, expected_mock);
        }
    }
}
