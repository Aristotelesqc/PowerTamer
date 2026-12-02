//! Windows active power-plan timeout reading (`powrprof.dll`).

use crate::events::PowerSource;
use crate::log::{FieldValue, Logger};
use crate::monitors::policy::{
    EffectiveLockTimeout, PlanTimeoutRead, resolve_lock_display_timeout,
};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex,
    SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::HKEY;
use windows_sys::core::GUID;

// SUB_VIDEO: {7516b95f-f776-4464-8c53-06167f40cc99}
const GUID_VIDEO_SUBGROUP: GUID = GUID {
    data1: 0x7516_b95f,
    data2: 0xf776,
    data3: 0x4464,
    data4: [0x8c, 0x53, 0x06, 0x16, 0x7f, 0x40, 0xcc, 0x99],
};

// GUID_VIDEO_CONSOLE_LOCK_TIMEOUT: {8ec4b3a5-6868-48c2-be75-4f3044be88a7}
const GUID_VIDEO_CONSOLE_LOCK_TIMEOUT: GUID = GUID {
    data1: 0x8ec4_b3a5,
    data2: 0x6868,
    data3: 0x48c2,
    data4: [0xbe, 0x75, 0x4f, 0x30, 0x44, 0xbe, 0x88, 0xa7],
};

// GUID_VIDEO_POWERDOWN_TIMEOUT: {3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e}
const GUID_VIDEO_POWERDOWN_TIMEOUT: GUID = GUID {
    data1: 0x3c0b_c021,
    data2: 0xc8a8,
    data3: 0x4e07,
    data4: [0xa9, 0x73, 0x6b, 0x14, 0xcb, 0xcb, 0x2b, 0x7e],
};

struct ActiveSchemeGuard(*mut GUID);

impl Drop for ActiveSchemeGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: PowerGetActiveScheme allocates the returned GUID buffer via LocalAlloc.
            let _ = unsafe { LocalFree(self.0.cast::<core::ffi::c_void>() as HLOCAL) };
            self.0 = std::ptr::null_mut();
        }
    }
}

/// Reads the effective lock-screen display timeout from the active Windows power plan
/// for the current AC/DC power source.
pub fn read_lock_display_timeout(
    power_source: Option<PowerSource>,
    logger: &Logger,
) -> EffectiveLockTimeout {
    let mut scheme_ptr: *mut GUID = std::ptr::null_mut();
    // SAFETY: Null root key selects machine active power policy; scheme_ptr is a valid out-ptr.
    let rc = unsafe {
        PowerGetActiveScheme(
            std::ptr::null_mut::<core::ffi::c_void>() as HKEY,
            &mut scheme_ptr,
        )
    };
    if rc != ERROR_SUCCESS || scheme_ptr.is_null() {
        logger.warn(
            "power_scheme_read_failed",
            &[("error_code", FieldValue::U64(u64::from(rc)))],
        );
        return EffectiveLockTimeout::Unreadable {
            error_code: rc,
            source: crate::monitors::policy::TimeoutSource::ConsoleLock,
        };
    }
    let _guard = ActiveSchemeGuard(scheme_ptr);

    let on_dc = is_on_battery(power_source);
    // SAFETY: scheme_ptr is a valid non-null GUID returned by PowerGetActiveScheme.
    let scheme_ref = unsafe { &*scheme_ptr };

    let lock_read = read_video_index(scheme_ref, &GUID_VIDEO_CONSOLE_LOCK_TIMEOUT, on_dc);
    resolve_lock_display_timeout(lock_read, || {
        read_video_index(scheme_ref, &GUID_VIDEO_POWERDOWN_TIMEOUT, on_dc)
    })
}

fn read_video_index(scheme: &GUID, setting: &GUID, on_dc: bool) -> PlanTimeoutRead {
    let mut val: u32 = 0;
    let null_hkey: HKEY = std::ptr::null_mut();
    // SAFETY: `scheme`, `GUID_VIDEO_SUBGROUP`, and `setting` are valid static/live GUID refs,
    // and `val` is a valid writable `u32` out-pointer.
    let rc = unsafe {
        if on_dc {
            PowerReadDCValueIndex(null_hkey, scheme, &GUID_VIDEO_SUBGROUP, setting, &mut val)
        } else {
            PowerReadACValueIndex(null_hkey, scheme, &GUID_VIDEO_SUBGROUP, setting, &mut val)
        }
    };

    if rc != ERROR_SUCCESS {
        PlanTimeoutRead::Unreadable { error_code: rc }
    } else if val == 0 {
        PlanTimeoutRead::Never
    } else {
        PlanTimeoutRead::Seconds(val)
    }
}

fn is_on_battery(power_source: Option<PowerSource>) -> bool {
    match power_source {
        Some(PowerSource::Dc | PowerSource::ShortTerm) => true,
        Some(PowerSource::Ac) => false,
        None => {
            // SAFETY: SYSTEM_POWER_STATUS is a plain Win32 struct where zeroed is valid.
            let mut sps: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
            // SAFETY: sps is a valid out-pointer.
            let ok = unsafe { GetSystemPowerStatus(&mut sps) };
            ok != 0 && sps.ACLineStatus == 0
        }
    }
}
