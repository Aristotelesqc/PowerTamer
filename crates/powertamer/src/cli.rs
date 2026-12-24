//! Offline recovery, offline configuration, and monitor diagnostics.

use crate::clock::Clock;
use crate::gate::{ConfigLock, GateError, MutationGate};
use crate::journal::codec::parse_journal;
use crate::journal::model::{Confidence, EntryPhase, JournalEntry, Operation, resource_hash};
use crate::journal::reconcile::migrate_inactive_sessions;
use crate::journal::store::{JournalFs, JournalWriter};
use crate::log::Logger;
use crate::monitors::config::MonitorsConfig;
use crate::monitors::ddc::DdcBackend;
use crate::monitors::discovery::MonitorDiscovery;
use crate::monitors::identity::{DiscoverySnapshot, MonitorPresence, extract_edid_model_id};
use crate::monitors::policy::{MonitorInstanceSettings, SessionAuth};
use crate::monitors::quirks::{
    VerificationOutcome, allows_protective_off, lookup_quirk, verify_restore_readback,
};
use crate::monitors::{VCP_POWER_MODE, VCP_POWER_ON};
use crate::workers::NORMAL_DDC_MAX_ATTEMPTS;
use std::collections::HashSet;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

/// Returns `true` when `err` indicates a closed stdout/stderr pipe (`BrokenPipe` or Win32
/// `ERROR_NO_DATA` = 232 / `ERROR_BROKEN_PIPE` = 109 / `ERROR_INVALID_HANDLE` = 6).
pub fn is_closed_pipe_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::BrokenPipe || matches!(err.raw_os_error(), Some(232 | 109 | 6))
}

/// Writes `lines` using `writeln!`, treating closed-pipe errors as a clean no-op.
pub fn write_lines_to<W: io::Write>(writer: &mut W, lines: &[String]) -> io::Result<()> {
    for line in lines {
        if let Err(err) = writeln!(writer, "{line}") {
            if is_closed_pipe_error(&err) {
                return Ok(());
            }
            return Err(err);
        }
    }
    if let Err(err) = writer.flush()
        && !is_closed_pipe_error(&err)
    {
        return Err(err);
    }
    Ok(())
}

/// Writes lines to stdout without panicking if stdout is closed (`os error 232`, etc.).
pub fn write_stdout_lines(lines: &[String]) {
    let mut out = io::stdout().lock();
    let _ = write_lines_to(&mut out, lines);
}

/// Writes a single line to stderr without panicking if stderr is closed.
pub fn write_stderr_line(line: &str) {
    let mut err = io::stderr().lock();
    let _ = writeln!(err, "{line}");
}

/// Formats discovered and ambiguous monitors alongside their persisted `monitors.json`
/// configuration as language-neutral `key=value` lines (ADR 0003).
///
/// Reports persisted configuration from `monitors.json` (not live in-memory settings of a
/// running core process).
#[cfg(any(windows, test))]
pub fn format_list_monitors(snapshot: &DiscoverySnapshot, config: &MonitorsConfig) -> Vec<String> {
    let mut lines = Vec::new();
    for mon in &snapshot.monitors {
        let model = mon.edid_model_id.as_deref().unwrap_or("unknown");
        let managed = mon
            .edid_model_id
            .as_deref()
            .and_then(lookup_quirk)
            .is_some_and(allows_protective_off);
        let settings = config.settings_or_default(&mon.resource_id);
        lines.push(format!(
            "monitor resource_id={} resource_hash={} display={} model={} managed={} opted_in={} wake_at_lock={} state_flags={} physical_count={}",
            mon.resource_id,
            resource_hash(&mon.resource_id),
            mon.display_name,
            model,
            managed,
            settings.opted_in,
            settings.wake_at_lock_screen,
            mon.state_flags,
            mon.physical_monitor_count,
        ));
    }
    for amb in &snapshot.ambiguous {
        lines.push(format!(
            "ambiguous display={} reason={} physical_count={} interfaces={}",
            amb.display_name,
            amb.reason,
            amb.physical_monitor_count,
            amb.interface_ids.len(),
        ));
    }
    if lines.is_empty() {
        lines.push("monitors count=0".to_string());
    }
    lines
}

/// Overall classification of an offline `--restore-owned` run (ADR 0005 section 6).
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreOwnedOutcome {
    VerifiedComplete,
    RestoredUnverified,
    Incomplete,
    Refused(&'static str),
}

#[cfg(any(windows, test))]
impl RestoreOwnedOutcome {
    /// Returns the process exit code corresponding to this outcome.
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::VerifiedComplete => 0,
            Self::RestoredUnverified => 3,
            Self::Incomplete => 4,
            Self::Refused(_) => 5,
        }
    }

    /// Returns a snake_case status code for stdout output.
    pub const fn status_code(self) -> &'static str {
        match self {
            Self::VerifiedComplete => "verified_complete",
            Self::RestoredUnverified => "restored_unverified",
            Self::Incomplete => "incomplete",
            Self::Refused(_) => "refused",
        }
    }
}

/// Target for `--forget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgetTarget {
    All,
    RecordId(String),
}

impl ForgetTarget {
    /// Parses `--forget` argument value (`"all"` or a specific `record_id`).
    pub fn parse(raw: &str) -> Self {
        if raw == "all" {
            Self::All
        } else {
            Self::RecordId(raw.to_string())
        }
    }
}

/// Executes offline `--restore-owned` against injected adapters for deterministic testing and Win32 use.
#[cfg(any(windows, test))]
#[allow(clippy::too_many_arguments)]
pub fn run_restore_owned_with(
    journal_dir: PathBuf,
    own_session_id: Option<u32>,
    core_running: Result<bool, u32>,
    auth: SessionAuth,
    live_sessions: Option<&HashSet<u32>>,
    gate: &dyn MutationGate,
    fs: Arc<dyn JournalFs>,
    discovery: &dyn MonitorDiscovery,
    ddc: &dyn DdcBackend,
    clock: Arc<dyn Clock>,
    logger: &Logger,
) -> (RestoreOwnedOutcome, Vec<String>) {
    let mut lines = Vec::new();

    match core_running {
        Ok(true) => {
            lines.push("status=refused reason=core_running".to_string());
            return (RestoreOwnedOutcome::Refused("core_running"), lines);
        }
        Ok(false) => {}
        Err(code) => {
            lines.push(format!(
                "status=refused reason=core_check_failed error_code={code}"
            ));
            return (RestoreOwnedOutcome::Refused("core_check_failed"), lines);
        }
    }

    let lease = match gate.try_acquire() {
        Ok(lease) => lease,
        Err(GateError::AlreadyHeld) => {
            lines.push("status=refused reason=gate_held".to_string());
            return (RestoreOwnedOutcome::Refused("gate_held"), lines);
        }
        Err(GateError::IoError { code }) => {
            lines.push(format!(
                "status=refused reason=gate_io_error error_code={code}"
            ));
            return (RestoreOwnedOutcome::Refused("gate_io_error"), lines);
        }
    };

    if !auth.holds_physical_console() {
        lines.push("status=refused reason=not_console_session".to_string());
        return (RestoreOwnedOutcome::Refused("not_console_session"), lines);
    }

    let writer = JournalWriter::open(
        lease,
        journal_dir.clone(),
        own_session_id,
        fs.clone(),
        clock.clone(),
        logger,
    );
    if writer.is_degraded() {
        lines.push("status=incomplete reason=journal_degraded".to_string());
        return (RestoreOwnedOutcome::Incomplete, lines);
    }

    // Reconcile inactive session files (including session-unknown.json) into own journal.
    let _migrated = migrate_inactive_sessions(&writer, own_session_id, live_sessions, true, logger);
    if writer.is_degraded() {
        lines.push("status=incomplete reason=journal_migration_degraded".to_string());
        return (RestoreOwnedOutcome::Incomplete, lines);
    }

    // A journal that could not be read may name a monitor that is still off. The list includes the
    // ones that this run has just set aside.
    let set_aside = match fs.list_set_aside_files(&journal_dir) {
        Ok(files) => {
            if !files.is_empty() {
                lines.push(format!("journal_set_aside count={}", files.len()));
            }
            files.len()
        }
        Err(err) => {
            lines.push(format!(
                "journal_set_aside error=list_failed os_error={}",
                err.raw_os_error().unwrap_or(-1)
            ));
            1
        }
    };

    let foreign_live_entries =
        count_live_foreign_entries(&*fs, &journal_dir, own_session_id, live_sessions);

    let snapshot = match discovery.enumerate() {
        Ok(s) => s,
        Err(code) => {
            lines.push(format!(
                "status=incomplete reason=discovery_failed error_code={code}"
            ));
            return (RestoreOwnedOutcome::Incomplete, lines);
        }
    };

    let entries = writer.entries();
    let mut unverified_count = 0usize;
    let mut incomplete_count = foreign_live_entries + set_aside;

    for entry in entries {
        if entry.phase == EntryPhase::RestoreUnverified {
            // Check if a reliable On observation now resolves it.
            let on_now = matches!(
                snapshot.find_monitor(&entry.resource_id),
                MonitorPresence::Present(_)
            ) && ddc.get_vcp(&entry.resource_id, VCP_POWER_MODE).ok()
                == Some(VCP_POWER_ON);
            if on_now {
                if writer.remove_record(&entry.record_id, logger).is_err() {
                    incomplete_count += 1;
                } else {
                    lines.push(format!(
                        "record id={} resource_hash={} outcome=verified_on",
                        entry.record_id,
                        resource_hash(&entry.resource_id),
                    ));
                }
            } else {
                unverified_count += 1;
                lines.push(format!(
                    "record id={} resource_hash={} outcome=restore_unverified",
                    entry.record_id,
                    resource_hash(&entry.resource_id),
                ));
            }
            continue;
        }

        match snapshot.find_monitor(&entry.resource_id) {
            MonitorPresence::Missing => {
                incomplete_count += 1;
                lines.push(format!(
                    "record id={} resource_hash={} outcome=device_missing",
                    entry.record_id,
                    resource_hash(&entry.resource_id),
                ));
                continue;
            }
            MonitorPresence::Ambiguous => {
                incomplete_count += 1;
                lines.push(format!(
                    "record id={} resource_hash={} outcome=ambiguous_identity",
                    entry.record_id,
                    resource_hash(&entry.resource_id),
                ));
                continue;
            }
            MonitorPresence::Present(_) => {}
        }

        let current_read = ddc.get_vcp(&entry.resource_id, VCP_POWER_MODE).ok();
        if current_read == Some(VCP_POWER_ON) {
            if writer.remove_record(&entry.record_id, logger).is_err() {
                incomplete_count += 1;
            } else {
                lines.push(format!(
                    "record id={} resource_hash={} outcome=already_on",
                    entry.record_id,
                    resource_hash(&entry.resource_id),
                ));
            }
            continue;
        }

        // Write-ahead intent before hardware call (preserving record_id and value_before).
        let next_gen = entry.generation.saturating_add(1);
        let intent = JournalEntry {
            operation: Operation::Restore,
            command_sent: VCP_POWER_ON,
            phase: EntryPhase::Intent,
            confidence: Confidence::Uncertain,
            generation: next_gen,
            updated_at_utc: clock.now_utc_rfc3339(),
            ..entry.clone()
        };
        if writer.persist_intent(intent.clone(), logger).is_err() {
            incomplete_count += 1;
            lines.push(format!(
                "record id={} resource_hash={} outcome=intent_persist_failed",
                entry.record_id,
                resource_hash(&entry.resource_id),
            ));
            continue;
        }

        let mut write_err = None;
        for _attempt in 0..NORMAL_DDC_MAX_ATTEMPTS {
            match ddc.set_vcp(&entry.resource_id, VCP_POWER_MODE, VCP_POWER_ON) {
                Ok(()) => {
                    write_err = None;
                    break;
                }
                Err(err) => {
                    write_err = Some(err);
                }
            }
        }

        let post_read = ddc.get_vcp(&entry.resource_id, VCP_POWER_MODE).ok();
        if let Some(err) = write_err {
            incomplete_count += 1;
            let failed = JournalEntry {
                observed_state: post_read,
                phase: EntryPhase::Failed,
                confidence: Confidence::Uncertain,
                updated_at_utc: clock.now_utc_rfc3339(),
                ..intent
            };
            let _ = writer.persist_outcome(failed, logger);
            lines.push(format!(
                "record id={} resource_hash={} outcome=write_failed error={}",
                entry.record_id,
                resource_hash(&entry.resource_id),
                err.as_str(),
            ));
            continue;
        }

        match verify_restore_readback(post_read) {
            VerificationOutcome::Match(_) => {
                if writer.remove_record(&entry.record_id, logger).is_err() {
                    incomplete_count += 1;
                } else {
                    lines.push(format!(
                        "record id={} resource_hash={} outcome=verified_on",
                        entry.record_id,
                        resource_hash(&entry.resource_id),
                    ));
                }
            }
            VerificationOutcome::Unavailable(_) => {
                unverified_count += 1;
                let unverified = JournalEntry {
                    observed_state: post_read,
                    phase: EntryPhase::RestoreUnverified,
                    confidence: Confidence::Presumed,
                    updated_at_utc: clock.now_utc_rfc3339(),
                    ..intent
                };
                if writer.persist_outcome(unverified, logger).is_err() {
                    incomplete_count += 1;
                }
                lines.push(format!(
                    "record id={} resource_hash={} outcome=restore_unverified",
                    entry.record_id,
                    resource_hash(&entry.resource_id),
                ));
            }
            VerificationOutcome::Contradiction(obs) => {
                incomplete_count += 1;
                let failed = JournalEntry {
                    observed_state: Some(obs),
                    phase: EntryPhase::Failed,
                    confidence: Confidence::Uncertain,
                    updated_at_utc: clock.now_utc_rfc3339(),
                    ..intent
                };
                let _ = writer.persist_outcome(failed, logger);
                lines.push(format!(
                    "record id={} resource_hash={} outcome=contradiction observed={obs}",
                    entry.record_id,
                    resource_hash(&entry.resource_id),
                ));
            }
        }
    }

    writer.close_clean(logger);

    let outcome = if incomplete_count > 0 || writer.is_degraded() {
        RestoreOwnedOutcome::Incomplete
    } else if unverified_count > 0 {
        RestoreOwnedOutcome::RestoredUnverified
    } else {
        RestoreOwnedOutcome::VerifiedComplete
    };

    lines.push(format!(
        "status={} unverified={} incomplete={} foreign_live={}",
        outcome.status_code(),
        unverified_count,
        incomplete_count,
        foreign_live_entries,
    ));
    (outcome, lines)
}

#[cfg(any(windows, test))]
fn count_live_foreign_entries(
    fs: &dyn JournalFs,
    journal_dir: &Path,
    own_session_id: Option<u32>,
    live_sessions: Option<&HashSet<u32>>,
) -> usize {
    let Ok(files) = fs.list_session_files(journal_dir) else {
        return 1;
    };
    let mut foreign = 0usize;
    for file in files {
        if file.is_temp {
            continue;
        }
        let is_own = match (own_session_id, file.session_id, file.is_unknown_session) {
            (Some(own), Some(sid), false) => own == sid,
            (None, None, true) => true,
            _ => false,
        };
        if is_own {
            continue;
        }
        let is_live = match (file.session_id, live_sessions) {
            (Some(sid), Some(live)) => live.contains(&sid),
            (Some(_), None) => true,
            _ => false,
        };
        if is_live {
            let count = fs
                .read_to_string(&file.path)
                .ok()
                .flatten()
                .and_then(|txt| parse_journal(&txt).ok())
                .map(|doc| doc.entries.len())
                .unwrap_or(1);
            foreign += count;
        }
    }
    foreign
}

/// Discards unresolved journal records via `--forget` while holding the per-user gate.
///
/// [`ForgetTarget::All`] also deletes the journals set aside, for the sessions whose records it can
/// discard: this one, the unknown one and those that Windows confirms are gone.
#[cfg(any(windows, test))]
#[allow(clippy::too_many_arguments)]
pub fn run_forget_with(
    target: &ForgetTarget,
    journal_dir: PathBuf,
    own_session_id: Option<u32>,
    core_running: Result<bool, u32>,
    live_sessions: Option<&HashSet<u32>>,
    gate: &dyn MutationGate,
    fs: Arc<dyn JournalFs>,
    clock: Arc<dyn Clock>,
    logger: &Logger,
) -> (u8, Vec<String>) {
    let mut lines = Vec::new();
    match core_running {
        Ok(true) => {
            lines.push("status=refused reason=core_running".to_string());
            return (5, lines);
        }
        Ok(false) => {}
        Err(code) => {
            lines.push(format!(
                "status=refused reason=core_check_failed error_code={code}"
            ));
            return (5, lines);
        }
    }

    let lease = match gate.try_acquire() {
        Ok(lease) => lease,
        Err(err) => {
            lines.push(format!("status=refused reason={}", err.as_str()));
            return (5, lines);
        }
    };

    let writer = JournalWriter::open(lease, journal_dir, own_session_id, fs, clock, logger);
    if writer.is_degraded() {
        lines.push("status=failed reason=journal_degraded".to_string());
        return (4, lines);
    }

    let _ = migrate_inactive_sessions(&writer, own_session_id, live_sessions, true, logger);
    if writer.is_degraded() {
        lines.push("status=failed reason=journal_migration_degraded".to_string());
        return (4, lines);
    }

    // Listed before anything is discarded, so that a folder that cannot be listed changes nothing.
    let mut set_aside = Vec::new();
    let mut kept = 0usize;
    if *target == ForgetTarget::All {
        match writer.fs().list_set_aside_files(writer.journal_dir()) {
            Ok(files) => {
                let total = files.len();
                set_aside = files;
                set_aside.retain(|file| match file.session_id {
                    None => true,
                    Some(id) => {
                        own_session_id == Some(id)
                            || live_sessions.is_some_and(|live| !live.contains(&id))
                    }
                });
                kept = total - set_aside.len();
            }
            Err(err) => {
                lines.push(format!(
                    "status=failed reason=set_aside_list_failed os_error={}",
                    err.raw_os_error().unwrap_or(-1)
                ));
                return (4, lines);
            }
        }
    }

    let mut removed = 0usize;
    let res = writer.mutate_batch(
        |entries| {
            let before = entries.len();
            match target {
                ForgetTarget::All => entries.clear(),
                ForgetTarget::RecordId(id) => entries.retain(|e| e.record_id != *id),
            }
            removed = before.saturating_sub(entries.len());
            removed > 0
        },
        logger,
    );
    if res.is_err() {
        lines.push("status=failed reason=journal_write_failed".to_string());
        return (4, lines);
    }
    let mut set_aside_removed = 0usize;
    let mut failure = None;
    for file in &set_aside {
        match writer.fs().remove_file_if_exists(&file.path) {
            Ok(()) => set_aside_removed += 1,
            Err(err) => failure = Some(err.raw_os_error().unwrap_or(-1)),
        }
    }
    writer.close_clean(logger);
    let mut counts = format!("removed={removed}");
    if *target == ForgetTarget::All {
        kept += set_aside.len() - set_aside_removed;
        counts += &format!(" set_aside_removed={set_aside_removed} set_aside_kept={kept}");
    }
    if let Some(code) = failure {
        lines.push(format!(
            "status=failed reason=set_aside_remove_failed os_error={code} {counts}"
        ));
        return (4, lines);
    }
    lines.push(format!("status=ok {counts}"));
    (0, lines)
}

/// Persists `--opt-in` for `resource_id` into `config_path` offline without touching any journal files.
#[cfg(test)]
pub fn run_opt_in_with(
    config_path: &Path,
    resource_id: &str,
    wake_at_lock: Option<bool>,
) -> (u8, Vec<String>) {
    let lock = crate::gate::test_support::FakeConfigLock::new();
    update_opt_state_locked(
        Ok(false),
        &lock,
        config_path,
        resource_id,
        true,
        wake_at_lock,
        500,
    )
}

/// Persists `--opt-out` for `resource_id` into `config_path` offline without touching any journal files.
#[cfg(test)]
pub fn run_opt_out_with(
    config_path: &Path,
    resource_id: &str,
    wake_at_lock: Option<bool>,
) -> (u8, Vec<String>) {
    let lock = crate::gate::test_support::FakeConfigLock::new();
    update_opt_state_locked(
        Ok(false),
        &lock,
        config_path,
        resource_id,
        false,
        wake_at_lock,
        500,
    )
}

/// Offline-only, lock-serialized `--opt-in` / `--opt-out` update of `monitors.json`.
///
/// Refuses immediately with exit code `5` if a core process is running (`core_running != Ok(false)`)
/// or if `config_lock` cannot be exclusively acquired within `max_lock_wait_ms` (e.g., another
/// session or custom `--config-dir` core holds the shared lock).
#[cfg(any(windows, test))]
#[allow(dead_code)]
pub fn update_opt_state_locked(
    core_running: Result<bool, u32>,
    config_lock: &dyn ConfigLock,
    config_path: &Path,
    resource_id: &str,
    opted_in: bool,
    wake_at_lock: Option<bool>,
    max_lock_wait_ms: u64,
) -> (u8, Vec<String>) {
    edit_config_offline(
        || core_running,
        config_lock,
        max_lock_wait_ms,
        || update_opt_state_with(config_path, resource_id, opted_in, wake_at_lock),
    )
}

#[cfg(any(windows, test))]
fn check_core_offline(core_running: Result<bool, u32>) -> Option<(u8, Vec<String>)> {
    match core_running {
        Ok(true) => Some((5, vec!["status=refused reason=core_running".to_string()])),
        Ok(false) => None,
        Err(code) => Some((
            5,
            vec![format!(
                "status=refused reason=core_check_failed error_code={code}"
            )],
        )),
    }
}

#[cfg(any(windows, test))]
fn edit_config_offline(
    mut probe_core_running: impl FnMut() -> Result<bool, u32>,
    config_lock: &dyn ConfigLock,
    max_lock_wait_ms: u64,
    edit: impl FnOnce() -> (u8, Vec<String>),
) -> (u8, Vec<String>) {
    if let Some(refused) = check_core_offline(probe_core_running()) {
        return refused;
    }

    let start = std::time::Instant::now();
    let budget = std::time::Duration::from_millis(max_lock_wait_ms);
    let _lease = loop {
        match config_lock.try_acquire_exclusive() {
            Ok(lease) => break lease,
            Err(GateError::IoError { code }) => {
                return (
                    5,
                    vec![format!(
                        "status=refused reason=config_lock_io_error error_code={code}"
                    )],
                );
            }
            Err(GateError::AlreadyHeld) => {
                let elapsed = start.elapsed();
                if elapsed >= budget {
                    return (5, vec!["status=refused reason=config_locked".to_string()]);
                }
                std::thread::sleep(std::time::Duration::from_millis(10).min(budget - elapsed));
                if let Some(refused) = check_core_offline(probe_core_running()) {
                    return refused;
                }
            }
        }
    };

    if let Some(refused) = check_core_offline(probe_core_running()) {
        return refused;
    }

    edit()
}

#[cfg(any(windows, test))]
fn update_opt_state_with(
    config_path: &Path,
    resource_id: &str,
    opted_in: bool,
    wake_at_lock: Option<bool>,
) -> (u8, Vec<String>) {
    let mut config = match MonitorsConfig::load_strict(config_path) {
        Ok(cfg) => cfg,
        Err(err) => {
            return (
                4,
                vec![format!("status=failed reason={}", err.reason_code())],
            );
        }
    };

    let wake_at_lock_screen = wake_at_lock.unwrap_or_else(|| {
        if opted_in {
            extract_edid_model_id(resource_id)
                .as_deref()
                .and_then(lookup_quirk)
                .is_some_and(|q| q.default_wake_at_lock_screen)
        } else {
            config
                .get(resource_id)
                .map(|s| s.wake_at_lock_screen)
                .unwrap_or(false)
        }
    });

    config.set(
        resource_id,
        MonitorInstanceSettings {
            opted_in,
            wake_at_lock_screen,
        },
    );

    if let Err(err) = config.save(config_path) {
        return (
            4,
            vec![format!(
                "status=failed reason=config_write_failed os_error={}",
                err.raw_os_error().unwrap_or(-1)
            )],
        );
    }

    let action = if opted_in { "opt_in" } else { "opt_out" };
    (
        0,
        vec![format!(
            "status=ok action={action} resource_id={resource_id} resource_hash={} opted_in={opted_in} wake_at_lock={wake_at_lock_screen}",
            resource_hash(resource_id),
        )],
    )
}

#[cfg(windows)]
pub fn run_opt_in(
    resource_id: String,
    wake_at_lock: Option<bool>,
    config_dir_override: Option<PathBuf>,
) -> ExitCode {
    run_opt_command(&resource_id, true, wake_at_lock, config_dir_override)
}

#[cfg(not(windows))]
pub fn run_opt_in(
    _resource_id: String,
    _wake_at_lock: Option<bool>,
    _config_dir_override: Option<PathBuf>,
) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(windows)]
pub fn run_opt_out(
    resource_id: String,
    wake_at_lock: Option<bool>,
    config_dir_override: Option<PathBuf>,
) -> ExitCode {
    run_opt_command(&resource_id, false, wake_at_lock, config_dir_override)
}

#[cfg(not(windows))]
pub fn run_opt_out(
    _resource_id: String,
    _wake_at_lock: Option<bool>,
    _config_dir_override: Option<PathBuf>,
) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(windows)]
fn run_opt_command(
    resource_id: &str,
    opted_in: bool,
    wake_at_lock: Option<bool>,
    config_dir_override: Option<PathBuf>,
) -> ExitCode {
    run_config_command(config_dir_override, |config_dir| {
        update_opt_state_with(
            &crate::paths::monitors_config_path(config_dir),
            resource_id,
            opted_in,
            wake_at_lock,
        )
    })
}

#[cfg(windows)]
pub fn run_keep_awake(enabled: bool, config_dir_override: Option<PathBuf>) -> ExitCode {
    run_config_command(config_dir_override, |config_dir| {
        update_keep_awake(&crate::paths::keep_awake_config_path(config_dir), enabled)
    })
}

#[cfg(not(windows))]
pub fn run_keep_awake(_enabled: bool, _config_dir_override: Option<PathBuf>) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(any(windows, test))]
fn update_keep_awake(path: &Path, enabled: bool) -> (u8, Vec<String>) {
    use crate::keep_awake::config::{self, PrepareEditError};

    let mut lines = Vec::new();
    match config::backup_before_edit(path) {
        Ok(Some(suffix)) => lines.push(format!(
            "status=ok action=keep_awake_config_backup suffix=.corrupt-{suffix}"
        )),
        Ok(None) => {}
        Err(PrepareEditError::UnsupportedVersion) => {
            return (4, vec!["status=failed reason=config_corrupt".to_owned()]);
        }
        Err(PrepareEditError::Read) => {
            return (
                4,
                vec!["status=failed reason=config_read_failed".to_owned()],
            );
        }
        Err(PrepareEditError::Backup(error)) => {
            return (
                4,
                vec![format!(
                    "status=failed reason=config_backup_failed os_error={}",
                    error.raw_os_error().unwrap_or(-1)
                )],
            );
        }
    }
    if let Err(err) = config::save(path, enabled) {
        lines.push(format!(
            "status=failed reason=config_write_failed os_error={}",
            err.raw_os_error().unwrap_or(-1)
        ));
        return (4, lines);
    }
    lines.push(format!("status=ok action=keep_awake enabled={enabled}"));
    (0, lines)
}

#[cfg(windows)]
fn run_config_command(
    config_dir_override: Option<PathBuf>,
    edit: impl FnOnce(&Path) -> (u8, Vec<String>),
) -> ExitCode {
    use crate::gate::win32::Win32ConfigLock;
    use crate::paths::{monitors_config_lock_path, resolve_config_dir};
    use crate::singleton;

    let config_dir = match resolve_config_dir(config_dir_override) {
        Ok(dir) => dir,
        Err(_) => {
            write_stderr_line("status=failed reason=config_dir_unavailable");
            return ExitCode::from(4);
        }
    };
    let config_lock = Win32ConfigLock::new(monitors_config_lock_path(&config_dir));
    let (code, lines) = edit_config_offline(singleton::is_running, &config_lock, 500, || {
        edit(&config_dir)
    });
    write_stdout_lines(&lines);
    ExitCode::from(code)
}

/// Reports live discovered monitor topology alongside persisted configuration from `monitors.json`.
#[cfg(windows)]
pub fn run_list_monitors(config_dir_override: Option<PathBuf>) -> ExitCode {
    use crate::monitors::discovery::MonitorDiscovery as _;
    use crate::monitors::discovery::win32::Win32Discovery;
    use crate::paths::{monitors_config_path, resolve_config_dir};

    let config = match resolve_config_dir(config_dir_override) {
        Ok(dir) => MonitorsConfig::load_fail_closed(&monitors_config_path(&dir), None),
        Err(_) => MonitorsConfig::default(),
    };

    match Win32Discovery.enumerate() {
        Ok(snapshot) => {
            let lines = format_list_monitors(&snapshot, &config);
            write_stdout_lines(&lines);
            ExitCode::SUCCESS
        }
        Err(code) => {
            write_stderr_line(&format!(
                "status=failed reason=discovery_failed error_code={code}"
            ));
            ExitCode::from(1)
        }
    }
}

#[cfg(not(windows))]
pub fn run_list_monitors(_config_dir_override: Option<PathBuf>) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(windows)]
pub fn run_restore_owned(journal_dir_override: Option<PathBuf>) -> ExitCode {
    let journal_dir = match crate::paths::resolve_journal_dir(journal_dir_override) {
        Ok(dir) => dir,
        Err(_) => {
            write_stderr_line("status=refused reason=journal_dir_unavailable");
            return ExitCode::from(5);
        }
    };
    let (outcome, lines) = restore_owned(journal_dir, crate::singleton::is_running);
    if outcome == RestoreOwnedOutcome::Refused("canonical_gate_dir_unavailable") {
        write_stderr_line(&lines[0]);
    } else {
        write_stdout_lines(&lines);
    }
    ExitCode::from(outcome.exit_code())
}

#[cfg(windows)]
fn restore_owned(
    journal_dir: PathBuf,
    probe_core_running: impl FnOnce() -> Result<bool, u32>,
) -> (RestoreOwnedOutcome, Vec<String>) {
    use crate::clock::SystemClock;
    use crate::gate::build_journal_gate;
    use crate::journal::store::RealJournalFs;
    use crate::monitors::ddc::win32::Win32DdcBackend;
    use crate::monitors::discovery::win32::Win32Discovery;
    use crate::platform::wts;
    let gate = match build_journal_gate(&journal_dir) {
        Ok(g) => g,
        Err(()) => {
            return (
                RestoreOwnedOutcome::Refused("canonical_gate_dir_unavailable"),
                vec!["status=refused reason=canonical_gate_dir_unavailable".to_owned()],
            );
        }
    };
    let own_sid = wts::query_session_id().ok();
    let remote = wts::is_remote_session();
    let auth = wts::query_session_auth(own_sid, remote);
    let logger = Logger::open_or_degraded(None);
    let live_sessions = wts::enumerate_live_sessions(&logger);
    let fs = Arc::new(RealJournalFs);
    let clock = Arc::new(SystemClock::new());

    run_restore_owned_with(
        journal_dir,
        own_sid,
        probe_core_running(),
        auth,
        live_sessions.as_ref(),
        &gate,
        fs,
        &Win32Discovery,
        &Win32DdcBackend,
        clock,
        &logger,
    )
}

#[cfg(not(windows))]
pub fn run_restore_owned(_journal_dir_override: Option<PathBuf>) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(windows)]
fn autostart_logger() -> Logger {
    // CLI invocations can run beside the core. Keep their rotation separate from core.log.
    let directory = crate::paths::default_data_dir()
        .ok()
        .map(|root| root.join("logs").join("autostart"));
    Logger::open_or_degraded(directory.as_deref())
}

#[cfg(windows)]
fn write_autostart_retry_hint(key: &str) {
    let locale = crate::i18n::windows_ui_language();
    let text = crate::i18n::tray_text(key, locale.as_deref(), |_, _| {});
    write_stderr_line(&text);
}

#[cfg(windows)]
pub fn run_autostart(action: crate::autostart::Action) -> ExitCode {
    let logger = autostart_logger();
    match crate::platform::autostart::run(action, &logger) {
        Ok(status) => {
            write_stdout_lines(&[status.code().to_owned()]);
            ExitCode::SUCCESS
        }
        Err(failure) => {
            write_stderr_line(&failure.line());
            if failure.is_uncertain() {
                write_autostart_retry_hint("tray-status-autostart-uncertain");
            }
            ExitCode::from(6)
        }
    }
}

#[cfg(not(windows))]
pub fn run_autostart(_action: crate::autostart::Action) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(any(windows, test))]
fn uninstall_with(
    restore: impl FnOnce() -> (RestoreOwnedOutcome, Vec<String>),
    remove_task: impl FnOnce() -> Result<crate::autostart::Status, crate::autostart::Failure>,
    paths: &[(&str, &Path)],
) -> (u8, Vec<String>) {
    let (outcome, mut lines) = restore();
    if matches!(outcome, RestoreOwnedOutcome::Refused(_)) {
        return (outcome.exit_code(), lines);
    }
    // Preserve recovery evidence for every outcome. Removing the logon task also prevents
    // automatic starts while the user decides what to do with unresolved recovery records.
    let code = match remove_task() {
        Ok(status) => {
            lines.push(format!("autostart={}", status.code()));
            outcome.exit_code()
        }
        Err(failure) => {
            lines.push(failure.line());
            match outcome {
                RestoreOwnedOutcome::VerifiedComplete => 6,
                RestoreOwnedOutcome::RestoredUnverified => 7,
                RestoreOwnedOutcome::Incomplete => 8,
                RestoreOwnedOutcome::Refused(_) => unreachable!(),
            }
        }
    };
    for (label, path) in paths {
        lines.push(format!("{label}={}", path.display()));
    }
    (code, lines)
}

#[cfg(any(windows, test))]
fn uninstall_locations<'a>(
    executable: &'a Path,
    config_dir: &'a Path,
    logs_dir: &'a Path,
    journal_dir: &'a Path,
) -> [(&'static str, &'a Path); 5] {
    [
        ("executable", executable),
        (
            "install_dir",
            executable.parent().expect("executable has a parent"),
        ),
        ("config_dir", config_dir),
        ("logs_dir", logs_dir),
        ("journal_dir", journal_dir),
    ]
}

#[cfg(windows)]
pub fn run_uninstall(journal_dir_override: Option<PathBuf>) -> ExitCode {
    use crate::singleton::{self, AcquireResult};

    // Reserve the same-session singleton through recovery and task removal. The exclusive
    // configuration lock checks for cores in other sessions using the standard configuration.
    let guard = singleton::acquire().map(|result| match result {
        AcquireResult::Acquired(guard) => Some(guard),
        AcquireResult::AlreadyRunning => None,
    });
    let mut retry_later = false;
    let (code, lines) = uninstall_when_stopped(guard, || {
        uninstall_while_stopped(journal_dir_override, &mut retry_later)
    });
    write_stdout_lines(&lines);
    if retry_later {
        write_autostart_retry_hint("tray-status-autostart-uninstall-retry");
    }
    ExitCode::from(code)
}

#[cfg(any(windows, test))]
fn uninstall_when_stopped<G>(
    guard: Result<Option<G>, u32>,
    uninstall: impl FnOnce() -> (u8, Vec<String>),
) -> (u8, Vec<String>) {
    let running = guard.as_ref().map(Option::is_none).map_err(|&code| code);
    if let Some(refused) = check_core_offline(running) {
        return refused;
    }
    uninstall()
}

#[cfg(windows)]
fn uninstall_while_stopped(
    journal_dir_override: Option<PathBuf>,
    retry_later: &mut bool,
) -> (u8, Vec<String>) {
    use crate::gate::win32::Win32ConfigLock;
    use crate::paths::{default_data_dir, monitors_config_lock_path};

    let Ok(data_dir) = default_data_dir() else {
        return (
            9,
            vec!["status=failed reason=data_dir_unavailable".to_owned()],
        );
    };
    let executable = match std::env::current_exe() {
        Ok(path) if path.parent().is_some() => path,
        _ => {
            return (
                9,
                vec!["status=failed reason=install_dir_unavailable".to_owned()],
            );
        }
    };
    let config_dir = data_dir.join("config");
    let logs_dir = data_dir.join("logs");
    let journal_dir = journal_dir_override.unwrap_or_else(|| data_dir.join("journal"));
    let config_lock = Win32ConfigLock::new(monitors_config_lock_path(&config_dir));
    edit_config_offline(
        || Ok(false),
        &config_lock,
        500,
        || {
            let operation = match crate::platform::autostart::Operation::acquire() {
                Ok(operation) => operation,
                Err(failure) => {
                    return (
                        5,
                        vec![
                            "status=refused reason=autostart_lock".to_owned(),
                            failure.line(),
                        ],
                    );
                }
            };
            uninstall_with(
                || restore_owned(journal_dir.clone(), || Ok(false)),
                || {
                    operation
                        .run(crate::autostart::Action::Off, &autostart_logger())
                        .inspect_err(|failure| *retry_later = failure.is_uncertain())
                },
                &uninstall_locations(&executable, &config_dir, &logs_dir, &journal_dir),
            )
        },
    )
}

#[cfg(not(windows))]
pub fn run_uninstall(_journal_dir_override: Option<PathBuf>) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(windows)]
pub fn run_forget(target: ForgetTarget, journal_dir_override: Option<PathBuf>) -> ExitCode {
    use crate::clock::SystemClock;
    use crate::gate::build_journal_gate;
    use crate::journal::store::RealJournalFs;
    use crate::paths::resolve_journal_dir;
    use crate::platform::wts;
    use crate::singleton;

    let journal_dir = match resolve_journal_dir(journal_dir_override) {
        Ok(dir) => dir,
        Err(_) => {
            write_stderr_line("status=refused reason=journal_dir_unavailable");
            return ExitCode::from(5);
        }
    };
    let gate = match build_journal_gate(&journal_dir) {
        Ok(g) => g,
        Err(()) => {
            write_stderr_line("status=refused reason=canonical_gate_dir_unavailable");
            return ExitCode::from(5);
        }
    };
    let own_sid = wts::query_session_id().ok();
    let logger = Logger::open_or_degraded(None);
    let live_sessions = wts::enumerate_live_sessions(&logger);
    let fs = Arc::new(RealJournalFs);
    let clock = Arc::new(SystemClock::new());

    let (code, lines) = run_forget_with(
        &target,
        journal_dir,
        own_sid,
        singleton::is_running(),
        live_sessions.as_ref(),
        &gate,
        fs,
        clock,
        &logger,
    );
    write_stdout_lines(&lines);
    ExitCode::from(code)
}

#[cfg(not(windows))]
pub fn run_forget(_target: ForgetTarget, _journal_dir_override: Option<PathBuf>) -> ExitCode {
    write_stderr_line("status=failed reason=windows_required");
    ExitCode::from(1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn uninstall_restores_before_removing_the_task_and_lists_leftovers() {
        use crate::autostart::test_support::FakeScheduler;
        use crate::autostart::{Action, Task};
        use std::cell::Cell;

        let fake = FakeScheduler::default();
        let task = Task::new("S-1-5-21-100-200-300-1001");
        let executable = Path::new(r"C:\Example\bin").join("powertamer.exe");
        let exe = || Ok(executable.display().to_string());
        task.execute(&fake, Action::On, exe).unwrap();
        let restored = Cell::new(false);
        let (code, lines) = uninstall_when_stopped(Ok(Some(())), || {
            uninstall_with(
                || {
                    assert_eq!(fake.removals.get(), 0);
                    restored.set(true);
                    (
                        RestoreOwnedOutcome::VerifiedComplete,
                        vec!["status=verified_complete".into()],
                    )
                },
                || {
                    assert!(restored.get());
                    task.execute(&fake, Action::Off, exe)
                        .map(|(status, _)| status)
                },
                &uninstall_locations(
                    &executable,
                    Path::new(r"C:\Example\config"),
                    Path::new(r"C:\Example\logs"),
                    Path::new(r"C:\Example\journal"),
                ),
            )
        });
        assert_eq!(code, 0);
        assert!(fake.tasks.borrow().is_empty());
        let executable_line = format!("executable={}", executable.display());
        assert_eq!(
            lines,
            [
                "status=verified_complete",
                "autostart=off",
                &executable_line,
                r"install_dir=C:\Example\bin",
                r"config_dir=C:\Example\config",
                r"logs_dir=C:\Example\logs",
                r"journal_dir=C:\Example\journal",
            ]
        );
    }

    #[test]
    fn uninstall_reports_uncertainty_and_checks_absence_after_a_late_create() {
        use crate::autostart::test_support::FakeScheduler;
        use crate::autostart::{Action, Failure, PENDING_MUTATION_BOUND, Task};
        use std::time::Duration;

        let fake = FakeScheduler::default();
        let sid = "S-1-5-21-100-200-300-1001";
        let executable = || Ok(r"C:\Example\powertamer.exe".to_owned());
        fake.defer_next_create.set(true);
        assert_eq!(
            Task::new(sid).execute(&fake, Action::On, executable),
            Err(Failure::uncertain("create_task", 1460)),
        );
        let uninstall = || {
            uninstall_with(
                || (RestoreOwnedOutcome::VerifiedComplete, Vec::new()),
                || {
                    Task::new(sid)
                        .execute(&fake, Action::Off, executable)
                        .map(|(status, _)| status)
                },
                &[],
            )
        };
        fake.advance_time(PENDING_MUTATION_BOUND - Duration::from_secs(1));
        let (code, lines) = uninstall();
        assert_eq!(code, 6);
        assert_eq!(
            lines,
            ["status=uncertain reason=autostart_mutation_pending os_error=0 retry=later"]
        );
        assert_eq!(fake.removals.get(), 0);

        fake.land_deferred_create();
        fake.ignore_removal.set(true);
        let (code, lines) = uninstall();
        assert_eq!(code, 6);
        assert_eq!(
            lines,
            ["status=failed reason=verify_task_absent schtasks_exit_code=0"]
        );
        assert_eq!(fake.tasks.borrow().len(), 1);

        fake.ignore_removal.set(false);
        assert_eq!(uninstall(), (0, vec!["autostart=off".to_owned()]));
        assert!(fake.tasks.borrow().is_empty());
    }

    #[test]
    fn uninstall_expires_an_unobserved_create_and_removes_the_old_task() {
        use crate::autostart::test_support::FakeScheduler;
        use crate::autostart::{Action, Failure, PENDING_MUTATION_BOUND, Scheduler, Task};
        use std::time::Duration;

        let fake = FakeScheduler::default();
        let task = Task::new("S-1-5-21-100-200-300-1001");
        let executable = || Ok(r"C:\Example\powertamer.exe".to_owned());
        task.execute(&fake, Action::On, executable).unwrap();
        fake.defer_next_create.set(true);
        assert_eq!(
            task.execute(&fake, Action::On, executable),
            Err(Failure::uncertain("create_task", 1460))
        );
        fake.advance_time(PENDING_MUTATION_BOUND + Duration::from_millis(1));
        let queries = fake.queries.get();
        let (code, lines) = uninstall_with(
            || (RestoreOwnedOutcome::VerifiedComplete, Vec::new()),
            || {
                task.execute(&fake, Action::Off, executable)
                    .map(|(status, _)| status)
            },
            &[],
        );
        assert_eq!((code, lines), (0, vec!["autostart=off".to_owned()]));
        assert_eq!(fake.pending_mutation(), Ok(None));
        assert_eq!(fake.queries.get(), queries + 2);
        assert_eq!(fake.removals.get(), 1);
        assert!(fake.tasks.borrow().is_empty());
    }

    #[test]
    fn uninstall_treats_a_shared_portable_folder_and_custom_journal_as_locations() {
        let shared = Path::new("Downloads");
        let executable = shared.join("powertamer.exe");
        let custom_journal = shared.join("notes");
        let (_, lines) = uninstall_with(
            || (RestoreOwnedOutcome::Incomplete, Vec::new()),
            || Ok(crate::autostart::Status::Off),
            &uninstall_locations(
                &executable,
                Path::new("config"),
                Path::new("logs"),
                &custom_journal,
            ),
        );
        assert_eq!(
            lines,
            [
                "autostart=off".to_owned(),
                format!("executable={}", executable.display()),
                "install_dir=Downloads".to_owned(),
                "config_dir=config".to_owned(),
                "logs_dir=logs".to_owned(),
                format!("journal_dir={}", custom_journal.display()),
            ]
        );
    }

    #[test]
    fn uninstall_refuses_before_restoration_or_task_removal_if_core_is_running() {
        let (code, lines) =
            uninstall_when_stopped::<()>(Ok(None), || panic!("uninstall must be offline"));
        assert_eq!(code, 5);
        assert_eq!(lines, ["status=refused reason=core_running"]);
        let (code, _) =
            uninstall_when_stopped::<()>(Err(5), || panic!("unknown core state must fail closed"));
        assert_eq!(code, 5);
        let (code, _) = uninstall_with(
            || (RestoreOwnedOutcome::Refused("gate_held"), Vec::new()),
            || panic!("must leave the task after a refusal"),
            &[],
        );
        assert_eq!(code, 5);
    }

    #[test]
    fn uninstall_preserves_the_outcome_of_recovery_and_task_removal() {
        use crate::autostart::{Failure, Status};

        for (outcome, removal_ok, removal_failed) in [
            (RestoreOwnedOutcome::VerifiedComplete, 0, 6),
            (RestoreOwnedOutcome::RestoredUnverified, 3, 7),
            (RestoreOwnedOutcome::Incomplete, 4, 8),
        ] {
            let restore = || (outcome, vec![format!("status={}", outcome.status_code())]);
            let (code, lines) = uninstall_with(restore, || Ok(Status::Off), &[]);
            assert_eq!(code, removal_ok);
            assert_eq!(lines[1], "autostart=off");
            let (code, lines) =
                uninstall_with(restore, || Err(Failure::schtasks("delete_task", 5)), &[]);
            assert_eq!(code, removal_failed);
            assert_eq!(
                lines[1],
                "status=failed reason=delete_task schtasks_exit_code=5"
            );
        }
    }

    use super::*;
    use crate::clock::test_support::FakeClock;
    use crate::gate::test_support::FakeGate;
    use crate::journal::codec::serialize_journal;
    use crate::journal::model::{JournalFile, MutationKind, PolicyLayer};
    use crate::journal::store::test_support::FakeJournalFs;
    use crate::monitors::ddc::DdcError;
    use crate::monitors::ddc::test_support::{FakeDdcBackend, FakeMonitorBehavior};
    use crate::monitors::discovery::test_support::FakeDiscovery;

    const MON_A: &str =
        r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

    fn seed_off_entry(record_id: &str, resource_id: &str, phase: EntryPhase) -> JournalEntry {
        JournalEntry {
            record_id: record_id.to_string(),
            resource_id: resource_id.to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: Some(4),
            phase,
            confidence: Confidence::Presumed,
            generation: 2,
            updated_at_utc: "2024-02-29T12:00:00.000Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        }
    }

    fn auth_ok() -> SessionAuth {
        SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        }
    }

    #[test]
    fn list_monitors_emits_codes_and_data_only() {
        let snap = DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        };
        let empty = MonitorsConfig::default();
        let lines = format_list_monitors(&snap, &empty);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("model=AUS2700"));
        assert!(lines[0].contains("managed=true"));
        assert!(lines[0].contains("opted_in=false"));
        assert!(lines[0].contains("wake_at_lock=false"));

        let mut configured = MonitorsConfig::default();
        configured.set(
            MON_A,
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            },
        );
        let lines_cfg = format_list_monitors(&snap, &configured);
        assert!(lines_cfg[0].contains("opted_in=true"));
        assert!(lines_cfg[0].contains("wake_at_lock=true"));
    }

    #[test]
    fn opt_in_and_opt_out_persist_per_instance_settings_without_touching_journal() {
        let base = std::env::temp_dir().join(format!("powertamer-cli-opt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let config_path = base.join("config").join("monitors.json");
        let journal_dir = base.join("journal");
        std::fs::create_dir_all(&journal_dir).expect("create journal dir");
        let sentinel_journal = journal_dir.join("session-1.json");
        std::fs::write(&sentinel_journal, "untouched-journal").expect("seed journal");

        // 1. --opt-in without --wake-at-lock on AUS2700 uses quirk default (true).
        let (code_in, out_in) = run_opt_in_with(&config_path, MON_A, None);
        assert_eq!(code_in, 0);
        assert_eq!(out_in.len(), 1);
        assert!(out_in[0].contains("status=ok action=opt_in"));
        assert!(out_in[0].contains("opted_in=true wake_at_lock=true"));

        // 2. --opt-out without --wake-at-lock preserves existing wake_at_lock_screen and does
        //    NOT touch any journal files.
        let (code_out, out_out) = run_opt_out_with(&config_path, MON_A, None);
        assert_eq!(code_out, 0);
        assert!(out_out[0].contains("status=ok action=opt_out"));
        assert!(out_out[0].contains("opted_in=false wake_at_lock=true"));
        assert_eq!(
            std::fs::read_to_string(&sentinel_journal).expect("read sentinel"),
            "untouched-journal"
        );

        // 3. Explicit --wake-at-lock=false overrides quirk default on --opt-in.
        let (code_ov, out_ov) = run_opt_in_with(&config_path, MON_A, Some(false));
        assert_eq!(code_ov, 0);
        assert!(out_ov[0].contains("opted_in=true wake_at_lock=false"));

        // 4. Unknown EDID model defaults wake_at_lock_screen to false when omitted.
        let unknown_mon =
            r"\\?\DISPLAY#UNK9999#5&00000001&0&UID0009#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let (code_unk, out_unk) = run_opt_in_with(&config_path, unknown_mon, None);
        assert_eq!(code_unk, 0);
        assert!(out_unk[0].contains("opted_in=true wake_at_lock=false"));

        let loaded = MonitorsConfig::load_fail_closed(&config_path, None);
        assert_eq!(
            loaded.settings_or_default(MON_A),
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: false,
            }
        );
        assert_eq!(
            loaded.settings_or_default(unknown_mon),
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: false,
            }
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn offline_restore_keeps_missing_exact_identity_when_same_model_is_available() {
        let logger = Logger::open_or_degraded(None);
        let fs = Arc::new(FakeJournalFs::new());
        let journal_dir = PathBuf::from("journal");
        let journal_path = journal_dir.join("session-1.json");
        let original = serialize_journal(&JournalFile {
            schema_version: 1,
            entries: vec![seed_off_entry("rec-missing", MON_A, EntryPhase::Applied)],
        });
        fs.seed_file(&journal_path, &original);
        let candidate = "DISPLAY#AUS2700#same_model_test_interface";
        let discovery = FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY2", candidate)],
            ambiguous: Vec::new(),
        });
        let ddc = FakeDdcBackend::new();
        ddc.set_monitor(
            candidate,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );

        let (outcome, lines) = run_restore_owned_with(
            journal_dir,
            Some(1),
            Ok(false),
            auth_ok(),
            None,
            &FakeGate::new(),
            fs.clone(),
            &discovery,
            &ddc,
            Arc::new(FakeClock::new(1_709_210_096_789)),
            &logger,
        );

        assert_eq!(outcome, RestoreOwnedOutcome::Incomplete);
        assert_eq!(outcome.exit_code(), 4);
        assert!(
            lines
                .iter()
                .any(|line| line.ends_with("outcome=device_missing"))
        );
        assert!(ddc.calls().is_empty());
        assert_eq!(
            fs.read_raw(&journal_path).as_deref(),
            Some(original.as_str())
        );
    }

    #[test]
    fn case_17_and_21_restore_owned_refusal_and_uninstall_outcomes() {
        let log_dir =
            std::env::temp_dir().join(format!("powertamer-cli-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Logger::open(&log_dir).expect("logger");
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let gate = FakeGate::new();
        let ddc = FakeDdcBackend::new();
        ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        let disc = FakeDiscovery::new(DiscoverySnapshot {
            monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
            ambiguous: Vec::new(),
        });
        let jdir = PathBuf::from("journal");

        fs.seed_file(
            &jdir.join("session-1.json"),
            &serialize_journal(&JournalFile {
                schema_version: 1,
                entries: vec![seed_off_entry("rec-1", MON_A, EntryPhase::Applied)],
            }),
        );

        // 1. Refused if core mutex is held.
        let (out_mutex, _) = run_restore_owned_with(
            jdir.clone(),
            Some(1),
            Ok(true),
            auth_ok(),
            None,
            &gate,
            fs.clone(),
            &disc,
            &ddc,
            clock.clone(),
            &logger,
        );
        assert_eq!(out_mutex, RestoreOwnedOutcome::Refused("core_running"));
        assert_eq!(ddc.write_count(), 0);

        // 2. Refused if per-user gate is already held.
        let held_lease = gate.try_acquire().expect("hold gate");
        let (out_gate, _) = run_restore_owned_with(
            jdir.clone(),
            Some(1),
            Ok(false),
            auth_ok(),
            None,
            &gate,
            fs.clone(),
            &disc,
            &ddc,
            clock.clone(),
            &logger,
        );
        assert_eq!(out_gate, RestoreOwnedOutcome::Refused("gate_held"));
        assert_eq!(ddc.write_count(), 0);
        drop(held_lease);

        // 3. Restored, unverified when read-back unavailable.
        ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                post_write_readback_override: Some(Err(DdcError::ApiError {
                    op: "GetVCPFeatureAndVCPFeatureReply",
                    code: 31,
                })),
                ..FakeMonitorBehavior::default()
            },
        );
        let (out_unv, _) = run_restore_owned_with(
            jdir.clone(),
            Some(1),
            Ok(false),
            auth_ok(),
            None,
            &gate,
            fs.clone(),
            &disc,
            &ddc,
            clock.clone(),
            &logger,
        );
        assert_eq!(out_unv, RestoreOwnedOutcome::RestoredUnverified);
        assert!(!gate.is_held());

        // 4. Verified complete once reliable On is observed.
        ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 1,
                ..FakeMonitorBehavior::default()
            },
        );
        let (out_ok, _) = run_restore_owned_with(
            jdir.clone(),
            Some(1),
            Ok(false),
            auth_ok(),
            None,
            &gate,
            fs.clone(),
            &disc,
            &ddc,
            clock.clone(),
            &logger,
        );
        assert_eq!(out_ok, RestoreOwnedOutcome::VerifiedComplete);

        // 5. Incomplete when a monitor fails or is missing, and --forget clears it.
        fs.seed_file(
            &jdir.join("session-1.json"),
            &serialize_journal(&JournalFile {
                schema_version: 1,
                entries: vec![seed_off_entry("rec-2", MON_A, EntryPhase::Relinquished)],
            }),
        );
        disc.set_snapshot(DiscoverySnapshot::default());
        let (out_inc, _) = run_restore_owned_with(
            jdir.clone(),
            Some(1),
            Ok(false),
            auth_ok(),
            None,
            &gate,
            fs.clone(),
            &disc,
            &ddc,
            clock.clone(),
            &logger,
        );
        assert_eq!(out_inc, RestoreOwnedOutcome::Incomplete);

        let (forget_code, _) = run_forget_with(
            &ForgetTarget::RecordId("rec-2".to_string()),
            jdir.clone(),
            Some(1),
            Ok(false),
            None,
            &gate,
            fs.clone(),
            clock,
            &logger,
        );
        assert_eq!(forget_code, 0);
        assert!(!fs.all_paths().contains(&jdir.join("session-1.json")));

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    /// An offline command in session 1 with one monitor, over an in-memory journal folder.
    struct Offline {
        fs: Arc<FakeJournalFs>,
        gate: FakeGate,
        discovery: FakeDiscovery,
        ddc: FakeDdcBackend,
        logger: Logger,
    }

    impl Offline {
        fn new() -> Self {
            let ddc = FakeDdcBackend::new();
            ddc.set_monitor(MON_A, FakeMonitorBehavior::default());
            Self {
                fs: Arc::new(FakeJournalFs::new()),
                gate: FakeGate::new(),
                discovery: FakeDiscovery::new(DiscoverySnapshot {
                    monitors: vec![FakeDiscovery::make_monitor(r"\\.\DISPLAY1", MON_A)],
                    ambiguous: Vec::new(),
                }),
                ddc,
                logger: Logger::open_or_degraded(None),
            }
        }

        fn with_file(name: &str, contents: &[u8]) -> Self {
            let offline = Self::new();
            offline.seed(name, contents);
            offline
        }

        fn seed(&self, name: &str, contents: &[u8]) {
            self.fs
                .seed_bytes(&Path::new("journal").join(name), contents);
        }

        fn has(&self, name: &str) -> bool {
            self.fs
                .all_paths()
                .contains(&Path::new("journal").join(name))
        }

        fn restore(&self, live: Option<&[u32]>) -> (RestoreOwnedOutcome, Vec<String>) {
            let live = live.map(|ids| ids.iter().copied().collect::<HashSet<u32>>());
            run_restore_owned_with(
                PathBuf::from("journal"),
                Some(1),
                Ok(false),
                auth_ok(),
                live.as_ref(),
                &self.gate,
                self.fs.clone(),
                &self.discovery,
                &self.ddc,
                Arc::new(FakeClock::new(1_709_210_096_789)),
                &self.logger,
            )
        }

        fn forget(&self, target: ForgetTarget, live: Option<&[u32]>) -> (u8, Vec<String>) {
            let live = live.map(|ids| ids.iter().copied().collect::<HashSet<u32>>());
            run_forget_with(
                &target,
                PathBuf::from("journal"),
                Some(1),
                Ok(false),
                live.as_ref(),
                &self.gate,
                self.fs.clone(),
                Arc::new(FakeClock::new(1_709_210_096_789)),
                &self.logger,
            )
        }
    }

    const SET_ASIDE_1: &str = "session-1.json.corrupt-20240101T000000Z";
    const SET_ASIDE_7: &str = "session-7.json.corrupt-20240101T000000Z";
    const SET_ASIDE_UNKNOWN: &str = "session-unknown.json.corrupt-20240101T000000Z";

    #[test]
    fn a_journal_set_aside_is_never_verified_until_the_user_discards_it() {
        const NEWER: &[u8] = br#"{"schema_version":99,"entries":[]}"#;
        for (name, contents) in [
            // Set aside by this run.
            ("session-1.json", b"{broken".as_slice()),
            ("session-1.json", b"{\xff\xfe"),
            ("session-1.json", NEWER),
            ("session-7.json", b"{broken"),
            ("session-7.json", b"{\xff\xfe"),
            ("session-7.json", NEWER),
            ("session-unknown.json", b"{broken"),
            // Set aside by an earlier run.
            (SET_ASIDE_1, b"{broken"),
            ("session-1.json.unsupported-v99-20240101T000000Z", NEWER),
            (SET_ASIDE_7, b"{broken"),
            (SET_ASIDE_UNKNOWN, b"{broken"),
        ] {
            let offline = Offline::with_file(name, contents);
            for _ in 0..2 {
                let (outcome, lines) = offline.restore(Some(&[1]));
                assert_eq!(outcome, RestoreOwnedOutcome::Incomplete, "{name}");
                assert_eq!(outcome.exit_code(), 4);
                assert_eq!(
                    lines,
                    [
                        "journal_set_aside count=1",
                        "status=incomplete unverified=0 incomplete=1 foreign_live=0",
                    ],
                    "{name}"
                );
            }
            // Kept as it was, whatever its name is now.
            let paths = offline.fs.all_paths();
            assert_eq!(paths.len(), 1, "{name}");
            assert_eq!(
                offline.fs.read_raw(&paths[0]).unwrap(),
                String::from_utf8_lossy(contents)
            );

            assert_eq!(
                offline.forget(ForgetTarget::All, Some(&[1])),
                (
                    0,
                    vec!["status=ok removed=0 set_aside_removed=1 set_aside_kept=0".to_owned()]
                ),
                "{name}"
            );
            assert!(offline.fs.all_paths().is_empty(), "{name}");
            let (outcome, _) = offline.restore(Some(&[1]));
            assert_eq!(outcome, RestoreOwnedOutcome::VerifiedComplete, "{name}");
        }
    }

    #[test]
    fn a_readable_empty_journal_or_none_is_still_verified() {
        let empty = serialize_journal(&JournalFile {
            schema_version: 1,
            entries: Vec::new(),
        });
        for offline in [
            Offline::new(),
            Offline::with_file("session-1.json", empty.as_bytes()),
        ] {
            assert_eq!(
                offline.restore(Some(&[1])),
                (
                    RestoreOwnedOutcome::VerifiedComplete,
                    vec![
                        "status=verified_complete unverified=0 incomplete=0 foreign_live=0"
                            .to_owned()
                    ]
                )
            );
        }
    }

    #[test]
    fn readable_records_are_restored_beside_a_journal_set_aside() {
        let offline = Offline::with_file(SET_ASIDE_7, b"{broken");
        let journal = serialize_journal(&JournalFile {
            schema_version: 1,
            entries: vec![seed_off_entry("rec-1", MON_A, EntryPhase::Applied)],
        });
        offline.seed("session-1.json", journal.as_bytes());
        offline.ddc.set_monitor(
            MON_A,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );

        // Even when the sessions cannot be listed.
        let (outcome, lines) = offline.restore(None);
        assert_eq!(outcome, RestoreOwnedOutcome::Incomplete);
        assert_eq!(lines[0], "journal_set_aside count=1");
        assert!(lines[1].ends_with("outcome=verified_on"));
        assert_eq!(offline.ddc.current_vcp_0xd6(MON_A), Some(1));
        assert!(!offline.has("session-1.json"));
        assert!(offline.has(SET_ASIDE_7));
    }

    #[test]
    fn a_journal_set_aside_is_reported_when_monitors_cannot_be_listed() {
        let offline = Offline::with_file("session-1.json", b"{broken");
        offline.discovery.set_enumerate_error(Some(87));
        let (outcome, lines) = offline.restore(Some(&[1]));
        assert_eq!(outcome, RestoreOwnedOutcome::Incomplete);
        assert_eq!(
            lines,
            [
                "journal_set_aside count=1",
                "status=incomplete reason=discovery_failed error_code=87",
            ]
        );
    }

    #[test]
    fn a_folder_or_file_that_cannot_be_used_is_never_verified_nor_forgotten() {
        let failing = |name: &str, fail: fn(&FakeJournalFs)| {
            let offline = Offline::with_file(name, b"{broken");
            fail(&offline.fs);
            offline
        };
        for (offline, restore_line, forget_line) in [
            // The folder itself: listing the other sessions' journals fails first.
            (
                failing(SET_ASIDE_1, |fs| fs.set_fail_session_list(true)),
                "status=incomplete reason=journal_migration_degraded",
                "status=failed reason=journal_migration_degraded",
            ),
            (
                failing(SET_ASIDE_1, |fs| fs.set_fail_set_aside_list(true)),
                "journal_set_aside error=list_failed os_error=5",
                "status=failed reason=set_aside_list_failed os_error=5",
            ),
            (
                failing("session-1.json", |fs| fs.set_fail_quarantine(true)),
                "status=incomplete reason=journal_degraded",
                "status=failed reason=journal_degraded",
            ),
            (
                failing("session-1.json", |fs| fs.set_fail_reads(true)),
                "status=incomplete reason=journal_degraded",
                "status=failed reason=journal_degraded",
            ),
            (
                failing("session-7.json", |fs| fs.set_fail_quarantine(true)),
                "status=incomplete reason=journal_migration_degraded",
                "status=failed reason=journal_migration_degraded",
            ),
        ] {
            let (outcome, lines) = offline.restore(Some(&[1]));
            assert_eq!(outcome, RestoreOwnedOutcome::Incomplete);
            assert_eq!(lines[0], restore_line);
            let (code, lines) = offline.forget(ForgetTarget::All, Some(&[1]));
            assert_eq!(code, 4);
            assert_eq!(lines, [forget_line]);
        }
    }

    #[test]
    fn uninstall_is_incomplete_with_a_journal_set_aside() {
        use crate::autostart::{Failure, Status};

        let offline = Offline::with_file("session-1.json", b"{broken");
        let restore = || offline.restore(Some(&[1]));
        let (code, lines) = uninstall_with(restore, || Ok(Status::Off), &[]);
        assert_eq!(code, 4);
        assert_eq!(lines[0], "journal_set_aside count=1");
        let (code, _) = uninstall_with(restore, || Err(Failure::schtasks("delete_task", 5)), &[]);
        assert_eq!(code, 8);
        assert_eq!(offline.fs.all_paths().len(), 1);
    }

    #[test]
    fn forget_all_discards_only_what_no_other_open_session_may_own() {
        let journal = serialize_journal(&JournalFile {
            schema_version: 1,
            entries: vec![seed_off_entry("rec-1", MON_A, EntryPhase::Applied)],
        });
        let similar = "session-1.json.corrupt-20240101T000000Z.bak";
        for (live, removed, kept, stays) in [
            (Some([1].as_slice()), 3, 0, false),
            (Some([1, 7].as_slice()), 2, 1, true),
            (None, 2, 1, true),
        ] {
            let offline = Offline::with_file("session-1.json", journal.as_bytes());
            for name in [SET_ASIDE_1, SET_ASIDE_7, SET_ASIDE_UNKNOWN, similar] {
                offline.seed(name, b"{broken");
            }
            // One record never takes the files with it.
            let one = offline.forget(ForgetTarget::RecordId("rec-0".to_owned()), live);
            assert_eq!(one, (0, vec!["status=ok removed=0".to_owned()]));
            assert_eq!(offline.fs.all_paths().len(), 5);

            assert_eq!(
                offline.forget(ForgetTarget::All, live),
                (
                    0,
                    vec![format!(
                        "status=ok removed=1 set_aside_removed={removed} set_aside_kept={kept}"
                    )]
                )
            );
            assert!(!offline.has(SET_ASIDE_1));
            assert!(!offline.has(SET_ASIDE_UNKNOWN));
            assert_eq!(offline.has(SET_ASIDE_7), stays);
            assert!(offline.has(similar));
        }
    }

    #[test]
    fn forget_all_fails_when_a_file_set_aside_cannot_be_deleted() {
        let offline = Offline::with_file(SET_ASIDE_1, b"{broken");
        offline.fs.set_fail_removals(true);
        assert_eq!(
            offline.forget(ForgetTarget::All, Some(&[1])),
            (
                4,
                vec![
                    "status=failed reason=set_aside_remove_failed os_error=5 removed=0 \
                     set_aside_removed=0 set_aside_kept=1"
                        .to_owned()
                ]
            )
        );
        assert!(offline.has(SET_ASIDE_1));
    }

    #[test]
    fn forget_all_leaves_files_set_aside_while_the_core_runs() {
        let offline = Offline::with_file(SET_ASIDE_1, b"{broken");
        let (code, lines) = run_forget_with(
            &ForgetTarget::All,
            PathBuf::from("journal"),
            Some(1),
            Ok(true),
            None,
            &offline.gate,
            offline.fs.clone(),
            Arc::new(FakeClock::new(1_709_210_096_789)),
            &offline.logger,
        );
        assert_eq!(code, 5);
        assert_eq!(lines, ["status=refused reason=core_running"]);
        assert!(offline.has(SET_ASIDE_1));
    }

    #[test]
    fn closed_stdout_pipe_does_not_panic() {
        struct ClosedPipeWriter {
            code: i32,
        }

        impl io::Write for ClosedPipeWriter {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Err(io::Error::from_raw_os_error(self.code))
            }

            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::from_raw_os_error(self.code))
            }
        }

        let lines = vec!["monitor model=AUS2700".to_string()];
        // Win32 ERROR_NO_DATA (232) and ERROR_BROKEN_PIPE (109) must return Ok(()) cleanly.
        let mut w232 = ClosedPipeWriter { code: 232 };
        assert!(write_lines_to(&mut w232, &lines).is_ok());

        let mut w109 = ClosedPipeWriter { code: 109 };
        assert!(write_lines_to(&mut w109, &lines).is_ok());
    }

    #[test]
    fn issue17_opt_out_refused_offline_when_core_running_or_shared_lock_held() {
        use crate::gate::test_support::FakeConfigLock;

        let base =
            std::env::temp_dir().join(format!("powertamer-cli-opt-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let config_path = base.join("config").join("monitors.json");
        let lock = FakeConfigLock::new();

        // Seed MON_A as opted in offline.
        let (seed_code, _) =
            update_opt_state_locked(Ok(false), &lock, &config_path, MON_A, true, Some(true), 100);
        assert_eq!(seed_code, 0);
        let original_bytes = std::fs::read(&config_path).expect("read seeded config");

        // 1. Refused when local core singleton is running.
        let (code_running, out_running) =
            update_opt_state_locked(Ok(true), &lock, &config_path, MON_A, false, None, 100);
        assert_eq!(code_running, 5);
        assert_eq!(out_running, vec!["status=refused reason=core_running"]);
        assert_eq!(
            std::fs::read(&config_path).expect("unchanged on core_running"),
            original_bytes
        );

        // 2. Refused when core_running check fails.
        let (code_err, out_err) =
            update_opt_state_locked(Err(5), &lock, &config_path, MON_A, false, None, 100);
        assert_eq!(code_err, 5);
        assert_eq!(
            out_err,
            vec!["status=refused reason=core_check_failed error_code=5"]
        );
        assert_eq!(
            std::fs::read(&config_path).expect("unchanged on core_check_failed"),
            original_bytes
        );

        // 3. Refused when another session / custom --config-dir core holds shared ConfigLock
        //    even if local singleton reports Ok(false).
        let shared_lease = lock.try_acquire_shared().expect("acquire shared lock");
        let (code_locked, out_locked) =
            update_opt_state_locked(Ok(false), &lock, &config_path, MON_A, false, None, 30);
        assert_eq!(code_locked, 5);
        assert_eq!(out_locked, vec!["status=refused reason=config_locked"]);
        assert_eq!(
            std::fs::read(&config_path).expect("unchanged on config_locked"),
            original_bytes
        );
        drop(shared_lease);

        // 4. Refused on lock I/O error with zero disk writes.
        lock.set_fail_io(true);
        let (code_io, out_io) =
            update_opt_state_locked(Ok(false), &lock, &config_path, MON_A, false, None, 30);
        assert_eq!(code_io, 5);
        assert_eq!(
            out_io,
            vec!["status=refused reason=config_lock_io_error error_code=5"]
        );
        assert_eq!(
            std::fs::read(&config_path).expect("unchanged on lock io error"),
            original_bytes
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// These tests are about lost updates, not about the wait: a slow disk on a CI runner can hold
    /// the lock for half a second per edit.
    const LOCK_WAIT_MS: u64 = 60_000;

    #[test]
    fn issue17_concurrent_opt_in_edits_to_distinct_monitors_preserve_both_without_lost_updates() {
        use crate::gate::test_support::FakeConfigLock;
        use std::sync::Barrier;

        const MON_B: &str =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

        let base = std::env::temp_dir().join(format!(
            "powertamer-cli-concurrent-distinct-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let config_path = Arc::new(base.join("config").join("monitors.json"));
        let lock = Arc::new(FakeConfigLock::new());
        let barrier = Arc::new(Barrier::new(2));

        let path_a = Arc::clone(&config_path);
        let lock_a = Arc::clone(&lock);
        let bar_a = Arc::clone(&barrier);
        let t_a = std::thread::spawn(move || {
            bar_a.wait();
            update_opt_state_locked(
                Ok(false),
                &*lock_a,
                &path_a,
                MON_A,
                true,
                Some(true),
                LOCK_WAIT_MS,
            )
        });

        let path_b = Arc::clone(&config_path);
        let lock_b = Arc::clone(&lock);
        let bar_b = Arc::clone(&barrier);
        let t_b = std::thread::spawn(move || {
            bar_b.wait();
            update_opt_state_locked(
                Ok(false),
                &*lock_b,
                &path_b,
                MON_B,
                true,
                Some(false),
                LOCK_WAIT_MS,
            )
        });

        let (code_a, _) = t_a.join().expect("join thread A");
        let (code_b, _) = t_b.join().expect("join thread B");
        assert_eq!(code_a, 0);
        assert_eq!(code_b, 0);

        let loaded = MonitorsConfig::load_strict(&config_path).expect("valid config");
        assert_eq!(
            loaded.settings_or_default(MON_A),
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: true,
            }
        );
        assert_eq!(
            loaded.settings_or_default(MON_B),
            MonitorInstanceSettings {
                opted_in: true,
                wake_at_lock_screen: false,
            }
        );
        assert!(!crate::journal::store::temp_path_for(&config_path).exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn issue17_concurrent_conflicting_edits_on_same_monitor_serialize_with_no_tmp_leftover() {
        use crate::gate::test_support::FakeConfigLock;
        use std::sync::Barrier;

        let base = std::env::temp_dir().join(format!(
            "powertamer-cli-concurrent-same-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let config_path = Arc::new(base.join("config").join("monitors.json"));
        let lock = Arc::new(FakeConfigLock::new());
        let barrier = Arc::new(Barrier::new(4));

        let mut handles = Vec::new();
        for idx in 0..4 {
            let p = Arc::clone(&config_path);
            let l = Arc::clone(&lock);
            let b = Arc::clone(&barrier);
            let opted_in = idx % 2 == 0;
            handles.push(std::thread::spawn(move || {
                b.wait();
                update_opt_state_locked(
                    Ok(false),
                    &*l,
                    &p,
                    MON_A,
                    opted_in,
                    Some(true),
                    LOCK_WAIT_MS,
                )
            }));
        }

        for h in handles {
            let (code, lines) = h.join().expect("join editor");
            assert_eq!(code, 0, "{lines:?}");
        }

        let loaded = MonitorsConfig::load_strict(&config_path).expect("valid serialized json");
        assert!(loaded.get(MON_A).is_some());
        assert!(!crate::journal::store::temp_path_for(&config_path).exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn issue17_corrupt_and_unsupported_monitors_json_fail_strictly_without_overwriting() {
        use crate::gate::test_support::FakeConfigLock;

        let base = std::env::temp_dir().join(format!(
            "powertamer-cli-corrupt-config-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create dir");
        let lock = FakeConfigLock::new();

        // 1. Corrupt JSON.
        let corrupt_path = base.join("corrupt.json");
        let corrupt_raw = "{corrupt_json";
        std::fs::write(&corrupt_path, corrupt_raw).expect("seed corrupt");
        let (code_corrupt, out_corrupt) =
            update_opt_state_locked(Ok(false), &lock, &corrupt_path, MON_A, true, None, 100);
        assert_eq!(code_corrupt, 4);
        assert_eq!(out_corrupt, vec!["status=failed reason=config_corrupt"]);
        assert_eq!(
            std::fs::read_to_string(&corrupt_path).expect("read corrupt"),
            corrupt_raw
        );

        // 2. Unsupported schema version.
        let unsupported_path = base.join("unsupported.json");
        let unsupported_raw = r#"{"schema_version":99,"instances":[]}"#;
        std::fs::write(&unsupported_path, unsupported_raw).expect("seed unsupported");
        let (code_unsup, out_unsup) =
            update_opt_state_locked(Ok(false), &lock, &unsupported_path, MON_A, false, None, 100);
        assert_eq!(code_unsup, 4);
        assert_eq!(out_unsup, vec!["status=failed reason=config_corrupt"]);
        assert_eq!(
            std::fs::read_to_string(&unsupported_path).expect("read unsupported"),
            unsupported_raw
        );

        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn tray_toggle_and_offline_cli_use_the_same_keep_awake_file() {
        use crate::gate::test_support::FakeConfigLock;
        use crate::keep_awake::config;

        let dir =
            std::env::temp_dir().join(format!("powertamer-tray-toggle-{}", std::process::id()));
        let path = crate::paths::keep_awake_config_path(&dir);
        let offline_lock = FakeConfigLock::new();
        let live_lock = FakeConfigLock::new();
        assert_eq!(
            edit_config_offline(
                || Ok(false),
                &offline_lock,
                0,
                || update_keep_awake(&path, true)
            )
            .0,
            0
        );
        let core_lease = offline_lock.try_acquire_shared().unwrap();
        let other_session = live_lock.try_acquire_exclusive().unwrap();
        assert_eq!(
            config::toggle_live(&path, &live_lock).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(config::load(&path).unwrap());
        drop(other_session);
        assert!(!config::toggle_live(&path, &live_lock).unwrap());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"schema_version":1,"enabled":false}"#
        );
        assert_eq!(
            edit_config_offline(
                || Ok(false),
                &offline_lock,
                0,
                || update_keep_awake(&path, true)
            )
            .0,
            5
        );
        assert!(config::toggle_live(&path, &live_lock).unwrap());
        drop(core_lease);
        assert!(config::load(&path).unwrap());
        assert_eq!(
            edit_config_offline(
                || Ok(false),
                &offline_lock,
                0,
                || update_keep_awake(&path, false)
            )
            .0,
            0
        );
        assert!(!config::load(&path).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn live_keep_awake_toggle_uses_the_latest_shared_file_and_preserves_invalid_bytes() {
        use crate::gate::test_support::FakeConfigLock;
        use crate::keep_awake::config;

        let dir =
            std::env::temp_dir().join(format!("powertamer-live-toggle-{}", std::process::id()));
        let path = crate::paths::keep_awake_config_path(&dir);
        let lock = FakeConfigLock::new();
        config::save(&path, false).unwrap();

        assert!(config::toggle_live(&path, &lock).unwrap());
        // A second core can still have the original off setting in memory.
        assert!(!config::toggle_live(&path, &lock).unwrap());
        assert!(!config::load(&path).unwrap());

        let corrupt = b"{broken";
        std::fs::write(&path, corrupt).unwrap();
        assert_eq!(
            config::toggle_live(&path, &lock).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keep_awake_offline_edit_persists_and_refuses_a_running_core() {
        use crate::gate::test_support::FakeConfigLock;
        use crate::keep_awake::config;

        let dir =
            std::env::temp_dir().join(format!("powertamer-cli-keep-awake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = crate::paths::keep_awake_config_path(&dir);
        let lock = FakeConfigLock::new();
        assert!(!config::load(&path).unwrap());

        let (code, lines) =
            edit_config_offline(|| Ok(false), &lock, 0, || update_keep_awake(&path, true));
        assert_eq!(code, 0);
        assert_eq!(lines, ["status=ok action=keep_awake enabled=true"]);
        assert!(config::load(&path).unwrap());

        let (code, lines) =
            edit_config_offline(|| Ok(true), &lock, 0, || update_keep_awake(&path, false));
        assert_eq!(code, 5);
        assert_eq!(lines, ["status=refused reason=core_running"]);

        let mut probes = 0;
        let (code, lines) = edit_config_offline(
            || {
                probes += 1;
                Ok(probes > 1)
            },
            &lock,
            0,
            || update_keep_awake(&path, false),
        );
        assert_eq!(code, 5);
        assert_eq!(lines, ["status=refused reason=core_running"]);

        let shared = lock.try_acquire_shared().unwrap();
        let (code, lines) =
            edit_config_offline(|| Ok(false), &lock, 0, || update_keep_awake(&path, false));
        assert_eq!(code, 5);
        assert_eq!(lines, ["status=refused reason=config_locked"]);
        assert!(config::load(&path).unwrap());
        drop(shared);

        let (code, lines) =
            edit_config_offline(|| Ok(false), &lock, 0, || update_keep_awake(&path, false));
        assert_eq!(code, 0);
        assert_eq!(lines, ["status=ok action=keep_awake enabled=false"]);
        assert!(!config::load(&path).unwrap());
        assert!(!crate::paths::monitors_config_path(&dir).exists());
        assert!(!crate::journal::store::temp_path_for(&path).exists());

        let unsupported = r#"{"schema_version":99,"enabled":true}"#;
        std::fs::write(&path, unsupported).unwrap();
        let (code, lines) =
            edit_config_offline(|| Ok(false), &lock, 0, || update_keep_awake(&path, false));
        assert_eq!(code, 4);
        assert_eq!(lines, ["status=failed reason=config_corrupt"]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), unsupported);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keep_awake_offline_edit_preserves_bom_and_corrupt_bytes_before_repair() {
        use crate::gate::test_support::FakeConfigLock;
        use crate::keep_awake::config;

        let dir = std::env::temp_dir().join(format!(
            "powertamer-cli-keep-awake-repair-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = crate::paths::keep_awake_config_path(&dir);
        let lock = FakeConfigLock::new();
        let bom = b"\xef\xbb\xbf{\"schema_version\":1,\"enabled\":true}";
        std::fs::write(&path, bom).unwrap();
        assert!(config::load(&path).unwrap());
        let mut backups = Vec::new();
        for bytes in [bom.as_slice(), b"{truncated", b"\xff"] {
            std::fs::write(&path, bytes).unwrap();
            let (code, lines) =
                edit_config_offline(|| Ok(false), &lock, 0, || update_keep_awake(&path, false));
            assert_eq!(code, 0);
            let suffix = lines[0]
                .strip_prefix("status=ok action=keep_awake_config_backup suffix=")
                .unwrap();
            assert!(suffix.starts_with(".corrupt-"));
            let backup = dir.join(format!("keep-awake.json{suffix}"));
            assert!(!backups.contains(&backup));
            assert_eq!(std::fs::read(&backup).unwrap(), bytes);
            backups.push(backup);
            assert!(!config::load(&path).unwrap());
            assert_eq!(
                std::fs::read(&path).unwrap(),
                br#"{"schema_version":1,"enabled":false}"#
            );
        }

        let unsupported_with_bom = b"\xef\xbb\xbf{\"schema_version\":99,\"enabled\":false}";
        std::fs::write(&path, unsupported_with_bom).unwrap();
        let (code, lines) = update_keep_awake(&path, true);
        assert_eq!(code, 4);
        assert_eq!(lines, ["status=failed reason=config_corrupt"]);
        assert_eq!(std::fs::read(&path).unwrap(), unsupported_with_bom);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keep_awake_offline_edit_reports_the_backup_even_if_replacement_fails() {
        let dir = std::env::temp_dir().join(format!(
            "powertamer-cli-keep-awake-replace-fails-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = crate::paths::keep_awake_config_path(&dir);
        let corrupt = b"{truncated";
        std::fs::write(&path, corrupt).unwrap();
        std::fs::create_dir_all(crate::journal::store::temp_path_for(&path)).unwrap();

        let (code, lines) = update_keep_awake(&path, true);
        assert_eq!(code, 4);
        let suffix = lines[0]
            .strip_prefix("status=ok action=keep_awake_config_backup suffix=")
            .unwrap();
        assert!(lines[1].starts_with("status=failed reason=config_write_failed "));
        assert_eq!(
            std::fs::read(dir.join(format!("keep-awake.json{suffix}"))).unwrap(),
            corrupt
        );
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
