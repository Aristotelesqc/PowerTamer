use powertamer_contracts::windows_pipe::PipeTarget;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetPropW, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, SetPropW,
    ShowWindow,
};

pub(crate) enum AcquireResult {
    Owner(InstanceLock),
    AlreadyRunning,
}

pub(crate) struct InstanceLock {
    mutex: usize,
    prop_name: Vec<u16>,
    registered_hwnd: Option<usize>,
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if let Some(hwnd) = self.registered_hwnd {
            // SAFETY: Best-effort cleanup; ignore if the window is already torn down.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::RemovePropW(
                    hwnd as HWND,
                    self.prop_name.as_ptr(),
                )
            };
        }
        if self.mutex != 0 {
            // SAFETY: `mutex` was created by `CreateMutexW`.
            unsafe { CloseHandle(self.mutex as HANDLE) };
        }
    }
}

impl InstanceLock {
    pub(crate) fn register_window(&mut self, hwnd: HWND) {
        // SAFETY: `hwnd` is a valid live window owned by this process and `prop_name` is
        // nul-terminated UTF-16.
        if unsafe { SetPropW(hwnd, self.prop_name.as_ptr(), 1usize as HANDLE) } != 0 {
            self.registered_hwnd = Some(hwnd as usize);
        }
    }
}

pub(crate) fn instance_key(
    target: &PipeTarget,
    session: Option<u32>,
) -> Result<String, &'static str> {
    match target {
        PipeTarget::Real => {
            let suffix = session.map_or_else(|| "unknown".into(), |id| id.to_string());
            Ok(format!("PowerTamer.UI.Real.s{suffix}"))
        }
        #[cfg(powertamer_mock)]
        PipeTarget::Mock(tag, profile) => {
            let session = session.ok_or("UI_SESSION_ID_UNAVAILABLE")?;
            Ok(format!(
                "PowerTamer.UI.Mock.s{session}.{}.{}",
                tag.as_str(),
                profile.as_str()
            ))
        }
        #[cfg(not(powertamer_mock))]
        PipeTarget::Mock(..) => Err("UI_UNEXPECTED_ARGUMENT"),
    }
}

pub(crate) fn acquire(key: &str) -> Result<AcquireResult, &'static str> {
    let mutex_name: Vec<u16> = OsStr::new(&format!("Local\\{key}.Mutex"))
        .encode_wide()
        .chain([0])
        .collect();
    let prop_name: Vec<u16> = OsStr::new(&format!("{key}.Hwnd"))
        .encode_wide()
        .chain([0])
        .collect();

    // SAFETY: `mutex_name` is nul-terminated UTF-16.
    let handle = unsafe { CreateMutexW(null(), 0, mutex_name.as_ptr()) };
    if handle.is_null() {
        return Err("UI_SINGLE_INSTANCE_FAILED");
    }
    // SAFETY: `GetLastError` checks whether the mutex already existed in this session.
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if !already_exists {
        return Ok(AcquireResult::Owner(InstanceLock {
            mutex: handle as usize,
            prop_name,
            registered_hwnd: None,
        }));
    }

    // SAFETY: Another instance owns the target mutex; release our handle before focusing it.
    unsafe { CloseHandle(handle) };
    focus_existing_window(&prop_name);
    Ok(AcquireResult::AlreadyRunning)
}

fn focus_existing_window(prop_name: &[u16]) {
    // The owner may still be registering its window or waiting for the frontend to mount.
    for attempt in 0..10 {
        let mut target: HWND = null_mut();
        let mut search = SearchState {
            prop_name: prop_name.as_ptr(),
            found: &mut target,
        };
        // SAFETY: `enum_proc` reads `SearchState` synchronously during `EnumWindows`.
        unsafe {
            EnumWindows(Some(enum_proc), (&raw mut search) as LPARAM);
        }
        if !target.is_null() {
            // SAFETY: `target` is a live top-level window found by `EnumWindows`.
            unsafe {
                if IsWindowVisible(target) == 0 {
                    continue;
                }
                if IsIconic(target) != 0 {
                    ShowWindow(target, SW_RESTORE);
                }
                SetForegroundWindow(target);
            }
            return;
        }
        if attempt < 9 {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct SearchState {
    prop_name: *const u16,
    found: *mut HWND,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    let state = unsafe { &mut *(lparam as *mut SearchState) };
    // SAFETY: `state.prop_name` is a valid nul-terminated UTF-16 string throughout `EnumWindows`.
    let marker = unsafe { GetPropW(hwnd, state.prop_name) };
    // SAFETY: `hwnd` is the current enumeration candidate. Startup shows its own window.
    if !marker.is_null() && unsafe { IsWindowVisible(hwnd) } != 0 {
        // SAFETY: `state.found` points to caller stack `HWND`.
        unsafe { *state.found = hwnd };
        return 0;
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(powertamer_mock)]
    use powertamer_contracts::windows_pipe::{MockPipeTag, MockProfile};

    #[test]
    fn instance_keys_keep_real_and_mock_targets_isolated() {
        let real = instance_key(&PipeTarget::Real, Some(7)).unwrap();
        assert_eq!(real, "PowerTamer.UI.Real.s7");
        assert_ne!(real, instance_key(&PipeTarget::Real, Some(8)).unwrap());

        #[cfg(powertamer_mock)]
        {
            let tag_def = MockPipeTag::default();
            let tag_alt = MockPipeTag::parse("alt").unwrap();
            let mock_conf = instance_key(
                &PipeTarget::Mock(tag_def.clone(), MockProfile::Conformance),
                Some(7),
            )
            .unwrap();
            let mock_exp = instance_key(
                &PipeTarget::Mock(tag_def, MockProfile::Exploratory),
                Some(7),
            )
            .unwrap();
            let mock_alt = instance_key(
                &PipeTarget::Mock(tag_alt, MockProfile::Conformance),
                Some(7),
            )
            .unwrap();
            assert_ne!(real, mock_conf);
            assert_ne!(mock_conf, mock_exp);
            assert_ne!(mock_conf, mock_alt);
            assert_eq!(
                instance_key(
                    &PipeTarget::Mock(MockPipeTag::default(), MockProfile::Conformance),
                    None
                ),
                Err("UI_SESSION_ID_UNAVAILABLE")
            );
        }
    }
}
