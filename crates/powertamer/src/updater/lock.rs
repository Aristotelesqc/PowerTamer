//! `%LOCALAPPDATA%\PowerTamer\updates\update.lock` (ADR 0009 §3, ADR 0034).
//!
//! Every PowerTamer launch holds it shared for its lifetime; the swap and the installer hold it
//! exclusively. It is taken first, before `monitor.lock` and before `monitors.lock` or the
//! singleton. It reuses the `LockFileEx` lock behind `monitors.lock` ([`ConfigLock`]).

use std::path::{Path, PathBuf};

use super::manifest::UpdateError;
use super::store::updates_dir;
use crate::gate::{ConfigLock, ConfigLockLease, GateError};

pub(crate) fn update_lock_path(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("update.lock")
}

/// A held shared or exclusive lease on `update.lock`, released on drop.
pub(crate) struct UpdateLease {
    _lease: Box<dyn ConfigLockLease>,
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

/// `update.lock` over any [`ConfigLock`], so tests run against the in-memory fake.
pub(crate) struct UpdateLock {
    lock: Box<dyn ConfigLock>,
}

impl UpdateLock {
    pub(crate) fn new(lock: Box<dyn ConfigLock>) -> Self {
        Self { lock }
    }

    /// The real lock file under `data_dir`. The lock creates `updates\` if it is missing.
    #[cfg(windows)]
    pub(crate) fn open(data_dir: &Path) -> Self {
        Self::new(Box::new(crate::gate::win32::Win32ConfigLock::new(
            update_lock_path(data_dir),
        )))
    }

    /// Held by every launch for its lifetime, so a swap cannot start under a running process.
    pub(crate) fn acquire_shared(&self) -> Result<UpdateLease, LockError> {
        self.lock
            .try_acquire_shared()
            .map(|lease| UpdateLease { _lease: lease })
            .map_err(LockError::from)
    }

    /// Held by the swap and the installer while they replace files.
    pub(crate) fn acquire_exclusive(&self) -> Result<UpdateLease, LockError> {
        self.lock
            .try_acquire_exclusive()
            .map(|lease| UpdateLease { _lease: lease })
            .map_err(LockError::from)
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
}
