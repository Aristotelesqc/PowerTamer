//! Windows implementation of the system-required power request.

use crate::events::{Observation, PowerSource};
use crate::keep_awake::{
    ExecutionFlags, KeepAwake, ObservedContext, PowerFailure, PowerRequests, SettingsFile,
    SystemExecutionState, sample_execution_state,
};
use crate::log::{FieldValue, Logger};
use std::io::Read as _;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, ES_AWAYMODE_REQUIRED, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    GetSystemPowerStatus, PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired,
    PowerSetRequest, SYSTEM_POWER_STATUS, SystemExecutionState as SystemExecutionStateLevel,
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
    observed_context: ObservedContext,
    logger: Arc<Logger>,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeepAwakeRuntime")
            .field("keep_awake_active", &self.active())
            .field("observed_context", &self.observed_context)
            .finish_non_exhaustive()
    }
}

impl Runtime {
    pub fn start(enabled: bool, logger: Arc<Logger>) -> Self {
        let baseline = sample_execution_state(false, read_execution_flags);
        log_execution_state(&logger, baseline, "startup_before_request");
        let mut observed_context = read_competitors(baseline, &logger);
        let request = enabled.then(|| {
            let mut request = new_request(&logger);
            request.set_enabled(true, |failure| log_failure(&logger, failure));
            request
        });
        if request.as_ref().is_some_and(KeepAwake::request_may_be_held) {
            observed_context.system_execution_state = SystemExecutionState::UnknownWhileOursActive;
            log_execution_state(
                &logger,
                observed_context.system_execution_state,
                "request_active",
            );
        }
        Self {
            request,
            observed_context,
            logger,
        }
    }

    pub fn active(&self) -> bool {
        self.request.as_ref().is_some_and(KeepAwake::active)
    }

    pub fn set_live_enabled(&mut self, enabled: bool) {
        let was_held = self.request_may_be_held();
        let request = match (&mut self.request, enabled) {
            (Some(request), _) => request,
            (slot @ None, true) => slot.insert(new_request(&self.logger)),
            (None, false) => return,
        };
        request.set_enabled(enabled, |failure| log_failure(&self.logger, failure));
        let held = request.request_may_be_held();
        if held != was_held {
            let state = sample_execution_state(held, read_execution_flags);
            let phase = if held {
                "request_active"
            } else {
                "after_release"
            };
            log_execution_state(&self.logger, state, phase);
            self.observed_context = read_competitors(state, &self.logger);
        }
    }

    pub fn read_observed_context(&mut self) -> &ObservedContext {
        let state = sample_execution_state(self.request_may_be_held(), read_execution_flags);
        log_execution_state(&self.logger, state, "section_read");
        self.observed_context = read_competitors(state, &self.logger);
        &self.observed_context
    }

    fn request_may_be_held(&self) -> bool {
        self.request
            .as_ref()
            .is_some_and(KeepAwake::request_may_be_held)
    }

    pub fn on_observation(&mut self, observation: Observation) {
        let was_active = self.active();
        let was_held = self.request_may_be_held();
        let mut released = None;
        let mut failures = Vec::new();
        if let Some(request) = &mut self.request {
            request.on_observation_with_release(
                observation,
                |failure| failures.push(failure),
                || released = Some(sample_execution_state(false, read_execution_flags)),
            );
        }
        for failure in failures {
            log_failure(&self.logger, failure);
        }
        if let Some(sample) = released {
            log_execution_state(&self.logger, sample, "after_release");
            self.observed_context.system_execution_state = sample;
        }
        if self.request_may_be_held() && (!was_held || released.is_some()) {
            let state = SystemExecutionState::UnknownWhileOursActive;
            log_execution_state(&self.logger, state, "request_active");
            self.observed_context.system_execution_state = state;
        }
        if was_active != self.active() {
            self.observed_context =
                read_competitors(self.observed_context.system_execution_state, &self.logger);
        }
    }

    pub fn stop(&mut self, ending_session: bool) {
        let Some(request) = &mut self.request else {
            return;
        };
        let was_held = request.request_may_be_held();
        let mut failures = Vec::new();
        request.set_enabled(false, |failure| failures.push(failure));
        let state = was_held
            .then(|| sample_execution_state(request.request_may_be_held(), read_execution_flags));
        if let Some(state) = state {
            self.observed_context.system_execution_state = state;
        }
        if ending_session {
            if state.is_some() || !failures.is_empty() {
                // Keep confirmed session-end cleanup free of synchronous logger and file I/O.
                let logger = Arc::clone(&self.logger);
                let _ = std::thread::Builder::new().spawn(move || {
                    for failure in failures {
                        log_failure(&logger, failure);
                    }
                    if let Some(state) = state {
                        log_execution_state(&logger, state, "session_end_release");
                    }
                });
            }
        } else {
            for failure in failures {
                log_failure(&self.logger, failure);
            }
            if let Some(state) = state {
                log_execution_state(&self.logger, state, "quit_release");
                self.observed_context = read_competitors(state, &self.logger);
            }
        }
    }
}

fn new_request(logger: &Logger) -> KeepAwake<Win32PowerRequests> {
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
    KeepAwake::new(Win32PowerRequests, reason, current_power_source())
}

fn read_competitors(state: SystemExecutionState, logger: &Logger) -> ObservedContext {
    let context = ObservedContext::read(
        state,
        || match process_names() {
            Ok(names) => Some(names),
            Err(code) => {
                logger.warn(
                    "keep_awake_process_snapshot_failed",
                    &[("error_code", FieldValue::U64(u64::from(code)))],
                );
                None
            }
        },
        read_competitor_settings,
    );
    for detection in &context.competing_keep_awake {
        let mut fields = vec![
            ("tool_id", FieldValue::Str(detection.tool_id)),
            (
                "detection_source",
                FieldValue::Str(detection.detection_source),
            ),
            ("setting", FieldValue::Str(detection.setting)),
        ];
        for (key, value) in [
            ("process_running", detection.process_running),
            ("keep_display_on", detection.keep_display_on),
            ("per_process_pc", detection.per_process_pc),
            ("per_process_display", detection.per_process_display),
        ] {
            if let Some(value) = value {
                fields.push((key, FieldValue::Bool(value)));
            }
        }
        if let Some(value) = detection.system_keep_awake {
            fields.push(("system_keep_awake", FieldValue::Str(value)));
        }
        logger.info("competing_keep_awake", &fields);
    }
    context
}

fn read_competitor_settings(file: SettingsFile) -> Option<String> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_RoamingAppData};

    const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;
    let (folder, relative_path) = match file {
        SettingsFile::PowerToysAwake => (
            &FOLDERID_LocalAppData,
            r"Microsoft\PowerToys\Awake\settings.json",
        ),
        SettingsFile::ProcessLasso => (
            &FOLDERID_RoamingAppData,
            r"ProcessLasso\config\prolasso.ini",
        ),
    };
    let path = crate::paths::known_folder_path(folder)
        .ok()?
        .join(relative_path);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return None;
    }
    decode_settings(bytes)
}

fn decode_settings(bytes: Vec<u8>) -> Option<String> {
    if let Some(content) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, remainder) = content.as_chunks::<2>();
        if !remainder.is_empty() {
            return None;
        }
        let units: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        return String::from_utf16(&units).ok();
    }
    let text = String::from_utf8(bytes).ok()?;
    Some(match text.strip_prefix('\u{feff}') {
        Some(content) => content.to_owned(),
        None => text,
    })
}

fn read_execution_flags() -> Result<ExecutionFlags, i32> {
    let mut flags = 0u32;
    // SAFETY: SystemExecutionState uses no input and writes one ULONG to the output buffer.
    let status = unsafe {
        CallNtPowerInformation(
            SystemExecutionStateLevel,
            std::ptr::null(),
            0,
            (&mut flags as *mut u32).cast(),
            std::mem::size_of_val(&flags) as u32,
        )
    };
    if status != 0 {
        return Err(status);
    }
    Ok(ExecutionFlags {
        system_required: flags & ES_SYSTEM_REQUIRED != 0,
        display_required: flags & ES_DISPLAY_REQUIRED != 0,
        away_mode: flags & ES_AWAYMODE_REQUIRED != 0,
    })
}

fn log_execution_state(logger: &Logger, state: SystemExecutionState, sample_point: &'static str) {
    let mut fields = vec![
        (
            "detection_source",
            FieldValue::Str("CallNtPowerInformation"),
        ),
        ("sample_point", FieldValue::Str(sample_point)),
    ];
    let status = match state {
        SystemExecutionState::Sampled(flags) => {
            fields.extend([
                ("system_required", FieldValue::Bool(flags.system_required)),
                ("display_required", FieldValue::Bool(flags.display_required)),
                ("away_mode", FieldValue::Bool(flags.away_mode)),
            ]);
            "sampled"
        }
        SystemExecutionState::UnknownWhileOursActive => "unknown_while_ours_active",
        SystemExecutionState::Unavailable(ntstatus) => {
            fields.push(("ntstatus", FieldValue::I64(i64::from(ntstatus))));
            "query_failed"
        }
    };
    fields.push(("status", FieldValue::Str(status)));
    if matches!(state, SystemExecutionState::Sampled(flags) if flags.system_required || flags.display_required || flags.away_mode)
    {
        logger.warn("system_execution_state", &fields);
    } else {
        logger.info("system_execution_state", &fields);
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
