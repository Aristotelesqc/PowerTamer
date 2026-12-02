//! Per-user monitor-mutation gate (`monitor.lock`) shared across sessions of the same account.

/// Error returned when acquiring the per-user monitor-mutation gate fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateError {
    AlreadyHeld,
    IoError { code: u32 },
}

impl GateError {
    /// Returns a snake_case diagnostic reason code.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::AlreadyHeld => "gate_held",
            Self::IoError { .. } => "gate_io_error",
        }
    }
}

/// Active lease representing exclusive ownership of the per-user monitor-mutation gate.
pub trait GateLease: Send + Sync {}

/// Abstraction over the per-user monitor-mutation lock file.
pub trait MutationGate: Send + Sync {
    /// Attempts a non-blocking exclusive acquisition of the gate.
    fn try_acquire(&self) -> Result<Box<dyn GateLease>, GateError>;
}

/// Win32 `CreateFileW` + `LockFileEx` exclusive gate on `monitor.lock`.
#[cfg(windows)]
pub mod win32 {
    use super::{GateError, GateLease, MutationGate};
    use std::fs;
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_LOCK_VIOLATION, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, OPEN_ALWAYS, UnlockFileEx,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    /// Real per-user lock-file gate backed by Win32 `LockFileEx`.
    pub struct Win32FileGate {
        lock_path: PathBuf,
    }

    impl Win32FileGate {
        /// Creates a gate targeting `lock_path` (for example `...\journal\monitor.lock`).
        pub fn new(lock_path: PathBuf) -> Self {
            Self { lock_path }
        }
    }

    struct Win32GateLease {
        handle: HANDLE,
    }

    // SAFETY: Win32 file handles are process-wide kernel objects; ownership of `handle`
    // is uniquely held by `Win32GateLease` and closed once on `Drop`.
    unsafe impl Send for Win32GateLease {}
    // SAFETY: `Win32GateLease` exposes no `&self` handle mutation after construction.
    unsafe impl Sync for Win32GateLease {}

    impl GateLease for Win32GateLease {}

    impl Drop for Win32GateLease {
        fn drop(&mut self) {
            if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
                // SAFETY: OVERLAPPED is a plain C struct where zeroed is valid for byte-range unlock at offset 0.
                let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
                // SAFETY: self.handle is a valid open file handle locked over [0, 1).
                let unlocked = unsafe { UnlockFileEx(self.handle, 0, 1, 0, &mut overlapped) };
                if unlocked == 0 {
                    // SAFETY: GetLastError has no preconditions.
                    let _err = unsafe { GetLastError() };
                }
                // SAFETY: self.handle was opened by CreateFileW and is closed once here.
                let closed = unsafe { CloseHandle(self.handle) };
                if closed == 0 {
                    // SAFETY: GetLastError has no preconditions.
                    let _err = unsafe { GetLastError() };
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }

    impl MutationGate for Win32FileGate {
        fn try_acquire(&self) -> Result<Box<dyn GateLease>, GateError> {
            if let Some(parent) = self.lock_path.parent()
                && !parent.as_os_str().is_empty()
                && let Err(err) = fs::create_dir_all(parent)
            {
                let code = err
                    .raw_os_error()
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                return Err(GateError::IoError { code });
            }

            let wide: Vec<u16> = self
                .lock_path
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            // Do not set FILE_SHARE_DELETE so monitor.lock cannot be unlinked while held.
            // SAFETY: wide is nul-terminated UTF-16 and all parameters are valid Win32 constants.
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_ALWAYS,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                // SAFETY: GetLastError has no preconditions.
                let code = unsafe { GetLastError() };
                return Err(GateError::IoError { code });
            }

            // SAFETY: OVERLAPPED is a plain C struct where zeroed locks starting at offset 0.
            let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
            // SAFETY: handle is valid; LockFileEx locks 1 byte non-blockingly.
            let locked = unsafe {
                LockFileEx(
                    handle,
                    LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                    0,
                    1,
                    0,
                    &mut overlapped,
                )
            };
            if locked == 0 {
                // SAFETY: GetLastError reads the LockFileEx failure code.
                let code = unsafe { GetLastError() };
                // SAFETY: handle was opened by CreateFileW and is no longer needed.
                let closed = unsafe { CloseHandle(handle) };
                if closed == 0 {
                    // SAFETY: GetLastError has no preconditions.
                    let _close_err = unsafe { GetLastError() };
                }
                if code == ERROR_LOCK_VIOLATION {
                    return Err(GateError::AlreadyHeld);
                }
                return Err(GateError::IoError { code });
            }

            Ok(Box::new(Win32GateLease { handle }))
        }
    }
}

/// Deterministic in-memory gate for failure-injection tests.
#[cfg(test)]
pub mod test_support {
    use super::{GateError, GateLease, MutationGate};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Shared mock gate whose acquisition state can be observed across callers.
    #[derive(Debug, Clone)]
    pub struct FakeGate {
        held: Arc<AtomicBool>,
        fail_io: Arc<AtomicBool>,
    }

    impl FakeGate {
        /// Creates a free mock gate.
        pub fn new() -> Self {
            Self {
                held: Arc::new(AtomicBool::new(false)),
                fail_io: Arc::new(AtomicBool::new(false)),
            }
        }

        /// Returns whether a lease is currently active.
        pub fn is_held(&self) -> bool {
            self.held.load(Ordering::SeqCst)
        }

        /// Injects an I/O failure on subsequent `try_acquire` calls.
        pub fn set_fail_io(&self, fail: bool) {
            self.fail_io.store(fail, Ordering::SeqCst);
        }
    }

    struct FakeGateLease {
        held: Arc<AtomicBool>,
    }

    impl GateLease for FakeGateLease {}

    impl Drop for FakeGateLease {
        fn drop(&mut self) {
            self.held.store(false, Ordering::SeqCst);
        }
    }

    impl MutationGate for FakeGate {
        fn try_acquire(&self) -> Result<Box<dyn GateLease>, GateError> {
            if self.fail_io.load(Ordering::SeqCst) {
                return Err(GateError::IoError { code: 5 });
            }
            if self
                .held
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return Err(GateError::AlreadyHeld);
            }
            Ok(Box::new(FakeGateLease {
                held: Arc::clone(&self.held),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::FakeGate;

    #[test]
    fn fake_gate_enforces_single_owner_and_releases_on_drop() {
        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("first acquire");
        assert!(gate.is_held());
        assert_eq!(gate.try_acquire().err(), Some(GateError::AlreadyHeld));

        drop(lease);
        assert!(!gate.is_held());
        assert!(gate.try_acquire().is_ok());

        gate.set_fail_io(true);
        assert_eq!(
            gate.try_acquire().err(),
            Some(GateError::IoError { code: 5 })
        );
    }

    #[cfg(windows)]
    #[test]
    fn win32_file_gate_excludes_second_handle_until_dropped() {
        use std::time::{SystemTime, UNIX_EPOCH};
        use win32::Win32FileGate;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "powertamer-gate-test-{}-{unique}",
            std::process::id()
        ));
        let lock_path = dir.join("monitor.lock");

        let gate_a = Win32FileGate::new(lock_path.clone());
        let gate_b = Win32FileGate::new(lock_path);

        let lease = gate_a.try_acquire().expect("first win32 lock");
        assert_eq!(gate_b.try_acquire().err(), Some(GateError::AlreadyHeld));
        drop(lease);
        assert!(gate_b.try_acquire().is_ok());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
