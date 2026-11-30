//! Bounded rotating JSON Lines diagnostic logger.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Maximum size of the active log file (`core.log`) before rotation (1 MiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Number of rotated backup files (`core.1.log` .. `core.3.log`).
pub const DEFAULT_MAX_ARCHIVES: usize = 3;

const LOG_FILE_NAME: &str = "core.log";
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
    Bool(bool),
    U64(u64),
    I64(i64),
}

struct LoggerInner {
    dir: PathBuf,
    file: Option<File>,
    current_size: u64,
    max_bytes: u64,
    max_archives: usize,
    rotation_enabled: bool,
    rotation_failed: bool,
    next_rotation_at: u64,
    #[cfg(test)]
    rotation_attempts: u64,
}

/// Thread-safe, bounded rotating JSON Lines logger.
pub struct Logger {
    run_id: String,
    inner: Mutex<LoggerInner>,
}

impl Logger {
    /// Opens or creates `core.log` inside `dir` with default rotation limits (1 MiB x 4 files).
    pub fn open(dir: &Path) -> io::Result<Self> {
        Self::open_with_options(dir, DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_ARCHIVES, true)
    }

    /// Opens or creates `core.log` inside `dir` with explicit rotation limits.
    #[cfg(test)]
    pub fn open_with_limits(dir: &Path, max_bytes: u64, max_archives: usize) -> io::Result<Self> {
        Self::open_with_options(dir, max_bytes, max_archives, true)
    }

    /// Opens or creates `core.log` inside `dir` in append-only mode without ever rotating logs.
    pub fn open_without_rotation(dir: &Path) -> io::Result<Self> {
        Self::open_with_options(dir, DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_ARCHIVES, false)
    }

    fn open_with_options(
        dir: &Path,
        max_bytes: u64,
        max_archives: usize,
        rotation_enabled: bool,
    ) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let active_path = dir.join(LOG_FILE_NAME);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&active_path)?;
        let current_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        let run_id = generate_run_id();

        Ok(Self {
            run_id,
            inner: Mutex::new(LoggerInner {
                dir: dir.to_path_buf(),
                file: Some(file),
                current_size,
                max_bytes,
                max_archives,
                rotation_enabled,
                rotation_failed: false,
                next_rotation_at: 0,
                #[cfg(test)]
                rotation_attempts: 0,
            }),
        })
    }

    #[cfg(test)]
    fn rotation_attempts(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .rotation_attempts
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
        let ts = format_utc_rfc3339_ms(now_unix_ms());
        let mut line = format_json_line(&ts, level, event, &self.run_id, fields);
        line.push('\n');

        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.write_line(line.as_bytes());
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
    fn write_line(&mut self, bytes: &[u8]) {
        let bytes_len = bytes.len() as u64;
        let threshold = if self.rotation_failed {
            self.next_rotation_at
        } else {
            self.max_bytes
        };
        if self.rotation_enabled
            && self.current_size > 0
            && self.current_size.saturating_add(bytes_len) > threshold
        {
            self.rotate(bytes_len);
        }

        if self.file.is_none() {
            let active_path = self.dir.join(LOG_FILE_NAME);
            self.file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&active_path)
                .ok();
            self.refresh_size(&active_path);
        }

        if let Some(file) = self.file.as_mut()
            && file.write_all(bytes).is_ok()
        {
            self.current_size = self.current_size.saturating_add(bytes_len);
        }
    }

    fn rotate(&mut self, pending_bytes: u64) {
        #[cfg(test)]
        {
            self.rotation_attempts = self.rotation_attempts.saturating_add(1);
        }

        // Close the open handle before renaming so Windows does not reject the rename.
        self.file = None;

        let active = self.dir.join(LOG_FILE_NAME);
        if self.move_active_away(&active).is_err() {
            // Keep existing log contents intact; retry only at the next threshold crossing.
            self.file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&active)
                .ok();
            self.refresh_size(&active);
            self.mark_rotation_failed(pending_bytes);
            return;
        }

        match OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&active)
        {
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

    fn move_active_away(&self, active: &Path) -> io::Result<()> {
        if self.max_archives > 0 {
            let oldest = archive_path(&self.dir, self.max_archives);
            remove_if_exists(&oldest)?;

            for idx in (1..self.max_archives).rev() {
                let src = archive_path(&self.dir, idx);
                let dst = archive_path(&self.dir, idx + 1);
                rename_if_exists(&src, &dst)?;
            }

            let first_archive = archive_path(&self.dir, 1);
            rename_if_exists(active, &first_archive)?;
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
        self.next_rotation_at = self
            .current_size
            .saturating_add(pending_bytes)
            .saturating_add(self.max_bytes.max(1));
    }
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

/// Formats a single JSON object line (without trailing newline).
pub fn format_json_line(
    ts: &str,
    level: Level,
    event: &str,
    run_id: &str,
    fields: &[(&str, FieldValue<'_>)],
) -> String {
    let mut out = String::with_capacity(128 + fields.len() * 24);
    out.push_str("{\"ts\":");
    push_json_string(&mut out, ts);
    out.push_str(",\"level\":");
    push_json_string(&mut out, level.as_str());
    out.push_str(",\"event\":");
    push_json_string(&mut out, event);
    out.push_str(",\"run\":");
    push_json_string(&mut out, run_id);

    for (key, value) in fields {
        out.push(',');
        push_json_string(&mut out, key);
        out.push(':');
        match *value {
            FieldValue::Str(s) => push_json_string(&mut out, s),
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
fn now_unix_ms() -> u64 {
    filetime_ticks_to_unix_ms(now_100ns_ticks())
}

#[cfg(not(windows))]
fn now_unix_ms() -> u64 {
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
            &[
                ("version", FieldValue::Str("0.1.0")),
                ("remote_session", FieldValue::Bool(false)),
                ("session_id", FieldValue::U64(2)),
                ("offset", FieldValue::I64(-1)),
            ],
        );
        assert_eq!(
            line,
            r#"{"ts":"2026-11-29T19:24:36.123Z","level":"info","event":"start","run":"0123456789abcdef","version":"0.1.0","remote_session":false,"session_id":2,"offset":-1}"#
        );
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
                logger.info("tick", &[("seq", FieldValue::U64(idx))]);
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
        assert!(contents.contains(r#""level":"warn","event":"warn_event""#));
        assert!(contents.contains(r#""level":"error","event":"error_event""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_rotation_logger_never_rotates_past_limit() {
        let dir = temp_test_dir("no_rotate");
        let active_path = dir.join("core.log");
        let initial_len = (DEFAULT_MAX_FILE_BYTES + 128) as usize;
        let mut seed = vec![b' '; initial_len];
        seed[initial_len - 1] = b'\n';
        fs::write(&active_path, &seed).expect("seed active log");

        let logger = Logger::open_without_rotation(&dir).expect("open no-rotation logger");
        logger.info("already_running", &[]);
        logger.flush();
        assert_eq!(logger.rotation_attempts(), 0);
        drop(logger);

        assert!(!dir.join("core.1.log").exists());
        let len = fs::metadata(&active_path).expect("active metadata").len();
        assert!(len > initial_len as u64);
        let contents = fs::read_to_string(&active_path).expect("read active log");
        assert!(contents.contains(r#""event":"already_running""#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_failure_preserves_active_log_and_retries_at_next_threshold() {
        let dir = temp_test_dir("rotate_fail");
        let blocking_archive = dir.join("core.3.log");
        fs::create_dir_all(&blocking_archive).expect("create blocking directory");

        // Each single-digit "tick" JSON line is ~98 bytes, so 3 lines (~294 B) cross 250 B.
        let logger = Logger::open_with_limits(&dir, 250, 3).expect("open logger");

        for idx in 0..3u64 {
            logger.info("tick", &[("seq", FieldValue::U64(idx))]);
        }
        assert_eq!(logger.rotation_attempts(), 1);
        assert!(!dir.join("core.1.log").exists());

        // Subsequent writes below the next threshold (~544 B) must not retry rotation.
        logger.info("tick", &[("seq", FieldValue::U64(3))]);
        logger.info("tick", &[("seq", FieldValue::U64(4))]);
        assert_eq!(
            logger.rotation_attempts(),
            1,
            "rotation should not retry on every line"
        );

        let contents = fs::read_to_string(dir.join("core.log")).expect("read unrotated log");
        for idx in 0..5u64 {
            assert!(
                contents.contains(&format!(r#""seq":{idx}"#)),
                "missing seq {idx} after failed rotation"
            );
        }

        // Line 5 (~588 B) crosses the next threshold and retries once.
        logger.info("tick", &[("seq", FieldValue::U64(5))]);
        assert_eq!(logger.rotation_attempts(), 2);
        assert!(!dir.join("core.1.log").exists());

        // Unblock rotation and cross the next threshold (~838 B) so rotation succeeds.
        fs::remove_dir_all(&blocking_archive).expect("remove blocking directory");
        for idx in 6..10u64 {
            logger.info("tick", &[("seq", FieldValue::U64(idx))]);
        }
        logger.flush();
        assert_eq!(logger.rotation_attempts(), 3);
        assert!(dir.join("core.1.log").exists());
        let active_len = fs::metadata(dir.join("core.log"))
            .expect("active metadata")
            .len();
        assert!(active_len <= 250, "active log exceeded limit: {active_len}");

        drop(logger);
        let _ = fs::remove_dir_all(&dir);
    }
}
