//! Windows implementation of the system-required power request.

mod sampler;
pub(crate) use sampler::SectionRefresh;

use crate::events::{Observation, PowerSource};
use crate::keep_awake::{
    Evidence, ExecutionFlags, ExecutionObservation, Freshness, KeepAwake, ObservedContext,
    PowerFailure, PowerRequests, SavedSetting, SettingsFile, SystemExecutionState,
    sample_execution_state,
};
use crate::log::{FieldValue, Logger};
use sampler::{Diagnostic, Sample, Sampler};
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
pub(crate) struct Win32PowerRequests;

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

pub(crate) struct Runtime<A: PowerRequests = Win32PowerRequests> {
    request: KeepAwake<A>,
    locale: Option<String>,
    apply_failure: Option<PowerFailure>,
    reason_failure: Option<PowerFailure>,
    #[cfg(test)]
    observed_context: ObservedContext,
    sampler: Option<Sampler>,
}

impl<A: PowerRequests> std::fmt::Debug for Runtime<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeepAwakeRuntime")
            .field("keep_awake_active", &self.active())
            .finish_non_exhaustive()
    }
}

impl Runtime {
    pub fn start(
        enabled: bool,
        logger: Arc<Logger>,
        published: tokio::sync::watch::Sender<Option<ObservedContext>>,
    ) -> Self {
        let sampler = match Sampler::start(Arc::clone(&logger), published.clone()) {
            Ok(sampler) => Some(sampler),
            Err(error) => {
                logger.warn(
                    "keep_awake_sampler_start_failed",
                    &[(
                        "os_error",
                        FieldValue::I64(i64::from(error.raw_os_error().unwrap_or(-1))),
                    )],
                );
                None
            }
        };
        let baseline = execution_sample(false, "startup_before_request");
        let locale = crate::i18n::windows_ui_language();
        let reason = resolve_reason(locale.as_deref(), sampler.as_ref());
        let mut request = KeepAwake::new(Win32PowerRequests, reason, current_power_source());
        let mut apply_failure = None;
        if enabled {
            request.set_enabled(true, |failure| {
                apply_failure.get_or_insert(failure);
                match &sampler {
                    Some(sampler) => sampler.report(Diagnostic::Failure(failure)),
                    None => log_failure(&logger, failure),
                }
            });
        }
        let held = request.request_may_be_held();
        let sample = if held {
            execution_sample(true, "request_active")
        } else {
            baseline
        };
        if let Some(sampler) = &sampler {
            if held {
                sampler.report(Diagnostic::Execution(baseline));
            }
            sampler.schedule(sample);
        } else {
            published.send_replace(Some(ObservedContext::unobserved(
                sample.execution,
                Freshness::Unavailable,
            )));
        }
        Self {
            request,
            locale,
            apply_failure,
            reason_failure: None,
            #[cfg(test)]
            observed_context: unobserved_context(sample, sampler.as_ref()),
            sampler,
        }
    }
}

impl<A: PowerRequests> Runtime<A> {
    pub fn active(&self) -> bool {
        self.request.active()
    }

    pub(crate) fn apply_failure(&self) -> Option<PowerFailure> {
        self.apply_failure
    }

    pub(crate) fn reason_failure(&self) -> Option<PowerFailure> {
        self.reason_failure
    }

    pub fn set_live_enabled(&mut self, enabled: bool) -> Result<(), PowerFailure> {
        let locale = enabled.then(crate::i18n::windows_ui_language).flatten();
        self.set_live_enabled_for(enabled, locale)
    }

    fn set_live_enabled_for(
        &mut self,
        enabled: bool,
        locale: Option<String>,
    ) -> Result<(), PowerFailure> {
        let was_held = self.active();
        let was_enabled = self.request.enabled();
        if enabled && !was_enabled {
            // The first acquisition uses the current reason.
            self.refresh_language_for(locale.clone());
        }
        self.apply_failure = None;
        self.request.set_enabled(enabled, |error| {
            self.apply_failure.get_or_insert(error);
            report_failure(self.sampler.as_ref(), error);
        });
        if enabled && was_enabled {
            self.refresh_language_for(locale);
        } else if !enabled {
            self.reason_failure = None;
        }
        if self.active() != was_held {
            self.schedule_sample(if self.active() {
                "request_active"
            } else {
                "after_release"
            });
        }
        self.apply_failure.map_or(Ok(()), Err)
    }

    pub(crate) fn section_refresh(&self) -> Option<SectionRefresh> {
        self.sampler.as_ref().map(Sampler::refresh_handle)
    }

    #[cfg(test)]
    pub fn read_observed_context(&mut self) -> &ObservedContext {
        let sample = execution_sample(self.active(), "section_read");
        self.observed_context = self
            .sampler
            .as_ref()
            .and_then(|sampler| sampler.read_or_schedule(sample))
            .unwrap_or_else(|| unobserved_context(sample, self.sampler.as_ref()));
        // Execution flags are read independently of the cached competitor evidence.
        self.observed_context.system_execution_state = sample.execution;
        &self.observed_context
    }

    pub fn refresh_language(&mut self) {
        self.refresh_language_for(crate::i18n::windows_ui_language());
    }

    fn refresh_language_for(&mut self, locale: Option<String>) {
        let was_held = self.active();
        if self.locale == locale && self.reason_failure.is_none() {
            return;
        }
        let reason = resolve_reason(locale.as_deref(), self.sampler.as_ref());
        self.locale = locale;
        self.reason_failure = None;
        let replaced = self.request.set_reason(reason, |error| {
            self.reason_failure.get_or_insert(error);
            report_failure(self.sampler.as_ref(), error);
        });
        if replaced && self.active() && self.reason_failure.is_none() {
            self.apply_failure = None;
        }
        if self.active() != was_held {
            self.schedule_sample("language_change");
        }
    }

    pub fn on_observation(&mut self, observation: Observation) {
        let mut failure = None;
        let attempted = self.request.on_observation_with_release(
            observation,
            |error| {
                failure.get_or_insert(error);
                report_failure(self.sampler.as_ref(), error);
            },
            || {},
        );
        if attempted {
            self.apply_failure = failure;
            if failure.is_none() {
                self.reason_failure = None;
            }
        }
        if matches!(
            observation,
            Observation::ResumeAutomatic
                | Observation::ResumeSystem
                | Observation::PowerSource(_)
                | Observation::Unknown {
                    source: crate::events::UnknownSource::PowerBroadcast,
                    raw: 0x0006
                }
        ) {
            self.schedule_sample("power_change");
        }
    }

    fn schedule_sample(&self, point: &'static str) {
        if let Some(sampler) = &self.sampler {
            sampler.schedule(execution_sample(self.active(), point));
        }
    }

    pub fn stop(&mut self, ending_session: bool) {
        if let Some(sampler) = &self.sampler {
            sampler.cancel_sample();
        }
        let request = &mut self.request;
        let was_held = request.request_may_be_held();
        request.set_enabled(false, |failure| {
            report_failure(self.sampler.as_ref(), failure)
        });
        if was_held {
            let point = if ending_session {
                "session_end_release"
            } else {
                "quit_release"
            };
            let sample = execution_sample(request.request_may_be_held(), point);
            if let Some(sampler) = &self.sampler {
                sampler.report(Diagnostic::Execution(sample));
            }
        }
    }
}

fn execution_sample(held: bool, point: &'static str) -> Sample {
    Sample {
        execution: ExecutionObservation::execution(sample_execution_state(
            held,
            read_execution_flags,
        )),
        point,
    }
}

#[cfg(test)]
fn unobserved_context(sample: Sample, sampler: Option<&Sampler>) -> ObservedContext {
    let freshness = if sampler.is_some() {
        Freshness::Pending
    } else {
        Freshness::Unavailable
    };
    ObservedContext::unobserved(sample.execution, freshness)
}

fn report_failure(sampler: Option<&Sampler>, failure: PowerFailure) {
    if let Some(sampler) = sampler {
        sampler.report(Diagnostic::Failure(failure));
    }
}

fn resolve_reason(locale: Option<&str>, sampler: Option<&Sampler>) -> String {
    crate::i18n::keep_awake_reason(locale, |catalog, code| {
        if let Some(sampler) = sampler {
            sampler.report(Diagnostic::MessageFallback {
                catalog: catalog.to_owned(),
                code: code.to_owned(),
            });
        }
    })
}

fn read_competitors(execution: ExecutionObservation, logger: &Logger) -> ObservedContext {
    let mut context = ObservedContext::read(
        execution.value,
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
    context.system_execution_state = execution;
    context
}

fn evidence_fields<T>(evidence: &Evidence<T>) -> Vec<(&'static str, FieldValue<'static>)> {
    let mut fields = vec![
        ("source", FieldValue::Str(evidence.source)),
        ("confidence", FieldValue::Str(evidence.confidence)),
    ];
    let freshness = match evidence.freshness {
        Freshness::ObservedAt(utc_ms) => {
            fields.push(("observed_at_utc_ms", FieldValue::U64(utc_ms)));
            "observed"
        }
        Freshness::StaleAt(utc_ms) => {
            fields.push(("observed_at_utc_ms", FieldValue::U64(utc_ms)));
            "stale"
        }
        Freshness::Pending => "pending",
        Freshness::Unavailable => "unavailable",
    };
    fields.push(("freshness", FieldValue::Str(freshness)));
    fields
}

fn log_competitors(logger: &Logger, context: &ObservedContext, point: &'static str) {
    for tool in &context.competing_keep_awake {
        let identity = [
            ("tool_id", FieldValue::Str(tool.tool_id)),
            ("sample_point", FieldValue::Str(point)),
        ];
        if tool.process.value != Some(false) {
            let mut fields = evidence_fields(&tool.process);
            fields.extend(identity);
            fields.push(("effect", FieldValue::Str("unknown")));
            if let Some(running) = tool.process.value {
                fields.push(("process_running", FieldValue::Bool(running)));
            }
            logger.info("keep_awake_competitor_process", &fields);
        }
        if let Some(setting) = &tool.setting {
            let mut fields = evidence_fields(setting);
            fields.extend(identity);
            match setting.value {
                SavedSetting::PowerToys {
                    mode,
                    keep_display_on,
                } => {
                    fields.push(("mode", FieldValue::Str(mode)));
                    if let Some(value) = keep_display_on {
                        fields.push(("keep_display_on", FieldValue::Bool(value)));
                    }
                }
                SavedSetting::ProcessLasso {
                    per_process_pc,
                    per_process_display,
                } => {
                    for (key, value) in [
                        ("per_process_pc", per_process_pc),
                        ("per_process_display", per_process_display),
                    ] {
                        if let Some(value) = value {
                            fields.push((key, FieldValue::Bool(value)));
                        }
                    }
                }
                SavedSetting::Unknown => fields.push(("setting", FieldValue::Str("unknown"))),
            }
            logger.info("keep_awake_competitor_setting", &fields);
        }
    }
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

fn log_execution_state(logger: &Logger, sample: Sample) {
    let state = sample.execution.value;
    let mut fields = evidence_fields(&sample.execution);
    fields.push(("sample_point", FieldValue::Str(sample.point)));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    struct FakePower(Rc<Cell<bool>>);

    impl PowerRequests for FakePower {
        type Handle = ();

        fn create(&mut self, _: &str) -> Result<(), u32> {
            Ok(())
        }

        fn set_system_required(&mut self, _: &()) -> Result<(), u32> {
            if self.0.get() { Err(5) } else { Ok(()) }
        }

        fn clear_system_required(&mut self, _: &()) -> Result<(), u32> {
            Ok(())
        }

        fn close(&mut self, _: &()) -> Result<(), u32> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_reason_change_preserves_live_success_and_can_retry_the_same_locale() {
        let fail = Rc::new(Cell::new(false));
        let mut runtime = Runtime {
            request: KeepAwake::new(
                FakePower(fail.clone()),
                resolve_reason(Some("en"), None),
                None,
            ),
            locale: Some("en".into()),
            apply_failure: None,
            reason_failure: None,
            observed_context: ObservedContext::unobserved(
                ExecutionObservation::execution(SystemExecutionState::Unavailable(0)),
                Freshness::Unavailable,
            ),
            sampler: None,
        };
        assert_eq!(
            runtime.set_live_enabled_for(true, Some("en".into())),
            Ok(())
        );
        fail.set(true);
        assert_eq!(
            runtime.set_live_enabled_for(true, Some("fr".into())),
            Ok(())
        );
        assert!(runtime.active());
        assert_eq!(runtime.apply_failure(), None);
        assert_eq!(
            runtime.reason_failure().unwrap().code,
            "power_set_request_failed"
        );

        runtime.on_observation(Observation::ResumeAutomatic);
        assert!(runtime.active());
        assert_eq!(
            runtime.apply_failure().unwrap().code,
            "power_set_request_failed"
        );
        assert!(runtime.reason_failure().is_some());
        runtime.on_observation(Observation::DisplayState(crate::events::DisplayState::On));
        assert!(runtime.apply_failure().is_some());

        fail.set(false);
        runtime.refresh_language_for(Some("fr".into()));
        assert!(runtime.active());
        assert_eq!(runtime.reason_failure(), None);
        assert_eq!(runtime.apply_failure(), None);
    }
}
