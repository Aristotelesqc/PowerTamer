//! The sealed copy of a commit: written from Git objects, named by a digest, and checked again
//! right before the build (ADR 0029 §2).

use crate::cache::failed;
use crate::git::{Git, TreeEntry};
use crate::sha256::{self, Sha256};
use crate::{BuildResult, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

/// Far above the repository today (about 1,000 files and 13 MB), far below what fills a disk.
const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PATH: usize = 180;
/// Folders that a build creates. A commit that holds one would mix its own files with the build's.
const BUILD_FOLDERS: [&str; 3] = [".git", "node_modules", "target"];

/// The files of a sealed copy, in the order of their paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listing(BTreeMap<String, SealedFile>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SealedFile {
    mode: String,
    size_bytes: u64,
    sha256: String,
}

impl Listing {
    /// Writes the files of `commit` in the new folder `folder`. No code of the commit runs.
    pub(crate) fn seal(git: &Git, commit: &str, folder: &Path) -> BuildResult<Self> {
        let tree = git.tree(commit)?;
        check_tree(&tree)?;
        fs::create_dir(folder).map_err(|error| failed("create", folder, &error))?;
        let mut objects = git.objects()?;
        for entry in &tree {
            let content = objects.read(entry)?;
            let path = folder.join(&entry.path);
            let parent = path.parent().unwrap_or(folder);
            fs::create_dir_all(parent).map_err(|error| failed("create", parent, &error))?;
            fs::write(&path, content).map_err(|error| failed("write", &path, &error))?;
        }
        // Read back from the disk: the digest names what the build will read.
        let mut files = BTreeMap::new();
        for entry in tree {
            files.insert(entry.path.clone(), read(folder, &entry.path, entry.mode)?);
        }
        let listing = Self(files);
        listing.verify(folder)?;
        Ok(listing)
    }

    /// The name of the exact content: SHA-256 over the sorted paths, modes, sizes and file hashes.
    pub(crate) fn digest(&self) -> Result<String> {
        let mut hasher = new_hasher()?;
        hasher.update(b"powertamer-source-v1\0");
        for (path, file) in &self.0 {
            // A path holds no NUL (`check_path`), so two listings never give the same bytes.
            let line = format!(
                "{path}\0{}\0{}\0{}\n",
                file.mode, file.size_bytes, file.sha256
            );
            hasher.update(line.as_bytes());
        }
        Ok(sha256::to_hex(&hasher.finish()))
    }

    /// Refuses a copy with a changed, missing or added file, a link, or a hidden stream.
    pub(crate) fn verify(&self, folder: &Path) -> Result<()> {
        let mut left: HashMap<&str, ()> = self.0.keys().map(|path| (path.as_str(), ())).collect();
        self.walk(folder, "", &mut left)?;
        if let Some(path) = left.keys().next() {
            return Err(format!("the sealed copy lost {path}"));
        }
        Ok(())
    }

    fn walk(&self, root: &Path, folder: &str, left: &mut HashMap<&str, ()>) -> Result<()> {
        let path = if folder.is_empty() {
            // Avoid appending a trailing separator, which makes symlink_metadata follow a root junction.
            root.components().collect()
        } else {
            root.join(folder)
        };
        require_plain(&path)?;
        let entries = fs::read_dir(&path).map_err(|error| failed("read", &path, &error))?;
        let mut empty = true;
        for entry in entries {
            let entry = entry.map_err(|error| failed("read", &path, &error))?;
            empty = false;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|name| format!("the sealed copy holds an unexpected {name:?}"))?;
            let inner = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            let kind = entry
                .file_type()
                .map_err(|error| failed("read", &entry.path(), &error))?;
            if kind.is_dir() {
                self.walk(root, &inner, left)?;
            } else if left.remove(inner.as_str()).is_none() {
                return Err(format!("the sealed copy holds an unexpected {inner}"));
            } else {
                self.require_same(root, &inner)?;
            }
        }
        if empty && !folder.is_empty() {
            return Err(format!(
                "the sealed copy holds an unexpected folder {folder}"
            ));
        }
        Ok(())
    }

    /// Checks the sealed files only: after a build, the folder also holds what the build made.
    pub(crate) fn verify_unchanged(&self, folder: &Path) -> Result<()> {
        self.0
            .keys()
            .try_for_each(|path| self.require_same(folder, path))
    }

    fn require_same(&self, folder: &Path, path: &str) -> Result<()> {
        let sealed = &self.0[path];
        if read(folder, path, sealed.mode.clone())? == *sealed {
            Ok(())
        } else {
            Err(format!("{path} changed in the sealed copy"))
        }
    }

    /// The hash of one sealed file, for the recipe.
    pub(crate) fn sha256(&self, path: &str) -> Result<&str> {
        self.0
            .get(path)
            .map(|file| file.sha256.as_str())
            .ok_or_else(|| format!("the commit has no {path}, so it cannot be built"))
    }
}

pub(crate) fn new_hasher() -> Result<Sha256> {
    Sha256::new().map_err(|error| format!("SHA-256 is unavailable: {error}"))
}

fn read(folder: &Path, path: &str, mode: String) -> Result<SealedFile> {
    let path = folder.join(path);
    require_plain(&path)?;
    let (size_bytes, sha256) =
        sha256::file_size_and_sha256(&path).map_err(|error| failed("read", &path, &error))?;
    Ok(SealedFile {
        mode,
        size_bytes,
        sha256,
    })
}

/// Refuses a commit that this copy cannot hold exactly, before anything is written.
fn check_tree(tree: &[TreeEntry]) -> Result<()> {
    if tree.is_empty() || tree.len() > MAX_FILES {
        return Err(format!("the commit has {} files", tree.len()));
    }
    let total: u64 = tree.iter().map(|entry| entry.size).sum();
    if total > MAX_BYTES {
        return Err(format!("the commit holds {total} bytes"));
    }
    // Windows keeps one file for `A` and `a`: every folder and file name must be unique whatever
    // its case.
    let mut names: HashMap<String, &str> = HashMap::new();
    for entry in tree {
        let path = entry.path.as_str();
        if !matches!(entry.mode.as_str(), "100644" | "100755") {
            return Err(format!("{path} is a link or a submodule, not a file"));
        }
        check_path(path).map_err(|reason| format!("{path:?} cannot be copied: {reason}"))?;
        let ends = path.match_indices('/').map(|(end, _)| end);
        for end in ends.chain([path.len()]) {
            let name = &path[..end];
            let previous = *names.entry(name.to_lowercase()).or_insert(name);
            if previous != name {
                return Err(format!("{name:?} and {previous:?} differ only by case"));
            }
        }
    }
    Ok(())
}

/// Accepts a relative path that Windows stores under exactly that name.
fn check_path(path: &str) -> std::result::Result<(), &'static str> {
    if path.len() > MAX_PATH {
        return Err("the path is too long");
    }
    for name in path.split('/') {
        if name.is_empty() || name == "." || name == ".." {
            return Err("the path leaves its folder");
        }
        // `:` would open a hidden stream or a drive.
        if name
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\'))
        {
            return Err("a character is not allowed");
        }
        if name.ends_with(['.', ' ']) {
            return Err("a name ends with a dot or a space");
        }
        if is_device(name) {
            return Err("a name is reserved by Windows");
        }
        // `GIT~1` is the short name that Windows may give `.git`.
        let lower = name.to_lowercase();
        if BUILD_FOLDERS.contains(&lower.as_str()) || lower.starts_with("git~") {
            return Err("the folder belongs to Git or to the build");
        }
    }
    Ok(())
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(port) = stem.strip_prefix("COM").or(stem.strip_prefix("LPT")) else {
        return false;
    };
    let mut digits = port.chars();
    matches!(
        (digits.next(), digits.next()),
        (Some('0'..='9' | '¹' | '²' | '³'), None)
    )
}

/// Refuses a link, a junction or any other reparse point, and a file or folder with a named stream.
fn require_plain(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|error| failed("read", path, &error))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(format!("{} is a link", path.display()));
        }
        streams::require_none(path)?;
    }
    if meta.file_type().is_symlink() {
        return Err(format!("{} is a link", path.display()));
    }
    Ok(())
}

#[cfg(windows)]
mod streams {
    use crate::Result;
    use crate::cache::failed;
    use std::io::Error;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        WIN32_FIND_STREAM_DATA,
    };

    /// Only the unnamed data stream, `::$DATA`, may exist.
    pub(super) fn require_none(path: &Path) -> Result<()> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut data = WIN32_FIND_STREAM_DATA::default();
        // SAFETY: `wide` ends with a NUL and `data` is the structure this information level fills.
        let find = unsafe {
            FindFirstStreamW(
                wide.as_ptr(),
                FindStreamInfoStandard,
                (&raw mut data).cast(),
                0,
            )
        };
        if find == INVALID_HANDLE_VALUE {
            let error = Error::last_os_error();
            // A folder has no unnamed stream, so an ordinary one has none at all.
            return if error.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) {
                Ok(())
            } else {
                Err(failed("read", path, &error))
            };
        }
        let mut named = false;
        loop {
            let length = data
                .cStreamName
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(data.cStreamName.len());
            named |= String::from_utf16_lossy(&data.cStreamName[..length]) != "::$DATA";
            // SAFETY: `find` is live and `data` is writable.
            if named || unsafe { FindNextStreamW(find, (&raw mut data).cast()) } == 0 {
                break;
            }
        }
        // Closing would replace the reason the search ended.
        let end = Error::last_os_error();
        // SAFETY: `find` is live and closed exactly once.
        unsafe { FindClose(find) };
        if named {
            return Err(format!("{} has a hidden stream", path.display()));
        }
        if end.raw_os_error() != Some(ERROR_HANDLE_EOF as i32) {
            return Err(failed("read", path, &end));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repository;

    fn entry(mode: &str, path: &str) -> TreeEntry {
        TreeEntry {
            mode: mode.to_owned(),
            object: "0".repeat(40),
            size: 1,
            path: path.to_owned(),
        }
    }

    fn refused(paths: &[&str]) -> bool {
        let tree: Vec<_> = paths.iter().map(|path| entry("100644", path)).collect();
        check_tree(&tree).is_err()
    }

    #[test]
    fn paths_that_windows_would_store_elsewhere_are_refused() {
        assert!(!refused(&[
            "Cargo.toml",
            "crates/a/src/lib.rs",
            ".github/x",
            "com.txt"
        ]));
        for path in [
            "",
            "/a",
            "a//b",
            "../a",
            "a/../b",
            "./a",
            "C:/a",
            "a:stream",
            r"a\b",
            "a.",
            "a /b",
            "nul",
            "a/NUL.txt",
            "com1",
            "LPT9.log",
            "com¹",
            "a\u{1}",
            "a?",
            ".git/config",
            "a/.GIT/hooks/x",
            "GIT~1/x",
            "apps/ui/node_modules/x",
            "Target/x",
            &"a/".repeat(100),
        ] {
            assert!(refused(&[path]), "{path:?}");
        }
    }

    #[test]
    fn names_that_differ_only_by_case_are_refused() {
        assert!(refused(&["README.md", "readme.md"]));
        assert!(refused(&["Docs/a", "docs/b"]));
        assert!(refused(&["É", "é"]));
        assert!(!refused(&["docs/a", "docs/b"]));
    }

    #[test]
    fn links_submodules_and_oversized_commits_are_refused() {
        assert!(check_tree(&[]).is_err());
        assert!(check_tree(&[entry("120000", "link")]).is_err());
        assert!(check_tree(&[entry("160000", "module")]).is_err());
        let mut large = entry("100644", "large");
        large.size = MAX_BYTES + 1;
        assert!(check_tree(&[large]).is_err());
        let many: Vec<_> = (0..=MAX_FILES)
            .map(|index| entry("100644", &index.to_string()))
            .collect();
        assert!(check_tree(&many).is_err());
    }

    fn sealed(name: &str) -> (Repository, String, std::path::PathBuf, Listing) {
        let repository = Repository::new(name);
        let commit = repository.commit(&[
            ("Cargo.toml", b"[workspace]\n"),
            ("empty", b""),
            ("src/deep/main.rs", b"fn main() {}\r\n\0\n"),
        ]);
        let folder = repository.dir.0.join("sealed");
        let listing = Listing::seal(&repository.reader(), &commit, &folder).unwrap();
        (repository, commit, folder, listing)
    }

    #[test]
    fn the_copy_is_the_commit_and_not_the_checkout() {
        let (repository, commit, folder, listing) = sealed("copy");
        assert_eq!(
            fs::read(folder.join("src/deep/main.rs")).unwrap(),
            b"fn main() {}\r\n\0\n"
        );
        assert!(!folder.join(".git").exists());
        // Edits, new files and attributes of the checkout do not reach a second copy.
        fs::write(repository.path().join("Cargo.toml"), "edited").unwrap();
        fs::write(repository.path().join("new"), "new").unwrap();
        fs::write(repository.path().join(".gitattributes"), "* text eol=crlf").unwrap();
        let again = repository.dir.0.join("again");
        let second = Listing::seal(&repository.reader(), &commit, &again).unwrap();
        assert_eq!(second, listing);
        assert_eq!(second.digest(), listing.digest());
    }

    #[test]
    fn the_digest_covers_paths_modes_and_content() {
        let (_repository, _commit, _folder, listing) = sealed("digest");
        let digest = listing.digest().unwrap();
        assert_eq!(digest.len(), 64);
        let mut renamed = listing.clone();
        let file = renamed.0.remove("empty").unwrap();
        renamed.0.insert("other".into(), file);
        let mut executable = listing.clone();
        executable.0.get_mut("empty").unwrap().mode = "100755".into();
        let mut edited = listing.clone();
        edited.0.get_mut("empty").unwrap().sha256 = "0".repeat(64);
        for changed in [renamed, executable, edited] {
            assert_ne!(changed.digest().unwrap(), digest);
        }
    }

    #[test]
    fn a_changed_copy_is_refused() {
        let (_repository, _commit, folder, listing) = sealed("changed");
        listing.verify(&folder).unwrap();

        let added = folder.join("build.rs");
        fs::write(&added, "").unwrap();
        assert!(listing.verify(&folder).is_err());
        // After a build, added files are expected.
        listing.verify_unchanged(&folder).unwrap();
        fs::remove_file(added).unwrap();

        let empty = folder.join("extra");
        fs::create_dir(&empty).unwrap();
        assert!(listing.verify(&folder).is_err());
        fs::remove_dir(empty).unwrap();

        let edited = folder.join("Cargo.toml");
        fs::write(&edited, "[workspacE]\n").unwrap();
        assert!(listing.verify(&folder).is_err());
        assert!(listing.verify_unchanged(&folder).is_err());
        fs::write(&edited, "[workspace]\n").unwrap();
        listing.verify(&folder).unwrap();

        fs::remove_file(&edited).unwrap();
        assert!(listing.verify(&folder).is_err());
        assert!(listing.verify_unchanged(&folder).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn hidden_streams_and_junctions_are_refused() {
        let (repository, _commit, folder, listing) = sealed("streams");
        let hidden = folder.join("Cargo.toml:hidden");
        fs::write(&hidden, "x").unwrap();
        assert!(listing.verify(&folder).is_err());
        fs::remove_file(&hidden).unwrap();
        listing.verify(&folder).unwrap();

        fs::write(folder.join("src:hidden"), "x").unwrap();
        assert!(listing.verify(&folder).is_err());
        fs::remove_file(folder.join("src:hidden")).unwrap();
        listing.verify(&folder).unwrap();

        // The same files, reached through a junction.
        let moved = repository.dir.0.join("moved");
        fs::rename(folder.join("src"), &moved).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(folder.join("src"))
            .arg(&moved)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(listing.verify(&folder).is_err());

        // Restore `src`, then replace the sealed root folder itself with a junction.
        fs::remove_dir(folder.join("src")).unwrap();
        fs::rename(&moved, folder.join("src")).unwrap();
        listing.verify(&folder).unwrap();

        let moved_root = repository.dir.0.join("moved-root");
        fs::rename(&folder, &moved_root).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&folder)
            .arg(&moved_root)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(listing.verify(&folder).is_err());
        assert!(listing.verify(&folder.join("")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused() {
        let (_repository, _commit, folder, listing) = sealed("links");
        fs::rename(folder.join("Cargo.toml"), folder.join("../outside")).unwrap();
        std::os::unix::fs::symlink("../outside", folder.join("Cargo.toml")).unwrap();
        assert!(listing.verify(&folder).is_err());
    }
}
