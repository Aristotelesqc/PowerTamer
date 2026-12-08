//! DDC/CI VCP read/write abstraction and Win32 Dxva2 backend.

use crate::monitors::connection::{
    ConnectionEvidence, ConnectorCandidate, DisplayTarget, find_connector_candidate,
};
use crate::monitors::identity::{DiscoverySnapshot, MonitorPresence, RawDisplayOutput};

/// Error returned by a DDC/CI read or write attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DdcError {
    DeviceNotFound,
    AmbiguousIdentity,
    ConnectorRejected(&'static str),
    ApiError { op: &'static str, code: u32 },
}

impl DdcError {
    /// Returns a snake_case diagnostic identifier for structured logging.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::DeviceNotFound => "device_not_found",
            Self::AmbiguousIdentity => "ambiguous_identity",
            Self::ConnectorRejected(reason) => reason,
            Self::ApiError { .. } => "win32_api_error",
        }
    }

    /// Returns the underlying Win32 error code when available (`0` otherwise).
    pub const fn error_code(&self) -> u32 {
        match self {
            Self::ApiError { code, .. } => *code,
            Self::DeviceNotFound | Self::AmbiguousIdentity | Self::ConnectorRejected(_) => 0,
        }
    }
}

/// Hardware abstraction for DDC/CI VCP operations keyed by `resource_id`.
pub trait DdcBackend: Send + Sync {
    /// Reads the current value of `vcp_code` from the monitor identified by `resource_id`.
    fn get_vcp(&self, resource_id: &str, vcp_code: u8) -> Result<u32, DdcError>;

    /// Writes `value` to `vcp_code` on the monitor identified by `resource_id`.
    fn set_vcp(&self, resource_id: &str, vcp_code: u8, value: u32) -> Result<(), DdcError>;

    /// Opens the exact physical target for an owned restore.
    fn open_restore_exact(
        &self,
        resource_id: &str,
    ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError>;

    /// Opens a separately validated, single physical target for an owned restore.
    fn open_restore_connector(
        &self,
        resource_id: &str,
        evidence: &ConnectionEvidence,
        candidate: &ConnectorCandidate,
    ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError>;
}

fn revalidate_connector<'a>(
    resource_id: &str,
    evidence: &ConnectionEvidence,
    candidate: &ConnectorCandidate,
    outputs: impl IntoIterator<Item = &'a RawDisplayOutput> + Clone,
    targets: &[DisplayTarget],
) -> Result<(), DdcError> {
    let snapshot =
        DiscoverySnapshot::from_raw_outputs(outputs.clone().into_iter().cloned().collect());
    if snapshot.find_monitor(resource_id) != MonitorPresence::Missing {
        return Err(DdcError::ConnectorRejected("exact_identity_reappeared"));
    }
    let current = find_connector_candidate(outputs, targets, evidence)
        .map_err(DdcError::ConnectorRejected)?;
    if !candidate.matches_at_open(&current) {
        return Err(DdcError::ConnectorRejected("connector_changed"));
    }
    Ok(())
}

/// A physical handle for an On write and any fallback verification reads.
pub trait RestoreMonitor {
    fn wake(&self) -> Result<(), DdcError>;
    fn read_power(&self) -> Result<u32, DdcError>;
}

/// Real Win32 Dxva2 DDC/CI backend.
#[cfg(windows)]
pub mod win32 {
    use super::{DdcBackend, DdcError, RestoreMonitor, revalidate_connector};
    use crate::monitors::connection::{
        ConnectionEvidence, ConnectionQuery, ConnectorCandidate, win32::query_display_targets,
    };
    use crate::monitors::discovery::win32::{
        enumerate_output_handles, enumerate_raw_outputs, utf16_z_to_string,
    };
    use crate::monitors::identity::{DiscoverySnapshot, MonitorPresence, resource_ids_equal};
    use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};
    use windows_sys::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, PHYSICAL_MONITOR,
        SetVCPFeature,
    };
    use windows_sys::Win32::Foundation::{GetLastError, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
        MONITORINFOEXW,
    };
    use windows_sys::core::BOOL;

    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;
    const MAX_MONITORS_PER_OUTPUT: u32 = 32;

    /// Win32 Dxva2 implementation of [`DdcBackend`].
    #[derive(Debug, Default, Clone, Copy)]
    pub struct Win32DdcBackend;

    struct PhysicalMonitorsGuard {
        monitors: Vec<PHYSICAL_MONITOR>,
    }

    impl Drop for PhysicalMonitorsGuard {
        fn drop(&mut self) {
            if !self.monitors.is_empty() {
                let count = u32::try_from(self.monitors.len()).unwrap_or(0);
                // SAFETY: `monitors` was populated by GetPhysicalMonitorsFromHMONITOR with `count`
                // handles and is destroyed once here.
                let ok = unsafe { DestroyPhysicalMonitors(count, self.monitors.as_mut_ptr()) };
                if ok == 0 {
                    // SAFETY: GetLastError has no preconditions.
                    let _err = unsafe { GetLastError() };
                }
            }
        }
    }

    impl DdcBackend for Win32DdcBackend {
        fn get_vcp(&self, resource_id: &str, vcp_code: u8) -> Result<u32, DdcError> {
            open_physical_monitor(resource_id)?.read(vcp_code)
        }

        fn set_vcp(&self, resource_id: &str, vcp_code: u8, value: u32) -> Result<(), DdcError> {
            open_physical_monitor(resource_id)?.write(vcp_code, value)
        }

        fn open_restore_exact(
            &self,
            resource_id: &str,
        ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError> {
            Ok(Box::new(open_physical_monitor(resource_id)?))
        }

        fn open_restore_connector(
            &self,
            resource_id: &str,
            evidence: &ConnectionEvidence,
            candidate: &ConnectorCandidate,
        ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError> {
            let targets =
                query_display_targets(ConnectionQuery::Connector(evidence)).map_err(|code| {
                    DdcError::ApiError {
                        op: "QueryDisplayConfig",
                        code,
                    }
                })?;
            let (outputs, complete) =
                enumerate_output_handles().map_err(|code| DdcError::ApiError {
                    op: "EnumDisplayMonitors",
                    code,
                })?;
            if !complete {
                return Err(DdcError::AmbiguousIdentity);
            }
            revalidate_connector(
                resource_id,
                evidence,
                candidate,
                outputs.iter().map(|(_, output)| output),
                &targets,
            )?;
            // The fresh CCD and GDI snapshots agree on one output and child.
            let (hmon, _) = outputs
                .into_iter()
                .find(|(_, output)| {
                    output
                        .display_name
                        .eq_ignore_ascii_case(&candidate.display_name)
                        && output.devices.iter().any(|child| {
                            resource_ids_equal(&child.device_interface_id, &candidate.resource_id)
                        })
                })
                .ok_or(DdcError::DeviceNotFound)?;
            Ok(Box::new(open_hmonitor(hmon)?))
        }
    }

    impl RestoreMonitor for PhysicalMonitorsGuard {
        fn wake(&self) -> Result<(), DdcError> {
            self.write(VCP_POWER_MODE, VCP_POWER_ON)
        }

        fn read_power(&self) -> Result<u32, DdcError> {
            self.read(VCP_POWER_MODE)
        }
    }

    impl PhysicalMonitorsGuard {
        fn read(&self, vcp_code: u8) -> Result<u32, DdcError> {
            let mut current: u32 = 0;
            let mut max_val: u32 = 0;
            // SAFETY: `self.monitors[0].hPhysicalMonitor` is a valid physical monitor handle;
            // `current` and `max_val` are valid out-pointers.
            let ok = unsafe {
                GetVCPFeatureAndVCPFeatureReply(
                    self.monitors[0].hPhysicalMonitor,
                    vcp_code,
                    std::ptr::null_mut(),
                    &mut current,
                    &mut max_val,
                )
            };
            if ok == 0 {
                // SAFETY: GetLastError has no preconditions.
                let code = unsafe { GetLastError() };
                return Err(DdcError::ApiError {
                    op: "GetVCPFeatureAndVCPFeatureReply",
                    code,
                });
            }
            Ok(current)
        }

        fn write(&self, vcp_code: u8, value: u32) -> Result<(), DdcError> {
            // SAFETY: `self.monitors[0].hPhysicalMonitor` is a valid physical monitor handle.
            let ok = unsafe { SetVCPFeature(self.monitors[0].hPhysicalMonitor, vcp_code, value) };
            if ok == 0 {
                // SAFETY: GetLastError has no preconditions.
                let code = unsafe { GetLastError() };
                return Err(DdcError::ApiError {
                    op: "SetVCPFeature",
                    code,
                });
            }
            Ok(())
        }
    }

    fn open_physical_monitor(resource_id: &str) -> Result<PhysicalMonitorsGuard, DdcError> {
        let raw = enumerate_raw_outputs().map_err(|code| DdcError::ApiError {
            op: "EnumDisplayMonitors",
            code,
        })?;
        let snapshot = DiscoverySnapshot::from_raw_outputs(raw);
        let target = match snapshot.find_monitor(resource_id) {
            MonitorPresence::Present(mon) => mon,
            MonitorPresence::Ambiguous => return Err(DdcError::AmbiguousIdentity),
            MonitorPresence::Missing => return Err(DdcError::DeviceNotFound),
        };

        let hmon = find_hmonitor_for_display_name(&target.display_name, &target.resource_id)?;
        open_hmonitor(hmon)
    }

    fn open_hmonitor(hmon: HMONITOR) -> Result<PhysicalMonitorsGuard, DdcError> {
        let mut physical_count: u32 = 0;
        // SAFETY: `hmon` is a valid HMONITOR and `physical_count` is a valid out-pointer.
        let ok_count =
            unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut physical_count) };
        if ok_count == 0 {
            // SAFETY: GetLastError has no preconditions.
            let code = unsafe { GetLastError() };
            return Err(DdcError::ApiError {
                op: "GetNumberOfPhysicalMonitorsFromHMONITOR",
                code,
            });
        }
        if physical_count == 0 {
            return Err(DdcError::DeviceNotFound);
        }
        if physical_count != 1 {
            return Err(DdcError::AmbiguousIdentity);
        }

        // SAFETY: PHYSICAL_MONITOR is a plain Win32 struct where zeroed initialization is valid.
        let mut arr = vec![unsafe { std::mem::zeroed::<PHYSICAL_MONITOR>() }];
        // SAFETY: `hmon` is valid and verified to have `physical_count == 1`.
        let ok = unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, 1, arr.as_mut_ptr()) };
        if ok == 0 {
            // SAFETY: GetLastError has no preconditions.
            let code = unsafe { GetLastError() };
            return Err(DdcError::ApiError {
                op: "GetPhysicalMonitorsFromHMONITOR",
                code,
            });
        }
        Ok(PhysicalMonitorsGuard { monitors: arr })
    }

    fn find_hmonitor_for_display_name(
        display_name: &str,
        resource_id: &str,
    ) -> Result<HMONITOR, DdcError> {
        let mut hmons: Vec<HMONITOR> = Vec::new();
        let vec_ptr = (&raw mut hmons) as LPARAM;
        // SAFETY: `enum_proc` expects `LPARAM` to point to a live `Vec<HMONITOR>`.
        let ok = unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_proc),
                vec_ptr,
            )
        };
        if ok == 0 {
            // SAFETY: GetLastError has no preconditions.
            let code = unsafe { GetLastError() };
            return Err(DdcError::ApiError {
                op: "EnumDisplayMonitors",
                code,
            });
        }

        for hmon in hmons {
            // SAFETY: MONITORINFOEXW is a plain C struct where zeroed is valid.
            let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `mi.monitorInfo` is at offset 0 of `MONITORINFOEXW`.
            if unsafe { GetMonitorInfoW(hmon, std::ptr::addr_of_mut!(mi.monitorInfo)) } == 0 {
                continue;
            }
            if !utf16_z_to_string(&mi.szDevice).eq_ignore_ascii_case(display_name) {
                continue;
            }
            for index in 0..MAX_MONITORS_PER_OUTPUT {
                // SAFETY: DISPLAY_DEVICEW is a plain C struct where zeroed is valid.
                let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
                dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                // SAFETY: `mi.szDevice` is nul-terminated UTF-16.
                let got_dev = unsafe {
                    EnumDisplayDevicesW(
                        mi.szDevice.as_ptr(),
                        index,
                        &mut dd,
                        EDD_GET_DEVICE_INTERFACE_NAME,
                    )
                };
                if got_dev == 0 {
                    break;
                }
                if utf16_z_to_string(&dd.DeviceID).eq_ignore_ascii_case(resource_id) {
                    return Ok(hmon);
                }
            }
        }
        Err(DdcError::DeviceNotFound)
    }

    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        if data != 0 && !hmon.is_null() {
            // SAFETY: `data` points to caller's live `Vec<HMONITOR>` during EnumDisplayMonitors.
            let list = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
            list.push(hmon);
        }
        TRUE
    }
}

/// Deterministic mock DDC backend supporting blocking hooks and failure injection.
#[cfg(test)]
pub mod test_support {
    use super::{DdcBackend, DdcError, RestoreMonitor, revalidate_connector};
    use crate::monitors::connection::{ConnectionEvidence, ConnectionQuery, ConnectorCandidate};
    use crate::monitors::discovery::{MonitorDiscovery, test_support::FakeDiscovery};
    use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};

    type OnWriteHook = Arc<dyn Fn(&str, u32) + Send + Sync>;

    /// Per-monitor programmable behavior in [`FakeDdcBackend`].
    #[derive(Debug, Clone)]
    pub struct FakeMonitorBehavior {
        pub vcp_0xd6: u32,
        pub next_read_result: Option<Result<u32, DdcError>>,
        pub read_result_override: Option<Result<u32, DdcError>>,
        pub scripted_reads: VecDeque<Result<u32, DdcError>>,
        pub write_error: Option<DdcError>,
        pub post_write_readback_override: Option<Result<u32, DdcError>>,
        pub missing: bool,
        pub map_5_to_4_on_write: bool,
        pub write_delay_ms: u64,
    }

    impl Default for FakeMonitorBehavior {
        fn default() -> Self {
            Self {
                vcp_0xd6: VCP_POWER_ON,
                next_read_result: None,
                read_result_override: None,
                scripted_reads: VecDeque::new(),
                write_error: None,
                post_write_readback_override: None,
                missing: false,
                map_5_to_4_on_write: false,
                write_delay_ms: 0,
            }
        }
    }

    /// Recorded DDC operation for test assertions.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct DdcCallRecord {
        pub kind: &'static str,
        pub resource_id: String,
        pub vcp_code: u8,
        pub value: Option<u32>,
    }

    struct BlockGate {
        blocked: bool,
        entered: bool,
    }

    type BlockGatePair = Arc<(Mutex<BlockGate>, Condvar)>;
    type BlockGateMap = Arc<Mutex<HashMap<String, BlockGatePair>>>;
    type ConnectorOpenHook = Arc<dyn Fn() + Send + Sync>;
    type ReadHook = Box<dyn FnOnce() + Send>;

    /// Controllable mock `DdcBackend`.
    #[derive(Clone)]
    pub struct FakeDdcBackend {
        monitors: Arc<Mutex<HashMap<String, FakeMonitorBehavior>>>,
        calls: Arc<Mutex<Vec<DdcCallRecord>>>,
        in_flight: Arc<AtomicUsize>,
        max_concurrent_observed: Arc<AtomicUsize>,
        block_gates: BlockGateMap,
        on_write: Arc<Mutex<Option<OnWriteHook>>>,
        connector_discovery: Arc<Mutex<Option<FakeDiscovery>>>,
        before_connector_open: Arc<Mutex<Option<ConnectorOpenHook>>>,
        before_next_read: Arc<Mutex<Option<ReadHook>>>,
    }

    impl FakeDdcBackend {
        /// Creates an empty `FakeDdcBackend`.
        pub fn new() -> Self {
            Self {
                monitors: Arc::new(Mutex::new(HashMap::new())),
                calls: Arc::new(Mutex::new(Vec::new())),
                in_flight: Arc::new(AtomicUsize::new(0)),
                max_concurrent_observed: Arc::new(AtomicUsize::new(0)),
                block_gates: Arc::new(Mutex::new(HashMap::new())),
                on_write: Arc::new(Mutex::new(None)),
                connector_discovery: Arc::default(),
                before_connector_open: Arc::default(),
                before_next_read: Arc::default(),
            }
        }

        fn key(resource_id: &str) -> String {
            resource_id.to_ascii_uppercase()
        }

        /// Inserts or updates mock state for `resource_id`.
        pub fn set_monitor(&self, resource_id: &str, behavior: FakeMonitorBehavior) {
            self.monitors
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(Self::key(resource_id), behavior);
        }

        /// Reads the simulated VCP `0xD6` value directly without logging a DDC call.
        pub fn current_vcp_0xd6(&self, resource_id: &str) -> Option<u32> {
            self.monitors
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Self::key(resource_id))
                .map(|m| m.vcp_0xd6)
        }

        /// Returns all recorded DDC calls in order.
        pub fn calls(&self) -> Vec<DdcCallRecord> {
            self.calls.lock().unwrap_or_else(|p| p.into_inner()).clone()
        }

        /// Returns the count of `set_vcp` calls recorded across all monitors.
        pub fn write_count(&self) -> usize {
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .filter(|c| c.kind == "set")
                .count()
        }

        /// Returns the maximum simultaneous in-flight DDC calls observed.
        pub fn max_concurrent_observed(&self) -> usize {
            self.max_concurrent_observed.load(Ordering::SeqCst)
        }

        /// Installs a barrier that blocks the next `set_vcp` for `resource_id` until released.
        pub fn block_writes_for(&self, resource_id: &str) {
            let gate = Arc::new((
                Mutex::new(BlockGate {
                    blocked: true,
                    entered: false,
                }),
                Condvar::new(),
            ));
            self.block_gates
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(Self::key(resource_id), gate);
        }

        /// Waits until a worker has entered the blocked `set_vcp` for `resource_id`.
        pub fn wait_until_write_entered(&self, resource_id: &str) {
            let gate = self
                .block_gates
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Self::key(resource_id))
                .cloned();
            if let Some(pair) = gate {
                let (lock, cv) = &*pair;
                let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
                while !guard.entered {
                    guard = cv.wait(guard).unwrap_or_else(|p| p.into_inner());
                }
            }
        }

        /// Unblocks `set_vcp` calls for `resource_id`.
        pub fn release_writes_for(&self, resource_id: &str) {
            let gate = self
                .block_gates
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&Self::key(resource_id));
            if let Some(pair) = gate {
                let (lock, cv) = &*pair;
                let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
                guard.blocked = false;
                cv.notify_all();
            }
        }

        /// Registers a callback invoked whenever `set_vcp` succeeds (e.g., to simulate HPD loss).
        pub fn set_on_write(&self, hook: OnWriteHook) {
            *self.on_write.lock().unwrap_or_else(|p| p.into_inner()) = Some(hook);
        }

        pub fn before_next_read(&self, hook: ReadHook) {
            *self.before_next_read.lock().unwrap() = Some(hook);
        }

        pub fn set_connector_discovery(&self, discovery: FakeDiscovery) {
            *self
                .connector_discovery
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = Some(discovery);
        }

        pub fn set_before_connector_open(&self, hook: ConnectorOpenHook) {
            *self
                .before_connector_open
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = Some(hook);
        }

        fn record_concurrency_enter(&self) {
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = self
                .max_concurrent_observed
                .fetch_max(now, Ordering::SeqCst);
        }

        fn record_concurrency_exit(&self) {
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
        }
    }

    struct FakeRestoreMonitor<'a> {
        backend: &'a FakeDdcBackend,
        resource_id: String,
    }

    impl RestoreMonitor for FakeRestoreMonitor<'_> {
        fn wake(&self) -> Result<(), DdcError> {
            self.backend
                .set_vcp(&self.resource_id, VCP_POWER_MODE, VCP_POWER_ON)
        }

        fn read_power(&self) -> Result<u32, DdcError> {
            self.backend.get_vcp(&self.resource_id, VCP_POWER_MODE)
        }
    }

    impl FakeDdcBackend {
        fn open_restore_monitor(
            &self,
            resource_id: &str,
        ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError> {
            let monitors = self.monitors.lock().unwrap_or_else(|p| p.into_inner());
            if !monitors
                .get(&Self::key(resource_id))
                .is_some_and(|m| !m.missing)
            {
                return Err(DdcError::DeviceNotFound);
            }
            Ok(Box::new(FakeRestoreMonitor {
                backend: self,
                resource_id: resource_id.to_string(),
            }))
        }
    }

    impl DdcBackend for FakeDdcBackend {
        fn open_restore_exact(
            &self,
            resource_id: &str,
        ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError> {
            self.open_restore_monitor(resource_id)
        }

        fn open_restore_connector(
            &self,
            resource_id: &str,
            evidence: &ConnectionEvidence,
            candidate: &ConnectorCandidate,
        ) -> Result<Box<dyn RestoreMonitor + '_>, DdcError> {
            let hook = self
                .before_connector_open
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            if let Some(hook) = hook {
                hook();
            }
            let discovery = self
                .connector_discovery
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .ok_or(DdcError::DeviceNotFound)?;
            let (_, outputs) = discovery.enumerate_for_restore().unwrap();
            let targets = discovery
                .connection_targets(ConnectionQuery::Connector(evidence))
                .unwrap();
            revalidate_connector(resource_id, evidence, candidate, &outputs, &targets)?;
            self.open_restore_monitor(&candidate.resource_id)
        }

        fn get_vcp(&self, resource_id: &str, vcp_code: u8) -> Result<u32, DdcError> {
            self.record_concurrency_enter();
            let hook = self.before_next_read.lock().unwrap().take();
            if let Some(hook) = hook {
                hook();
            }
            let key = Self::key(resource_id);
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(DdcCallRecord {
                    kind: "get",
                    resource_id: resource_id.to_string(),
                    vcp_code,
                    value: None,
                });

            let result = {
                let mut map = self.monitors.lock().unwrap_or_else(|p| p.into_inner());
                match map.get_mut(&key) {
                    None => Err(DdcError::DeviceNotFound),
                    Some(m) if m.missing => Err(DdcError::DeviceNotFound),
                    Some(m) => {
                        if let Some(result) = m.next_read_result.take() {
                            result
                        } else if let Some(read) = m.scripted_reads.pop_front() {
                            read
                        } else if let Some(ref ov) = m.read_result_override {
                            ov.clone()
                        } else if vcp_code == VCP_POWER_MODE {
                            Ok(m.vcp_0xd6)
                        } else {
                            Err(DdcError::ApiError {
                                op: "GetVCPFeatureAndVCPFeatureReply",
                                code: 1,
                            })
                        }
                    }
                }
            };
            self.record_concurrency_exit();
            result
        }

        fn set_vcp(&self, resource_id: &str, vcp_code: u8, value: u32) -> Result<(), DdcError> {
            self.record_concurrency_enter();
            let key = Self::key(resource_id);

            let gate = self
                .block_gates
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&key)
                .cloned();
            if let Some(pair) = gate {
                let (lock, cv) = &*pair;
                let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
                guard.entered = true;
                cv.notify_all();
                while guard.blocked {
                    guard = cv.wait(guard).unwrap_or_else(|p| p.into_inner());
                }
            }

            let delay_ms = self
                .monitors
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&key)
                .map(|m| m.write_delay_ms)
                .unwrap_or(0);
            if delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }

            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(DdcCallRecord {
                    kind: "set",
                    resource_id: resource_id.to_string(),
                    vcp_code,
                    value: Some(value),
                });

            let result = {
                let mut map = self.monitors.lock().unwrap_or_else(|p| p.into_inner());
                match map.get_mut(&key) {
                    None => Err(DdcError::DeviceNotFound),
                    Some(m) if m.missing => Err(DdcError::DeviceNotFound),
                    Some(m) => {
                        if let Some(ref err) = m.write_error {
                            Err(err.clone())
                        } else {
                            if vcp_code == VCP_POWER_MODE {
                                m.vcp_0xd6 = if m.map_5_to_4_on_write && value == 5 {
                                    4
                                } else {
                                    value
                                };
                                if let Some(ov) = m.post_write_readback_override.take() {
                                    m.read_result_override = Some(ov);
                                }
                            }
                            Ok(())
                        }
                    }
                }
            };

            if result.is_ok()
                && let Some(hook) = self
                    .on_write
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
            {
                hook(resource_id, value);
            }

            self.record_concurrency_exit();
            result
        }
    }
}
