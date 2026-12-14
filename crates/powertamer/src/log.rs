//! Bounded rotating JSON Lines diagnostic logger.

use crate::journal::codec::parse_json_document;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, TryLockError};

/// Diagnostic log JSON schema version emitted on every line.
pub const LOG_SCHEMA_VERSION: u64 = 1;

/// Maximum size of the active log file (`core.log`) before rotation (1 MiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Number of rotated backup files (`core.1.log` .. `core.3.log`).
pub const DEFAULT_MAX_ARCHIVES: usize = 3;

const LOG_FILE_NAME: &str = "core.log";
#[cfg(any(windows, test))]
const DUPLICATE_LOG_FILE_NAME: &str = "duplicate.log";
const ROTATION_RETRY_INTERVAL: u64 = 8;
const FILETIME_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// Typed structured field value emitted in a log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldValue<'a> {
    Str(&'a str),
    /// A preformatted value. Invalid or multiline JSON is written as an escaped string.
    Json(&'a str),
    Bool(bool),
    U64(u64),
    I64(i64),
}

pub fn log_monitor_discovery_unknown(
    logger: &Logger,
    entry: &crate::journal::model::JournalEntry,
    reason: &str,
    error_code: Option<u32>,
) {
    let hash = crate::journal::model::resource_hash(&entry.resource_id);
    let mut fields = vec![
        ("record_id", FieldValue::Str(&entry.record_id)),
        ("resource_hash", FieldValue::Str(&hash)),
        ("outcome", FieldValue::Str("unknown")),
        ("reason", FieldValue::Str(reason)),
    ];
    if let Some(since) = &entry.missing_since_utc {
        fields.push(("missing_since_utc", FieldValue::Str(since)));
    }
    if let Some(code) = error_code {
        fields.push(("error_code", FieldValue::U64(u64::from(code))));
    }
    logger.warn("monitor_recovery_discovery", &fields);
}

struct LoggerInner {
    dir: Option<PathBuf>,
    #[cfg(all(windows, powertamer_mock))]
    mock_stderr: bool,
    file_name: &'static str,
    file: Option<File>,
    current_size: u64,
    max_bytes: u64,
    hard_ceiling_bytes: u64,
    max_archives: usize,
    rotation_enabled: bool,
    truncate_on_open: bool,
    rotation_failed: bool,
    next_rotation_at: u64,
    degraded: bool,
    dropped_lines: u64,
    next_seq: u64,
    #[cfg(test)]
    rotation_attempts: u64,
    #[cfg(test)]
    fail_writes: bool,
}

/// Thread-safe, bounded rotating JSON Lines logger.
pub struct Logger {
    run_id: String,
    contended_drops: AtomicU64,
    inner: Mutex<LoggerInner>,
}

impl Logger {
    /// Opens or creates `core.log` inside `dir` with default rotation limits (1 MiB x 4 files).
    pub fn open(dir: &Path) -> io::Result<Self> {
        Self::open_with_options(
            dir,
            LOG_FILE_NAME,
            DEFAULT_MAX_FILE_BYTES,
            DEFAULT_MAX_ARCHIVES,
            true,
            false,
        )
    }

    /// Opens or creates `core.log` inside `dir`, falling back to degraded mode on error.
    ///
    /// Diagnostic log unavailability never prevents the core process from starting.
    #[cfg(any(windows, test))]
    pub fn open_or_degraded(dir: Option<&Path>) -> Self {
        if let Some(path) = dir
            && let Ok(logger) = Self::open(path)
        {
            return logger;
        }

        Self {
            run_id: generate_run_id(),
            contended_drops: AtomicU64::new(0),
            inner: Mutex::new(LoggerInner {
                dir: dir.map(Path::to_path_buf),
                #[cfg(all(windows, powertamer_mock))]
                mock_stderr: false,
                file_name: LOG_FILE_NAME,
                file: None,
                current_size: 0,
                max_bytes: DEFAULT_MAX_FILE_BYTES,
                hard_ceiling_bytes: DEFAULT_MAX_FILE_BYTES.saturating_mul(2),
                max_archives: DEFAULT_MAX_ARCHIVES,
                rotation_enabled: true,
                truncate_on_open: false,
                rotation_failed: false,
                next_rotation_at: 0,
                degraded: true,
                dropped_lines: 0,
                next_seq: 1,
                #[cfg(test)]
                rotation_attempts: 0,
                #[cfg(test)]
                fail_writes: false,
            }),
        }
    }

    /// Sends mock diagnostics to stderr without opening a log directory (ADR 0018 §6).
    #[cfg(all(windows, powertamer_mock))]
    pub fn mock_stderr() -> Self {
        let mut logger = Self::open_or_degraded(None);
        let inner = logger.inner.get_mut().expect("new logger");
        inner.mock_stderr = true;
        inner.degraded = false;
        logger
    }

    /// Opens or creates `core.log` inside `dir` with explicit rotation limits.
    #[cfg(test)]
    pub fn open_with_limits(dir: &Path, max_bytes: u64, max_archives: usize) -> io::Result<Self> {
        Self::open_with_options(dir, LOG_FILE_NAME, max_bytes, max_archives, true, false)
    }

    /// Opens and truncates `duplicate.log` inside `dir` without rotation.
    ///
    /// Used by non-owner instances so they never append to or rotate the owner's `core.log`.
    #[cfg(any(windows, test))]
    pub fn open_duplicate(dir: &Path) -> io::Result<Self> {
        Self::open_with_options(
            dir,
            DUPLICATE_LOG_FILE_NAME,
            DEFAULT_MAX_FILE_BYTES,
            0,
            false,
            true,
        )
    }

    fn open_with_options(
        dir: &Path,
        file_name: &'static str,
        max_bytes: u64,
        max_archives: usize,
        rotation_enabled: bool,
        truncate_on_open: bool,
    ) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let rotation_failed = rotation_enabled
            && max_archives > 0
            && recover_interrupted_rotation(dir, file_name, max_archives).is_err();
        let file = open_active_file(dir, file_name, truncate_on_open)?;
        let current_size = if truncate_on_open {
            0
        } else {
            file.metadata().map(|m| m.len()).unwrap_or(0)
        };
        let hard_ceiling_bytes = max_bytes.saturating_mul(2);
        let next_rotation_at = if rotation_failed {
            let step = (max_bytes / 2).max(1);
            current_size
                .saturating_add(step)
                .max(max_bytes)
                .min(hard_ceiling_bytes)
        } else {
            0
        };
        let run_id = generate_run_id();

        Ok(Self {
            run_id,
            contended_drops: AtomicU64::new(0),
            inner: Mutex::new(LoggerInner {
                dir: Some(dir.to_path_buf()),
                #[cfg(all(windows, powertamer_mock))]
                mock_stderr: false,
                file_name,
                file: Some(file),
                current_size,
                max_bytes,
                hard_ceiling_bytes,
                max_archives,
                rotation_enabled,
                truncate_on_open,
                rotation_failed,
                next_rotation_at,
                degraded: false,
                dropped_lines: 0,
                next_seq: 1,
                #[cfg(test)]
                rotation_attempts: 0,
                #[cfg(test)]
                fail_writes: false,
            }),
        })
    }

    #[cfg(test)]
    pub(crate) fn lock_for_test(&self) -> impl Drop + '_ {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[cfg(test)]
    fn rotation_attempts(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .rotation_attempts
    }

    #[cfg(test)]
    fn is_degraded(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .degraded
    }

    #[cfg(test)]
    pub(crate) fn dropped_lines(&self) -> u64 {
        let inner_drops = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .dropped_lines;
        inner_drops.saturating_add(self.contended_drops.load(Ordering::Relaxed))
    }

    #[cfg(test)]
    fn set_fail_writes(&self, fail: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .fail_writes = fail;
    }

    /// Logs an `info` event.
    pub fn info(&self, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        self.log(Level::Info, event, fields);
    }

    /// Logs a `warn` event.
    pub fn warn(&self, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        self.log(Level::Warn, event, fields);
    }

    /// Logs an `error` event.
    pub fn error(&self, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        self.log(Level::Error, event, fields);
    }

    /// Formats and writes one JSON Lines record, rotating if the active file would exceed the cap.
    pub fn log(&self, level: Level, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.fold_contended_drops(&mut inner);
        let ts = format_utc_rfc3339_ms(now_unix_ms());
        inner.log_event(&self.run_id, &ts, level, event, fields);
    }

    /// Best-effort non-blocking `info` log for bounded shutdown paths (`try_lock()`).
    #[cfg(any(windows, test))]
    pub fn try_info(&self, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        self.try_log(Level::Info, event, fields);
    }

    /// Best-effort `warn` log if the logger lock is available (`try_lock()`).
    #[cfg(any(windows, test))]
    pub fn try_warn(&self, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        self.try_log(Level::Warn, event, fields);
    }

    #[cfg(any(windows, test))]
    fn try_log(&self, level: Level, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        let mut inner = match self.inner.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                self.contended_drops.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        self.fold_contended_drops(&mut inner);
        let ts = format_utc_rfc3339_ms(now_unix_ms());
        inner.log_event(&self.run_id, &ts, level, event, fields);
    }

    fn fold_contended_drops(&self, inner: &mut LoggerInner) {
        let contended = self.contended_drops.swap(0, Ordering::Relaxed);
        if contended > 0 {
            inner.degraded = true;
            inner.dropped_lines = inner.dropped_lines.saturating_add(contended);
        }
    }

    /// Best-effort non-blocking error log + flush for panic hooks so a panic while the
    /// logger lock is already held on the same thread cannot deadlock.
    #[cfg(any(windows, test))]
    pub fn try_error_and_flush(&self, event: &str, fields: &[(&str, FieldValue<'_>)]) {
        let mut inner = match self.inner.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        self.fold_contended_drops(&mut inner);
        let ts = format_utc_rfc3339_ms(now_unix_ms());
        inner.log_event(&self.run_id, &ts, Level::Error, event, fields);
        if let Some(file) = inner.file.as_mut() {
            let _ = file.flush();
            let _ = file.sync_data();
        }
    }

    /// Flushes and syncs the active log file to disk.
    pub fn flush(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(file) = inner.file.as_mut() {
            let _ = file.flush();
            let _ = file.sync_data();
        }
    }
}

impl LoggerInner {
    fn log_event(
        &mut self,
        run_id: &str,
        ts: &str,
        level: Level,
        event: &str,
        fields: &[(&str, FieldValue<'_>)],
    ) {
        #[cfg(all(windows, powertamer_mock))]
        if self.mock_stderr {
            let mut mock_fields = Vec::with_capacity(fields.len() + 1);
            mock_fields.push(("origin", FieldValue::Str("mock")));
            mock_fields.extend_from_slice(fields);
            let line = format_json_line(ts, level, event, run_id, self.next_seq, &mock_fields);
            crate::cli::write_stderr_line(&line);
            self.next_seq = self.next_seq.saturating_add(1);
            return;
        }

        if self.dir.is_none() {
            self.degraded = true;
            self.dropped_lines = self.dropped_lines.saturating_add(1);
            return;
        }

        if self.degraded && self.dropped_lines > 0 {
            let mut recovery = format_json_line(
                ts,
                Level::Warn,
                "log_degraded",
                run_id,
                self.next_seq,
                &[("dropped_lines", FieldValue::U64(self.dropped_lines))],
            );
            recovery.push('\n');
            if !self.try_write_bytes(recovery.as_bytes()) {
                self.degraded = true;
                self.dropped_lines = self.dropped_lines.saturating_add(1);
                return;
            }
            self.next_seq = self.next_seq.saturating_add(1);
            self.degraded = false;
            self.dropped_lines = 0;
        }

        let mut line = format_json_line(ts, level, event, run_id, self.next_seq, fields);
        line.push('\n');
        if self.try_write_bytes(line.as_bytes()) {
            self.next_seq = self.next_seq.saturating_add(1);
            self.degraded = false;
        } else {
            self.degraded = true;
            self.dropped_lines = self.dropped_lines.saturating_add(1);
        }
    }

    fn try_write_bytes(&mut self, bytes: &[u8]) -> bool {
        if self.file.is_none() && !self.ensure_open() {
            return false;
        }

        let bytes_len = bytes.len() as u64;
        let at_ceiling = self.rotation_enabled
            && self.current_size.saturating_add(bytes_len) > self.hard_ceiling_bytes;

        let should_rotate = if self.rotation_enabled && self.current_size > 0 {
            if self.degraded && self.rotation_failed && at_ceiling {
                self.dropped_lines > 0 && self.dropped_lines.is_multiple_of(ROTATION_RETRY_INTERVAL)
            } else {
                let threshold = if self.rotation_failed {
                    self.next_rotation_at
                } else {
                    self.max_bytes
                };
                self.current_size.saturating_add(bytes_len) > threshold
            }
        } else {
            false
        };

        if should_rotate {
            self.rotate(bytes_len);
        }

        if self.rotation_enabled
            && self.current_size.saturating_add(bytes_len) > self.hard_ceiling_bytes
        {
            return false;
        }

        #[cfg(test)]
        if self.fail_writes {
            self.file = None;
            return false;
        }

        let Some(file) = self.file.as_mut() else {
            return false;
        };
        match file.write_all(bytes) {
            Ok(()) => {
                self.current_size = self.current_size.saturating_add(bytes_len);
                true
            }
            Err(_) => {
                let active_path = self.dir.as_ref().map(|d| d.join(self.file_name));
                self.file = None;
                if let Some(active) = active_path {
                    self.refresh_size(&active);
                }
                false
            }
        }
    }

    fn ensure_open(&mut self) -> bool {
        let Some(dir) = self.dir.as_ref() else {
            return false;
        };
        if fs::create_dir_all(dir).is_err() {
            self.file = None;
            return false;
        }
        let active_path = dir.join(self.file_name);
        match open_active_file(dir, self.file_name, self.truncate_on_open) {
            Ok(file) => {
                self.file = Some(file);
                if self.truncate_on_open {
                    self.current_size = 0;
                } else {
                    self.refresh_size(&active_path);
                }
                true
            }
            Err(_) => {
                self.file = None;
                false
            }
        }
    }

    fn rotate(&mut self, pending_bytes: u64) {
        #[cfg(test)]
        {
            self.rotation_attempts = self.rotation_attempts.saturating_add(1);
        }

        let Some(dir) = self.dir.clone() else {
            return;
        };

        // Close the open handle before renaming so Windows does not reject the rename.
        self.file = None;

        let active = dir.join(self.file_name);
        if self.move_active_away(&dir, &active).is_err() {
            // Keep existing log contents intact; retry only at the next threshold crossing.
            self.file = open_active_file(&dir, self.file_name, self.truncate_on_open).ok();
            self.refresh_size(&active);
            self.mark_rotation_failed(pending_bytes);
            return;
        }

        match open_active_file(&dir, self.file_name, true) {
            Ok(file) => {
                self.file = Some(file);
                self.current_size = 0;
                self.rotation_failed = false;
                self.next_rotation_at = 0;
            }
            Err(_) => {
                self.file = None;
                self.refresh_size(&active);
                self.mark_rotation_failed(pending_bytes);
            }
        }
    }

    fn move_active_away(&self, dir: &Path, active: &Path) -> io::Result<()> {
        if self.max_archives > 0 {
            // Complete any interrupted previous rotation before moving `active` to `staging` so
            // an existing `.rotating` file is never overwritten.
            recover_interrupted_rotation(dir, self.file_name, self.max_archives)?;

            // Move the active file to a staging path before touching existing archives so a
            // locked or missing active log never deletes or shifts older archives for nothing.
            let staging = dir.join(format!("{}.rotating", self.file_name));
            match fs::rename(active, &staging) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(err) => return Err(err),
            }

            if let Err(err) = shift_staging_to_first_archive(dir, &staging, self.max_archives) {
                let _ = fs::rename(&staging, active);
                return Err(err);
            }
        } else {
            remove_if_exists(active)?;
        }
        Ok(())
    }

    fn refresh_size(&mut self, active: &Path) {
        self.current_size = self
            .file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .or_else(|| fs::metadata(active).ok())
            .map(|m| m.len())
            .unwrap_or(0);
    }

    fn mark_rotation_failed(&mut self, pending_bytes: u64) {
        self.rotation_failed = true;
        let step = (self.max_bytes / 2).max(1);
        self.next_rotation_at = self
            .current_size
            .saturating_add(pending_bytes)
            .saturating_add(step)
            .min(self.hard_ceiling_bytes);
    }
}

fn open_active_file(dir: &Path, file_name: &str, truncate_on_open: bool) -> io::Result<File> {
    let active_path = dir.join(file_name);
    let mut options = OpenOptions::new();
    options.create(true);
    if truncate_on_open {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    options.open(&active_path)
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

fn rename_if_exists(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

fn archive_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("core.{index}.log"))
}

fn shift_staging_to_first_archive(
    dir: &Path,
    staging: &Path,
    max_archives: usize,
) -> io::Result<()> {
    let oldest = archive_path(dir, max_archives);
    remove_if_exists(&oldest)?;

    for idx in (1..max_archives).rev() {
        let src = archive_path(dir, idx);
        let dst = archive_path(dir, idx + 1);
        rename_if_exists(&src, &dst)?;
    }

    let first_archive = archive_path(dir, 1);
    fs::rename(staging, &first_archive)?;
    Ok(())
}

/// Recovers an interrupted rotation if `<file_name>.rotating` already exists on disk.
///
/// Leaves `staging` untouched on any failure so diagnostic logs are never deleted or overwritten.
fn recover_interrupted_rotation(
    dir: &Path,
    file_name: &str,
    max_archives: usize,
) -> io::Result<()> {
    if max_archives == 0 {
        return Ok(());
    }
    let staging = dir.join(format!("{file_name}.rotating"));
    let meta = match fs::metadata(&staging) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "staging_path_is_not_file",
        ));
    }
    shift_staging_to_first_archive(dir, &staging, max_archives)
}

/// Formats a single JSON object line (without trailing newline).
pub fn format_json_line(
    ts: &str,
    level: Level,
    event: &str,
    run_id: &str,
    seq: u64,
    fields: &[(&str, FieldValue<'_>)],
) -> String {
    let mut out = String::with_capacity(160 + fields.len() * 24);
    out.push_str("{\"schema\":");
    let _ = write!(out, "{LOG_SCHEMA_VERSION}");
    out.push_str(",\"ts\":");
    push_json_string(&mut out, ts);
    out.push_str(",\"level\":");
    push_json_string(&mut out, level.as_str());
    out.push_str(",\"event\":");
    push_json_string(&mut out, event);
    out.push_str(",\"run\":");
    push_json_string(&mut out, run_id);
    out.push_str(",\"seq\":");
    let _ = write!(out, "{seq}");

    for (key, value) in fields {
        out.push(',');
        push_json_string(&mut out, key);
        out.push(':');
        match *value {
            FieldValue::Str(s) => push_json_string(&mut out, s),
            FieldValue::Json(json) => {
                if !json.contains(['\n', '\r']) && parse_json_document(json).is_ok() {
                    out.push_str(json);
                } else {
                    push_json_string(&mut out, json);
                }
            }
            FieldValue::Bool(b) => out.push_str(if b { "true" } else { "false" }),
            FieldValue::U64(n) => {
                let _ = write!(out, "{n}");
            }
            FieldValue::I64(n) => {
                let _ = write!(out, "{n}");
            }
        }
    }

    out.push('}');
    out
}

/// Appends `value` as a properly escaped JSON string literal including surrounding quotes.
pub fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Converts Windows `FILETIME` 100-ns ticks since 1601-01-01 to Unix milliseconds.
pub const fn filetime_ticks_to_unix_ms(ticks_100ns: u64) -> u64 {
    ticks_100ns.saturating_sub(FILETIME_UNIX_EPOCH_TICKS) / 10_000
}

/// Formats a Unix millisecond timestamp as UTC RFC 3339 with millisecond precision.
pub fn format_utc_rfc3339_ms(unix_ms: u64) -> String {
    let total_secs = unix_ms / 1_000;
    let millis = (unix_ms % 1_000) as u32;
    let days = (total_secs / 86_400) as i64;
    let sod = total_secs % 86_400;
    let hour = (sod / 3_600) as u32;
    let minute = ((sod % 3_600) / 60) as u32;
    let second = (sod % 60) as u32;

    // Howard Hinnant's civil-from-days algorithm, exact for proleptic Gregorian dates.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

#[cfg(windows)]
fn now_100ns_ticks() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;

    let mut ft = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    // SAFETY: ft is a valid writable FILETIME struct.
    unsafe { GetSystemTimePreciseAsFileTime(&mut ft) };
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

#[cfg(windows)]
pub(crate) fn now_unix_ms() -> u64 {
    filetime_ticks_to_unix_ms(now_100ns_ticks())
}

#[cfg(not(windows))]
pub(crate) fn now_unix_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn generate_run_id() -> String {
    #[cfg(windows)]
    let seed = now_100ns_ticks();
    #[cfg(not(windows))]
    let seed = now_unix_ms().wrapping_mul(10_000);

    // SplitMix64 mixing of startup time and PID avoids any machine/user identifiers.
    let mut x = seed ^ (u64::from(std::process::id()).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    format!("{x:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_test_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "powertamer-log-test-{name}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn escapes_json_strings() {
        let mut out = String::new();
        push_json_string(&mut out, "a\"b\\c\nd\re\tf\u{0008}\u{000C}\u{0001}");
        assert_eq!(out, r#""a\"b\\c\nd\re\tf\b\f\u0001""#);
    }

    #[test]
    fn formats_json_line_with_typed_fields() {
        let line = format_json_line(
            "2026-11-29T19:24:36.123Z",
            Level::Info,
            "start",
            "0123456789abcdef",
            7,
            &[
                ("version", FieldValue::Str("0.1.0")),
                ("remote_session", FieldValue::Bool(false)),
                ("session_id", FieldValue::U64(2)),
                ("offset", FieldValue::I64(-1)),
            ],
        );
        assert_eq!(
            line,
            r#"{"schema":1,"ts":"2026-11-29T19:24:36.123Z","level":"info","event":"start","run":"0123456789abcdef","seq":7,"version":"0.1.0","remote_session":false,"session_id":2,"offset":-1}"#
        );
    }

    #[test]
    fn json_fields_escape_invalid_values_and_line_breaks() {
        let line = format_json_line(
            "2026-11-29T19:24:36.123Z",
            Level::Info,
            "test",
            "run",
            1,
            &[
                ("invalid", FieldValue::Json(r#"1,"injected":2"#)),
                ("multiline", FieldValue::Json("[\n1\r]")),
                ("valid", FieldValue::Json("[1]")),
            ],
        );
        assert!(parse_json_document(&line).is_ok());
        assert!(!line.contains(['\n', '\r']));
        assert!(line.contains(r#""invalid":"1,\"injected\":2""#));
        assert!(line.contains(r#""multiline":"[\n1\r]""#));
        assert!(line.contains(r#""valid":[1]"#));
    }

    #[test]
    fn formats_utc_timestamps_accurately() {
        assert_eq!(format_utc_rfc3339_ms(0), "1970-01-01T00:00:00.000Z");
        // 2024-02-29T12:34:56.789Z (leap day)
        let leap_ms = 1_709_210_096_789u64;
        assert_eq!(format_utc_rfc3339_ms(leap_ms), "2024-02-29T12:34:56.789Z");
        // FILETIME ticks corresponding to 1970-01-01T00:00:01.250Z
        assert_eq!(
            filetime_ticks_to_unix_ms(FILETIME_UNIX_EPOCH_TICKS + 12_500_000),
            1_250
        );
    }

    #[test]
    fn rotates_and_caps_archive_count() {
        let dir = temp_test_dir("rotate");
        {
            let logger = Logger::open_with_limits(&dir, 180, 3).expect("open logger");
            for idx in 0..25u64 {
                logger.info("tick", &[("index", FieldValue::U64(idx))]);
            }
            logger.flush();
        }

        assert!(dir.join("core.log").exists());
        assert!(dir.join("core.1.log").exists());
        assert!(dir.join("core.2.log").exists());
        assert!(dir.join("core.3.log").exists());
        assert!(!dir.join("core.4.log").exists());

        for name in ["core.log", "core.1.log", "core.2.log", "core.3.log"] {
            let len = fs::metadata(dir.join(name))
                .expect("archive metadata")
                .len();
            assert!(len <= 180, "{name} exceeded limit: {len}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_warn_and_error_levels() {
        let dir = temp_test_dir("levels");
        let logger = Logger::open(&dir).expect("open logger");
        logger.warn("warn_event", &[("code", FieldValue::U64(5))]);
        logger.error("error_event", &[("detail", FieldValue::Str("bad"))]);
        logger.flush();
        drop(logger);

        let contents = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(contents.contains(r#""schema":1"#));
        assert!(contents.contains(r#""seq":1"#));
        assert!(contents.contains(r#""seq":2"#));
        assert!(contents.contains(r#""level":"warn","event":"warn_event""#));
        assert!(contents.contains(r#""level":"error","event":"error_event""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_logger_truncates_separate_file_without_touching_core_log() {
        let dir = temp_test_dir("duplicate");
        let core_path = dir.join("core.log");
        let dup_path = dir.join("duplicate.log");
        fs::write(&core_path, "owner-line\n").expect("seed owner log");
        fs::write(&dup_path, "stale-duplicate-line-that-should-be-truncated\n")
            .expect("seed duplicate log");

        let logger = Logger::open_duplicate(&dir).expect("open duplicate logger");
        logger.info("already_running", &[]);
        logger.flush();
        assert_eq!(logger.rotation_attempts(), 0);
        drop(logger);

        assert!(!dir.join("core.1.log").exists());
        assert_eq!(
            fs::read_to_string(&core_path).expect("read owner log"),
            "owner-line\n"
        );
        let dup_contents = fs::read_to_string(&dup_path).expect("read duplicate log");
        assert!(!dup_contents.contains("stale-duplicate"));
        assert!(dup_contents.contains(r#""event":"already_running""#));
        assert_eq!(dup_contents.lines().count(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn separate_session_loggers_rotate_independently() {
        let base = temp_test_dir("two_sessions");
        let session_1_dir = base.join("session-1");
        let session_2_dir = base.join("session-2");

        {
            let logger_1 =
                Logger::open_with_limits(&session_1_dir, 180, 2).expect("open session 1");
            let logger_2 =
                Logger::open_with_limits(&session_2_dir, 180, 2).expect("open session 2");

            for idx in 0..8u64 {
                logger_1.info(
                    "tick",
                    &[
                        ("session", FieldValue::U64(1)),
                        ("index", FieldValue::U64(idx)),
                    ],
                );
                logger_2.info(
                    "tick",
                    &[
                        ("session", FieldValue::U64(2)),
                        ("index", FieldValue::U64(idx)),
                    ],
                );
            }
            logger_1.flush();
            logger_2.flush();
        }

        for (dir, expected_tag, forbidden_tag) in [
            (&session_1_dir, r#""session":1"#, r#""session":2"#),
            (&session_2_dir, r#""session":2"#, r#""session":1"#),
        ] {
            assert!(dir.join("core.log").exists());
            assert!(dir.join("core.1.log").exists());
            assert!(dir.join("core.2.log").exists());
            assert!(!dir.join("core.3.log").exists());

            for name in ["core.log", "core.1.log", "core.2.log"] {
                let path = dir.join(name);
                let len = fs::metadata(&path).expect("metadata").len();
                assert!(len <= 180, "{name} exceeded limit: {len}");
                let text = fs::read_to_string(&path).expect("read session log");
                assert!(text.contains(expected_tag));
                assert!(!text.contains(forbidden_tag));
            }
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rotation_failure_preserves_active_log_and_retries_at_next_threshold() {
        let dir = temp_test_dir("rotate_fail");
        let blocking_archive = dir.join("core.3.log");
        fs::create_dir_all(&blocking_archive).expect("create blocking directory");

        // Each single-digit "tick" JSON line is ~118 bytes:
        // lines 0..2 cross 300 B -> rotation attempt 1 fails, next threshold ~504 B.
        let logger = Logger::open_with_limits(&dir, 300, 3).expect("open logger");

        for idx in 0..3u64 {
            logger.info("tick", &[("index", FieldValue::U64(idx))]);
        }
        assert_eq!(logger.rotation_attempts(), 1);
        assert!(!dir.join("core.1.log").exists());

        // Line 3 (~472 B total) stays below the next threshold and must not retry rotation.
        logger.info("tick", &[("index", FieldValue::U64(3))]);
        assert_eq!(
            logger.rotation_attempts(),
            1,
            "rotation should not retry on every line"
        );

        let contents = fs::read_to_string(dir.join("core.log")).expect("read unrotated log");
        for idx in 0..4u64 {
            assert!(
                contents.contains(&format!(r#""index":{idx}"#)),
                "missing index {idx} after failed rotation"
            );
        }

        // Line 4 (~590 B) crosses ~504 B and retries once, still within the 600 B hard ceiling.
        logger.info("tick", &[("index", FieldValue::U64(4))]);
        assert_eq!(logger.rotation_attempts(), 2);
        assert!(!dir.join("core.1.log").exists());
        assert!(!logger.is_degraded());

        // Unblock rotation and cross 600 B so rotation succeeds.
        fs::remove_dir_all(&blocking_archive).expect("remove blocking directory");
        for idx in 5..8u64 {
            logger.info("tick", &[("index", FieldValue::U64(idx))]);
        }
        logger.flush();
        // At least one more attempt succeeds; longer lines may cross the limit again after it.
        assert!(logger.rotation_attempts() >= 3);
        assert!(dir.join("core.1.log").exists());
        assert!(!logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);
        let active_len = fs::metadata(dir.join("core.log"))
            .expect("active metadata")
            .len();
        assert!(active_len <= 300, "active log exceeded limit: {active_len}");

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hard_ceiling_stops_unbounded_growth_and_recovers() {
        let dir = temp_test_dir("hard_ceiling");
        let blocking_archive = dir.join("core.3.log");
        fs::create_dir_all(&blocking_archive).expect("create blocking directory");

        // max_bytes = 300 -> hard ceiling = 600.
        let logger = Logger::open_with_limits(&dir, 300, 3).expect("open logger");
        for idx in 0..5u64 {
            logger.info("tick", &[("index", FieldValue::U64(idx))]);
        }
        assert_eq!(logger.rotation_attempts(), 2);
        assert!(!logger.is_degraded());
        let len_at_cap = fs::metadata(dir.join("core.log")).expect("metadata").len();
        assert!(len_at_cap <= 600);

        // Line 5 crosses the 600 B hard ceiling -> rotation attempt 3 fails -> degraded.
        logger.info("tick", &[("index", FieldValue::U64(5))]);
        assert_eq!(logger.rotation_attempts(), 3);
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 1);
        assert_eq!(
            fs::metadata(dir.join("core.log")).expect("metadata").len(),
            len_at_cap
        );

        // Drops 2..=8 must not grow the file or spam rotation attempts on every line.
        for idx in 6..13u64 {
            logger.info("tick", &[("index", FieldValue::U64(idx))]);
        }
        assert_eq!(logger.rotation_attempts(), 3);
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 8);
        assert_eq!(
            fs::metadata(dir.join("core.log")).expect("metadata").len(),
            len_at_cap
        );

        // Unblock rotation; the next log (with dropped_lines == 8) retries rotation and recovers.
        fs::remove_dir_all(&blocking_archive).expect("remove blocking directory");
        logger.info("recovered", &[("index", FieldValue::U64(13))]);
        logger.flush();

        assert_eq!(logger.rotation_attempts(), 4);
        assert!(!logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);
        assert!(dir.join("core.1.log").exists());

        let active_contents = fs::read_to_string(dir.join("core.log")).expect("read active log");
        assert!(active_contents.contains(r#""event":"log_degraded""#));
        assert!(active_contents.contains(r#""dropped_lines":8"#));
        assert!(active_contents.contains(r#""event":"recovered""#));

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_unavailable_runs_degraded_and_recovers() {
        let dir = temp_test_dir("startup_degraded");
        let blocker = dir.join("not_a_dir");
        fs::write(&blocker, b"blocking-file").expect("create blocking file");

        let log_dir = blocker.join("session-1");
        let logger = Logger::open_or_degraded(Some(&log_dir));
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);

        for idx in 0..3u64 {
            logger.info("early", &[("index", FieldValue::U64(idx))]);
        }
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 3);

        // Remove the blocker so the directory can now be created and opened.
        fs::remove_file(&blocker).expect("remove blocking file");
        logger.info("after_unblock", &[]);
        logger.flush();

        assert!(!logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);

        let contents = fs::read_to_string(log_dir.join("core.log")).expect("read recovered log");
        assert!(contents.contains(r#""event":"log_degraded""#));
        assert!(contents.contains(r#""dropped_lines":3"#));
        assert!(contents.contains(r#""seq":1"#));
        assert!(contents.contains(r#""event":"after_unblock""#));
        assert!(contents.contains(r#""seq":2"#));

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_error_marks_degraded_and_emits_log_degraded_on_recovery() {
        let dir = temp_test_dir("write_err");
        let logger = Logger::open(&dir).expect("open logger");

        logger.info("before", &[]);
        assert!(!logger.is_degraded());

        logger.set_fail_writes(true);
        logger.info("drop_1", &[]);
        logger.info("drop_2", &[]);
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 2);

        logger.set_fail_writes(false);
        logger.info("after", &[]);
        logger.flush();
        assert!(!logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);

        drop(logger);
        let contents = fs::read_to_string(dir.join("core.log")).expect("read log");
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains(r#""event":"before""#));
        assert!(lines[0].contains(r#""seq":1"#));
        assert!(lines[1].contains(r#""event":"log_degraded""#));
        assert!(lines[1].contains(r#""dropped_lines":2"#));
        assert!(lines[1].contains(r#""seq":2"#));
        assert!(lines[2].contains(r#""event":"after""#));
        assert!(lines[2].contains(r#""seq":3"#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unavailable_none_path_stays_degraded_and_counts_drops() {
        let logger = Logger::open_or_degraded(None);
        assert!(logger.is_degraded());
        logger.info("start", &[]);
        logger.warn("warn", &[]);
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 2);
    }

    #[test]
    fn startup_degraded_recovers_without_spurious_log_degraded_when_zero_dropped() {
        let dir = temp_test_dir("startup_degraded_zero");
        let blocker = dir.join("not_a_dir");
        fs::write(&blocker, b"blocking-file").expect("create blocking file");

        let log_dir = blocker.join("session-1");
        let logger = Logger::open_or_degraded(Some(&log_dir));
        assert!(logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);

        // Unblock before any failed write occurs; recovery must not emit dropped_lines: 0.
        fs::remove_file(&blocker).expect("remove blocking file");
        logger.info("first_event", &[]);
        logger.flush();

        assert!(!logger.is_degraded());
        assert_eq!(logger.dropped_lines(), 0);

        drop(logger);
        let contents = fs::read_to_string(log_dir.join("core.log")).expect("read log");
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains(r#""event":"first_event""#));
        assert!(lines[0].contains(r#""seq":1"#));
        assert!(!contents.contains("log_degraded"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_active_rename_preserves_existing_archives() {
        let dir = temp_test_dir("preserve_archives");
        fs::write(dir.join("core.1.log"), "archive-1\n").expect("seed archive 1");
        fs::write(dir.join("core.2.log"), "archive-2\n").expect("seed archive 2");
        fs::write(dir.join("core.3.log"), "archive-3\n").expect("seed archive 3");
        // A directory at the staging path blocks moving core.log away before touching archives.
        fs::create_dir_all(dir.join("core.log.rotating")).expect("create staging blocker");

        let logger = Logger::open_with_limits(&dir, 120, 3).expect("open logger");
        logger.info("tick", &[("index", FieldValue::U64(0))]);
        logger.info("tick", &[("index", FieldValue::U64(1))]);
        assert_eq!(logger.rotation_attempts(), 1);

        assert_eq!(
            fs::read_to_string(dir.join("core.1.log")).expect("read archive 1"),
            "archive-1\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("core.2.log")).expect("read archive 2"),
            "archive-2\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("core.3.log")).expect("read archive 3"),
            "archive-3\n"
        );

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_error_and_flush_skips_instead_of_deadlocking_when_locked() {
        let dir = temp_test_dir("try_error");
        let logger = Logger::open(&dir).expect("open logger");

        {
            let _held = logger.inner.lock().expect("lock inner");
            logger.try_error_and_flush("panic", &[("message", FieldValue::Str("would_block"))]);
        }

        logger.try_error_and_flush("panic", &[("message", FieldValue::Str("written"))]);
        drop(logger);

        let contents = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(!contents.contains("would_block"));
        assert!(contents.contains(r#""event":"panic""#));
        assert!(contents.contains(r#""message":"written""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_info_and_try_warn_skip_and_count_drops_when_contended() {
        let dir = temp_test_dir("try_info_warn");
        let logger = Logger::open(&dir).expect("open logger");

        {
            let _held = logger.inner.lock().expect("lock inner");
            logger.try_info("contended_info", &[]);
            logger.try_warn("contended_warn", &[]);
        }

        assert_eq!(logger.dropped_lines(), 2);
        logger.try_info("after_info", &[]);
        logger.try_warn("after_warn", &[]);
        logger.flush();
        assert_eq!(logger.dropped_lines(), 0);
        drop(logger);

        let contents = fs::read_to_string(dir.join("core.log")).expect("read log");
        assert!(!contents.contains("contended_info"));
        assert!(!contents.contains("contended_warn"));
        assert!(contents.contains(r#""event":"log_degraded""#));
        assert!(contents.contains(r#""dropped_lines":2"#));
        assert!(contents.contains(r#""event":"after_info""#));
        assert!(contents.contains(r#""event":"after_warn""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_recovers_interrupted_rotation_when_active_missing() {
        let dir = temp_test_dir("recover_no_active");
        fs::write(dir.join("core.log.rotating"), "staged-line\n").expect("seed staging");
        fs::write(dir.join("core.1.log"), "old-1\n").expect("seed archive 1");

        let logger = Logger::open_with_limits(&dir, 300, 3).expect("open logger");
        logger.info("fresh", &[]);
        logger.flush();
        drop(logger);

        assert!(!dir.join("core.log.rotating").exists());
        assert_eq!(
            fs::read_to_string(dir.join("core.1.log")).expect("read archive 1"),
            "staged-line\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("core.2.log")).expect("read archive 2"),
            "old-1\n"
        );
        let active = fs::read_to_string(dir.join("core.log")).expect("read active");
        assert!(active.contains(r#""event":"fresh""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_recovers_interrupted_rotation_preserving_active_log() {
        let dir = temp_test_dir("recover_with_active");
        fs::write(dir.join("core.log.rotating"), "staged-line\n").expect("seed staging");
        fs::write(dir.join("core.log"), "existing-active\n").expect("seed active");
        fs::write(dir.join("core.1.log"), "old-1\n").expect("seed archive 1");

        let logger = Logger::open_with_limits(&dir, 300, 3).expect("open logger");
        logger.info("appended", &[]);
        logger.flush();
        drop(logger);

        assert!(!dir.join("core.log.rotating").exists());
        assert_eq!(
            fs::read_to_string(dir.join("core.1.log")).expect("read archive 1"),
            "staged-line\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("core.2.log")).expect("read archive 2"),
            "old-1\n"
        );
        let active = fs::read_to_string(dir.join("core.log")).expect("read active");
        assert!(active.starts_with("existing-active\n"));
        assert!(active.contains(r#""event":"appended""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_recovers_preexisting_staging_without_overwriting_data() {
        let dir = temp_test_dir("recover_during_rotate");
        let logger = Logger::open_with_limits(&dir, 140, 3).expect("open logger");

        // Simulate a leftover .rotating file appearing before rotation runs.
        fs::write(dir.join("core.log.rotating"), "orphaned-staging\n").expect("seed staging");
        logger.info("first", &[("index", FieldValue::U64(0))]);
        logger.info("second", &[("index", FieldValue::U64(1))]);
        logger.flush();
        drop(logger);

        assert!(!dir.join("core.log.rotating").exists());
        // The preexisting staging became core.1.log first, then rotated to core.2.log when active rotated.
        assert_eq!(
            fs::read_to_string(dir.join("core.2.log")).expect("read archive 2"),
            "orphaned-staging\n"
        );
        let archive_1 = fs::read_to_string(dir.join("core.1.log")).expect("read archive 1");
        assert!(archive_1.contains(r#""event":"first""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocked_staging_recovery_preserves_staging_and_respects_hard_ceiling() {
        let dir = temp_test_dir("recover_blocked");
        fs::write(dir.join("core.log.rotating"), "staged-precious\n").expect("seed staging");
        // Block oldest archive removal so shift fails.
        fs::create_dir_all(dir.join("core.3.log")).expect("create archive blocker");

        // max_bytes = 200 -> hard_ceiling_bytes = 400.
        let logger = Logger::open_with_limits(&dir, 200, 3).expect("open logger");
        for idx in 0..8u64 {
            logger.info("tick", &[("index", FieldValue::U64(idx))]);
        }

        // Staging file must be preserved untouched on recovery error.
        assert_eq!(
            fs::read_to_string(dir.join("core.log.rotating")).expect("read staging"),
            "staged-precious\n"
        );
        let active_len = fs::metadata(dir.join("core.log"))
            .expect("active metadata")
            .len();
        assert!(
            active_len <= 400,
            "active log exceeded hard ceiling: {active_len}"
        );
        assert!(logger.is_degraded());
        assert!(logger.dropped_lines() > 0);

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }
}
