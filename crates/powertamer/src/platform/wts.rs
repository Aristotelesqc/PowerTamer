//! Windows Terminal Services (WTS) session identity, lock state, and session enumeration.

use crate::log::{FieldValue, Logger};
use crate::monitors::policy::SessionAuth;
use std::collections::HashSet;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSION_INFOW,
    WTS_SESSIONSTATE_LOCK, WTS_SESSIONSTATE_UNLOCK, WTSDown, WTSEnumerateSessionsW, WTSFreeMemory,
    WTSGetActiveConsoleSessionId, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
use windows_sys::core::PWSTR;

struct WtsBuf(*mut core::ffi::c_void);

impl Drop for WtsBuf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: self.0 was allocated by a WTS* query/enumerate API.
            unsafe { WTSFreeMemory(self.0) };
        }
    }
}

/// Queries the Windows session ID of the current process.
pub fn query_session_id() -> Result<u32, u32> {
    let mut session_id: u32 = 0;
    // SAFETY: session_id is a valid writable u32 out-pointer.
    let ok = unsafe { ProcessIdToSessionId(std::process::id(), &mut session_id) };
    if ok == 0 {
        // SAFETY: GetLastError has no preconditions.
        return Err(unsafe { GetLastError() });
    }
    Ok(session_id)
}

/// Returns whether the current process is running in a remote (RDP) session.
pub fn is_remote_session() -> bool {
    // SAFETY: GetSystemMetrics(SM_REMOTESESSION) has no pointer arguments or side effects.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Returns the session ID currently attached to the physical console, or `None` if detached.
pub fn query_active_console_session_id() -> Option<u32> {
    // SAFETY: WTSGetActiveConsoleSessionId takes no arguments.
    let sid = unsafe { WTSGetActiveConsoleSessionId() };
    if sid == 0xFFFF_FFFF { None } else { Some(sid) }
}

/// Queries fresh console-ownership authorization evidence for the current process.
pub fn query_session_auth(
    own_session_id: Option<u32>,
    remote_or_disconnected: bool,
) -> SessionAuth {
    let active_console_session_id = query_active_console_session_id();
    SessionAuth {
        own_session_id,
        active_console_session_id,
        remote_or_disconnected,
        foreign_console_unreadable: active_console_session_id.is_none() || own_session_id.is_none(),
    }
}

/// Queries whether the current WTS session is currently locked (`Some(true)`), unlocked
/// (`Some(false)`), or unknown (`None`).
pub fn query_lock_state(logger: &Logger) -> Option<bool> {
    let mut buffer: PWSTR = std::ptr::null_mut();
    let mut bytes_returned: u32 = 0;
    // SAFETY: WTS_CURRENT_SERVER_HANDLE and WTS_CURRENT_SESSION are valid sentinel values,
    // and buffer/bytes_returned are valid out-pointers.
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes_returned,
        )
    };
    if ok == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.warn(
            "lock_state_unknown",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        return None;
    }

    let _guard = WtsBuf(buffer.cast());

    if buffer.is_null() || (bytes_returned as usize) < std::mem::size_of::<WTSINFOEXW>() {
        logger.warn(
            "lock_state_unknown",
            &[("reason", FieldValue::Str("short_buffer"))],
        );
        return None;
    }

    // SAFETY: buffer is non-null and holds at least size_of::<WTSINFOEXW>() bytes.
    let info = unsafe { std::ptr::read_unaligned(buffer.cast::<WTSINFOEXW>()) };
    if info.Level != 1 {
        logger.warn(
            "lock_state_unknown",
            &[("level", FieldValue::U64(u64::from(info.Level)))],
        );
        return None;
    }

    // SAFETY: info.Level == 1 selects WTSInfoExLevel1 in the WTSINFOEX_LEVEL union.
    let flags = unsafe { info.Data.WTSInfoExLevel1.SessionFlags };
    if i64::from(flags) == i64::from(WTS_SESSIONSTATE_LOCK) {
        Some(true)
    } else if i64::from(flags) == i64::from(WTS_SESSIONSTATE_UNLOCK) {
        Some(false)
    } else {
        logger.warn(
            "lock_state_unknown",
            &[("session_flags", FieldValue::I64(i64::from(flags)))],
        );
        None
    }
}

/// Enumerates live WTS session IDs on the local machine (`State != WTSDown`).
///
/// Returns `None` on failure so dead-session migration skips foreign numeric session files
/// rather than risking touching a live session's journal.
pub fn enumerate_live_sessions(logger: &Logger) -> Option<HashSet<u32>> {
    let mut ptr: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count: u32 = 0;
    // SAFETY: WTS_CURRENT_SERVER_HANDLE is a valid sentinel; version must be 1, reserved 0.
    let ok =
        unsafe { WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut ptr, &mut count) };
    if ok == 0 {
        // SAFETY: GetLastError has no preconditions.
        let err = unsafe { GetLastError() };
        logger.warn(
            "wts_enumerate_sessions_failed",
            &[("error_code", FieldValue::U64(u64::from(err)))],
        );
        return None;
    }
    let _guard = WtsBuf(ptr.cast());
    if ptr.is_null() || count == 0 {
        return Some(HashSet::new());
    }

    // SAFETY: WTSEnumerateSessionsW succeeded with `count` initialized WTS_SESSION_INFOW entries.
    let slice = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
    let mut live = HashSet::with_capacity(slice.len());
    for entry in slice {
        if entry.State != WTSDown {
            live.insert(entry.SessionId);
        }
    }
    Some(live)
}
