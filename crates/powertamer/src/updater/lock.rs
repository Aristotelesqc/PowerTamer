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

enum LockBackend {
    Config(Box<dyn ConfigLock>),
    #[cfg(windows)]
    ShareMode(PathBuf),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::test_support::FakeConfigLock;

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
