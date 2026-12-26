//! Launch and foreground-focus helpers for the sibling `powertamer-ui.exe` window.

use crate::log::{FieldValue, Logger};
use powertamer_contracts::windows_pipe::{self, PipeTarget};
#[cfg(powertamer_mock)]
use powertamer_contracts::{MockPipeTag, MockProfile};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};
#[cfg(any(powertamer_mock, test))]
use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, GetLastError, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, OpenMutexW, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
};

const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
#[cfg(powertamer_mock)]
use windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetPropW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindow, WM_CLOSE,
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

fn instance_mutex_name(target: &PipeTarget, session: Option<u32>) -> Option<Vec<u16>> {
    let key = windows_pipe::ui_instance_key(target, session).ok()?;
    Some(
        OsStr::new(&format!("Local\\{key}.Mutex"))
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
    let Some((window, pid)) = window_prop_name(target, windows_pipe::session_id())
        .and_then(|prop_name| find_window(&prop_name, expected_ui_exe))
    else {
        return false;
    };
    // SAFETY: `window` is a visible top-level window verified by `enum_proc`.
    unsafe {
        AllowSetForegroundWindow(pid);
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
    true
}

/// Whether a window of `expected_ui_exe` is open for `target`, whichever process opened it.
/// Counts both visible and hidden marked windows, and fails closed when process verification fails.
#[cfg(powertamer_mock)]
pub(crate) fn window_is_open(target: &PipeTarget, expected_ui_exe: &Path) -> bool {
    window_prop_name(target, windows_pipe::session_id())
        .is_some_and(|prop_name| has_open_window(&prop_name, expected_ui_exe))
}

/// Outcome of checking the owning process of a window carrying the instance property.
#[cfg(any(powertamer_mock, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowOwner {
    /// Positive canonical executable path match.
    Matches,
    /// Positive canonical executable path mismatch.
    OtherExecutable,
    /// Owning process exited before it could be opened (`ERROR_INVALID_PARAMETER`).
    Exited,
    /// Process or image inspection failed; cannot prove the owner is unrelated.
    Unverifiable,
}

/// Whether `window_is_open` should treat a marked window as an open UI window.
#[cfg(any(powertamer_mock, test))]
fn marked_window_counts_as_open(pid: u32, owner: WindowOwner) -> bool {
    if pid == 0 {
        return false;
    }
    match owner {
        WindowOwner::Matches | WindowOwner::Unverifiable => true,
        WindowOwner::OtherExecutable | WindowOwner::Exited => false,
    }
}

#[cfg(any(powertamer_mock, test))]
fn classify_process_owner(pid: u32, expected_canonical: Option<&Path>) -> WindowOwner {
    // SAFETY: Requests query-limited access only for image verification.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        // SAFETY: GetLastError has no preconditions.
        return if unsafe { GetLastError() } == ERROR_INVALID_PARAMETER {
            WindowOwner::Exited
        } else {
            WindowOwner::Unverifiable
        };
    }
    // SAFETY: `raw` was returned by `OpenProcess` and is uniquely owned here.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let Some(expected_canonical) = expected_canonical else {
        return WindowOwner::Unverifiable;
    };
    let mut buffer = vec![0u16; 4096];
    let mut len = buffer.len() as u32;
    // SAFETY: `buffer` has room for `len` UTF-16 code units.
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut len)
    } == 0
    {
        return WindowOwner::Unverifiable;
    }
    let image = String::from_utf16_lossy(&buffer[..len as usize]);
    match Path::new(&image).canonicalize() {
        Ok(actual) if actual == expected_canonical => WindowOwner::Matches,
        Ok(_) => WindowOwner::OtherExecutable,
        Err(_) => WindowOwner::Unverifiable,
    }
}

#[cfg(any(powertamer_mock, test))]
struct OpenSearchState<'a> {
    prop_name: *const u16,
    expected_canonical: Option<&'a Path>,
    open: bool,
}

#[cfg(any(powertamer_mock, test))]
unsafe extern "system" fn open_enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    let state = unsafe { &mut *(lparam as *mut OpenSearchState<'_>) };
    // SAFETY: `state.prop_name` is nul-terminated UTF-16 throughout `EnumWindows`.
    // Do NOT require IsWindowVisible: hidden startup mock windows already carry this property.
    if unsafe { GetPropW(hwnd, state.prop_name) }.is_null() {
        return 1;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` receives the owning process ID for `hwnd`.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    let owner = if pid == 0 {
        WindowOwner::Unverifiable
    } else {
        classify_process_owner(pid, state.expected_canonical)
    };
    if marked_window_counts_as_open(pid, owner) {
        state.open = true;
        return 0;
    }
    1
}

#[cfg(any(powertamer_mock, test))]
fn has_open_window(prop_name: &[u16], expected_ui_exe: &Path) -> bool {
    let expected_canonical = expected_ui_exe.canonicalize().ok();
    let mut search = OpenSearchState {
        prop_name: prop_name.as_ptr(),
        expected_canonical: expected_canonical.as_deref(),
        open: false,
    };
    // SAFETY: `open_enum_proc` reads `OpenSearchState` synchronously during `EnumWindows`.
    unsafe { EnumWindows(Some(open_enum_proc), (&raw mut search) as LPARAM) };
    search.open
}

/// The visible window marked with `prop_name` that belongs to `expected_ui_exe`, and its process.
fn find_window(prop_name: &[u16], expected_ui_exe: &Path) -> Option<(HWND, u32)> {
    let expected_canonical = expected_ui_exe.canonicalize().ok()?;
    let mut search = SearchState {
        prop_name: prop_name.as_ptr(),
        expected_canonical: &expected_canonical,
        found: std::ptr::null_mut(),
        found_pid: 0,
    };
    // SAFETY: `enum_proc` reads `SearchState` synchronously during `EnumWindows`.
    unsafe { EnumWindows(Some(enum_proc), (&raw mut search) as LPARAM) };
    (!search.found.is_null()).then_some((search.found, search.found_pid))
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

fn open_matching_process(pid: u32, expected_canonical: &Path, access: u32) -> Option<OwnedHandle> {
    // SAFETY: Requests a handle for image verification (and optional wait).
    let process = unsafe { OpenProcess(access, 0, pid) };
    if process.is_null() {
        return None;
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
        return None;
    }
    let image = String::from_utf16_lossy(&buffer[..len as usize]);
    Path::new(&image)
        .canonicalize()
        .is_ok_and(|actual| actual == expected_canonical)
        .then_some(process)
}

fn process_matches_exe(pid: u32, expected_canonical: &Path) -> bool {
    open_matching_process(pid, expected_canonical, PROCESS_QUERY_LIMITED_INFORMATION).is_some()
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
/// Live real UI processes spawned by this core, retained beyond `STARTUP_GRACE`.
static TRACKED_REAL_UI: Mutex<Vec<(u32, OwnedHandle)>> = Mutex::new(Vec::new());

fn handle_still_running(handle: &OwnedHandle) -> bool {
    // SAFETY: `handle` is a live process handle with `SYNCHRONIZE`.
    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

fn record_real_ui(child: &Child) {
    // SAFETY: `child` stays alive throughout this call, keeping the handle valid.
    let borrowed = unsafe { BorrowedHandle::borrow_raw(child.as_raw_handle()) };
    if let Ok(owned) = borrowed.try_clone_to_owned() {
        let mut tracked = TRACKED_REAL_UI
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        tracked.retain(|(_, handle)| handle_still_running(handle));
        tracked.push((child.id(), owned));
    }
}

fn snapshot_tracked_real_ui() -> Vec<(u32, OwnedHandle)> {
    let mut tracked = TRACKED_REAL_UI
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    tracked.retain(|(_, handle)| handle_still_running(handle));
    tracked
        .iter()
        .filter_map(|(pid, handle)| handle.try_clone().ok().map(|h| (*pid, h)))
        .collect()
}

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
            if matches!(target, PipeTarget::Real) {
                record_real_ui(&child);
            }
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

struct CloseScanState<'a> {
    prop_name: &'a [u16],
    expected_canonical: &'a Path,
    windows: Vec<(HWND, u32)>,
    unverifiable: bool,
}

unsafe extern "system" fn close_enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    let state = unsafe { &mut *(lparam as *mut CloseScanState<'_>) };
    // SAFETY: `state.prop_name` is nul-terminated UTF-16 throughout `EnumWindows`.
    // Do NOT require IsWindowVisible: hidden startup windows already carry this property.
    if unsafe { GetPropW(hwnd, state.prop_name.as_ptr()) }.is_null() {
        return 1;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` receives the owning process ID for `hwnd`.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        state.unverifiable = true;
        return 1;
    }
    if open_matching_process(
        pid,
        state.expected_canonical,
        PROCESS_QUERY_LIMITED_INFORMATION,
    )
    .is_none()
    {
        // A marked window whose process we cannot inspect/match fails closed.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw.is_null() {
            state.unverifiable = true;
        } else {
            // SAFETY: Close the temporary handle owned only for this check.
            drop(unsafe { OwnedHandle::from_raw_handle(raw) });
        }
        return 1;
    }
    state.windows.push((hwnd, pid));
    1
}

enum MutexPresence {
    Absent,
    Present,
    Unknown,
}

fn check_instance_mutex(mutex_name: &[u16]) -> MutexPresence {
    // SAFETY: `mutex_name` is nul-terminated UTF-16.
    let handle = unsafe { OpenMutexW(SYNCHRONIZE_ACCESS, 0, mutex_name.as_ptr()) };
    if !handle.is_null() {
        // SAFETY: Uniquely owned mutex handle returned by `OpenMutexW`.
        drop(unsafe { OwnedHandle::from_raw_handle(handle) });
        return MutexPresence::Present;
    }
    // SAFETY: GetLastError has no preconditions.
    if unsafe { GetLastError() } == ERROR_FILE_NOT_FOUND {
        MutexPresence::Absent
    } else {
        MutexPresence::Unknown
    }
}

/// Whether a UI process for `target` holds its instance mutex, which it creates once it has its
/// `update.lock` lease. A mutex this process may not open exists all the same.
#[cfg(powertamer_mock)]
pub(crate) fn ui_instance_exists(target: &PipeTarget) -> bool {
    instance_mutex_name(target, windows_pipe::session_id())
        .is_some_and(|name| !matches!(check_instance_mutex(&name), MutexPresence::Absent))
}

#[cfg_attr(test, allow(clippy::too_many_arguments))]
fn close_ui_for_target(
    prop_name: &[u16],
    mutex_name: &[u16],
    expected_ui_exe: &Path,
    tracked: Vec<(u32, OwnedHandle)>,
    extra_ui_pids: &[u32],
    budget: Duration,
    logger: &Logger,
    #[cfg(test)] skip_wait_pid: Option<u32>,
) -> bool {
    let exe_missing = match std::fs::symlink_metadata(expected_ui_exe) {
        Ok(_) => false,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => return false,
    };
    if exe_missing && tracked.is_empty() && extra_ui_pids.is_empty() {
        return matches!(check_instance_mutex(mutex_name), MutexPresence::Absent);
    }
    let Ok(expected_canonical) = expected_ui_exe.canonicalize() else {
        return false;
    };
    let mut handles: std::collections::HashMap<u32, OwnedHandle> = tracked.into_iter().collect();
    for &pid in extra_ui_pids {
        if let std::collections::hash_map::Entry::Vacant(slot) = handles.entry(pid)
            && let Some(handle) = open_matching_process(
                pid,
                &expected_canonical,
                PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE_ACCESS,
            )
        {
            slot.insert(handle);
        }
    }
    let mut posted: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let deadline = Instant::now() + budget;

    loop {
        let mut scan = CloseScanState {
            prop_name,
            expected_canonical: &expected_canonical,
            windows: Vec::new(),
            unverifiable: false,
        };
        // SAFETY: `scan` lives for the entire synchronous `EnumWindows` call.
        unsafe { EnumWindows(Some(close_enum_proc), (&raw mut scan) as LPARAM) };
        if scan.unverifiable {
            logger.try_warn("ui_close_unverifiable", &[]);
            return false;
        }
        for (hwnd, pid) in &scan.windows {
            #[cfg(test)]
            let track_pid = skip_wait_pid != Some(*pid);
            #[cfg(not(test))]
            let track_pid = true;
            if track_pid
                && let std::collections::hash_map::Entry::Vacant(slot) = handles.entry(*pid)
                && let Some(handle) = open_matching_process(
                    *pid,
                    &expected_canonical,
                    PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE_ACCESS,
                )
            {
                slot.insert(handle);
            }
            if posted.insert(*hwnd as usize) {
                // SAFETY: `hwnd` is a verified window of our UI image; async WM_CLOSE only.
                unsafe { PostMessageW(*hwnd, WM_CLOSE, 0, 0) };
            }
        }

        handles.retain(|_, handle| handle_still_running(handle));
        let mutex_present = match check_instance_mutex(mutex_name) {
            MutexPresence::Absent => false,
            MutexPresence::Present => true,
            MutexPresence::Unknown => return false,
        };
        if handles.is_empty() && scan.windows.is_empty() && !mutex_present {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            logger.try_warn(
                "ui_close_timeout",
                &[
                    ("processes", FieldValue::U64(handles.len() as u64)),
                    ("windows", FieldValue::U64(scan.windows.len() as u64)),
                    ("mutex_present", FieldValue::Bool(mutex_present)),
                ],
            );
            return false;
        }
        let slice = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(50));
        if let Some((_, first)) = handles.iter().next() {
            // SAFETY: `first` is a live process handle with `SYNCHRONIZE`.
            let wait = unsafe {
                WaitForSingleObject(first.as_raw_handle(), slice.as_millis().min(50) as u32)
            };
            if wait == WAIT_OBJECT_0 {
                continue;
            }
        } else {
            std::thread::sleep(slice);
        }
    }
}

/// Posts `WM_CLOSE` asynchronously to any real sibling `powertamer-ui.exe` windows
/// (without changing focus or terminating) and waits up to `budget` for exit.
#[allow(
    dead_code,
    reason = "Wired into WindowContext::execute_quit in milestone 3B"
)]
pub(crate) fn close_real_ui(budget: Duration, extra_ui_pids: &[u32], logger: &Logger) -> bool {
    let session = windows_pipe::session_id();
    let (Some(prop_name), Some(mutex_name)) = (
        window_prop_name(&PipeTarget::Real, session),
        instance_mutex_name(&PipeTarget::Real, session),
    ) else {
        return false;
    };
    let Ok(current_exe) = std::env::current_exe() else {
        return false;
    };
    let ui_exe = sibling_ui_exe(&current_exe);
    let tracked = snapshot_tracked_real_ui();
    close_ui_for_target(
        &prop_name,
        &mutex_name,
        &ui_exe,
        tracked,
        extra_ui_pids,
        budget,
        logger,
        #[cfg(test)]
        None,
    )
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

    fn wide_nul(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain([0]).collect()
    }

    #[test]
    fn a_marked_window_is_found_only_for_its_own_executable() {
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, RemovePropW, SW_SHOWNOACTIVATE, SetPropW,
            WS_EX_NOACTIVATE, WS_POPUP,
        };
        let prop_name = wide_nul(&format!("PowerTamer.Test.UI.Find.{}", std::process::id()));
        let class_name = wide_nul("Static");
        let this_exe = std::env::current_exe().unwrap();
        assert!(find_window(&prop_name, &this_exe).is_none());
        // The window must be visible to be found, and must not take the foreground from the tests that
        // run at the same time (#539).
        // SAFETY: The names are nul-terminated; `Static` is a system class.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        // SAFETY: `window` belongs to this thread and `prop_name` outlives the property.
        unsafe {
            SetPropW(window, prop_name.as_ptr(), 1usize as HANDLE);
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        let found = find_window(&prop_name, &this_exe);
        let elsewhere = find_window(&prop_name, Path::new(r"C:\Windows\explorer.exe"));
        // SAFETY: As above.
        unsafe {
            RemovePropW(window, prop_name.as_ptr());
            DestroyWindow(window);
        }
        assert_eq!(found, Some((window, std::process::id())));
        assert!(elsewhere.is_none());
    }

    #[test]
    fn marked_window_open_decision_fails_closed_for_unverifiable_owners() {
        assert!(!marked_window_counts_as_open(0, WindowOwner::Matches));
        assert!(!marked_window_counts_as_open(0, WindowOwner::Unverifiable));
        assert!(marked_window_counts_as_open(1234, WindowOwner::Matches));
        assert!(marked_window_counts_as_open(
            1234,
            WindowOwner::Unverifiable
        ));
        assert!(!marked_window_counts_as_open(
            1234,
            WindowOwner::OtherExecutable
        ));
        assert!(!marked_window_counts_as_open(1234, WindowOwner::Exited));
    }

    #[test]
    fn open_window_check_counts_hidden_and_visible_marked_windows_and_fails_closed() {
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, RemovePropW, SW_SHOWNOACTIVATE, SetPropW,
            WS_EX_NOACTIVATE, WS_POPUP,
        };
        let prop_name = wide_nul(&format!("PowerTamer.Test.UI.Open.{}", std::process::id()));
        let class_name = wide_nul("Static");
        let this_exe = std::env::current_exe().unwrap();
        let explorer = Path::new(r"C:\Windows\explorer.exe");
        let missing = Path::new(r"C:\PowerTamer\does-not-exist-ui.exe");
        assert!(!has_open_window(&prop_name, &this_exe));
        // SAFETY: The names are nul-terminated; `Static` is a system class.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        // SAFETY: `window` belongs to this thread and `prop_name` outlives the property.
        unsafe {
            SetPropW(window, prop_name.as_ptr(), 1usize as HANDLE);
        }
        // Hidden marked window: strict focus check ignores it, open check counts it.
        let hidden_focus = find_window(&prop_name, &this_exe);
        let hidden_open = has_open_window(&prop_name, &this_exe);
        let hidden_wrong = has_open_window(&prop_name, explorer);
        let hidden_unverifiable = has_open_window(&prop_name, missing);
        // SAFETY: Show without activating to avoid stealing focus from concurrent tests (#539).
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        let visible_open = has_open_window(&prop_name, &this_exe);
        let visible_wrong = has_open_window(&prop_name, explorer);
        // SAFETY: As above.
        unsafe {
            RemovePropW(window, prop_name.as_ptr());
            DestroyWindow(window);
        }
        assert!(hidden_focus.is_none());
        assert!(hidden_open);
        assert!(!hidden_wrong);
        assert!(hidden_unverifiable);
        assert!(visible_open);
        assert!(!visible_wrong);
    }

    #[test]
    fn close_ui_returns_true_when_no_ui_runs_or_exe_missing() {
        let dir =
            std::env::temp_dir().join(format!("powertamer-ui-close-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logger = Logger::open(&dir).unwrap();
        let unique = format!(
            "PowerTamer.Test.UI.None.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let prop = wide_nul(&format!("{unique}.Hwnd"));
        let mutex = wide_nul(&format!("Local\\{unique}.Mutex"));
        assert!(close_ui_for_target(
            &prop,
            &mutex,
            &dir.join("missing-ui.exe"),
            Vec::new(),
            &[],
            Duration::from_millis(200),
            &logger,
            None,
        ));
        drop(logger);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_ui_closes_marked_hidden_and_visible_windows_and_times_out_unresponsive() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use windows_sys::Win32::Foundation::{HANDLE, LRESULT, WPARAM};
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
            PostQuitMessage, RegisterClassExW, RemovePropW, SW_SHOWNOACTIVATE, SetPropW,
            TranslateMessage, UnregisterClassW, WA_INACTIVE, WM_ACTIVATE, WM_DESTROY, WNDCLASSEXW,
            WS_EX_NOACTIVATE, WS_OVERLAPPED,
        };

        // Set when Windows activates the window that the test closes. The foreground window of the
        // desktop would not do: any other test or program can change it during the call (#539).
        static ACTIVATED: AtomicBool = AtomicBool::new(false);

        unsafe extern "system" fn responsive_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_ACTIVATE && wparam as u32 & 0xffff != WA_INACTIVE {
                ACTIVATED.store(true, Ordering::Relaxed);
            }
            if msg == WM_CLOSE {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            if msg == WM_DESTROY {
                unsafe { PostQuitMessage(0) };
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        let dir =
            std::env::temp_dir().join(format!("powertamer-ui-close-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logger = Logger::open(&dir).unwrap();
        let current_exe = std::env::current_exe().unwrap();

        for visible in [false, true] {
            let unique = format!(
                "PowerTamer.Test.UI.{}.{}.{visible}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            );
            let prop_name = wide_nul(&format!("{unique}.Hwnd"));
            let mutex_name = wide_nul(&format!("Local\\{unique}.Mutex"));
            let class_name = wide_nul(&unique);
            let (ready_tx, ready_rx) = std::sync::mpsc::channel::<usize>();
            let prop_for_thread = prop_name.clone();
            let thread = std::thread::spawn(move || {
                let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(responsive_proc),
                    hInstance: hinst,
                    lpszClassName: class_name.as_ptr(),
                    ..unsafe { std::mem::zeroed() }
                };
                unsafe { RegisterClassExW(&wc) };
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_NOACTIVATE,
                        class_name.as_ptr(),
                        class_name.as_ptr(),
                        WS_OVERLAPPED,
                        0,
                        0,
                        100,
                        100,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        hinst,
                        std::ptr::null(),
                    )
                };
                unsafe { SetPropW(hwnd, prop_for_thread.as_ptr(), 1usize as HANDLE) };
                if visible {
                    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                }
                let _ = ready_tx.send(hwnd as usize);
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                unsafe {
                    RemovePropW(hwnd, prop_for_thread.as_ptr());
                    UnregisterClassW(class_name.as_ptr(), hinst);
                }
            });
            let _hwnd = ready_rx.recv().unwrap();
            assert!(close_ui_for_target(
                &prop_name,
                &mutex_name,
                &current_exe,
                Vec::new(),
                &[],
                Duration::from_secs(2),
                &logger,
                Some(std::process::id()),
            ));
            thread.join().unwrap();
            assert!(
                !ACTIVATED.load(Ordering::Relaxed),
                "the window was activated before or while it was closed (visible: {visible})"
            );
        }

        // Unresponsive window (ignores WM_CLOSE) times out without being terminated.
        const WM_TEST_DESTROY: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;
        unsafe extern "system" fn stubborn_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_CLOSE {
                return 0;
            }
            if msg == WM_TEST_DESTROY {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            if msg == WM_DESTROY {
                unsafe { PostQuitMessage(0) };
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        let unique = format!(
            "PowerTamer.Test.UI.Stubborn.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let prop_name = wide_nul(&format!("{unique}.Hwnd"));
        let mutex_name = wide_nul(&format!("Local\\{unique}.Mutex"));
        let class_name = wide_nul(&unique);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<usize>();
        let prop_for_thread = prop_name.clone();
        let thread = std::thread::spawn(move || {
            let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(stubborn_proc),
                hInstance: hinst,
                lpszClassName: class_name.as_ptr(),
                ..unsafe { std::mem::zeroed() }
            };
            unsafe { RegisterClassExW(&wc) };
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    WS_OVERLAPPED,
                    0,
                    0,
                    100,
                    100,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null(),
                )
            };
            unsafe { SetPropW(hwnd, prop_for_thread.as_ptr(), 1usize as HANDLE) };
            let _ = ready_tx.send(hwnd as usize);
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            unsafe {
                RemovePropW(hwnd, prop_for_thread.as_ptr());
                UnregisterClassW(class_name.as_ptr(), hinst);
            }
        });
        let hwnd_raw = ready_rx.recv().unwrap();
        let started = Instant::now();
        assert!(!close_ui_for_target(
            &prop_name,
            &mutex_name,
            &current_exe,
            Vec::new(),
            &[],
            Duration::from_millis(120),
            &logger,
            Some(std::process::id()),
        ));
        assert!(started.elapsed() >= Duration::from_millis(100));
        // Cleanly tear down the stubborn test window.
        unsafe {
            PostMessageW(hwnd_raw as HWND, WM_TEST_DESTROY, 0, 0);
        }
        thread.join().unwrap();
        drop(logger);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
