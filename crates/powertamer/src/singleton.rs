//! Per-session single-instance mutex guard.

use crate::log::{FieldValue, Logger};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, FALSE, GetLastError, HANDLE,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW};

const MUTEX_NAME: &str = "Local\\PowerTamer.Core";
const MUTEX_SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

/// Owns the session-local singleton mutex handle for the lifetime of the process.
pub struct InstanceGuard {
    handle: HANDLE,
}

impl InstanceGuard {
    /// Releases the mutex handle explicitly and logs if `CloseHandle` fails.
    pub fn release(mut self, logger: &Logger) {
        if !self.handle.is_null() {
            // SAFETY: self.handle is a valid mutex handle owned by this guard.
            let ok = unsafe { CloseHandle(self.handle) };
            if ok == 0 {
                // SAFETY: GetLastError has no preconditions.
                let err = unsafe { GetLastError() };
                logger.warn(
                    "close_handle_failed",
                    &[
                        ("resource", FieldValue::Str("singleton_mutex")),
                        ("error_code", FieldValue::U64(u64::from(err))),
                    ],
                );
                logger.flush();
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: self.handle is a valid mutex handle owned by this guard.
            let ok = unsafe { CloseHandle(self.handle) };
            if ok == 0 {
                // SAFETY: GetLastError has no preconditions.
                let _err = unsafe { GetLastError() };
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

/// Result of attempting to acquire the per-session singleton mutex.
pub enum AcquireResult {
    Acquired(InstanceGuard),
    AlreadyRunning,
}

/// Attempts to create or acquire the `Local\PowerTamer.Core` mutex.
pub fn acquire() -> Result<AcquireResult, u32> {
    let wide_name: Vec<u16> = MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: wide_name is nul-terminated UTF-16 and security attributes are optional.
    let handle = unsafe { CreateMutexW(std::ptr::null(), FALSE, wide_name.as_ptr()) };
    if handle.is_null() {
        // SAFETY: GetLastError has no preconditions.
        return Err(unsafe { GetLastError() });
    }

    // SAFETY: GetLastError reads the status set by CreateMutexW.
    let err = unsafe { GetLastError() };
    if err == ERROR_ALREADY_EXISTS {
        // SAFETY: handle was returned by CreateMutexW and must be closed when exiting.
        let ok = unsafe { CloseHandle(handle) };
        if ok == 0 {
            // SAFETY: GetLastError has no preconditions.
            let _close_err = unsafe { GetLastError() };
        }
        return Ok(AcquireResult::AlreadyRunning);
    }

    Ok(AcquireResult::Acquired(InstanceGuard { handle }))
}

/// Checks whether the session-local `Local\PowerTamer.Core` mutex already exists.
///
/// Fails closed by returning `Err(error_code)` on unexpected Win32 errors.
pub fn is_running() -> Result<bool, u32> {
    let wide_name: Vec<u16> = MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: wide_name is nul-terminated UTF-16.
    let handle = unsafe { OpenMutexW(MUTEX_SYNCHRONIZE_ACCESS, 0, wide_name.as_ptr()) };
    if !handle.is_null() {
        // SAFETY: handle was returned by OpenMutexW and must be closed immediately.
        let ok = unsafe { CloseHandle(handle) };
        if ok == 0 {
            // SAFETY: GetLastError has no preconditions.
            let _close_err = unsafe { GetLastError() };
        }
        return Ok(true);
    }

    // SAFETY: GetLastError reads the failure code set by OpenMutexW.
    let err = unsafe { GetLastError() };
    if err == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Err(err)
    }
}
