//! Shared `update.lock` participation for installed `powertamer-ui.exe` launches
//! (ADR 0034 §1, ADR 0038 §2).
//!
//! Portable, worktree, and Preview Manager launches outside the registered install folder
//! do not take `update.lock`, keeping mock previews isolated (ADR 0029).

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE,
    GetLastError, INVALID_HANDLE_VALUE, S_OK,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_BACKUP_SEMANTICS, FILE_NAME_NORMALIZED,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFinalPathNameByHandleW, OPEN_ALWAYS,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath};
use windows_sys::core::PWSTR;

const UNINSTALL_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer";
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Held shared lease on `%LOCALAPPDATA%\PowerTamer\updates\update.lock`, released on drop.
pub struct UpdateLease {
    _handle: OwnedHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    /// An exclusive update swap or installer holds `update.lock`.
    Held,
    /// The lock path or registry lookup failed unexpectedly.
    Io(i32),
}

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was opened by `RegOpenKeyExW` and is closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }
}

struct KnownFolderBuf(PWSTR);

impl Drop for KnownFolderBuf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `SHGetKnownFolderPath` allocates with `CoTaskMemAlloc`.
            unsafe { CoTaskMemFree(self.0.cast()) };
        }
    }
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn path_to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn strip_wrapping_quotes(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map_or(trimmed, str::trim)
}

fn normalize_for_compare(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let stripped = text
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| text.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or(text);
    stripped.trim_end_matches('\\').to_ascii_uppercase()
}

fn default_data_dir() -> io::Result<PathBuf> {
    let mut raw_path: PWSTR = null_mut();
    // SAFETY: valid GUID pointer and writable output slot.
    let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut raw_path) };
    let _guard = KnownFolderBuf(raw_path);
    if hr != S_OK || raw_path.is_null() {
        return Err(io::Error::from_raw_os_error(hr));
    }
    let mut len = 0usize;
    // SAFETY: `raw_path` is nul-terminated UTF-16 returned by `SHGetKnownFolderPath`.
    unsafe {
        while *raw_path.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw_path, len);
        Ok(PathBuf::from(OsString::from_wide(slice)).join("PowerTamer"))
    }
}

fn read_install_location() -> io::Result<Option<PathBuf>> {
    let subkey_w = to_wide(UNINSTALL_KEY_PATH);
    let name_w = to_wide("InstallLocation");
    let mut hkey: HKEY = null_mut();
    // SAFETY: nul-terminated UTF-16 subkey, read-only access, valid out-pointer.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _guard = OwnedRegKey(hkey);

    let mut value_type = 0u32;
    let mut bytes = 0u32;
    // SAFETY: queries buffer size for `InstallLocation`.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null(),
            &mut value_type,
            null_mut(),
            &mut bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != 0 && status != ERROR_MORE_DATA {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    if value_type != REG_SZ {
        return Ok(None);
    }
    let units = (bytes as usize).div_ceil(2);
    let mut buf = vec![0u16; units];
    let mut read_bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` spans `read_bytes` writable bytes.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            null(),
            &mut value_type,
            buf.as_mut_ptr().cast(),
            &mut read_bytes,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let valid_units = (read_bytes as usize) / 2;
    let end = buf[..valid_units]
        .iter()
        .position(|&u| u == 0)
        .unwrap_or(valid_units);
    let raw = OsString::from_wide(&buf[..end])
        .to_string_lossy()
        .into_owned();
    let trimmed = strip_wrapping_quotes(&raw);
    if trimmed.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(trimmed);
    Ok(path.is_absolute().then_some(path))
}

fn final_path(path: &Path) -> io::Result<PathBuf> {
    let wide = path_to_wide(path);
    // SAFETY: opens handle for final-path query only, without restricting concurrent access.
    let raw = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE || raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a newly created valid handle.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut buf = vec![0u16; 32_768];
    // SAFETY: valid handle and writable UTF-16 buffer.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            raw,
            buf.as_mut_ptr(),
            buf.len() as u32,
            FILE_NAME_NORMALIZED,
        )
    } as usize;
    drop(handle);
    if len == 0 || len >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])))
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

fn check_no_reparse_below_root(data_dir: &Path, relative: &[&str]) -> io::Result<()> {
    let mut current = data_dir.to_path_buf();
    for segment in relative {
        let comp = Path::new(segment);
        if comp.components().count() != 1
            || !matches!(comp.components().next(), Some(Component::Normal(_)))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid lock segment",
            ));
        }
        current.push(segment);
        match fs::symlink_metadata(&current) {
            Ok(meta) if is_reparse_or_symlink(&meta) => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "reparse point refused below data_dir",
                ));
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

/// Acquires shared `update.lock` when `exe_path` resides in `install_dir`.
/// Returns `Ok(None)` when not running from the registered install folder.
pub fn acquire_shared_at(
    exe_path: &Path,
    data_dir: &Path,
    install_dir: Option<&Path>,
) -> Result<Option<UpdateLease>, LockError> {
    let Some(install_dir) = install_dir else {
        return Ok(None);
    };
    let Some(exe_dir) = exe_path.parent() else {
        return Ok(None);
    };
    let (Ok(exe_final), Ok(install_final)) = (final_path(exe_dir), final_path(install_dir)) else {
        return Ok(None);
    };
    if normalize_for_compare(&exe_final) != normalize_for_compare(&install_final) {
        return Ok(None);
    }

    let lock_io = |err: io::Error| LockError::Io(err.raw_os_error().unwrap_or(-1));
    check_no_reparse_below_root(data_dir, &["updates", "update.lock"]).map_err(lock_io)?;
    let updates_dir = data_dir.join("updates");
    fs::create_dir_all(&updates_dir).map_err(lock_io)?;
    check_no_reparse_below_root(data_dir, &["updates", "update.lock"]).map_err(lock_io)?;

    let lock_path = updates_dir.join("update.lock");
    let wide = path_to_wide(&lock_path);
    // Do not include FILE_SHARE_DELETE so the lock file cannot be unlinked while held.
    // SAFETY: `wide` is nul-terminated UTF-16 and all flags are valid Win32 constants.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        // SAFETY: `GetLastError` has no preconditions.
        let code = unsafe { GetLastError() };
        return if code == ERROR_SHARING_VIOLATION {
            Err(LockError::Held)
        } else {
            Err(LockError::Io(code as i32))
        };
    }
    // SAFETY: `CreateFileW` returned a newly owned valid handle.
    Ok(Some(UpdateLease {
        _handle: unsafe { OwnedHandle::from_raw_handle(handle) },
    }))
}

/// Acquires shared `update.lock` when running from the registered HKCU install folder.
pub fn acquire_if_installed() -> Result<Option<UpdateLease>, LockError> {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => return Err(LockError::Io(err.raw_os_error().unwrap_or(-1))),
    };
    let install_dir = match read_install_location() {
        Ok(dir) => dir,
        Err(err) => return Err(LockError::Io(err.raw_os_error().unwrap_or(-1))),
    };
    let Some(install_dir) = install_dir else {
        return Ok(None);
    };
    let data_dir = match default_data_dir() {
        Ok(dir) => dir,
        Err(err) => return Err(LockError::Io(err.raw_os_error().unwrap_or(-1))),
    };
    acquire_shared_at(&exe, &data_dir, Some(&install_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "pt-ui-update-lock-{name}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn open_exclusive(path: &Path) -> Result<OwnedHandle, LockError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let wide = path_to_wide(path);
        // SAFETY: `wide` is nul-terminated UTF-16 and all flags are valid Win32 constants.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            // SAFETY: `GetLastError` has no preconditions.
            let code = unsafe { GetLastError() };
            return if code == ERROR_SHARING_VIOLATION {
                Err(LockError::Held)
            } else {
                Err(LockError::Io(code as i32))
            };
        }
        // SAFETY: `CreateFileW` returned a newly owned valid handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    #[test]
    fn non_installed_path_skips_update_lock() {
        let install = temp_dir("install-skip");
        let other = temp_dir("portable-skip");
        let data = temp_dir("data-skip");
        let exe = other.join("powertamer-ui.exe");
        assert!(
            acquire_shared_at(&exe, &data, Some(&install))
                .unwrap()
                .is_none()
        );
        assert!(acquire_shared_at(&exe, &data, None).unwrap().is_none());
        assert!(!data.join("updates").exists());
        let _ = fs::remove_dir_all(install);
        let _ = fs::remove_dir_all(other);
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn exclusive_lock_blocks_installed_ui_and_shared_coexists_until_drop() {
        let install = temp_dir("install");
        let data = temp_dir("data");
        let exe = install.join("powertamer-ui.exe");
        let lock_file = data.join("updates").join("update.lock");

        let exclusive = open_exclusive(&lock_file).unwrap();
        assert_eq!(
            acquire_shared_at(&exe, &data, Some(&install)).err(),
            Some(LockError::Held)
        );
        drop(exclusive);

        // Two shared leases (core + UI) coexist and block exclusive acquisition.
        let core_lease = acquire_shared_at(&exe, &data, Some(&install))
            .unwrap()
            .expect("installed path takes shared lock");
        let ui_lease = acquire_shared_at(&exe, &data, Some(&install))
            .unwrap()
            .expect("second shared lease succeeds");
        assert_eq!(open_exclusive(&lock_file).err(), Some(LockError::Held));
        drop(ui_lease);
        assert_eq!(open_exclusive(&lock_file).err(), Some(LockError::Held));
        drop(core_lease);

        let exclusive_after = open_exclusive(&lock_file).unwrap();
        drop(exclusive_after);
        let _ = fs::remove_dir_all(install);
        let _ = fs::remove_dir_all(data);
    }
}
