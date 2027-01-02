//! Install-folder eligibility, volume checks, other-session detection and `DisplayVersion`
//! (ADR 0009 §3, ADR 0034 §§1, 4).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::store::updates_dir;

/// Per-user uninstall registry key written by the Tauri NSIS installer (ADR 0034 §1).
pub(crate) const UNINSTALL_KEY_PATH: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer";

/// Program basenames belonging to PowerTamer in the install folder.
const PROGRAM_BASENAMES: [&str; 3] = ["powertamer.exe", "powertamer-ui.exe", "pwrtmr.exe"];

/// Abstraction over the HKCU uninstall key so tests never touch the real registry.
pub(crate) trait UninstallRegistry {
    /// Reads `InstallLocation`, returning `Ok(None)` if the key or value is absent.
    fn read_install_location(&self) -> io::Result<Option<String>>;
    /// Reads `DisplayVersion`, returning `Ok(None)` if the key or value is absent.
    fn read_display_version(&self) -> io::Result<Option<String>>;
    /// Writes only `DisplayVersion` (ADR 0034 §4).
    fn write_display_version(&self, display_version: &str) -> io::Result<()>;
}

/// Real HKCU uninstall registry access on Windows.
#[cfg(windows)]
pub(crate) struct HkcuUninstallRegistry;

#[cfg(windows)]
impl UninstallRegistry for HkcuUninstallRegistry {
    fn read_install_location(&self) -> io::Result<Option<String>> {
        win32::read_hkcu_string(UNINSTALL_KEY_PATH, "InstallLocation")
    }

    fn read_display_version(&self) -> io::Result<Option<String>> {
        win32::read_hkcu_string(UNINSTALL_KEY_PATH, "DisplayVersion")
    }

    fn write_display_version(&self, display_version: &str) -> io::Result<()> {
        win32::write_hkcu_string(UNINSTALL_KEY_PATH, "DisplayVersion", display_version)
    }
}

/// Corrects `DisplayVersion` at an ordinary start of an installed release build, when the write that
/// follows an update failed (ADR 0034 §4). Returns whether it was written.
///
/// Only for `dev` and `stable`, whose installer writes the build's own version. The installer of a
/// `local` or `pr` build writes the version of its package instead.
pub(crate) fn refresh_display_version(
    channel: &str,
    version: &str,
    registry: &dyn UninstallRegistry,
) -> io::Result<bool> {
    if !matches!(channel, "stable" | "dev")
        || registry.read_display_version()?.as_deref() == Some(version)
    {
        return Ok(false);
    }
    registry.write_display_version(version).map(|()| true)
}

/// Whether this running build is eligible for self-update and its verified install folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InstallEligibility {
    /// Eligible; holds the install folder resolved from `InstallLocation`.
    Eligible(PathBuf),
    /// Not eligible; holds the contract `unavailable_reason`.
    Unavailable(&'static str),
}

/// Strips a single surrounding pair of double quotes after trimming outer whitespace.
pub(crate) fn strip_wrapping_quotes(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map_or(trimmed, str::trim)
}

/// Returns `true` for the three PowerTamer executable basenames (case-insensitive).
pub(crate) fn is_program_basename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PROGRAM_BASENAMES.contains(&lower.as_str())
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

/// Returns `true` when `candidate` is strictly inside `root` (respecting directory boundaries).
pub(crate) fn path_is_inside(candidate: &Path, root: &Path) -> bool {
    let cand = normalize_for_compare(candidate);
    let base = normalize_for_compare(root);
    if base.is_empty() || cand.len() <= base.len() {
        return false;
    }
    cand.starts_with(&base) && cand.as_bytes().get(base.len()) == Some(&b'\\')
}

/// Whether the install folder is on the volume of `updates\`, which a swap by rename needs
/// (ADR 0034 §1). An error means that Windows could not tell.
pub(super) fn is_on_updates_volume(install_final: &Path, data_dir: &Path) -> io::Result<bool> {
    let updates = updates_dir(data_dir);
    let updates_anchor = if updates.exists() {
        updates.as_path()
    } else {
        data_dir
    };
    same_volume(install_final, &final_path(updates_anchor)?)
}

/// Resolves the registered install folder from HKCU `InstallLocation` and checks volume
/// alignment with `updates\` without creating write-probe files in `install_dir`.
pub(crate) fn resolve_registered_install_dir(
    data_dir: &Path,
    registry: &dyn UninstallRegistry,
) -> Option<PathBuf> {
    let recorded = registry.read_install_location().ok()??;
    let install_text = strip_wrapping_quotes(&recorded);
    if install_text.is_empty() {
        return None;
    }
    let install_dir = Path::new(install_text);
    if !install_dir.is_absolute() {
        return None;
    }
    let install_final = final_path(install_dir).ok()?;
    is_on_updates_volume(&install_final, data_dir)
        .unwrap_or(false)
        .then_some(install_final)
}

/// The registered install folder, when `exe_path` sits directly in it (ADR 0034 §1).
///
/// Does not look at the volume: an install on another volume cannot update itself, but its
/// programs still run from the install folder. An absent, empty or unreadable `InstallLocation`
/// means that the build is not installed.
pub(crate) fn registered_folder_of(
    exe_path: &Path,
    registry: &dyn UninstallRegistry,
) -> Option<PathBuf> {
    let recorded = registry.read_install_location().ok()??;
    let install_text = strip_wrapping_quotes(&recorded);
    if install_text.is_empty() {
        return None;
    }
    let install_dir = Path::new(install_text);
    if !install_dir.is_absolute() {
        return None;
    }
    let exe_final = final_path(exe_path.parent()?).ok()?;
    let install_final = final_path(install_dir).ok()?;
    (normalize_for_compare(&exe_final) == normalize_for_compare(&install_final))
        .then_some(install_final)
}

/// Verifies that `exe_path` sits in the folder recorded by `InstallLocation`, on the same volume
/// as `updates\`, and (when `require_writable` is true) that the folder is writable.
pub(crate) fn check_install_folder_with_probe(
    exe_path: &Path,
    data_dir: &Path,
    registry: &dyn UninstallRegistry,
    require_writable: bool,
) -> InstallEligibility {
    let Some(install_final) = registered_folder_of(exe_path, registry) else {
        return InstallEligibility::Unavailable("not_installed");
    };
    if !is_on_updates_volume(&install_final, data_dir).unwrap_or(false) {
        return InstallEligibility::Unavailable("install_location_unsupported");
    }
    if require_writable && !is_dir_writable(&install_final) {
        return InstallEligibility::Unavailable("install_location_unsupported");
    }
    InstallEligibility::Eligible(install_final)
}

/// Verifies that `exe_path` sits in the folder recorded by `InstallLocation`, on the same volume
/// as `updates\`, and that the folder is writable.
///
/// Separate from [`check_eligibility`] so an explicit ADR 0029 `local -> signed` transition can
/// reuse the exact same folder checks.
pub(crate) fn check_install_folder(
    exe_path: &Path,
    data_dir: &Path,
    registry: &dyn UninstallRegistry,
) -> InstallEligibility {
    check_install_folder_with_probe(exe_path, data_dir, registry, true)
}

/// Checks full self-update eligibility: release channel (`stable`/`dev`) plus
/// [`check_install_folder`] (ADR 0009 §3, ADR 0034 §1).
pub(crate) fn check_eligibility(
    channel: &str,
    exe_path: &Path,
    data_dir: &Path,
    registry: &dyn UninstallRegistry,
) -> InstallEligibility {
    if !matches!(channel, "stable" | "dev") {
        return InstallEligibility::Unavailable("non_release_build");
    }
    check_install_folder(exe_path, data_dir, registry)
}

fn is_dir_writable(dir: &Path) -> bool {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(
        ".powertamer-write-probe-{}-{unique}",
        std::process::id()
    ));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
pub(crate) fn final_path(path: &Path) -> io::Result<PathBuf> {
    win32::final_path(path)
}

#[cfg(not(windows))]
pub(crate) fn final_path(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}

#[cfg(windows)]
fn same_volume(a: &Path, b: &Path) -> io::Result<bool> {
    let va = win32::volume_path(a)?;
    let vb = win32::volume_path(b)?;
    Ok(normalize_for_compare(&va) == normalize_for_compare(&vb))
}

#[cfg(not(windows))]
fn same_volume(_a: &Path, _b: &Path) -> io::Result<bool> {
    Ok(true)
}

/// Returns `true` if another Windows session of the same user account runs a PowerTamer binary
/// from `install_dir`, or if peer session inspection fails (fail closed, ADR 0009 §3).
#[cfg(windows)]
pub(crate) fn other_session_active(install_dir: &Path) -> bool {
    win32::other_session_active(install_dir)
}

#[cfg(windows)]
pub(super) use win32::session_core_image;

#[cfg(windows)]
mod win32 {
    use super::{is_program_basename, path_is_inside};
    use std::ffi::OsString;
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA,
        ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Security::{
        EqualSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_NAME_NORMALIZED, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, GetFinalPathNameByHandleW, GetVolumePathNameW,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: handle is uniquely owned and closed once here.
                unsafe { CloseHandle(self.0) };
                self.0 = null_mut();
            }
        }
    }

    struct OwnedRegKey(HKEY);
    impl Drop for OwnedRegKey {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: key is uniquely owned and closed once here.
                unsafe { RegCloseKey(self.0) };
                self.0 = null_mut();
            }
        }
    }

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn path_to_wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub(super) fn read_hkcu_string(subkey: &str, name: &str) -> io::Result<Option<String>> {
        let subkey_w = to_wide(subkey);
        let name_w = to_wide(name);
        let mut hkey: HKEY = null_mut();
        // SAFETY: nul-terminated UTF-16 subkey and valid out-pointer.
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
        // SAFETY: queries required buffer size for value `name`.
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
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "registry value is not REG_SZ",
            ));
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
        Ok(Some(
            OsString::from_wide(&buf[..end])
                .to_string_lossy()
                .into_owned(),
        ))
    }

    pub(super) fn write_hkcu_string(subkey: &str, name: &str, value: &str) -> io::Result<()> {
        let subkey_w = to_wide(subkey);
        let name_w = to_wide(name);
        let data_w = to_wide(value);
        let mut hkey: HKEY = null_mut();
        // SAFETY: nul-terminated UTF-16 subkey and valid out-pointer.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let _guard = OwnedRegKey(hkey);
        // SAFETY: `data_w` is nul-terminated UTF-16 and byte length matches `size_of_val`.
        let status = unsafe {
            RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_SZ,
                data_w.as_ptr().cast(),
                (data_w.len() * 2) as u32,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    }

    pub(super) fn final_path(path: &Path) -> io::Result<PathBuf> {
        let wide = path_to_wide(path);
        // SAFETY: opens handle for metadata/final-path query only, without locking out others.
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
        let _guard = OwnedHandle(raw);

        // SAFETY: queries required length in UTF-16 units including nul terminator.
        let needed = unsafe { GetFinalPathNameByHandleW(raw, null_mut(), 0, FILE_NAME_NORMALIZED) };
        if needed == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u16; needed as usize];
        // SAFETY: `buf` holds `needed` UTF-16 code units.
        let written = unsafe {
            GetFinalPathNameByHandleW(raw, buf.as_mut_ptr(), needed, FILE_NAME_NORMALIZED)
        };
        if written == 0 || written >= needed {
            return Err(io::Error::last_os_error());
        }
        Ok(PathBuf::from(OsString::from_wide(&buf[..written as usize])))
    }

    pub(super) fn volume_path(path: &Path) -> io::Result<PathBuf> {
        let wide = path_to_wide(path);
        let mut buf = vec![0u16; 32_768];
        // SAFETY: `wide` is nul-terminated and `buf` holds its declared length.
        let ok = unsafe { GetVolumePathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
        Ok(PathBuf::from(OsString::from_wide(&buf[..end])))
    }

    fn token_user_sid(process: HANDLE) -> Result<Vec<usize>, u32> {
        let mut token: HANDLE = null_mut();
        // SAFETY: valid process handle and writable token out-pointer.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
            return Err(unsafe { GetLastError() });
        }
        let _token = OwnedHandle(token);
        let mut needed = 0u32;
        // SAFETY: probes required size for TokenUser.
        unsafe { GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed) };
        if needed == 0 {
            return Err(unsafe { GetLastError() });
        }
        let mut aligned = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
        // SAFETY: `aligned` has pointer alignment and spans at least `needed` bytes.
        if unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                aligned.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
        {
            return Err(unsafe { GetLastError() });
        }
        Ok(aligned)
    }

    fn sid_ptr(buf: &[usize]) -> *mut core::ffi::c_void {
        // SAFETY: `buf` was populated by GetTokenInformation(TokenUser) and is pointer-aligned.
        let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
        user.User.Sid
    }

    /// The class name alone does not identify our own session's core. The caller pins the
    /// process through both the PID checks and this inspection.
    pub(crate) fn session_core_image(
        process: &std::os::windows::io::OwnedHandle,
        pid: u32,
    ) -> io::Result<PathBuf> {
        use std::os::windows::io::AsRawHandle;
        let current = powertamer_contracts::windows_pipe::session_id()
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let mut session = 0;
        // SAFETY: The process is pinned and session points to writable storage.
        if unsafe { ProcessIdToSessionId(pid, &mut session) } == 0 || session != current {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let error = |code: u32| io::Error::from_raw_os_error(code as i32);
        let owner = token_user_sid(process.as_raw_handle()).map_err(error)?;
        // SAFETY: The pseudo-handle is valid for this process.
        let user = token_user_sid(unsafe { GetCurrentProcess() }).map_err(error)?;
        // SAFETY: Both SID buffers remain live through comparison.
        if unsafe { EqualSid(sid_ptr(&owner), sid_ptr(&user)) } == 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let image = process_image_path(process.as_raw_handle()).map_err(error)?;
        final_path(&image)
    }

    fn process_image_path(process: HANDLE) -> Result<PathBuf, u32> {
        let mut buf = vec![0u16; 4096];
        let mut len = buf.len() as u32;
        // SAFETY: valid process handle and writable buffer of `len` UTF-16 units.
        if unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) } == 0 {
            return Err(unsafe { GetLastError() });
        }
        Ok(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
    }

    pub(super) fn other_session_active(install_dir: &Path) -> bool {
        let Ok(install_final) = final_path(install_dir) else {
            return true;
        };
        // SAFETY: GetCurrentProcessId / GetCurrentProcess have no preconditions.
        let current_pid = unsafe { GetCurrentProcessId() };
        let mut current_session = 0u32;
        if unsafe { ProcessIdToSessionId(current_pid, &mut current_session) } == 0 {
            return true;
        }
        let Ok(current_sid) = token_user_sid(unsafe { GetCurrentProcess() }) else {
            return true;
        };

        // SAFETY: snapshots process list; closed by OwnedHandle.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return true;
        }
        let _snap = OwnedHandle(snap);

        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        // SAFETY: `entry.dwSize` is initialized and `snap` is valid.
        let mut ok = unsafe { Process32FirstW(snap, &mut entry) } != 0;
        if !ok {
            return true;
        }
        while ok {
            let pid = entry.th32ProcessID;
            let name_len = entry
                .szExeFile
                .iter()
                .position(|&u| u == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = OsString::from_wide(&entry.szExeFile[..name_len])
                .to_string_lossy()
                .into_owned();
            if pid != current_pid && is_program_basename(&name) {
                let mut session = 0u32;
                // SAFETY: queries session ID for `pid`.
                if unsafe { ProcessIdToSessionId(pid, &mut session) } == 0 {
                    let err = unsafe { GetLastError() };
                    if err != ERROR_INVALID_PARAMETER {
                        return true;
                    }
                } else if session != current_session {
                    // SAFETY: requests query-limited access only.
                    let proc_handle =
                        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
                    if proc_handle.is_null() {
                        let err = unsafe { GetLastError() };
                        if err != ERROR_INVALID_PARAMETER {
                            return true;
                        }
                    } else {
                        let _proc = OwnedHandle(proc_handle);
                        let other_sid = match token_user_sid(proc_handle) {
                            Ok(sid) => sid,
                            Err(_) => return true,
                        };
                        // SAFETY: both SID pointers come from valid TokenUser buffers.
                        let same_user =
                            unsafe { EqualSid(sid_ptr(&current_sid), sid_ptr(&other_sid)) } != 0;
                        if same_user {
                            let Ok(image) = process_image_path(proc_handle) else {
                                return true;
                            };
                            let Ok(image_final) = final_path(&image) else {
                                return true;
                            };
                            if path_is_inside(&image_final, &install_final) {
                                return true;
                            }
                        }
                    }
                }
            }
            // SAFETY: continues enumerating `snap` into initialized `entry`.
            ok = unsafe { Process32NextW(snap, &mut entry) } != 0;
        }
        let last = unsafe { GetLastError() };
        last != ERROR_NO_MORE_FILES
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct FakeRegistry {
        install_location: Option<String>,
        display_version: RefCell<Option<String>>,
        read_error: bool,
    }

    impl UninstallRegistry for FakeRegistry {
        fn read_install_location(&self) -> io::Result<Option<String>> {
            if self.read_error {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            } else {
                Ok(self.install_location.clone())
            }
        }

        fn read_display_version(&self) -> io::Result<Option<String>> {
            Ok(self.display_version.borrow().clone())
        }

        fn write_display_version(&self, display_version: &str) -> io::Result<()> {
            *self.display_version.borrow_mut() = Some(display_version.to_owned());
            Ok(())
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-install-env-{name}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn strips_quotes_and_checks_program_basenames_and_containment() {
        assert_eq!(
            strip_wrapping_quotes(r#" "C:\App\PowerTamer" "#),
            r"C:\App\PowerTamer"
        );
        assert_eq!(
            strip_wrapping_quotes(r"C:\App\PowerTamer"),
            r"C:\App\PowerTamer"
        );
        assert_eq!(strip_wrapping_quotes(r#""""#), "");

        assert!(is_program_basename("powertamer.exe"));
        assert!(is_program_basename("POWERTAMER-UI.EXE"));
        assert!(is_program_basename("pwrtmr.exe"));
        assert!(!is_program_basename("explorer.exe"));

        assert!(path_is_inside(
            Path::new(r"\\?\C:\Users\Test\AppData\Local\PowerTamer\cli\pwrtmr.exe"),
            Path::new(r"c:\users\test\appdata\local\powertamer\")
        ));
        assert!(!path_is_inside(
            Path::new(r"C:\Users\Test\AppData\Local\PowerTamer2\powertamer.exe"),
            Path::new(r"C:\Users\Test\AppData\Local\PowerTamer")
        ));
    }

    #[test]
    fn eligibility_checks_channel_install_location_and_display_version() {
        let install = TempDir::new("install");
        let other = TempDir::new("other");
        let exe = install.0.join("powertamer.exe");
        fs::write(&exe, b"exe").unwrap();

        let reg = FakeRegistry {
            install_location: Some(format!("\"{}\"", install.0.display())),
            ..FakeRegistry::default()
        };

        // local and pr builds report non_release_build even when installed.
        for channel in ["local", "pr", ""] {
            assert_eq!(
                check_eligibility(channel, &exe, &install.0, &reg),
                InstallEligibility::Unavailable("non_release_build")
            );
        }
        // Lower-level folder check succeeds independently of channel.
        assert!(matches!(
            check_install_folder(&exe, &install.0, &reg),
            InstallEligibility::Eligible(_)
        ));
        // dev and stable builds succeed in the matching install folder.
        for channel in ["dev", "stable"] {
            assert!(matches!(
                check_eligibility(channel, &exe, &install.0, &reg),
                InstallEligibility::Eligible(_)
            ));
        }
        // Running from another folder reports not_installed.
        let portable_exe = other.0.join("powertamer.exe");
        fs::write(&portable_exe, b"exe").unwrap();
        assert_eq!(
            check_eligibility("dev", &portable_exe, &install.0, &reg),
            InstallEligibility::Unavailable("not_installed")
        );
        // Missing or unreadable registry value reports not_installed.
        assert_eq!(
            check_eligibility("dev", &exe, &install.0, &FakeRegistry::default()),
            InstallEligibility::Unavailable("not_installed")
        );
        // Relative InstallLocation is rejected instead of resolved against the cwd.
        for relative_path in [".", "PowerTamer", r".\PowerTamer"] {
            let relative = FakeRegistry {
                install_location: Some(relative_path.to_owned()),
                ..FakeRegistry::default()
            };
            assert_eq!(registered_folder_of(&exe, &relative), None);
            assert_eq!(
                check_eligibility("dev", &exe, &install.0, &relative),
                InstallEligibility::Unavailable("not_installed")
            );
        }
        let unreadable = FakeRegistry {
            read_error: true,
            ..FakeRegistry::default()
        };
        assert_eq!(
            check_eligibility("dev", &exe, &install.0, &unreadable),
            InstallEligibility::Unavailable("not_installed")
        );
        // DisplayVersion writes through the trait without touching HKCU.
        reg.write_display_version("0.1.0-dev.42+abcdef0").unwrap();
        assert_eq!(
            reg.display_version.borrow().as_deref(),
            Some("0.1.0-dev.42+abcdef0")
        );
    }

    #[test]
    fn an_installed_release_build_corrects_only_a_different_display_version() {
        let registry = FakeRegistry::default();
        let shown = || registry.display_version.borrow().clone();
        for channel in ["local", "pr"] {
            assert!(!refresh_display_version(channel, "0.2.0-local", &registry).unwrap());
        }
        assert_eq!(shown(), None);
        assert!(refresh_display_version("dev", "0.2.0-dev.7", &registry).unwrap());
        assert_eq!(shown().as_deref(), Some("0.2.0-dev.7"));
        assert!(!refresh_display_version("dev", "0.2.0-dev.7", &registry).unwrap());
        assert!(refresh_display_version("stable", "0.2.0", &registry).unwrap());
        assert_eq!(shown().as_deref(), Some("0.2.0"));
    }
}
