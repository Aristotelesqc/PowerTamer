//! `%LOCALAPPDATA%\PowerTamer\updates\update.lock` (ADR 0009 §3, ADR 0034).
//!
//! Every PowerTamer launch holds it shared for its lifetime; the swap and the installer hold it
//! exclusively. It is taken first, before `monitor.lock` and before `monitors.lock` or the
//! singleton.
//!
//! On Windows, [`UpdateLock::open`] enforces shared/exclusive access using kernel file-object
//! share modes (`dwShareMode = 0` for exclusive vs `FILE_SHARE_READ | FILE_SHARE_WRITE` for
//! shared) so an exclusive lease can be inherited across `CreateProcessW` into the known-good
//! supervisor with zero unprotected gap (ADR 0009 §3). Tests may still inject [`ConfigLock`]
//! via [`UpdateLock::new`].

use std::path::{Path, PathBuf};

use super::manifest::UpdateError;
use super::store::updates_dir;
use crate::gate::{ConfigLock, ConfigLockLease, GateError};

pub(crate) fn update_lock_path(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("update.lock")
}

/// A held shared or exclusive lease on `update.lock`, released on drop.
pub(crate) struct UpdateLease {
    backing: LeaseBacking,
}

enum LeaseBacking {
    Config(Box<dyn ConfigLockLease>),
    #[cfg(windows)]
    Handle(win32::InheritableLockHandle),
}

impl UpdateLease {
    /// Returns the raw Windows handle for share-mode leases so the core can hand off an
    /// exclusive lock across `CreateProcessW` without releasing it. Returns `None` for
    /// fake/injected [`ConfigLock`] leases.
    #[cfg(windows)]
    pub(crate) fn raw_handle(&self) -> Option<windows_sys::Win32::Foundation::HANDLE> {
        match &self.backing {
            LeaseBacking::Handle(handle) => Some(handle.raw()),
            LeaseBacking::Config(_) => None,
        }
    }

    /// Takes ownership of an already-acquired Windows `update.lock` handle inherited across
    /// process creation.
    ///
    /// # Safety
    /// `handle` must be a valid, uniquely owned handle to `update.lock` transferred to this
    /// process. It will be closed once when the returned [`UpdateLease`] is dropped.
    #[cfg(windows)]
    pub(crate) unsafe fn from_inherited_handle(
        handle: windows_sys::Win32::Foundation::HANDLE,
    ) -> Self {
        Self {
            backing: LeaseBacking::Handle(win32::InheritableLockHandle { handle }),
        }
    }
}

/// Why `update.lock` could not be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockError {
    /// Another holder conflicts: a swap or install holds it exclusively, or (for an exclusive
    /// request) another launch holds it shared. Reported as `update_in_progress`.
    Held,
    /// The lock file could not be opened or locked, with the Win32 error code.
    Io { code: u32 },
}

impl LockError {
    /// The contract code for a refused update step. An I/O failure leaves the install unproven
    /// and fails closed like a held lock.
    pub(crate) fn update_error(self) -> UpdateError {
        UpdateError::InProgress
    }
}

impl From<GateError> for LockError {
    fn from(error: GateError) -> Self {
        match error {
            GateError::AlreadyHeld => Self::Held,
            GateError::IoError { code } => Self::Io { code },
        }
    }
}

/// `update.lock` over either the Windows share-mode implementation or an injected [`ConfigLock`].
pub(crate) struct UpdateLock {
    backend: LockBackend,
}

pub(crate) struct StagingLease {
    #[cfg(windows)]
    _writer: win32::InheritableLockHandle,
}

pub(super) struct MutationLease {
    _staging: StagingLease,
    _install: UpdateLease,
}

enum LockBackend {
    Config(Box<dyn ConfigLock>),
    #[cfg(windows)]
    ShareMode(PathBuf),
}

fn check_update_paths(data_dir: &Path) -> Result<PathBuf, UpdateError> {
    let path = updates_dir(data_dir).join("staging.lock");
    for file in [
        update_lock_path(data_dir),
        path.clone(),
        super::store::state_path(data_dir),
        super::stage::download_dir(data_dir),
        super::stage::staged_dir(data_dir),
    ] {
        super::tx::check_under_root(data_dir, &file).map_err(|_| UpdateError::FileError)?;
    }
    Ok(path)
}

impl UpdateLock {
    pub(crate) fn new(lock: Box<dyn ConfigLock>) -> Self {
        Self {
            backend: LockBackend::Config(lock),
        }
    }

    /// The real lock file under `data_dir`. Creating the lease creates `updates\` if missing.
    #[cfg(windows)]
    pub(crate) fn open(data_dir: &Path) -> Self {
        Self {
            backend: LockBackend::ShareMode(update_lock_path(data_dir)),
        }
    }

    /// Acquires exclusive `staging.lock` without taking a second `update.lock` handle.
    /// Used by the resident process, which already holds shared `update.lock` (ADR 0038 §2).
    pub(super) fn acquire_staging_only(
        &self,
        data_dir: &Path,
    ) -> Result<StagingLease, UpdateError> {
        let path = check_update_paths(data_dir)?;
        #[cfg(windows)]
        let writer = win32::acquire(&path, true).map_err(|e| e.update_error())?;
        #[cfg(not(windows))]
        let _ = path;
        Ok(StagingLease {
            #[cfg(windows)]
            _writer: writer,
        })
    }

    /// Acquires exclusive `staging.lock` without taking `update.lock`, preserving [`LockError`]
    /// so the detached swap path can distinguish `staging_locked` from I/O errors (ADR 0044 §4).
    #[cfg(windows)]
    pub(super) fn acquire_staging_raw(&self, data_dir: &Path) -> Result<StagingLease, LockError> {
        let path = check_update_paths(data_dir).map_err(|_| LockError::Io { code: 0 })?;
        let writer = win32::acquire(&path, true)?;
        Ok(StagingLease { _writer: writer })
    }

    /// Readers may coexist with downloads. Only one session can change the staged tree
    /// and state.json at a time. Always take the shared install lease first.
    pub(super) fn begin_mutation(&self, data_dir: &Path) -> Result<MutationLease, UpdateError> {
        let _ = check_update_paths(data_dir)?;
        let install = self.acquire_shared().map_err(|e| e.update_error())?;
        let staging = self.acquire_staging_only(data_dir)?;
        Ok(MutationLease {
            _staging: staging,
            _install: install,
        })
    }

    /// Held by every launch for its lifetime, so a swap cannot start under a running process.
    pub(crate) fn acquire_shared(&self) -> Result<UpdateLease, LockError> {
        match &self.backend {
            LockBackend::Config(lock) => lock
                .try_acquire_shared()
                .map(|lease| UpdateLease {
                    backing: LeaseBacking::Config(lease),
                })
                .map_err(LockError::from),
            #[cfg(windows)]
            LockBackend::ShareMode(path) => win32::acquire(path, false).map(|handle| UpdateLease {
                backing: LeaseBacking::Handle(handle),
            }),
        }
    }

    /// Held by the swap and the installer while they replace files.
    pub(crate) fn acquire_exclusive(&self) -> Result<UpdateLease, LockError> {
        match &self.backend {
            LockBackend::Config(lock) => lock
                .try_acquire_exclusive()
                .map(|lease| UpdateLease {
                    backing: LeaseBacking::Config(lease),
                })
                .map_err(LockError::from),
            #[cfg(windows)]
            LockBackend::ShareMode(path) => win32::acquire(path, true).map(|handle| UpdateLease {
                backing: LeaseBacking::Handle(handle),
            }),
        }
    }
}

/// Names the processes that hold `path` open, as `pid:name`, for the `update_lock_lost` log
/// event (ADR 0038 §3). Best effort: an empty list when Windows cannot tell.
#[cfg(windows)]
pub(crate) fn lock_holders(path: &Path) -> Vec<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
        RmStartSession,
    };
    const ERROR_MORE_DATA: u32 = 234;

    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let mut session = 0u32;
    // SAFETY: `key` has room for the session key and its terminator.
    if unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) } != 0 {
        return Vec::new();
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let files = [wide.as_ptr()];
    let mut holders = Vec::new();
    // SAFETY: `files` holds one nul-terminated path that outlives the session.
    let registered = unsafe {
        RmRegisterResources(
            session,
            1,
            files.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        )
    } == 0;
    if registered {
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut reasons = 0u32;
        // SAFETY: a first call with no buffer only reports how many entries exist.
        let first = unsafe {
            RmGetList(
                session,
                &mut needed,
                &mut count,
                std::ptr::null_mut(),
                &mut reasons,
            )
        };
        if first == ERROR_MORE_DATA && needed > 0 {
            // SAFETY: RM_PROCESS_INFO is plain data; zero is a valid initial value.
            let mut infos: Vec<RM_PROCESS_INFO> =
                vec![unsafe { std::mem::zeroed() }; needed as usize];
            count = needed;
            // SAFETY: `infos` has room for `count` entries.
            let second = unsafe {
                RmGetList(
                    session,
                    &mut needed,
                    &mut count,
                    infos.as_mut_ptr(),
                    &mut reasons,
                )
            };
            if second == 0 {
                for info in infos.iter().take(count as usize) {
                    let name_len = info
                        .strAppName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.strAppName.len());
                    holders.push(format!(
                        "{}:{}",
                        info.Process.dwProcessId,
                        String::from_utf16_lossy(&info.strAppName[..name_len])
                    ));
                }
            }
        }
    }
    // SAFETY: `session` was started above and is ended once.
    unsafe { RmEndSession(session) };
    holders
}

#[cfg(windows)]
mod win32 {
    use super::LockError;
    use std::fs;
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_ALWAYS,
    };

    pub(super) struct InheritableLockHandle {
        pub(super) handle: HANDLE,
    }

    // SAFETY: Win32 file handles are kernel objects uniquely owned by this wrapper and closed once
    // on Drop.
    unsafe impl Send for InheritableLockHandle {}
    // SAFETY: No `&self` method mutates the handle after construction.
    unsafe impl Sync for InheritableLockHandle {}

    impl InheritableLockHandle {
        pub(super) fn raw(&self) -> HANDLE {
            self.handle
        }
    }

    impl Drop for InheritableLockHandle {
        fn drop(&mut self) {
            if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
                // SAFETY: `handle` is uniquely owned and closed exactly once here.
                let closed = unsafe { CloseHandle(self.handle) };
                if closed == 0 {
                    // SAFETY: GetLastError has no preconditions.
                    let _err = unsafe { GetLastError() };
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }

    pub(super) fn acquire(
        lock_path: &Path,
        exclusive: bool,
    ) -> Result<InheritableLockHandle, LockError> {
        if let Some(parent) = lock_path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(err) = fs::create_dir_all(parent)
        {
            let code = err
                .raw_os_error()
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            return Err(LockError::Io { code });
        }

        let wide: Vec<u16> = lock_path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // Do not include FILE_SHARE_DELETE so the lock file cannot be unlinked while held.
        let share_mode = if exclusive {
            0
        } else {
            FILE_SHARE_READ | FILE_SHARE_WRITE
        };
        // SAFETY: `wide` is nul-terminated UTF-16 and all flags are valid Win32 constants.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                share_mode,
                std::ptr::null(),
                OPEN_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            // SAFETY: GetLastError has no preconditions.
            let code = unsafe { GetLastError() };
            return if code == ERROR_SHARING_VIOLATION {
                Err(LockError::Held)
            } else {
                Err(LockError::Io { code })
            };
        }
        Ok(InheritableLockHandle { handle })
    }
}

#[cfg(windows)]
pub(crate) use handoff::{inherited_commit, inherited_lease, inherited_ready};

#[cfg(windows)]
mod handoff {
    use super::{LockError, UpdateLease, UpdateLock, update_lock_path};
    use crate::updater::install_env::{final_path, normalize_for_compare};
    use std::ffi::OsString;
    use std::fs::File;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::{Path, PathBuf};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{
        CompareObjectHandles, DUPLICATE_SAME_ACCESS, DuplicateHandle, GetHandleInformation, HANDLE,
        HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NAME_NORMALIZED, FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType,
        GetFinalPathNameByHandleW,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_DUP_HANDLE,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

    fn parent(pid: u32, expected: &Path, extra_access: u32) -> Option<OwnedHandle> {
        // SAFETY: Query a live process. Keep its handle while checking the snapshot and image.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | extra_access, 0, pid) };
        if raw.is_null() {
            return None;
        }
        // SAFETY: OpenProcess returned a new owned handle.
        let process = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut own_session = 0;
        let mut parent_session = 0;
        // SAFETY: Current process ID is always available. Both output slots are writable.
        let current = unsafe { GetCurrentProcessId() };
        if unsafe { ProcessIdToSessionId(current, &mut own_session) } == 0
            || unsafe { ProcessIdToSessionId(pid, &mut parent_session) } == 0
            || own_session != parent_session
        {
            return None;
        }
        // SAFETY: Snapshot all processes and own the returned handle on success.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return None;
        }
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snap) };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        // SAFETY: The snapshot is live and the sized entry is writable throughout iteration.
        let mut found = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
        while found != 0 && entry.th32ProcessID != current {
            found = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
        }
        if found == 0 || entry.th32ParentProcessID != pid {
            return None;
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        // SAFETY: The process has query rights and buf spans len units.
        if unsafe { QueryFullProcessImageNameW(raw, 0, buf.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        let matches = final_path(&path)
            .ok()
            .zip(final_path(expected).ok())
            .is_some_and(|(a, b)| normalize_for_compare(&a) == normalize_for_compare(&b));
        matches.then_some(process)
    }

    fn inherited(raw: usize, kind: u32) -> Option<HANDLE> {
        let handle = raw as HANDLE;
        let mut flags = 0;
        // SAFETY: Query only. No ownership is assumed for a command-line handle number.
        if handle.is_null()
            || handle == INVALID_HANDLE_VALUE
            || unsafe { GetHandleInformation(handle, &mut flags) } == 0
            || flags & HANDLE_FLAG_INHERIT == 0
            || unsafe { GetFileType(handle) } != kind
        {
            return None;
        }
        Some(handle)
    }

    /// Only accept the same kernel file object as the parent's exclusive lock. The parent
    /// retains its lease until the child acknowledges this step. No path reopen for ownership.
    /// Returns the inherited lease together with a `SYNCHRONIZE` handle to the validated parent.
    pub(crate) fn inherited_lease(
        raw: usize,
        parent_pid: u32,
        core_exe: &Path,
        data_dir: &Path,
    ) -> Option<(UpdateLease, OwnedHandle)> {
        let handle = inherited(raw, FILE_TYPE_DISK)?;
        let process = parent(
            parent_pid,
            core_exe,
            PROCESS_DUP_HANDLE | SYNCHRONIZE_ACCESS,
        )?;
        let mut copy = null_mut();
        // SAFETY: The parent is open for duplication. Inherited handles retain their numeric
        // value across CreateProcessW. No DUPLICATE_CLOSE_SOURCE or inheritance on this copy.
        if unsafe {
            DuplicateHandle(
                process.as_raw_handle(),
                handle,
                GetCurrentProcess(),
                &mut copy,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        } == 0
        {
            return None;
        }
        // SAFETY: DuplicateHandle returned a new handle owned by this process.
        let duplicate = unsafe { OwnedHandle::from_raw_handle(copy) };
        // SAFETY: Both handles remain open through comparison.
        if unsafe { CompareObjectHandles(handle, duplicate.as_raw_handle()) } == 0 {
            return None;
        }
        let mut buf = vec![0u16; 32768];
        // SAFETY: This is a disk file handle and buf is writable up to its length.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                FILE_NAME_NORMALIZED,
            )
        } as usize;
        if len == 0 || len >= buf.len() {
            return None;
        }
        let actual = PathBuf::from(OsString::from_wide(&buf[..len]));
        let expected_lock = final_path(&update_lock_path(data_dir)).ok()?;
        if normalize_for_compare(&actual) != normalize_for_compare(&expected_lock)
            || !matches!(
                UpdateLock::open(data_dir).acquire_shared(),
                Err(LockError::Held)
            )
        {
            return None;
        }
        // SAFETY: Disarm inheritance before taking sole ownership of the transferred handle.
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return None;
        }
        // SAFETY: The inherited object matches the parent's open lock, which denies shared
        // access. Clearing inheritance also prevents a second adoption of the same number.
        Some((
            unsafe { UpdateLease::from_inherited_handle(handle) },
            process,
        ))
    }

    fn inherited_pipe(raw: usize, supervisor_exe: &Path) -> Option<File> {
        let handle = inherited(raw, FILE_TYPE_PIPE)?;
        let mut server = 0;
        // SAFETY: The inherited object is a pipe and the PID slot is writable.
        if unsafe { GetNamedPipeServerProcessId(handle, &mut server) } == 0 {
            return None;
        }
        let _parent = parent(server, supervisor_exe, 0)?;
        // SAFETY: Do not allow another launch to inherit the handoff pipe.
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return None;
        }
        // SAFETY: The validated supervisor transferred only this pipe end, now uniquely owned.
        Some(unsafe { File::from_raw_handle(handle) })
    }

    /// The supervisor creates the readiness pipe and retains its read end.
    pub(crate) fn inherited_ready(raw: usize, supervisor_exe: &Path) -> Option<File> {
        inherited_pipe(raw, supervisor_exe)
    }

    /// The supervisor creates the commit pipe and retains its write end.
    pub(crate) fn inherited_commit(raw: usize, supervisor_exe: &Path) -> Option<File> {
        inherited_pipe(raw, supervisor_exe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::test_support::FakeConfigLock;

    #[cfg(windows)]
    #[test]
    fn command_line_numbers_cannot_adopt_local_handles() {
        use std::io::{Read, Write};
        use std::os::windows::io::AsRawHandle;

        let exe = std::env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        let (mut reader, mut writer) = std::io::pipe().unwrap();
        let write_end = writer.as_raw_handle() as usize;
        for raw in [0, usize::MAX, write_end] {
            assert!(inherited_ready(raw, &exe).is_none());
            assert!(inherited_commit(raw, &exe).is_none());
            assert!(inherited_lease(raw, std::process::id(), &exe, dir).is_none());
        }
        // A rejected argument never consumes a handle owned by the caller.
        writer.write_all(b"x").unwrap();
        let mut byte = [0];
        reader.read_exact(&mut byte).unwrap();
        assert_eq!(&byte, b"x");
    }

    #[cfg(windows)]
    #[test]
    fn validated_handoff_keeps_exclusivity_until_child_release() {
        use crate::updater::install::spawn_with_handles;
        use std::ffi::{OsStr, OsString};
        use std::io::Read;
        use std::os::windows::io::AsRawHandle;
        use std::time::Duration;
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

        let exe = std::env::current_exe().unwrap();
        let dir = std::env::temp_dir()
            .join(powertamer_contracts::windows_pipe::new_instance_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let lock = UpdateLock::open(&dir);
        let lease = lock.acquire_exclusive().unwrap();
        let (mut reader, writer) = std::io::pipe().unwrap();
        let (commit_reader, mut commit_writer) = std::io::pipe().unwrap();
        let mut handles = [
            lease.raw_handle().unwrap(),
            writer.as_raw_handle(),
            commit_reader.as_raw_handle(),
        ];
        let mut command = OsString::from("\"");
        command.push(&exe);
        command.push("\" --exact updater::lock::tests::validated_handoff_child --nocapture");
        let pid = std::process::id().to_string();
        let disk = (handles[0] as usize).to_string();
        let pipe = (handles[1] as usize).to_string();
        let commit_pipe = (handles[2] as usize).to_string();
        let env = [
            ("POWERTAMER_TEST_HANDOFF_PARENT", OsStr::new(&pid)),
            ("POWERTAMER_TEST_HANDOFF_DISK", OsStr::new(&disk)),
            ("POWERTAMER_TEST_HANDOFF_PIPE", OsStr::new(&pipe)),
            ("POWERTAMER_TEST_HANDOFF_COMMIT", OsStr::new(&commit_pipe)),
        ];
        let child = spawn_with_handles(&exe, &command, &dir, &mut handles, 0, &env).unwrap();
        drop(writer);
        drop(commit_reader);
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut ack = [0];
            let _ = send.send(reader.read_exact(&mut ack).map(|()| ack[0]));
        });
        assert_eq!(
            recv.recv_timeout(Duration::from_secs(10)).unwrap().unwrap(),
            1
        );
        drop(lease);
        assert_eq!(lock.acquire_shared().err(), Some(LockError::Held));
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        std::io::Write::write_all(&mut commit_writer, b"ok\n").unwrap();
        drop(commit_writer);
        std::fs::write(dir.join("release"), b"go").unwrap();

        let mut exit_code = 1;
        // SAFETY: The child process handle is live through both calls. The code slot is writable.
        unsafe {
            assert_eq!(
                WaitForSingleObject(child.as_raw_handle(), 10_000),
                WAIT_OBJECT_0
            );
            assert_ne!(GetExitCodeProcess(child.as_raw_handle(), &mut exit_code), 0);
        }
        assert_eq!(exit_code, 0);
        drop(lock.acquire_exclusive().unwrap());
        std::fs::remove_file(dir.join("release")).unwrap();
        std::fs::remove_file(update_lock_path(&dir)).unwrap();
        std::fs::remove_dir(updates_dir(&dir)).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn validated_handoff_child() {
        use std::io::Write;
        use std::time::{Duration, Instant};

        let Ok(parent) = std::env::var("POWERTAMER_TEST_HANDOFF_PARENT") else {
            return;
        };
        let pid = parent.parse().unwrap();
        let disk = std::env::var("POWERTAMER_TEST_HANDOFF_DISK")
            .unwrap()
            .parse()
            .unwrap();
        let pipe = std::env::var("POWERTAMER_TEST_HANDOFF_PIPE")
            .unwrap()
            .parse()
            .unwrap();
        let commit_pipe = std::env::var("POWERTAMER_TEST_HANDOFF_COMMIT")
            .unwrap()
            .parse()
            .unwrap();
        let exe = std::env::current_exe().unwrap();
        let dir = std::env::current_dir().unwrap();
        let mut ack = inherited_ready(pipe, &exe).expect("supervisor pipe");
        let mut commit = inherited_commit(commit_pipe, &exe).expect("supervisor commit pipe");
        let Some((lease, _parent_handle)) = inherited_lease(disk, pid, &exe, &dir) else {
            ack.write_all(&[0]).unwrap();
            panic!("exclusive parent lease rejected");
        };
        // Cleared inheritance prevents reuse or accidental propagation to another process.
        assert!(inherited_ready(pipe, &exe).is_none());
        assert!(inherited_commit(commit_pipe, &exe).is_none());
        assert!(inherited_lease(disk, pid, &exe, &dir).is_none());
        ack.write_all(&[1]).unwrap();
        drop(ack);
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(&mut commit), &mut line).unwrap();
        assert_eq!(line.trim_end(), "ok");
        drop(commit);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !dir.join("release").exists() {
            assert!(Instant::now() < deadline, "missing parent release");
            std::thread::sleep(Duration::from_millis(15));
        }
        drop(lease);
    }

    fn lock() -> (FakeConfigLock, UpdateLock) {
        let fake = FakeConfigLock::new();
        (fake.clone(), UpdateLock::new(Box::new(fake)))
    }

    #[test]
    fn lives_next_to_the_updater_state() {
        let data = Path::new("data");
        assert_eq!(
            update_lock_path(data),
            data.join("updates").join("update.lock")
        );
    }

    #[test]
    fn launches_share_it_and_block_the_swap() {
        let (fake, lock) = lock();
        let first = lock.acquire_shared().unwrap();
        let second = lock.acquire_shared().unwrap();
        assert_eq!(fake.shared_count(), 2);
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        drop(first);
        drop(second);
        assert_eq!(fake.shared_count(), 0);
        let swap = lock.acquire_exclusive().unwrap();
        assert!(fake.is_exclusive_held());
        drop(swap);
        assert!(!fake.is_exclusive_held());
    }

    #[test]
    fn a_swap_in_progress_refuses_a_new_launch() {
        let (_fake, lock) = lock();
        let _swap = lock.acquire_exclusive().unwrap();
        let refused = lock.acquire_shared().err().unwrap();
        assert_eq!(refused, LockError::Held);
        assert_eq!(refused.update_error().code(), "update_in_progress");
    }

    #[test]
    fn io_failures_fail_closed() {
        let (fake, lock) = lock();
        fake.set_fail_io(true);
        let refused = lock.acquire_exclusive().err().unwrap();
        assert_eq!(refused, LockError::Io { code: 5 });
        assert_eq!(refused.update_error(), UpdateError::InProgress);
    }

    #[cfg(windows)]
    #[test]
    fn win32_share_mode_lock_coordinates_shared_and_exclusive_leases() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "powertamer-update-lock-{}-{unique}",
            std::process::id()
        ));
        let lock = UpdateLock::open(&dir);

        let first = lock.acquire_shared().unwrap();
        let second = lock.acquire_shared().unwrap();
        assert!(first.raw_handle().is_some());
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        drop(first);
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        drop(second);

        let exclusive = lock.acquire_exclusive().unwrap();
        assert!(exclusive.raw_handle().is_some());
        assert_eq!(lock.acquire_shared().err(), Some(LockError::Held));
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        drop(exclusive);

        let reopened = lock.acquire_shared().unwrap();
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
