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

impl Cache {
    /// The folder of this Windows account.
    pub(crate) fn default_root() -> Result<PathBuf> {
        let data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("LOCALAPPDATA is not set")?;
        Ok(data.join("PowerTamer").join("build-cache"))
    }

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
}
