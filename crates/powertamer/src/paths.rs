//! Data and diagnostic log directory resolution.

use std::path::{Path, PathBuf};

/// Redacted log path label used when logs live at the default `%LOCALAPPDATA%` location.
pub const DEFAULT_LOG_DIR_LABEL: &str = "%LOCALAPPDATA%\\PowerTamer\\logs";

/// Resolved log directory and whether it is the default `%LOCALAPPDATA%` location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogLocation {
    Default(PathBuf),
    Custom(PathBuf),
}

impl LogLocation {
    /// Returns the filesystem path to the log directory.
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

/// Resolves and creates the log directory, honoring an optional CLI override.
#[cfg(windows)]
pub fn resolve_log_dir(override_dir: Option<PathBuf>) -> Result<LogLocation, String> {
    let location = match override_dir {
        Some(dir) => LogLocation::Custom(dir),
        None => LogLocation::Default(default_data_dir()?.join("logs")),
    };
    std::fs::create_dir_all(location.path())
        .map_err(|err| format!("create_dir_all failed: {err}"))?;
    Ok(location)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_label_hides_user_paths() {
        let default = LogLocation::Default(PathBuf::from(
            r"C:\Users\example\AppData\Local\PowerTamer\logs",
        ));
        assert_eq!(default.redacted_label(), DEFAULT_LOG_DIR_LABEL);

        let custom = LogLocation::Custom(PathBuf::from(r"C:\Users\example\tmp"));
        assert_eq!(custom.redacted_label(), "custom");
    }
}
