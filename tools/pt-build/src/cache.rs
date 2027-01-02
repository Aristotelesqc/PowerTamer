//! The folder where `pt-build` works: `%LOCALAPPDATA%\PowerTamer\build-cache\` (ADR 0029 §2).
//!
//! It keeps one sealed copy with its build files, and one finished package. Each build replaces the
//! one before it, so the folder cannot grow.

use crate::Result;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub(crate) struct Cache {
    root: PathBuf,
    /// Held for a whole step, so two builds never share a folder and nothing is deleted under one.
    _lock: File,
}

/// Bind the cache and the environment inherited by the build tools to the same Known Folders
/// that the core probes. A redirected process must not even create the cache or its lock.
#[cfg(windows)]
pub(crate) fn checked_root() -> crate::BuildResult<PathBuf> {
    use crate::{paths, virtualization};
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_RoamingAppData};

    check_roots_with(
        std::env::var_os("APPDATA"),
        std::env::var_os("LOCALAPPDATA"),
        || paths::known_folder_path(&FOLDERID_RoamingAppData),
        || paths::known_folder_path(&FOLDERID_LocalAppData),
        virtualization::probe_own_folders,
    )
}

#[cfg(windows)]
fn check_roots_with(
    env_roaming: Option<std::ffi::OsString>,
    env_local: Option<std::ffi::OsString>,
    known_roaming: impl FnOnce() -> Result<PathBuf>,
    known_local: impl FnOnce() -> Result<PathBuf>,
    probe: impl FnOnce(&Path) -> crate::virtualization::VirtualizationStatus,
) -> crate::BuildResult<PathBuf> {
    use crate::{Failure, paths};

    let check_pair = |env_val: Option<std::ffi::OsString>,
                      known_res: Result<PathBuf>|
     -> crate::BuildResult<PathBuf> {
        let env = env_val
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or(Failure::AppData("folder_unknown"))?;
        let known = known_res.map_err(|_| Failure::AppData("folder_unknown"))?;
        if !env.is_absolute()
            || !known.is_absolute()
            || paths::normalize_for_compare(&env) != paths::normalize_for_compare(&known)
        {
            return Err(Failure::AppData("root_mismatch"));
        }
        Ok(known)
    };
    check_pair(env_roaming, known_roaming())?;
    let data = check_pair(env_local, known_local())?.join("PowerTamer");
    let status = probe(&data);
    if let Some(reason) = status.refusal_reason() {
        return Err(Failure::AppData(status.detail_code().unwrap_or(reason)));
    }
    Ok(data.join("build-cache"))
}

#[cfg(not(windows))]
pub(crate) fn checked_root() -> crate::BuildResult<PathBuf> {
    Err(crate::Failure::AppData("folder_unknown"))
}

impl Cache {
    pub(crate) fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root).map_err(|error| failed("create", root, &error))?;
        let path = root.join("build.lock");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| failed("open", &path, &error))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self {
                root: root.to_owned(),
                _lock: lock,
            }),
            Err(TryLockError::WouldBlock) => {
                Err("another pt-build is working. Wait for it to end, then run this again.".into())
            }
            Err(TryLockError::Error(error)) => Err(failed("lock", &path, &error)),
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The sealed copy. The names are short because Windows build tools still trip on long paths.
    pub(crate) fn source(&self) -> PathBuf {
        self.root.join("s")
    }

    pub(crate) fn target(&self) -> PathBuf {
        self.root.join("t")
    }

    /// What `prepare` found, for `compile`.
    pub(crate) fn prepared(&self) -> PathBuf {
        self.root.join("prepared.json")
    }

    pub(crate) fn packages(&self) -> PathBuf {
        self.root.join("packages")
    }

    /// Forgets the last sealed copy and its build files. The record goes first: without it nothing
    /// left behind can be built.
    pub(crate) fn clear_build(&self) -> Result<()> {
        let record = self.prepared();
        match fs::remove_file(&record) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(failed("delete", &record, &error));
            }
            _ => {}
        }
        remove_dir(&self.source())?;
        remove_dir(&self.target())
    }
}

/// Deletes a folder if it exists. Links inside it, such as the ones pnpm makes, are not followed.
pub(crate) fn remove_dir(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(failed("delete", path, &error)),
        _ => Ok(()),
    }
}

pub(crate) fn failed(action: &str, path: &Path, error: &std::io::Error) -> String {
    format!("could not {action} {}: {error}", path.display())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct TempDir(pub(crate) PathBuf);

    impl TempDir {
        pub(crate) fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("pt-build-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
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
    fn a_second_build_waits_for_the_first() {
        let dir = TempDir::new("lock");
        let first = Cache::open(&dir.0).unwrap();
        assert!(Cache::open(&dir.0).is_err());
        drop(first);
        assert!(Cache::open(&dir.0).is_ok());
    }

    #[test]
    fn clearing_removes_the_copy_and_keeps_the_package() {
        let dir = TempDir::new("clear");
        let cache = Cache::open(&dir.0).unwrap();
        cache.clear_build().unwrap();
        for folder in [cache.source(), cache.target(), cache.packages()] {
            fs::create_dir_all(folder.join("inner")).unwrap();
        }
        fs::write(cache.prepared(), "{}").unwrap();
        cache.clear_build().unwrap();
        assert!(!cache.source().exists() && !cache.target().exists());
        assert!(!cache.prepared().exists());
        assert!(cache.packages().exists());
    }

    #[cfg(windows)]
    #[test]
    fn checked_root_fails_closed_on_mismatch_unknown_virtualized_or_indeterminate() {
        use crate::Failure;
        use crate::virtualization::{IndeterminateReason, VirtualizationStatus};
        use std::ffi::OsString;

        let roaming = PathBuf::from(r"C:\Users\example\AppData\Roaming");
        let local = PathBuf::from(r"C:\Users\example\AppData\Local");
        let other = PathBuf::from(r"C:\Users\example\Redirected");
        let ok_probe = |_: &Path| VirtualizationStatus::NotVirtualized;

        // Matching roots + clean probe returns build-cache.
        assert_eq!(
            check_roots_with(
                Some(roaming.as_os_str().to_owned()),
                Some(local.as_os_str().to_owned()),
                || Ok(roaming.clone()),
                || Ok(local.clone()),
                ok_probe,
            ),
            Ok(local.join("PowerTamer").join("build-cache"))
        );

        // Missing or empty env var -> folder_unknown (never calls probe).
        for missing in [None, Some(OsString::new())] {
            assert_eq!(
                check_roots_with(
                    missing.clone(),
                    Some(local.as_os_str().to_owned()),
                    || Ok(roaming.clone()),
                    || Ok(local.clone()),
                    |_| panic!("probe must not run"),
                ),
                Err(Failure::AppData("folder_unknown"))
            );
            assert_eq!(
                check_roots_with(
                    Some(roaming.as_os_str().to_owned()),
                    missing,
                    || Ok(roaming.clone()),
                    || Ok(local.clone()),
                    |_| panic!("probe must not run"),
                ),
                Err(Failure::AppData("folder_unknown"))
            );
        }

        // Known folder lookup error -> folder_unknown.
        assert_eq!(
            check_roots_with(
                Some(roaming.as_os_str().to_owned()),
                Some(local.as_os_str().to_owned()),
                || Err("failed".into()),
                || Ok(local.clone()),
                |_| panic!("probe must not run"),
            ),
            Err(Failure::AppData("folder_unknown"))
        );

        // Mismatched ROAMING or LOCAL env var -> root_mismatch (never calls probe).
        assert_eq!(
            check_roots_with(
                Some(other.as_os_str().to_owned()),
                Some(local.as_os_str().to_owned()),
                || Ok(roaming.clone()),
                || Ok(local.clone()),
                |_| panic!("probe must not run"),
            ),
            Err(Failure::AppData("root_mismatch"))
        );
        assert_eq!(
            check_roots_with(
                Some(roaming.as_os_str().to_owned()),
                Some(other.as_os_str().to_owned()),
                || Ok(roaming.clone()),
                || Ok(local.clone()),
                |_| panic!("probe must not run"),
            ),
            Err(Failure::AppData("root_mismatch"))
        );

        // Virtualized -> appdata_virtualized.
        assert_eq!(
            check_roots_with(
                Some(roaming.as_os_str().to_owned()),
                Some(local.as_os_str().to_owned()),
                || Ok(roaming.clone()),
                || Ok(local.clone()),
                |_| VirtualizationStatus::Virtualized {
                    roaming: true,
                    local: false,
                },
            ),
            Err(Failure::AppData("appdata_virtualized"))
        );

        // Indeterminate -> detail code.
        assert_eq!(
            check_roots_with(
                Some(roaming.as_os_str().to_owned()),
                Some(local.as_os_str().to_owned()),
                || Ok(roaming.clone()),
                || Ok(local.clone()),
                |_| VirtualizationStatus::Indeterminate(IndeterminateReason::WriteFailed),
            ),
            Err(Failure::AppData("write_failed"))
        );
    }
}
