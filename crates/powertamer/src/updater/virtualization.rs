//! Fail-closed Known Folder (`FOLDERID_RoamingAppData` / `FOLDERID_LocalAppData`) MSIX
//! `LocalCache` virtualization self-probe (ADR 0047 §5).
//!
//! Checks the resolved folder paths themselves (and `data_dir`), confirms `data_dir` matches
//! `<local_dir>\PowerTamer`, then writes a uniquely named temporary probe file in each root and
//! scans `<local_dir>\Packages\*\LocalCache\{Roaming,Local}\` for those file names. A missing
//! `Packages` directory (or missing `LocalCache` subdirectories for a package) is not
//! virtualized; any unknown/relative folder, mismatched data root, or unexpected I/O error fails
//! closed as [`VirtualizationStatus::Indeterminate`] with a fixed path-free detail code.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const PACKAGES_DIR: &str = "Packages";
const LOCAL_CACHE_DIR: &str = "LocalCache";
const ROAMING_LEAF: &str = "Roaming";
const LOCAL_LEAF: &str = "Local";
const PROBE_BYTES: &[u8] = b"pt-probe";

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Why the virtualization probe could not reach a definitive answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "Structured variants distinguish probe failure stages for tests and diagnostics"
)]
pub(crate) enum IndeterminateReason {
    FolderUnknown,
    RootMismatch,
    WriteFailed,
    ScanFailed,
    CleanupFailed,
}

impl IndeterminateReason {
    /// Returns a fixed path-free snake_case detail code for this failure stage.
    #[cfg(any(windows, test))]
    pub(crate) fn detail_code(self) -> &'static str {
        match self {
            Self::FolderUnknown => "folder_unknown",
            Self::RootMismatch => "root_mismatch",
            Self::WriteFailed => "write_failed",
            Self::ScanFailed => "scan_failed",
            Self::CleanupFailed => "cleanup_failed",
        }
    }
}

/// Outcome of probing Known Folders for MSIX `LocalCache` redirection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "Consumed by Windows source-install admission and cross-platform unit tests"
)]
pub(crate) enum VirtualizationStatus {
    NotVirtualized,
    Virtualized { roaming: bool, local: bool },
    Indeterminate(IndeterminateReason),
}

impl VirtualizationStatus {
    /// Returns the stable snake_case refusal reason code, or `None` when not virtualized.
    #[cfg(any(windows, test))]
    pub(crate) fn refusal_reason(self) -> Option<&'static str> {
        match self {
            Self::NotVirtualized => None,
            Self::Virtualized { .. } => Some("appdata_virtualized"),
            Self::Indeterminate(_) => Some("virtualization_probe_failed"),
        }
    }

    /// Returns a fixed path-free snake_case detail code when the probe was indeterminate.
    #[cfg(any(windows, test))]
    pub(crate) fn detail_code(self) -> Option<&'static str> {
        match self {
            Self::Indeterminate(reason) => Some(reason.detail_code()),
            Self::NotVirtualized | Self::Virtualized { .. } => None,
        }
    }
}

/// Removes a temporary probe file when dropped, even if scanning exits early or panics.
pub(crate) struct ProbeFileGuard {
    path: Option<PathBuf>,
}

impl ProbeFileGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn cleanup(&mut self) -> io::Result<()> {
        let Some(path) = self.path.take() else {
            return Ok(());
        };
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

impl Drop for ProbeFileGuard {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

#[cfg(any(windows, test))]
fn in_package_cache(path: &Path) -> bool {
    let parts: Vec<String> = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    parts
        .windows(3)
        .any(|window| window[0] == "packages" && window[2] == "localcache")
}

#[cfg(any(windows, test))]
fn expected_local_matches_data_dir(local_dir: &Path, data_dir: &Path) -> bool {
    super::install_env::normalize_for_compare(data_dir)
        == super::install_env::normalize_for_compare(&local_dir.join("PowerTamer"))
}

/// Probes the current process's Known Folders (`FOLDERID_RoamingAppData` and
/// `FOLDERID_LocalAppData`) and verifies `data_dir` matches `<local_dir>\PowerTamer` (ADR 0047 §5).
#[cfg(windows)]
pub(crate) fn probe_own_folders(data_dir: &Path) -> VirtualizationStatus {
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_RoamingAppData};

    let (Ok(roaming_dir), Ok(local_dir)) = (
        crate::paths::known_folder_path(&FOLDERID_RoamingAppData),
        crate::paths::known_folder_path(&FOLDERID_LocalAppData),
    ) else {
        return VirtualizationStatus::Indeterminate(IndeterminateReason::FolderUnknown);
    };
    if !roaming_dir.is_absolute() || !local_dir.is_absolute() || !data_dir.is_absolute() {
        return VirtualizationStatus::Indeterminate(IndeterminateReason::FolderUnknown);
    }
    let roaming = in_package_cache(&roaming_dir);
    let local = in_package_cache(&local_dir);
    let data_in_cache = in_package_cache(data_dir);
    if roaming || local || data_in_cache {
        return VirtualizationStatus::Virtualized {
            roaming,
            local: local || data_in_cache,
        };
    }
    if !expected_local_matches_data_dir(&local_dir, data_dir) {
        return VirtualizationStatus::Indeterminate(IndeterminateReason::RootMismatch);
    }
    probe_dirs(&roaming_dir, &local_dir)
}

/// Probes explicit `roaming_dir` and `local_dir` roots using real filesystem probe files.
#[cfg(any(windows, test))]
pub(crate) fn probe_dirs(roaming_dir: &Path, local_dir: &Path) -> VirtualizationStatus {
    probe_dirs_with(roaming_dir, local_dir, create_real_probe)
}

/// Probes explicit `roaming_dir` and `local_dir` roots with an injectable probe writer so tests
/// can simulate MSIX `LocalCache` redirection deterministically.
#[cfg(any(windows, test))]
pub(crate) fn probe_dirs_with(
    roaming_dir: &Path,
    local_dir: &Path,
    write_probe: impl Fn(&Path, &str) -> io::Result<ProbeFileGuard>,
) -> VirtualizationStatus {
    if roaming_dir.as_os_str().is_empty()
        || local_dir.as_os_str().is_empty()
        || !roaming_dir.is_absolute()
        || !local_dir.is_absolute()
    {
        return VirtualizationStatus::Indeterminate(IndeterminateReason::FolderUnknown);
    }
    let roaming_in_cache = in_package_cache(roaming_dir);
    let local_in_cache = in_package_cache(local_dir);
    if roaming_in_cache || local_in_cache {
        return VirtualizationStatus::Virtualized {
            roaming: roaming_in_cache,
            local: local_in_cache,
        };
    }

    let roaming_name = unique_probe_name(ROAMING_LEAF);
    let local_name = unique_probe_name(LOCAL_LEAF);

    let Ok(mut roaming_guard) = write_probe(roaming_dir, &roaming_name) else {
        return VirtualizationStatus::Indeterminate(IndeterminateReason::WriteFailed);
    };
    let Ok(mut local_guard) = write_probe(local_dir, &local_name) else {
        let _ = roaming_guard.cleanup();
        return VirtualizationStatus::Indeterminate(IndeterminateReason::WriteFailed);
    };

    let packages_dir = local_dir.join(PACKAGES_DIR);
    let scan_result = scan_packages_for_probes(&packages_dir, &roaming_name, &local_name);

    let roaming_cleaned = roaming_guard.cleanup();
    let local_cleaned = local_guard.cleanup();

    match scan_result {
        Ok((false, false)) => {
            if roaming_cleaned.is_err() || local_cleaned.is_err() {
                VirtualizationStatus::Indeterminate(IndeterminateReason::CleanupFailed)
            } else {
                VirtualizationStatus::NotVirtualized
            }
        }
        Ok((roaming, local)) => VirtualizationStatus::Virtualized { roaming, local },
        Err(_) => VirtualizationStatus::Indeterminate(IndeterminateReason::ScanFailed),
    }
}

#[cfg(any(windows, test))]
fn unique_probe_name(leaf: &str) -> String {
    let seq = PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        ".powertamer-virt-probe-{}-{}-{nanos}-{seq}",
        leaf.to_ascii_lowercase(),
        std::process::id()
    )
}

#[cfg(any(windows, test))]
fn create_real_probe(dir: &Path, file_name: &str) -> io::Result<ProbeFileGuard> {
    create_real_probe_with(dir, file_name, |file| {
        file.write_all(PROBE_BYTES).and_then(|()| file.sync_all())
    })
}

#[cfg(any(windows, test))]
fn create_real_probe_with(
    dir: &Path,
    file_name: &str,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<ProbeFileGuard> {
    let path = dir.join(file_name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let guard = ProbeFileGuard::new(path);
    let written = write(&mut file);
    drop(file);
    written?;
    Ok(guard)
}

#[cfg(any(windows, test))]
fn scan_packages_for_probes(
    packages_dir: &Path,
    roaming_name: &str,
    local_name: &str,
) -> io::Result<(bool, bool)> {
    let entries = match fs::read_dir(packages_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok((false, false)),
        Err(err) => return Err(err),
    };

    let mut roaming_found = false;
    let mut local_found = false;

    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if !file_type.is_dir() && !file_type.is_symlink() {
            continue;
        }
        let local_cache = entry.path().join(LOCAL_CACHE_DIR);
        if !roaming_found && probe_exists_in_cache(&local_cache.join(ROAMING_LEAF), roaming_name)? {
            roaming_found = true;
        }
        if !local_found && probe_exists_in_cache(&local_cache.join(LOCAL_LEAF), local_name)? {
            local_found = true;
        }
        if roaming_found && local_found {
            break;
        }
    }

    Ok((roaming_found, local_found))
}

#[cfg(any(windows, test))]
fn probe_exists_in_cache(cache_dir: &Path, probe_name: &str) -> io::Result<bool> {
    match fs::symlink_metadata(cache_dir.join(probe_name)) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let seq = PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-virt-probe-test-{name}-{}-{nanos}-{seq}",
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

    fn count_entries(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|ft| ft.is_file()))
            .count()
    }

    #[test]
    fn clean_pass_with_existing_packages_and_cleanup() {
        let root = TempDir::new("clean");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        let pkg_roaming = local
            .join(PACKAGES_DIR)
            .join("Example.Pkg_123")
            .join(LOCAL_CACHE_DIR)
            .join(ROAMING_LEAF);
        let pkg_local = local
            .join(PACKAGES_DIR)
            .join("Example.Pkg_123")
            .join(LOCAL_CACHE_DIR)
            .join(LOCAL_LEAF);
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&pkg_roaming).unwrap();
        fs::create_dir_all(&pkg_local).unwrap();

        let status = probe_dirs(&roaming, &local);
        assert_eq!(status, VirtualizationStatus::NotVirtualized);
        assert_eq!(status.refusal_reason(), None);
        assert_eq!(count_entries(&roaming), 0);
        assert_eq!(count_entries(&local), 0);
    }

    #[test]
    fn missing_packages_dir_is_not_virtualized_and_cleans_up() {
        let root = TempDir::new("no-packages");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&local).unwrap();

        assert_eq!(
            probe_dirs(&roaming, &local),
            VirtualizationStatus::NotVirtualized
        );
        assert_eq!(count_entries(&roaming), 0);
        assert_eq!(count_entries(&local), 0);
    }

    #[test]
    fn missing_local_cache_subdirs_inside_package_are_not_virtualized() {
        let root = TempDir::new("no-localcache");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(local.join(PACKAGES_DIR).join("Example.Pkg_123")).unwrap();

        assert_eq!(
            probe_dirs(&roaming, &local),
            VirtualizationStatus::NotVirtualized
        );
        assert_eq!(count_entries(&roaming), 0);
        assert_eq!(count_entries(&local), 0);
    }

    #[test]
    fn roaming_redirection_is_refused_and_probe_is_cleaned_up() {
        let root = TempDir::new("roaming-virt");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        let redirected = local
            .join(PACKAGES_DIR)
            .join("Host.App_abc")
            .join(LOCAL_CACHE_DIR)
            .join(ROAMING_LEAF);
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&redirected).unwrap();

        let status = probe_dirs_with(&roaming, &local, |dir, name| {
            if dir == roaming {
                create_real_probe(&redirected, name)
            } else {
                create_real_probe(dir, name)
            }
        });
        assert_eq!(
            status,
            VirtualizationStatus::Virtualized {
                roaming: true,
                local: false
            }
        );
        assert_eq!(status.refusal_reason(), Some("appdata_virtualized"));
        assert_eq!(count_entries(&redirected), 0);
        assert_eq!(count_entries(&local), 0);
    }

    #[test]
    fn local_redirection_is_refused_and_probe_is_cleaned_up() {
        let root = TempDir::new("local-virt");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        let redirected = local
            .join(PACKAGES_DIR)
            .join("Host.App_abc")
            .join(LOCAL_CACHE_DIR)
            .join(LOCAL_LEAF);
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&redirected).unwrap();

        let status = probe_dirs_with(&roaming, &local, |dir, name| {
            if dir == local {
                create_real_probe(&redirected, name)
            } else {
                create_real_probe(dir, name)
            }
        });
        assert_eq!(
            status,
            VirtualizationStatus::Virtualized {
                roaming: false,
                local: true
            }
        );
        assert_eq!(status.refusal_reason(), Some("appdata_virtualized"));
        assert_eq!(count_entries(&roaming), 0);
        assert_eq!(count_entries(&redirected), 0);
    }

    #[test]
    fn unreadable_packages_or_write_failure_fails_closed_and_cleans_up() {
        let root = TempDir::new("indeterminate");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&local).unwrap();

        // A regular file named `Packages` cannot be listed as a directory (deterministic across
        // both standard and elevated Windows tokens).
        fs::write(local.join(PACKAGES_DIR), b"not-a-dir").unwrap();
        let status = probe_dirs(&roaming, &local);
        assert_eq!(
            status,
            VirtualizationStatus::Indeterminate(IndeterminateReason::ScanFailed)
        );
        assert_eq!(status.refusal_reason(), Some("virtualization_probe_failed"));
        assert_eq!(count_entries(&roaming), 0);
        // Only the synthetic `Packages` file remains; both probe files were removed.
        assert_eq!(count_entries(&local), 1);

        fs::remove_file(local.join(PACKAGES_DIR)).unwrap();
        assert_eq!(count_entries(&local), 0);

        // Failure writing second probe still cleans up first probe and fails closed.
        let status = probe_dirs_with(&roaming, &local, |dir, name| {
            if dir == local {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            } else {
                create_real_probe(dir, name)
            }
        });
        assert_eq!(
            status,
            VirtualizationStatus::Indeterminate(IndeterminateReason::WriteFailed)
        );
        assert_eq!(status.refusal_reason(), Some("virtualization_probe_failed"));
        assert_eq!(count_entries(&roaming), 0);

        // Missing/empty root fails closed.
        let status = probe_dirs(Path::new(""), &local);
        assert_eq!(
            status,
            VirtualizationStatus::Indeterminate(IndeterminateReason::FolderUnknown)
        );
        assert_eq!(status.detail_code(), Some("folder_unknown"));
    }

    #[test]
    fn relative_roots_fail_closed_as_folder_unknown() {
        let root = TempDir::new("relative-roots");
        let abs = root.0.join("Local");
        fs::create_dir_all(&abs).unwrap();
        for (roaming, local) in [
            (Path::new("Roaming"), abs.as_path()),
            (abs.as_path(), Path::new("Local")),
            (Path::new("Roaming"), Path::new("Local")),
        ] {
            let status = probe_dirs(roaming, local);
            assert_eq!(
                status,
                VirtualizationStatus::Indeterminate(IndeterminateReason::FolderUnknown)
            );
            assert_eq!(status.refusal_reason(), Some("virtualization_probe_failed"));
            assert_eq!(status.detail_code(), Some("folder_unknown"));
        }
    }

    #[test]
    fn in_package_cache_detected_directly_without_writing_probes() {
        assert!(in_package_cache(Path::new(
            r"C:\Users\example\AppData\Local\Packages\Host.App_123\LocalCache\Roaming"
        )));
        assert!(in_package_cache(Path::new(
            r"C:\Users\example\AppData\Local\packages\Host.App_123\localcache\local"
        )));
        assert!(!in_package_cache(Path::new(
            r"C:\Users\example\AppData\Roaming"
        )));
        assert!(!in_package_cache(Path::new(
            r"C:\Users\example\AppData\Local\PowerTamer"
        )));

        let root = TempDir::new("direct-cache");
        let cache_roaming = root
            .0
            .join(PACKAGES_DIR)
            .join("Host.App_123")
            .join(LOCAL_CACHE_DIR)
            .join(ROAMING_LEAF);
        let cache_local = root
            .0
            .join(PACKAGES_DIR)
            .join("Host.App_123")
            .join(LOCAL_CACHE_DIR)
            .join(LOCAL_LEAF);
        let plain_roaming = root.0.join("Roaming");
        let plain_local = root.0.join("Local");
        fs::create_dir_all(&cache_roaming).unwrap();
        fs::create_dir_all(&cache_local).unwrap();
        fs::create_dir_all(&plain_roaming).unwrap();
        fs::create_dir_all(&plain_local).unwrap();

        let status = probe_dirs_with(&cache_roaming, &plain_local, |_, _| {
            panic!("must not write probe when root is already in LocalCache")
        });
        assert_eq!(
            status,
            VirtualizationStatus::Virtualized {
                roaming: true,
                local: false
            }
        );
        assert_eq!(status.detail_code(), None);

        let status = probe_dirs_with(&plain_roaming, &cache_local, |_, _| {
            panic!("must not write probe when root is already in LocalCache")
        });
        assert_eq!(
            status,
            VirtualizationStatus::Virtualized {
                roaming: false,
                local: true
            }
        );
        assert_eq!(status.detail_code(), None);
    }

    #[test]
    fn expected_local_matches_data_dir_normalizes_spelling_and_rejects_mismatch() {
        assert!(expected_local_matches_data_dir(
            Path::new(r"C:\Users\example\AppData\Local"),
            Path::new(r"c:\users\example\appdata\local\powertamer\"),
        ));
        assert!(expected_local_matches_data_dir(
            Path::new(r"C:\Users\example\AppData\Local\"),
            Path::new(r"C:/Users/example/AppData/Local/PowerTamer"),
        ));
        assert!(!expected_local_matches_data_dir(
            Path::new(r"C:\Users\example\AppData\Local"),
            Path::new(r"C:\Users\example\AppData\Local\OtherApp"),
        ));
        assert!(!expected_local_matches_data_dir(
            Path::new(r"C:\Users\example\AppData\Local"),
            Path::new(r"D:\Data\PowerTamer"),
        ));

        let status = VirtualizationStatus::Indeterminate(IndeterminateReason::RootMismatch);
        assert_eq!(status.refusal_reason(), Some("virtualization_probe_failed"));
        assert_eq!(status.detail_code(), Some("root_mismatch"));
        assert_eq!(
            IndeterminateReason::WriteFailed.detail_code(),
            "write_failed"
        );
        assert_eq!(IndeterminateReason::ScanFailed.detail_code(), "scan_failed");
        assert_eq!(
            IndeterminateReason::CleanupFailed.detail_code(),
            "cleanup_failed"
        );
    }

    #[test]
    fn valid_matched_pair_with_missing_packages_dir_passes() {
        let root = TempDir::new("matched-pair");
        let roaming = root.0.join("Roaming");
        let local = root.0.join("Local");
        let data_dir = local.join("PowerTamer");
        fs::create_dir_all(&roaming).unwrap();
        fs::create_dir_all(&data_dir).unwrap();
        assert!(expected_local_matches_data_dir(&local, &data_dir));
        assert!(!in_package_cache(&roaming));
        assert!(!in_package_cache(&local));
        assert!(!in_package_cache(&data_dir));
        assert_eq!(
            probe_dirs(&roaming, &local),
            VirtualizationStatus::NotVirtualized
        );
        assert_eq!(count_entries(&roaming), 0);
        assert_eq!(count_entries(&local), 0);
    }

    #[test]
    fn post_create_write_failure_cleans_up_probe_file() {
        let root = TempDir::new("write-fail-cleanup");
        let dir = root.0.join("Roaming");
        fs::create_dir_all(&dir).unwrap();

        let err = create_real_probe_with(&dir, ".powertamer-virt-probe-test", |_| {
            Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"))
        });
        assert!(err.is_err());
        assert_eq!(count_entries(&dir), 0);
    }
}
