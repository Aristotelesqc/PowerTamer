//! Data and diagnostic log directory resolution.

use std::path::{Path, PathBuf};

/// Redacted log path label used when logs live at the default `%LOCALAPPDATA%` location.
pub const DEFAULT_LOG_DIR_LABEL: &str = "%LOCALAPPDATA%\\PowerTamer\\logs\\session-<id>";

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

/// Resolves the default per-user data directory (`%LOCALAPPDATA%\PowerTamer`) using Win32.
#[cfg(windows)]
pub fn default_data_dir() -> Result<PathBuf, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::S_OK;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath};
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
    // SAFETY: FOLDERID_LocalAppData is a valid static GUID and raw_path is a valid out-pointer.
    let hr = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            0,
            std::ptr::null_mut(),
            &mut raw_path,
        )
    };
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
    let local_app_data = OsString::from_wide(slice);
    Ok(PathBuf::from(local_app_data).join("PowerTamer"))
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
}
