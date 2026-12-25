//! Runtime monitor discovery (`EnumDisplayMonitors` + `EnumDisplayDevicesW`).

use crate::monitors::connection::{ConnectionQuery, DisplayTarget};
use crate::monitors::identity::{DiscoverySnapshot, MonitorDetails, RawDisplayOutput};

/// Where [`MonitorDiscovery::describe`] sends what it reads about one snapshot.
pub trait DetailsSink {
    /// Publishes details in the order of the snapshot, unless the snapshot is stale.
    fn publish(&mut self, details: Vec<MonitorDetails>);

    /// False once a newer observation replaced the snapshot. A slow read then has no use.
    fn is_current(&self) -> bool;

    /// WMI did not answer in full, or not for every monitor that has a live connection.
    fn wmi_incomplete(&self, gap: WmiGap);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WmiGap {
    /// Monitors with a live connection.
    pub expected: usize,
    pub matched: usize,
    /// Rows WMI returned, whichever monitor they name.
    pub rows: usize,
    /// `HRESULT` of the read, or of the first class, that failed.
    pub error: Option<i32>,
}

/// Abstraction over runtime display topology enumeration.
pub trait MonitorDiscovery: Send + Sync {
    /// Enumerates attached monitor device interfaces and physical monitor counts.
    fn enumerate(&self) -> Result<DiscoverySnapshot, u32>;

    /// Enumerates exact identities and retains the raw output and child list for restore.
    fn enumerate_for_restore(&self) -> Result<(DiscoverySnapshot, Vec<RawDisplayOutput>), u32>;

    /// Queries active connector mappings. It can pause briefly before a retry, so call it only
    /// from a worker or coordinator thread, never from the window thread.
    fn connection_targets(&self, query: ConnectionQuery<'_>) -> Result<Vec<DisplayTarget>, u32>;

    /// Reads the EDID Windows cached for a monitor interface, unvalidated. No DDC/CI traffic.
    fn cached_edid(&self, resource_id: &str) -> Option<Vec<u8>>;

    /// Reads display-only facts for each monitor of `snapshot`, in the same order, and publishes
    /// them once or more, each time complete with what is known by then. A fact that cannot be
    /// read is `None`; this never fails. Same threading rule as `connection_targets`.
    fn describe(&self, snapshot: &DiscoverySnapshot, sink: &mut dyn DetailsSink) {
        sink.publish(vec![MonitorDetails::default(); snapshot.monitors.len()]);
    }
}

/// Real Win32 monitor discovery adapter.
///
/// Uses `EnumDisplayMonitors`, `GetMonitorInfoW`, `EnumDisplayDevicesW` with
/// `EDD_GET_DEVICE_INTERFACE_NAME` (without filtering on `DISPLAY_DEVICE_ACTIVE`), and
/// `GetNumberOfPhysicalMonitorsFromHMONITOR`.
#[cfg(windows)]
pub mod win32 {
    use super::{DetailsSink, MonitorDiscovery, WmiGap};
    use crate::monitors::connection::{
        ConnectionQuery, DisplayTarget,
        win32::{cached_edid, device_instance_id, query_color_states, query_display_targets},
    };
    use crate::monitors::facts::{Attribution, MonitorFacts, win32 as readers, wmi_reading};
    use crate::monitors::identity::{
        DiscoverySnapshot, DisplayMode, MonitorDetails, RawDisplayOutput, RawMonitorDevice,
        resource_ids_equal,
    };
    use windows_sys::Win32::Devices::Display::GetNumberOfPhysicalMonitorsFromHMONITOR;
    use windows_sys::Win32::Foundation::{GetLastError, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplayMonitors,
        EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows_sys::core::BOOL;

    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;
    const MAX_CHILDREN_PER_OUTPUT: u32 = 64;

    /// Win32 runtime monitor discovery backend.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct Win32Discovery;

    impl MonitorDiscovery for Win32Discovery {
        fn enumerate(&self) -> Result<DiscoverySnapshot, u32> {
            enumerate_raw_outputs().map(DiscoverySnapshot::from_raw_outputs)
        }

        fn enumerate_for_restore(&self) -> Result<(DiscoverySnapshot, Vec<RawDisplayOutput>), u32> {
            let outputs = enumerate_raw_outputs()?;
            Ok((
                DiscoverySnapshot::from_raw_outputs(outputs.clone()),
                outputs,
            ))
        }

        fn connection_targets(
            &self,
            query: ConnectionQuery<'_>,
        ) -> Result<Vec<DisplayTarget>, u32> {
            query_display_targets(query)
        }

        fn cached_edid(&self, resource_id: &str) -> Option<Vec<u8>> {
            cached_edid(resource_id)
        }

        fn describe(&self, snapshot: &DiscoverySnapshot, sink: &mut dyn DetailsSink) {
            let read = || {
                let topology =
                    || query_display_targets(ConnectionQuery::Topology).unwrap_or_default();
                (
                    topology(),
                    readers::read_outputs(),
                    query_color_states(),
                    topology(),
                )
            };
            // The mapping must be the same around the reads for a fact to belong to a monitor. A
            // query that failed once gets a second chance; a real change brings a new observation.
            let mut reads = read();
            if reads.0.is_empty() || reads.0 != reads.3 {
                reads = read();
            }
            let (targets, outputs, colors, after) = reads;
            let adapters = adapter_names();
            let attributions: Vec<_> = snapshot
                .monitors
                .iter()
                .map(|monitor| Attribution::new(monitor, &targets, &after, cached_edid).ok())
                .collect();
            let mut details: Vec<_> = snapshot
                .monitors
                .iter()
                .zip(&attributions)
                .map(|(monitor, attribution)| {
                    let color = colors
                        .iter()
                        .find(|(resource_id, _)| {
                            resource_ids_equal(resource_id, &monitor.resource_id)
                        })
                        .map(|(_, color)| *color);
                    MonitorDetails {
                        monitor_name: targets
                            .iter()
                            .find(|target| {
                                resource_ids_equal(&target.resource_id, &monitor.resource_id)
                            })
                            .and_then(|target| target.monitor_name.clone()),
                        adapter_name: adapters
                            .iter()
                            .find(|(output, _)| output.eq_ignore_ascii_case(&monitor.display_name))
                            .map(|(_, adapter)| adapter.clone()),
                        desktop_mode: desktop_mode(&monitor.display_name),
                        facts: Some(
                            attribution
                                .as_ref()
                                .map_or_else(MonitorFacts::default, |attribution| {
                                    MonitorFacts::read(attribution, &outputs, color)
                                }),
                        ),
                    }
                })
                .collect();
            // WMI starts a provider process and can be slow, so the rest does not wait for it.
            sink.publish(details.clone());
            let expected = attributions.iter().flatten().count();
            if expected == 0 || !sink.is_current() {
                return;
            }
            let (readings, error) = match readers::read_wmi(&|| sink.is_current()) {
                Ok(answer) => (answer.readings, answer.incomplete),
                Err(error) => (Vec::new(), Some(error)),
            };
            if !sink.is_current() {
                return;
            }
            let mut matched = 0;
            for ((monitor, attribution), detail) in snapshot
                .monitors
                .iter()
                .zip(&attributions)
                .zip(&mut details)
            {
                let Some((attribution, facts)) = attribution.as_ref().zip(detail.facts.as_mut())
                else {
                    continue;
                };
                // Without a whole answer, what WMI said before still stands where it is silent now.
                facts.wmi_pending = error.is_some();
                if !readings.is_empty()
                    && let Some(device_id) = device_instance_id(&monitor.resource_id)
                    && let Some(reading) = wmi_reading(&readings, &device_id, monitor, attribution)
                {
                    facts.add_wmi(attribution, reading);
                    matched += 1;
                }
            }
            if matched < expected || error.is_some() {
                sink.wmi_incomplete(WmiGap {
                    expected,
                    matched,
                    rows: readings.len(),
                    error: error.map(|error| error.0),
                });
            }
            sink.publish(details);
        }
    }

    /// Maps each GDI output name (`\\.\DISPLAYn`) to the name of the adapter that drives it.
    fn adapter_names() -> Vec<(String, String)> {
        (0..MAX_CHILDREN_PER_OUTPUT)
            .map_while(|index| {
                // SAFETY: DISPLAY_DEVICEW is a plain Win32 struct where zeroed is valid.
                let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
                dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                // SAFETY: A null device name enumerates adapters; `dd.cb` is initialized.
                let ok = unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut dd, 0) };
                (ok != 0).then(|| {
                    (
                        utf16_z_to_string(&dd.DeviceName),
                        utf16_z_to_string(&dd.DeviceString).trim().to_owned(),
                    )
                })
            })
            .filter(|(_, adapter)| !adapter.is_empty())
            .collect()
    }

    fn desktop_mode(display_name: &str) -> Option<DisplayMode> {
        let name: Vec<u16> = display_name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: DEVMODEW is a plain Win32 struct where zeroed is valid.
        let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        // SAFETY: `name` is nul-terminated UTF-16 and `mode.dmSize` is initialized.
        let ok = unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) };
        // SAFETY: For display devices, Windows fills the position view of the union.
        let position = unsafe { mode.Anonymous1.Anonymous2.dmPosition };
        (ok != 0 && mode.dmPelsWidth != 0 && mode.dmPelsHeight != 0).then_some(DisplayMode {
            x: position.x,
            y: position.y,
            width: mode.dmPelsWidth,
            height: mode.dmPelsHeight,
            // 0 and 1 mean the hardware default rate.
            refresh_hz: (mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency),
            // SAFETY: For display devices, Windows fills the orientation in the same union view.
            // DMDO_90, DMDO_180 and DMDO_270 (1 to 3) turn the image counter-clockwise, which
            // keeps it upright on a monitor turned clockwise by the same angle.
            rotation: match unsafe { mode.Anonymous1.Anonymous2.dmDisplayOrientation } {
                1 => 90,
                2 => 180,
                3 => 270,
                _ => 0,
            },
        })
    }

    pub(crate) fn enumerate_raw_outputs() -> Result<Vec<RawDisplayOutput>, u32> {
        let (outputs, _) = enumerate_output_handles()?;
        Ok(outputs.into_iter().map(|(_, output)| output).collect())
    }

    /// Keeps each output paired with the HMONITOR that was actually enumerated.
    pub(crate) fn enumerate_output_handles()
    -> Result<(Vec<(HMONITOR, RawDisplayOutput)>, bool), u32> {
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
        let mut complete = true;
        for hmon in hmons {
            // SAFETY: MONITORINFOEXW is a plain Win32 struct where zeroed initialization is valid.
            let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `mi.monitorInfo` is the first field of `MONITORINFOEXW` and `cbSize` is set
            // to `size_of::<MONITORINFOEXW>()`.
            let got_info = unsafe { GetMonitorInfoW(hmon, std::ptr::addr_of_mut!(mi.monitorInfo)) };
            if got_info == 0 {
                complete = false;
                continue;
            }

            let display_name = utf16_z_to_string(&mi.szDevice);
            let (devices, children_complete) = enumerate_children(|index| {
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
                    return None;
                }
                // Intentionally do NOT filter on DISPLAY_DEVICE_ACTIVE: a monitor turned off over
                // DDC/CI may lose active status and must still be discovered to turn back on.
                Some(RawMonitorDevice {
                    device_interface_id: utf16_z_to_string(&dd.DeviceID),
                    state_flags: dd.StateFlags,
                })
            });
            complete &= children_complete;

            let mut physical_monitor_count: u32 = 0;
            // SAFETY: `hmon` is a valid HMONITOR and `physical_monitor_count` is a valid out-ptr.
            let ok_phys = unsafe {
                GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut physical_monitor_count)
            };
            if ok_phys == 0 {
                physical_monitor_count = 0;
            }

            outputs.push((
                hmon,
                RawDisplayOutput {
                    display_name,
                    physical_monitor_count,
                    devices,
                },
            ));
        }

        Ok((outputs, complete))
    }

    fn enumerate_children(
        read_child: impl FnMut(u32) -> Option<RawMonitorDevice>,
    ) -> (Vec<RawMonitorDevice>, bool) {
        let devices: Vec<_> = (0..MAX_CHILDREN_PER_OUTPUT).map_while(read_child).collect();
        let complete = devices.len() < MAX_CHILDREN_PER_OUTPUT as usize;
        (devices, complete)
    }

    #[test]
    fn child_enumeration_stops_at_failure_or_the_cap() {
        for (failure_index, calls, complete) in [(Some(2), 3, true), (None, 64, false)] {
            let mut actual_calls = 0;
            let (devices, actual_complete) = enumerate_children(|index| {
                actual_calls += 1;
                (Some(index) != failure_index).then(|| RawMonitorDevice {
                    device_interface_id: format!("DISPLAY#ABC1234#{index}"),
                    state_flags: 0,
                })
            });
            assert_eq!(actual_calls, calls);
            assert_eq!(devices.len(), if complete { calls - 1 } else { calls });
            assert_eq!(actual_complete, complete);
        }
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
    use super::{DetailsSink, MonitorDiscovery};
    use crate::monitors::connection::{ConnectionQuery, DisplayTarget};
    use crate::monitors::identity::{
        DiscoveredMonitor, DiscoverySnapshot, MonitorDetails, RawDisplayOutput, RawMonitorDevice,
        extract_edid_model_id,
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// Test hook that replaces `describe`, e.g. to block it on a barrier.
    pub type DescribeHook = Arc<dyn Fn(&DiscoverySnapshot, &mut dyn DetailsSink) + Send + Sync>;

    #[derive(Clone, Default)]
    struct DescribeHolder(Arc<Mutex<Option<DescribeHook>>>);

    impl std::fmt::Debug for DescribeHolder {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("DescribeHolder")
        }
    }

    /// Controllable mock `MonitorDiscovery` backend.
    #[derive(Debug, Clone)]
    pub struct FakeDiscovery {
        topology: Arc<Mutex<(DiscoverySnapshot, Vec<RawDisplayOutput>)>>,
        connection_targets: Arc<Mutex<Vec<DisplayTarget>>>,
        edids: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        enumerate_error: Arc<Mutex<Option<u32>>>,
        describe_hook: DescribeHolder,
    }

    impl FakeDiscovery {
        /// Creates a `FakeDiscovery` seeded with `snapshot`.
        pub fn new(snapshot: DiscoverySnapshot) -> Self {
            Self {
                topology: Arc::new(Mutex::new((DiscoverySnapshot::default(), Vec::new()))),
                connection_targets: Arc::default(),
                edids: Arc::default(),
                enumerate_error: Arc::default(),
                describe_hook: DescribeHolder::default(),
            }
            .with_snapshot(snapshot)
        }

        fn with_snapshot(self, snapshot: DiscoverySnapshot) -> Self {
            self.set_snapshot(snapshot);
            self
        }

        /// Replaces the current topology snapshot (e.g., to simulate HPD unplug or reconnect).
        pub fn set_snapshot(&self, snapshot: DiscoverySnapshot) {
            let outputs = snapshot
                .monitors
                .iter()
                .map(|monitor| RawDisplayOutput {
                    display_name: monitor.display_name.clone(),
                    physical_monitor_count: monitor.physical_monitor_count,
                    devices: vec![RawMonitorDevice {
                        device_interface_id: monitor.resource_id.clone(),
                        state_flags: monitor.state_flags,
                    }],
                })
                .chain(snapshot.ambiguous.iter().map(|output| {
                    RawDisplayOutput {
                        display_name: output.display_name.clone(),
                        physical_monitor_count: output.physical_monitor_count,
                        devices: output
                            .interface_ids
                            .iter()
                            .map(|id| RawMonitorDevice {
                                device_interface_id: id.clone(),
                                state_flags: 0,
                            })
                            .collect(),
                    }
                }))
                .collect();
            *self.topology.lock().unwrap_or_else(|p| p.into_inner()) = (snapshot, outputs);
        }

        /// Seeds discovery with all raw outputs, including zero-count outputs and inactive children.
        pub fn set_outputs(&self, outputs: Vec<RawDisplayOutput>) {
            let snapshot = DiscoverySnapshot::from_raw_outputs(outputs.clone());
            *self.topology.lock().unwrap_or_else(|p| p.into_inner()) = (snapshot, outputs);
        }

        pub fn set_connection_targets(&self, targets: Vec<DisplayTarget>) {
            *self
                .connection_targets
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = targets;
        }

        /// Sets the EDID read for each monitor interface; the others have none.
        pub fn set_edids(&self, edids: HashMap<String, Vec<u8>>) {
            *self.edids.lock().unwrap() = edids;
        }

        pub fn set_describe_hook(&self, hook: Option<DescribeHook>) {
            *self.describe_hook.0.lock().unwrap() = hook;
        }

        pub fn set_enumerate_error(&self, error: Option<u32>) {
            *self.enumerate_error.lock().unwrap() = error;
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
        fn cached_edid(&self, resource_id: &str) -> Option<Vec<u8>> {
            self.edids.lock().unwrap().get(resource_id).cloned()
        }

        fn describe(&self, snapshot: &DiscoverySnapshot, sink: &mut dyn DetailsSink) {
            let hook = self.describe_hook.0.lock().unwrap().clone();
            match hook {
                Some(hook) => hook(snapshot, sink),
                None => sink.publish(vec![MonitorDetails::default(); snapshot.monitors.len()]),
            }
        }

        fn enumerate(&self) -> Result<DiscoverySnapshot, u32> {
            if let Some(code) = *self.enumerate_error.lock().unwrap() {
                return Err(code);
            }
            Ok(self
                .topology
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .0
                .clone())
        }

        fn enumerate_for_restore(&self) -> Result<(DiscoverySnapshot, Vec<RawDisplayOutput>), u32> {
            Ok(self
                .topology
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone())
        }

        fn connection_targets(
            &self,
            _query: ConnectionQuery<'_>,
        ) -> Result<Vec<DisplayTarget>, u32> {
            Ok(self
                .connection_targets
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone())
        }
    }
}
