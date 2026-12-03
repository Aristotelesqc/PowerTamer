//! Windows implementation of the system-required power request.

use crate::events::{Observation, PowerSource};
use crate::keep_awake::{
    CompetingKeepAwake, KeepAwake, PowerFailure, PowerRequests, detect_competitors,
};
use crate::log::{FieldValue, Logger};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired,
    PowerSetRequest, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

#[derive(Debug)]
struct Win32PowerRequests;

impl PowerRequests for Win32PowerRequests {
    type Handle = HANDLE;

    fn create(&mut self, reason: &str) -> Result<HANDLE, u32> {
        let mut reason_wide: Vec<_> = reason.encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason_wide.as_mut_ptr(),
            },
        };
        // SAFETY: The context and its NUL-terminated reason string live through the call.
        unsafe {
            let handle = PowerCreateRequest(&context);
            if handle == INVALID_HANDLE_VALUE {
                Err(GetLastError())
            } else {
                Ok(handle)
            }
        }
    }

    fn set_system_required(&mut self, handle: &HANDLE) -> Result<(), u32> {
        // SAFETY: The controller owns the live power request handle.
        unsafe {
            if PowerSetRequest(*handle, PowerRequestSystemRequired) == 0 {
                return Err(GetLastError());
            }
        }
        Ok(())
    }

    fn clear_system_required(&mut self, handle: &HANDLE) -> Result<(), u32> {
        // SAFETY: The controller owns the live power request handle.
        unsafe {
            if PowerClearRequest(*handle, PowerRequestSystemRequired) == 0 {
                return Err(GetLastError());
            }
        }
        Ok(())
    }

    fn close(&mut self, handle: &HANDLE) -> Result<(), u32> {
        // SAFETY: The controller owns the request and discards the handle on success.
        unsafe {
            if CloseHandle(*handle) == 0 {
                return Err(GetLastError());
            }
        }
        Ok(())
    }
}

pub struct Runtime {
    request: Option<KeepAwake<Win32PowerRequests>>,
    detections: Vec<CompetingKeepAwake>,
    logger: Arc<Logger>,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeepAwakeRuntime")
            .field("keep_awake_active", &self.active())
            .field("competing_keep_awake", &self.detections)
            .finish_non_exhaustive()
    }
}

impl Runtime {
    pub fn start(enabled: bool, logger: Arc<Logger>) -> Self {
        let request = enabled.then(|| {
            let locale = crate::i18n::windows_ui_language();
            let reason = crate::i18n::keep_awake_reason(locale.as_deref(), |catalog, code| {
                logger.warn(
                    "message_fallback",
                    &[
                        ("locale", FieldValue::Str(catalog)),
                        ("reason", FieldValue::Str(code)),
                    ],
                );
            });
            let mut request = KeepAwake::new(Win32PowerRequests, reason, current_power_source());
            request.set_enabled(true, |failure| log_failure(&logger, failure));
            request
        });
        let mut runtime = Self {
            request,
            detections: Vec::new(),
            logger,
        };
        runtime.refresh_competitors();
        runtime
    }

    pub fn active(&self) -> bool {
        self.request.as_ref().is_some_and(KeepAwake::active)
    }

    pub fn competitors(&self) -> &[CompetingKeepAwake] {
        &self.detections
    }

    pub fn on_observation(&mut self, observation: Observation) {
        let before = self.active();
        if let Some(request) = &mut self.request {
            request.on_observation(observation, |failure| log_failure(&self.logger, failure));
        }
        if self.active() != before {
            self.refresh_competitors();
        }
    }

    pub fn stop(&mut self, ending_session: bool) {
        let Some(request) = &mut self.request else {
            return;
        };
        if ending_session {
            let mut failures = Vec::new();
            request.set_enabled(false, |failure| failures.push(failure));
            if !failures.is_empty() {
                // WM_ENDSESSION must not wait for the logger lock or disk. Attempt to
                // record failures in the background before Windows terminates the process.
                let logger = Arc::clone(&self.logger);
                let _ = std::thread::Builder::new().spawn(move || {
                    for failure in failures {
                        log_failure(&logger, failure);
                    }
                });
            }
        } else {
            let before = request.active();
            request.set_enabled(false, |failure| log_failure(&self.logger, failure));
            if before {
                self.refresh_competitors();
            }
        }
    }

    fn refresh_competitors(&mut self) {
        self.detections.clear();
        match process_names() {
            Ok(names) => self.detections = detect_competitors(names),
            Err(code) => self.logger.warn(
                "keep_awake_process_snapshot_failed",
                &[("error_code", FieldValue::U64(u64::from(code)))],
            ),
        }
        for detection in self.competitors() {
            self.logger.warn(
                "competing_keep_awake",
                &[
                    ("tool_id", FieldValue::Str(detection.tool_id)),
                    (
                        "detection_source",
                        FieldValue::Str(detection.detection_source),
                    ),
                    ("active", FieldValue::Bool(detection.active)),
                ],
            );
        }
    }
}

fn log_failure(logger: &Logger, failure: PowerFailure) {
    logger.error(
        failure.code,
        &[("error_code", FieldValue::U64(u64::from(failure.error_code)))],
    );
}

fn current_power_source() -> Option<PowerSource> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: status points to writable SYSTEM_POWER_STATUS storage.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    match status.ACLineStatus {
        0 => Some(PowerSource::Dc),
        1 => Some(PowerSource::Ac),
        _ => None,
    }
}

fn process_names() -> Result<Vec<String>, u32> {
    // SAFETY: TH32CS_SNAPPROCESS reads a process snapshot. The PID parameter is ignored.
    let snapshot = unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return Err(GetLastError());
        }
        OwnedHandle::from_raw_handle(raw)
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut names = Vec::new();
    // SAFETY: The snapshot is live and entry has the required size and writable storage.
    unsafe {
        let mut ok = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while ok != 0 {
            let end = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szExeFile.len());
            names.push(String::from_utf16_lossy(&entry.szExeFile[..end]));
            ok = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
        let code = GetLastError();
        if code != ERROR_NO_MORE_FILES {
            return Err(code);
        }
    }
    Ok(names)
}
