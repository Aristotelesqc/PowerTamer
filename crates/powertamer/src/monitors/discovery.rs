//! Runtime monitor discovery (`EnumDisplayMonitors` + `EnumDisplayDevicesW`).

use crate::monitors::identity::DiscoverySnapshot;

/// Abstraction over runtime display topology enumeration.
pub trait MonitorDiscovery: Send + Sync {
    /// Enumerates attached monitor device interfaces and physical monitor counts.
    fn enumerate(&self) -> Result<DiscoverySnapshot, u32>;
}

/// Real Win32 monitor discovery adapter.
///
/// Uses `EnumDisplayMonitors`, `GetMonitorInfoW`, `EnumDisplayDevicesW` with
/// `EDD_GET_DEVICE_INTERFACE_NAME` (without filtering on `DISPLAY_DEVICE_ACTIVE`), and
/// `GetNumberOfPhysicalMonitorsFromHMONITOR`.
#[cfg(windows)]
pub mod win32 {
    use super::MonitorDiscovery;
    use crate::monitors::identity::{DiscoverySnapshot, RawDisplayOutput, RawMonitorDevice};
    use windows_sys::Win32::Devices::Display::GetNumberOfPhysicalMonitorsFromHMONITOR;
    use windows_sys::Win32::Foundation::{GetLastError, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
        MONITORINFOEXW,
    };
    use windows_sys::core::BOOL;

    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;
    const MAX_MONITORS_PER_OUTPUT: u32 = 32;

    /// Win32 runtime monitor discovery backend.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct Win32Discovery;

    impl MonitorDiscovery for Win32Discovery {
        fn enumerate(&self) -> Result<DiscoverySnapshot, u32> {
            enumerate_raw_outputs().map(DiscoverySnapshot::from_raw_outputs)
        }
    }

    pub(crate) fn enumerate_raw_outputs() -> Result<Vec<RawDisplayOutput>, u32> {
        let mut hmons: Vec<HMONITOR> = Vec::new();
        let vec_ptr = (&raw mut hmons) as LPARAM;
        // SAFETY: `enum_monitors_proc` expects `LPARAM` to point to a valid `Vec<HMONITOR>`
        // for the synchronous duration of `EnumDisplayMonitors`.
        let ok = unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_monitors_proc),
                vec_ptr,
            )
        };
        if ok == 0 {
            // SAFETY: GetLastError has no preconditions.
            return Err(unsafe { GetLastError() });
        }

        let mut outputs = Vec::with_capacity(hmons.len());
        for hmon in hmons {
            // SAFETY: MONITORINFOEXW is a plain Win32 struct where zeroed initialization is valid.
            let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `mi.monitorInfo` is the first field of `MONITORINFOEXW` and `cbSize` is set
            // to `size_of::<MONITORINFOEXW>()`.
            let got_info = unsafe { GetMonitorInfoW(hmon, std::ptr::addr_of_mut!(mi.monitorInfo)) };
            if got_info == 0 {
                continue;
            }

            let display_name = utf16_z_to_string(&mi.szDevice);
            let mut devices = Vec::new();

            for index in 0..MAX_MONITORS_PER_OUTPUT {
                // SAFETY: DISPLAY_DEVICEW is a plain Win32 struct where zeroed is valid.
                let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
                dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                // SAFETY: `mi.szDevice` is nul-terminated UTF-16 and `dd.cb` is initialized.
                let ok_dev = unsafe {
                    EnumDisplayDevicesW(
                        mi.szDevice.as_ptr(),
                        index,
                        &mut dd,
                        EDD_GET_DEVICE_INTERFACE_NAME,
                    )
                };
                if ok_dev == 0 {
                    break;
                }
                // Intentionally do NOT filter on DISPLAY_DEVICE_ACTIVE: a monitor turned off over
                // DDC/CI may lose active status and must still be discovered to turn back on.
                let device_interface_id = utf16_z_to_string(&dd.DeviceID);
                if !device_interface_id.is_empty() {
                    devices.push(RawMonitorDevice {
                        device_interface_id,
                        state_flags: dd.StateFlags,
                    });
                }
            }

            let mut physical_monitor_count: u32 = 0;
            // SAFETY: `hmon` is a valid HMONITOR and `physical_monitor_count` is a valid out-ptr.
            let ok_phys = unsafe {
                GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut physical_monitor_count)
            };
            if ok_phys == 0 {
                physical_monitor_count = 0;
            }

            outputs.push(RawDisplayOutput {
                display_name,
                physical_monitor_count,
                devices,
            });
        }

        Ok(outputs)
    }

    unsafe extern "system" fn enum_monitors_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        if data != 0 && !hmon.is_null() {
            // SAFETY: `data` points to the caller's live `Vec<HMONITOR>` during EnumDisplayMonitors.
            let list = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
            list.push(hmon);
        }
        TRUE
    }

    pub(crate) fn utf16_z_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }
}

/// Deterministic in-memory discovery fake for failure-injection tests.
#[cfg(test)]
pub mod test_support {
    use super::MonitorDiscovery;
    use crate::monitors::identity::{DiscoveredMonitor, DiscoverySnapshot, extract_edid_model_id};
    use std::sync::{Arc, Mutex};

    /// Controllable mock `MonitorDiscovery` backend.
    #[derive(Debug, Clone)]
    pub struct FakeDiscovery {
        snapshot: Arc<Mutex<DiscoverySnapshot>>,
    }

    impl FakeDiscovery {
        /// Creates a `FakeDiscovery` seeded with `snapshot`.
        pub fn new(snapshot: DiscoverySnapshot) -> Self {
            Self {
                snapshot: Arc::new(Mutex::new(snapshot)),
            }
        }

        /// Replaces the current topology snapshot (e.g., to simulate HPD unplug or reconnect).
        pub fn set_snapshot(&self, snapshot: DiscoverySnapshot) {
            *self.snapshot.lock().unwrap_or_else(|p| p.into_inner()) = snapshot;
        }

        /// Convenience helper to construct a single-monitor `DiscoveredMonitor`.
        pub fn make_monitor(display_name: &str, resource_id: &str) -> DiscoveredMonitor {
            DiscoveredMonitor {
                display_name: display_name.to_string(),
                resource_id: resource_id.to_string(),
                edid_model_id: extract_edid_model_id(resource_id),
                state_flags: 1,
                physical_monitor_count: 1,
            }
        }
    }

    impl MonitorDiscovery for FakeDiscovery {
        fn enumerate(&self) -> Result<DiscoverySnapshot, u32> {
            Ok(self
                .snapshot
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone())
        }
    }
}
