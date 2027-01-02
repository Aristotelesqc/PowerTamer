//! Data and diagnostic log directory resolution.

use std::path::{Path, PathBuf};

/// Redacted log path label used when logs live at the default `%LOCALAPPDATA%` location.
pub const DEFAULT_LOG_DIR_LABEL: &str = "%LOCALAPPDATA%\\PowerTamer\\logs\\session-<id>";

/// Redacted journal directory label used when journals live under `%LOCALAPPDATA%`.
#[cfg(any(windows, test))]
pub const DEFAULT_JOURNAL_DIR_LABEL: &str = "%LOCALAPPDATA%\\PowerTamer\\journal";

/// Redacted configuration directory label used when config lives under `%LOCALAPPDATA%`.
#[cfg(any(windows, test))]
pub const DEFAULT_CONFIG_DIR_LABEL: &str = "%LOCALAPPDATA%\\PowerTamer\\config";

/// Folder name used when the WTS session ID cannot be queried.
#[cfg(any(windows, test))]
const UNKNOWN_SESSION_FOLDER: &str = "session-unknown";

/// Resolved log directory and whether it is the default `%LOCALAPPDATA%` location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogLocation {
    Default(PathBuf),
    Custom(PathBuf),
}

impl LogLocation {
    /// Returns the filesystem path to the log directory.
    #[cfg(any(windows, test))]
    pub fn path(&self) -> &Path {
        match self {
            Self::Default(path) | Self::Custom(path) => path,
        }
    }

    /// Returns a machine-agnostic label safe to write into diagnostic logs.
    pub const fn redacted_label(&self) -> &'static str {
        match self {
            Self::Default(_) => DEFAULT_LOG_DIR_LABEL,
            Self::Custom(_) => "custom",
        }
    }
}

/// Normalizes a resolved filesystem path for case-insensitive Windows comparison.
pub(crate) fn normalize_for_compare(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let stripped = text
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| text.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or(text);
    stripped.trim_end_matches('\\').to_ascii_uppercase()
}

/// Resolves the default per-user data directory (`%LOCALAPPDATA%\PowerTamer`) using Win32.
#[cfg(windows)]
pub fn default_data_dir() -> Result<PathBuf, String> {
    use windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData;
    known_folder_path(&FOLDERID_LocalAppData).map(|path| path.join("PowerTamer"))
}

#[cfg(windows)]
pub fn known_folder_path(folder: &windows_sys::core::GUID) -> Result<PathBuf, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::S_OK;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    use windows_sys::core::PWSTR;

    struct KnownFolderBuf(PWSTR);
    impl Drop for KnownFolderBuf {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: SHGetKnownFolderPath allocates the returned buffer with CoTaskMemAlloc.
                unsafe { CoTaskMemFree(self.0.cast()) };
            }
        }
    }

    let mut raw_path: PWSTR = std::ptr::null_mut();
    // SAFETY: folder points to a GUID and raw_path is a valid out-pointer.
    let hr = unsafe { SHGetKnownFolderPath(folder, 0, std::ptr::null_mut(), &mut raw_path) };
    let _guard = KnownFolderBuf(raw_path);

    if hr != S_OK || raw_path.is_null() {
        return Err(format!("SHGetKnownFolderPath failed: 0x{hr:08x}"));
    }

    let mut len = 0usize;
    // SAFETY: SHGetKnownFolderPath succeeded and guarantees a nul-terminated UTF-16 string.
    while unsafe { *raw_path.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: raw_path points to `len` valid UTF-16 code units.
    let slice = unsafe { std::slice::from_raw_parts(raw_path, len) };
    Ok(PathBuf::from(OsString::from_wide(slice)))
}

/// Returns the per-session log directory (`<base_dir>\session-<id>`) so concurrent sessions
/// of the same account never write to or rotate the same `core.log`.
#[cfg(any(windows, test))]
pub fn session_log_dir(base_dir: &Path, session_id: Option<u32>) -> PathBuf {
    match session_id {
        Some(id) => base_dir.join(format!("session-{id}")),
        None => base_dir.join(UNKNOWN_SESSION_FOLDER),
    }
}

/// Resolves the per-session log directory, honoring an optional CLI override.
///
/// Does not fail if the directory cannot be created yet; the logger opens in degraded mode
/// and retries later so diagnostic log unavailability never blocks core startup.
#[cfg(windows)]
pub fn resolve_log_dir(
    override_dir: Option<PathBuf>,
    session_id: Option<u32>,
) -> Result<LogLocation, String> {
    let location = match override_dir {
        Some(dir) => LogLocation::Custom(session_log_dir(&dir, session_id)),
        None => LogLocation::Default(session_log_dir(
            &default_data_dir()?.join("logs"),
            session_id,
        )),
    };
    Ok(location)
}

/// Returns the filename for a session's mutation journal (`session-<id>.json` or `session-unknown.json`).
pub fn session_journal_filename(session_id: Option<u32>) -> String {
    match session_id {
        Some(id) => format!("session-{id}.json"),
        None => "session-unknown.json".to_string(),
    }
}

/// Returns the path to a session's mutation journal inside `journal_dir`.
pub fn session_journal_path(journal_dir: &Path, session_id: Option<u32>) -> PathBuf {
    journal_dir.join(session_journal_filename(session_id))
}

/// Returns the path to the per-user monitor-mutation lock file inside `journal_dir`.
#[cfg(any(windows, test))]
pub fn lock_file_path(journal_dir: &Path) -> PathBuf {
    journal_dir.join("monitor.lock")
}

/// Resolves the per-user mutation journal directory, honoring an optional CLI override.
#[cfg(windows)]
pub fn resolve_journal_dir(override_dir: Option<PathBuf>) -> Result<PathBuf, String> {
    match override_dir {
        Some(dir) => Ok(dir),
        None => Ok(default_data_dir()?.join("journal")),
    }
}

/// Returns the path to the per-instance monitor opt-in configuration file inside `config_dir`.
pub fn monitors_config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("monitors.json")
}

/// Returns the path to the Monitors page view preferences (layout scale and alignment) inside
/// `config_dir`. They stay out of `monitors.json`, which holds only the opt-in intent (ADR 0011),
/// and their write lock (`monitors-view.lock`) stays clear of the core's shared `monitors.lock`.
#[cfg(any(windows, test))]
pub fn monitors_view_config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("monitors-view.json")
}

/// Returns the path to the install-local salt for stored monitor hashes inside `config_dir`.
pub fn monitors_salt_path(config_dir: &Path) -> PathBuf {
    config_dir.join("monitors-salt.json")
}

#[cfg(any(windows, test))]
pub fn keep_awake_config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("keep-awake.json")
}

/// Returns the path to the shared/exclusive lock file protecting offline configuration.
pub fn monitors_config_lock_path(config_dir: &Path) -> PathBuf {
    config_dir.join("monitors.lock")
}

/// Resolves the per-user configuration directory, honoring an optional CLI override.
#[cfg(windows)]
pub fn resolve_config_dir(override_dir: Option<PathBuf>) -> Result<PathBuf, String> {
    match override_dir {
        Some(dir) => Ok(dir),
        None => Ok(default_data_dir()?.join("config")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_label_hides_user_paths() {
        let default = LogLocation::Default(PathBuf::from(
            r"C:\Users\example\AppData\Local\PowerTamer\logs\session-1",
        ));
        assert_eq!(
            default.path(),
            Path::new(r"C:\Users\example\AppData\Local\PowerTamer\logs\session-1")
        );
        assert_eq!(default.redacted_label(), DEFAULT_LOG_DIR_LABEL);

        let custom = LogLocation::Custom(PathBuf::from(r"C:\Users\example\tmp\session-1"));
        assert_eq!(custom.path(), Path::new(r"C:\Users\example\tmp\session-1"));
        assert_eq!(custom.redacted_label(), "custom");
    }

    #[test]
    fn session_log_dir_uses_session_namespace() {
        let base = PathBuf::from("logs");
        assert_eq!(session_log_dir(&base, Some(1)), base.join("session-1"));
        assert_eq!(session_log_dir(&base, Some(2)), base.join("session-2"));
        assert_eq!(session_log_dir(&base, None), base.join("session-unknown"));
    }

    #[test]
    fn journal_paths_follow_session_convention() {
        let base = PathBuf::from("journal");
        assert_eq!(session_journal_filename(Some(4)), "session-4.json");
        assert_eq!(session_journal_filename(None), "session-unknown.json");
        assert_eq!(
            session_journal_path(&base, Some(4)),
            base.join("session-4.json")
        );
        assert_eq!(
            session_journal_path(&base, None),
            base.join("session-unknown.json")
        );
        assert_eq!(lock_file_path(&base), base.join("monitor.lock"));
        assert_eq!(
            monitors_config_path(Path::new("config")),
            Path::new("config").join("monitors.json")
        );
        assert_eq!(
            monitors_config_lock_path(Path::new("config")),
            Path::new("config").join("monitors.lock")
        );
        // The page's view preferences and their lock never share a name with the opt-in store.
        let view = monitors_view_config_path(Path::new("config"));
        assert_eq!(view, Path::new("config").join("monitors-view.json"));
        assert_ne!(view, monitors_config_path(Path::new("config")));
        assert_ne!(
            view.with_extension("lock"),
            monitors_config_lock_path(Path::new("config"))
        );
    }
}
