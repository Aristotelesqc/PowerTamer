//! Questions for the installed build before a source install (ADR 0044 §4 and 0046 §1).
//! A core can be hung. Inspect its top-level window and pin its owner, without asking the pipe.

use powertamer_contracts::{ErrorCode, RpcError};
use serde_json::{Value, json};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
};

use super::{
    detached_source::unavailable,
    install_env::{self, HkcuUninstallRegistry},
};

const WAIT_FOR_EXIT_MS: u32 = 30_000; // ADR 0044 §4 step 3
const SYNCHRONIZE: u32 = 0x0010_0000;

#[derive(Debug)]
struct CoreWindow {
    hwnd: HWND,
    process: OwnedHandle,
    pid: u32,
    folder: PathBuf,
}

fn owner(hwnd: HWND) -> io::Result<u32> {
    let mut pid = 0;
    // SAFETY: The output is writable. A stale HWND returns zero.
    if unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0 || pid == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(pid)
}

fn locate(
    class: &str,
    singleton: impl FnOnce() -> Result<bool, u32>,
) -> io::Result<Option<CoreWindow>> {
    let class: Vec<u16> = class.encode_utf16().chain([0]).collect();
    // SAFETY: Search only top-level windows in the calling desktop. The mock has a different
    // class. No title lookup or synchronous message to a possibly unresponsive thread.
    let find =
        |after| unsafe { FindWindowExW(null_mut(), after, class.as_ptr(), std::ptr::null()) };
    let hwnd = find(null_mut());
    let running = singleton().map_err(|code| io::Error::from_raw_os_error(code as i32))?;
    if hwnd.is_null() && !running {
        return Ok(None);
    }
    // A starting or exiting core, or two windows, cannot be attributed safely.
    if hwnd.is_null() || !running || !find(hwnd).is_null() {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    let pid = owner(hwnd)?;
    // SAFETY: Request only query and wait rights for the window's owner.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcess returned a new handle, owned exactly once.
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    let image = install_env::session_core_image(&process, pid)?;
    if !image
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("powertamer.exe"))
        || owner(hwnd)? != pid
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let folder = image.parent().ok_or(io::ErrorKind::InvalidData)?.to_owned();
    Ok(Some(CoreWindow {
        hwnd,
        process,
        pid,
        folder,
    }))
}

fn current() -> Result<Option<CoreWindow>, RpcError> {
    locate(
        crate::platform::window::WINDOW_CLASS_NAME,
        crate::singleton::is_running,
    )
    .map_err(|_| unavailable("core_window_unknown", None))
}

fn from_install(folder: &Path, root: &Path) -> bool {
    let (Ok(folder), Ok(root)) = (
        install_env::final_path(folder),
        install_env::final_path(root),
    ) else {
        return false;
    };
    install_env::normalize_for_compare(&folder) == install_env::normalize_for_compare(&root)
}

pub(super) fn snapshot(root: &Path) -> Result<Value, RpcError> {
    snapshot_from(
        root,
        current(),
        install_env::other_session_active,
        can_outlive_caller,
    )
}

fn snapshot_from(
    root: &Path,
    window: Result<Option<CoreWindow>, RpcError>,
    other_session_active: impl FnOnce(&Path) -> bool,
    can_outlive: impl FnOnce() -> bool,
) -> Result<Value, RpcError> {
    let window = window?;
    let folder = window
        .as_ref()
        .map(|w| w.folder.to_string_lossy().into_owned());
    let from_install_folder = window
        .as_ref()
        .is_some_and(|w| from_install(&w.folder, root));
    Ok(json!({
        "core":{
            "running": window.is_some(),
            "from_install_folder": from_install_folder,
            "folder": folder,
            "pid": window.as_ref().map(|w| w.pid),
        },
        "other_session_active": other_session_active(root),
        "can_outlive_caller": can_outlive(),
    }))
}

/// Use the registered location, never a window, path or PID supplied by the caller.
pub(crate) fn close_window() -> Result<Value, RpcError> {
    let exe = std::env::current_exe().map_err(|_| unavailable("not_installed", None))?;
    let root = install_env::registered_folder_of(&exe, &HkcuUninstallRegistry)
        .ok_or_else(|| unavailable("not_installed", None))?;
    close(current()?, &root, WAIT_FOR_EXIT_MS)
}

fn close(window: Option<CoreWindow>, root: &Path, timeout: u32) -> Result<Value, RpcError> {
    let Some(window) = window else {
        return Ok(json!({"closed":false}));
    };
    if !from_install(&window.folder, root) {
        return Err(unavailable("core_outside_install_folder", None));
    }
    let handle = window.process.as_raw_handle();
    // SAFETY: The process remains pinned through the final HWND check, post and wait.
    if unsafe { WaitForSingleObject(handle, 0) } != WAIT_TIMEOUT
        || owner(window.hwnd).ok() != Some(window.pid)
        || unsafe { PostMessageW(window.hwnd, WM_CLOSE, 0, 0) } == 0
    {
        return Err(unavailable("core_window_unknown", None));
    }
    // SAFETY: Wait only for the process we inspected. No termination rights were requested.
    match unsafe { WaitForSingleObject(handle, timeout) } {
        WAIT_OBJECT_0 => Ok(json!({"closed":true})),
        WAIT_TIMEOUT => Err(RpcError::with_details(
            ErrorCode::Timeout,
            json!({"stage":"exiting"}),
        )),
        _ => Err(RpcError::new(ErrorCode::InternalError)),
    }
}

/// BREAKAWAY can succeed while an outer job still owns the child. Inspect the child itself.
/// Run no application code, inherit no handles and never use a fallback inside the job.
pub(super) fn can_outlive_caller() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW,
        PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess,
    };
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let image: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: Absolute image path, no inherited handles, and valid startup/output buffers.
    if unsafe {
        CreateProcessW(
            image.as_ptr(),
            null_mut(),
            null(),
            null(),
            0,
            CREATE_SUSPENDED | CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW,
            null(),
            null(),
            &startup,
            &mut info,
        )
    } == 0
    {
        return false;
    }
    // SAFETY: Both handles are freshly owned. Only this suspended probe child can be ended.
    unsafe {
        let _thread = OwnedHandle::from_raw_handle(info.hThread);
        let process = OwnedHandle::from_raw_handle(info.hProcess);
        let raw = process.as_raw_handle();
        let mut in_job = 1;
        let outside = IsProcessInJob(raw, null_mut(), &mut in_job) != 0 && in_job == 0;
        TerminateProcess(raw, 0) != 0 && WaitForSingleObject(raw, 5000) == WAIT_OBJECT_0 && outside
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::process::{Child, Command, Stdio};
    use std::ptr::null;
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
        PostQuitMessage, RegisterClassW, TranslateMessage, UnregisterClassW, WNDCLASSW,
    };

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_id(label: &str) -> String {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{label}-{}-{nanos}-{seq}", std::process::id())
    }

    fn reason_of(err: &RpcError) -> Option<&str> {
        err.details
            .as_ref()
            .and_then(|d| d["unavailable_reason"].as_str())
    }

    unsafe extern "system" fn test_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CLOSE {
            // SAFETY: Destroys the test window created on this thread and posts WM_QUIT.
            unsafe {
                DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            return 0;
        }
        // SAFETY: Forwards unhandled messages to default procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// Runs a disposable hidden window in a child process and signals readiness on stdout.
    fn run_window_child(mode: &str, class_name: &str) {
        let wide_class: Vec<u16> = std::ffi::OsStr::new(class_name)
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: Registers a unique window class in this disposable child process.
        let (hinstance, atom) = unsafe {
            let hinstance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(test_wndproc),
                hInstance: hinstance,
                lpszClassName: wide_class.as_ptr(),
                ..Default::default()
            };
            let atom = RegisterClassW(&wc);
            assert_ne!(atom, 0);
            (hinstance, atom)
        };
        // SAFETY: Creates a top-level hidden window for the disposable test class.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide_class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };
        assert!(!hwnd.is_null());
        println!("window-ready");
        let _ = io::stdout().flush();

        if mode == "hung" {
            // Deliberately never pump messages to simulate a hung core window thread.
            std::thread::sleep(std::time::Duration::from_secs(60));
        } else {
            let mut msg = MSG::default();
            // SAFETY: Pumps this thread's message queue until PostQuitMessage(0).
            while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        // SAFETY: Unregisters the class owned by this child before exiting.
        unsafe {
            let _ = UnregisterClassW(atom as usize as *const u16, hinstance);
        }
    }

    fn run_job_probe_child() {
        // Wait for the parent to assign this child to its test job(s).
        let _ = io::stdin().read_line(&mut String::new());
        println!("can_outlive={}", can_outlive_caller());
        let _ = io::stdout().flush();
    }

    struct TempCore {
        dir: PathBuf,
        exe: PathBuf,
    }

    impl TempCore {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(unique_id(label));
            fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("powertamer.exe");
            fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
            Self { dir, exe }
        }
    }

    impl Drop for TempCore {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn spawn_window_child(
        exe: &Path,
        mode: &str,
        class_name: &str,
    ) -> (Child, BufReader<std::process::ChildStdout>) {
        let mut child = Command::new(exe)
            .args([
                "--exact",
                "updater::readiness::tests::window_and_job_child_entry",
                "--nocapture",
            ])
            .env("PT_READY_TEST_ROLE", mode)
            .env("PT_READY_TEST_CLASS", class_name)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let ready = reader
            .by_ref()
            .lines()
            .any(|line| line.unwrap().contains("window-ready"));
        assert!(ready, "child window did not report ready");
        (child, reader)
    }

    fn make_job(allow_breakaway: bool) -> OwnedHandle {
        // SAFETY: Creates an anonymous job object owned uniquely by the caller.
        let job = unsafe {
            let raw = CreateJobObjectW(null(), null());
            assert!(!raw.is_null());
            OwnedHandle::from_raw_handle(raw)
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | if allow_breakaway {
                JOB_OBJECT_LIMIT_BREAKAWAY_OK
            } else {
                0
            };
        // SAFETY: `limits` is initialized and `job` is a live job handle.
        let ok = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        };
        assert_ne!(ok, 0);
        job
    }

    #[test]
    fn window_and_job_child_entry() {
        if let Ok(role) = std::env::var("PT_READY_TEST_ROLE") {
            match role.as_str() {
                "job_probe" => run_job_probe_child(),
                mode => {
                    let class_name = std::env::var("PT_READY_TEST_CLASS").unwrap();
                    run_window_child(mode, &class_name);
                }
            }
        }
    }

    #[test]
    fn locates_running_hung_absent_foreign_and_ignores_mock_windows() {
        let install = TempCore::new("pt-ready-install");
        let install_final = install_env::final_path(&install.dir).unwrap();
        let other = TempCore::new("pt-ready-other");
        let core_class = unique_id("PowerTamerCoreTest");
        let mock_class = unique_id("PowerTamerMockTest");

        // 1. Absent core.
        let absent = locate(&core_class, || Ok(false)).unwrap();
        assert!(absent.is_none());
        let snap = snapshot_from(&install_final, Ok(absent), |_| false, || true).unwrap();
        assert_eq!(snap["core"]["running"], false);
        assert_eq!(snap["core"]["from_install_folder"], false);
        assert!(snap["core"]["folder"].is_null());
        assert!(snap["core"]["pid"].is_null());
        assert_eq!(
            close(None, &install_final, 500).unwrap(),
            json!({"closed": false})
        );

        // 2. Mock window alone never counts as a real core.
        let (mut mock, _mock_out) = spawn_window_child(&install.exe, "pump", &mock_class);
        assert!(locate(&core_class, || Ok(false)).unwrap().is_none());

        // 3. Running core beside a mock window: finds only the core and closes cleanly.
        let (mut running, mut running_out) = spawn_window_child(&install.exe, "pump", &core_class);
        let running_pid = running.id();
        let found = locate(&core_class, || Ok(true)).unwrap().unwrap();
        assert_eq!(found.pid, running_pid);
        assert!(from_install(&found.folder, &install.dir));
        assert!(from_install(&found.folder, &install_final));
        let snap = snapshot_from(
            &install_final,
            Ok(locate(&core_class, || Ok(true)).unwrap()),
            |_| false,
            || true,
        )
        .unwrap();
        assert_eq!(snap["core"]["running"], true);
        assert_eq!(snap["core"]["from_install_folder"], true);
        assert_eq!(snap["core"]["pid"], running_pid);
        assert_eq!(
            close(Some(found), &install_final, 5_000).unwrap(),
            json!({"closed": true})
        );
        let mut running_tail = String::new();
        let _ = running_out.read_to_string(&mut running_tail);
        assert!(running.wait().unwrap().success(), "{running_tail}");

        // 4. Hung core: located without blocking or calling any pipe; close times out cleanly.
        let (mut hung, _hung_out) = spawn_window_child(&install.exe, "hung", &core_class);
        let hung_pid = hung.id();
        let found = locate(&core_class, || Ok(true)).unwrap().unwrap();
        assert_eq!(found.pid, hung_pid);
        let err = close(Some(found), &install_final, 200).unwrap_err();
        assert_eq!(err.error_code, ErrorCode::Timeout);
        assert_eq!(err.details, Some(json!({"stage": "exiting"})));
        assert!(hung.try_wait().unwrap().is_none());
        let _ = hung.kill();
        let _ = hung.wait();

        // 5. Foreign-folder core: reported accurately and refused without posting WM_CLOSE.
        let (mut foreign, _foreign_out) = spawn_window_child(&other.exe, "pump", &core_class);
        let foreign_pid = foreign.id();
        let found = locate(&core_class, || Ok(true)).unwrap().unwrap();
        assert_eq!(found.pid, foreign_pid);
        assert!(!from_install(&found.folder, &install.dir));
        assert!(!from_install(&found.folder, &install_final));
        let snap = snapshot_from(
            &install_final,
            Ok(locate(&core_class, || Ok(true)).unwrap()),
            |_| false,
            || true,
        )
        .unwrap();
        assert_eq!(snap["core"]["running"], true);
        assert_eq!(snap["core"]["from_install_folder"], false);
        assert_eq!(snap["core"]["pid"], foreign_pid);
        let err = close(Some(found), &install_final, 5_000).unwrap_err();
        assert_eq!(err.error_code, ErrorCode::ActionUnavailable);
        assert_eq!(reason_of(&err), Some("core_outside_install_folder"));
        assert!(foreign.try_wait().unwrap().is_none());
        let _ = foreign.kill();
        let _ = foreign.wait();

        // 6. Ambiguous state (window exists while singleton is false) fails closed.
        let err = locate(&mock_class, || Ok(false)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WouldBlock);

        // Clean up the mock window child.
        let _ = mock.kill();
        let _ = mock.wait();
    }

    #[test]
    fn can_outlive_caller_respects_job_breakaway_limits() {
        let spawn_probe = |jobs: &[OwnedHandle]| {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "updater::readiness::tests::window_and_job_child_entry",
                    "--nocapture",
                ])
                .env("PT_READY_TEST_ROLE", "job_probe")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            for job in jobs {
                // SAFETY: Both job and child process handles remain live.
                let ok =
                    unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
                assert_ne!(ok, 0);
            }
            writeln!(child.stdin.as_mut().unwrap()).unwrap();
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            let answer = reader
                .by_ref()
                .lines()
                .find_map(|line| {
                    line.unwrap()
                        .strip_prefix("can_outlive=")
                        .map(str::to_owned)
                })
                .unwrap();
            assert!(child.wait().unwrap().success());
            answer
        };

        // Job without breakaway: always false.
        let no_breakaway = [make_job(false)];
        assert_eq!(spawn_probe(&no_breakaway), "false");

        // Nested jobs where the outer job forbids breakaway: always false even though the inner
        // job allows breakaway.
        let nested = [make_job(false), make_job(true)];
        assert_eq!(spawn_probe(&nested), "false");

        // Job with breakaway: true whenever the test runner itself can break out of any job it
        // runs in.
        let with_breakaway = [make_job(true)];
        let expected = if can_outlive_caller() {
            "true"
        } else {
            "false"
        };
        assert_eq!(spawn_probe(&with_breakaway), expected);
    }
}
