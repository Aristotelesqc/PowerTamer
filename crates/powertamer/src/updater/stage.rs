//! Download, verify and stage an update archive (ADR 0009 §3, ADR 0036 §1).
//!
//! The archive streams into `updates\download\<version>.zip.partial` while its size and SHA-256
//! are checked against the signed manifest. Its entries are then extracted into
//! `updates\staged\<version>.partial\`, each one checked against `files[]` (name, size, SHA-256)
//! with nothing missing or extra. The channel's high-water marks are raised and saved, every other
//! staged build is deleted, and only then does the folder become `updates\staged\<version>\`.
//! Any failure deletes what this attempt wrote and never touches installed binaries or
//! configuration. A failure before the marks are saved leaves them as they were; a failure after
//! that point leaves no staged build at all, so none sits below the marks, and a retry stages the
//! same version again.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use zip::CompressionMethod;
use zip::ZipArchive;

use super::check::{MANIFEST_MAX_BYTES, SIGNATURE_MAX_BYTES, VerifiedManifest};
use super::machine::UpdaterState;
use super::manifest::{self, CLI_PATH, Channel, Manifest, State, UpdateError};
use super::net::{self, NetError, Policy, Transport};
use super::semver::SemVer;
use super::sha256::{self, Sha256};
use super::store::{self, PersistedState};

/// Why staging failed: an update error code, or a local file error.
#[derive(Debug)]
pub(crate) enum StageError {
    Update(UpdateError),
    /// Writing, renaming or reading a local file failed (disk full, access denied, ...).
    Io(io::Error),
    /// Marks are durable. Even if old files survive cleanup, never offer them again.
    Promotion(io::Error),
}

impl From<UpdateError> for StageError {
    fn from(error: UpdateError) -> Self {
        Self::Update(error)
    }
}

impl From<io::Error> for StageError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl StageError {
    /// The code the updater reports. A local file error names its cause (ADR 0036 §4): a full
    /// disk, which the person can fix by freeing space, or any other file failure.
    pub(crate) fn update_error(&self) -> UpdateError {
        match self {
            Self::Update(error) => *error,
            Self::Io(error) | Self::Promotion(error) if is_disk_full(error) => {
                UpdateError::DiskFull
            }
            Self::Io(_) | Self::Promotion(_) => UpdateError::FileError,
        }
    }
}

/// No room left: the standard library reports `ERROR_HANDLE_DISK_FULL` (39) and
/// `ERROR_DISK_FULL` (112) as [`io::ErrorKind::StorageFull`], like `ENOSPC` elsewhere, and a used-up
/// disk quota (`ERROR_DISK_QUOTA_EXCEEDED`, 1295) as [`io::ErrorKind::QuotaExceeded`]. Both ask
/// the person to free space.
fn is_disk_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

/// `updates\download\`, where archives are downloaded.
pub(crate) fn download_dir(data_dir: &Path) -> PathBuf {
    store::updates_dir(data_dir).join("download")
}

/// `updates\staged\`, which holds at most one verified build.
pub(crate) fn staged_dir(data_dir: &Path) -> PathBuf {
    store::updates_dir(data_dir).join("staged")
}

/// `updates\staged\<version>\`.
pub(crate) fn staged_build_dir(data_dir: &Path, version: &str) -> PathBuf {
    staged_dir(data_dir).join(version)
}

/// `updates\staged\<version>\files\`, holding the verified archive payload (`files[]`).
pub(crate) fn staged_payload_dir(build_dir: &Path) -> PathBuf {
    build_dir.join("files")
}

/// `updates\staged\<version>\manifest.json`, holding the exact signed manifest bytes.
pub(crate) fn staged_manifest_path(build_dir: &Path) -> PathBuf {
    build_dir.join("manifest.json")
}

/// `updates\staged\<version>\manifest.json.minisig`, holding the detached Minisign signature.
pub(crate) fn staged_signature_path(build_dir: &Path) -> PathBuf {
    build_dir.join("manifest.json.minisig")
}

pub(super) fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Reads a regular file (never following symlinks or reparse points) up to `max_bytes`.
fn read_bounded_regular_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, UpdateError> {
    let meta = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            UpdateError::ArchiveInvalid
        } else {
            UpdateError::FileError
        }
    })?;
    if is_symlink_or_reparse(&meta) || !meta.file_type().is_file() || meta.len() > max_bytes {
        return Err(UpdateError::ArchiveInvalid);
    }
    let mut bytes = Vec::new();
    let file = fs::File::open(path).map_err(|_| UpdateError::FileError)?;
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UpdateError::FileError)?;
    if bytes.len() as u64 > max_bytes {
        return Err(UpdateError::ArchiveInvalid);
    }
    Ok(bytes)
}

/// Inputs for re-verifying a staged build immediately before swapping it into place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VerifyStagedInputs<'a> {
    pub(crate) channel: Channel,
    pub(crate) running: &'a SemVer,
    /// The channel's persisted high-water marks.
    pub(crate) state: &'a State,
    pub(crate) stable_base_floor: &'a SemVer,
    /// The config and journal schema versions supported by the target / on-disk data.
    pub(crate) supported_ceilings: (u32, u32),
    /// Explicit, user-confirmed `Dev -> Stable` channel switch (ADR 0009 §3, ADR 0025 §3).
    pub(crate) confirmed_channel_switch: bool,
    /// Explicit, user-confirmed downgrade to an older build (ADR 0025 §3).
    pub(crate) confirmed_downgrade: bool,
    pub(crate) trusted_keys: &'a [&'a str],
}

/// Re-verifies a staged build from disk before installing it (ADR 0009 §3, ADR 0036 §1).
///
/// Folder presence alone never authorizes installation: this re-checks the Minisign signature,
/// manifest structure, version/replay/floor/schema rules, and every file (rejecting symlinks,
/// unexpected files/directories, missing files, wrong sizes, and SHA-256 mismatches).
pub(crate) fn verify_staged(
    data_dir: &Path,
    version: &str,
    inputs: VerifyStagedInputs<'_>,
) -> Result<VerifiedManifest, UpdateError> {
    if inputs.trusted_keys.is_empty() {
        return Err(UpdateError::SignatureInvalid);
    }
    if SemVer::parse(version).is_none() {
        return Err(UpdateError::ArchiveInvalid);
    }
    let build_dir = staged_build_dir(data_dir, version);
    let raw_json =
        read_bounded_regular_file(&staged_manifest_path(&build_dir), MANIFEST_MAX_BYTES)?;
    let sig_bytes =
        read_bounded_regular_file(&staged_signature_path(&build_dir), SIGNATURE_MAX_BYTES)?;
    let signature = std::str::from_utf8(&sig_bytes).map_err(|_| UpdateError::SignatureInvalid)?;
    let manifest =
        manifest::parse_verified(&raw_json, signature, inputs.trusted_keys, inputs.channel)?;
    if manifest.version != version || !manifest.files_are_safe() {
        return Err(UpdateError::ArchiveInvalid);
    }
    if inputs.confirmed_downgrade {
        manifest::decide_downgrade(
            &manifest,
            inputs.running,
            inputs.stable_base_floor,
            inputs.supported_ceilings,
            true,
        )?;
    } else if manifest::decide(
        &manifest,
        inputs.running,
        inputs.state,
        inputs.stable_base_floor,
        inputs.supported_ceilings,
        inputs.confirmed_channel_switch,
    )? != manifest::Decision::Available
    {
        return Err(UpdateError::RollbackBlocked);
    }

    let payload_dir = staged_payload_dir(&build_dir);
    verify_payload_tree(&payload_dir, &manifest)?;
    Ok(VerifiedManifest {
        manifest,
        raw_json,
        signature: signature.to_owned(),
    })
}

fn verify_payload_tree(payload_dir: &Path, manifest: &Manifest) -> Result<(), UpdateError> {
    let dir_meta = fs::symlink_metadata(payload_dir).map_err(|_| UpdateError::ArchiveInvalid)?;
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.file_type().is_dir() {
        return Err(UpdateError::ArchiveInvalid);
    }
    let allow_cli_dir = manifest.files.iter().any(|file| file.path == CLI_PATH);
    let mut expected: HashMap<&str, (u64, &str)> = manifest
        .files
        .iter()
        .map(|file| (file.path.as_str(), (file.size_bytes, file.sha256.as_str())))
        .collect();
    let mut seen_cli_dir = false;

    for entry in fs::read_dir(payload_dir).map_err(|_| UpdateError::FileError)? {
        let entry = entry.map_err(|_| UpdateError::FileError)?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|_| UpdateError::ArchiveInvalid)?;
        if is_symlink_or_reparse(&meta) {
            return Err(UpdateError::ArchiveInvalid);
        }
        let file_type = meta.file_type();
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| UpdateError::ArchiveInvalid)?;
        if file_type.is_dir() {
            if !allow_cli_dir || name != "cli" || seen_cli_dir {
                return Err(UpdateError::ArchiveInvalid);
            }
            seen_cli_dir = true;
            verify_cli_subdir(&entry.path(), &mut expected)?;
            continue;
        }
        if !file_type.is_file() {
            return Err(UpdateError::ArchiveInvalid);
        }
        let Some((size_bytes, sha256)) = expected.remove(name.as_str()) else {
            return Err(UpdateError::ArchiveInvalid);
        };
        verify_single_file(&entry.path(), size_bytes, sha256)?;
    }

    if !expected.is_empty() {
        return Err(UpdateError::ArchiveInvalid);
    }
    Ok(())
}

fn verify_cli_subdir(
    cli_dir: &Path,
    expected: &mut HashMap<&str, (u64, &str)>,
) -> Result<(), UpdateError> {
    let mut found_cli = false;
    for entry in fs::read_dir(cli_dir).map_err(|_| UpdateError::FileError)? {
        let entry = entry.map_err(|_| UpdateError::FileError)?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|_| UpdateError::ArchiveInvalid)?;
        if is_symlink_or_reparse(&meta) || !meta.file_type().is_file() {
            return Err(UpdateError::ArchiveInvalid);
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| UpdateError::ArchiveInvalid)?;
        if name != "pwrtmr.exe" || found_cli {
            return Err(UpdateError::ArchiveInvalid);
        }
        let Some((size_bytes, sha256)) = expected.remove(CLI_PATH) else {
            return Err(UpdateError::ArchiveInvalid);
        };
        verify_single_file(&entry.path(), size_bytes, sha256)?;
        found_cli = true;
    }
    if found_cli {
        Ok(())
    } else {
        Err(UpdateError::ArchiveInvalid)
    }
}

fn verify_single_file(
    path: &Path,
    expected_size: u64,
    expected_sha: &str,
) -> Result<(), UpdateError> {
    let meta = fs::symlink_metadata(path).map_err(|_| UpdateError::ArchiveInvalid)?;
    if is_symlink_or_reparse(&meta) || !meta.file_type().is_file() {
        return Err(UpdateError::ArchiveInvalid);
    }
    let (actual_size, actual_sha) =
        sha256::file_size_and_sha256(path).map_err(|_| UpdateError::FileError)?;
    if actual_size != expected_size || actual_sha != expected_sha {
        return Err(UpdateError::ChecksumMismatch);
    }
    Ok(())
}

fn write_synced_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Downloads the manifest's archive to `path`, checking its size and SHA-256 as it streams.
/// `progress` receives the bytes received so far. On failure the file is deleted.
pub(crate) fn download(
    transport: &mut dyn Transport,
    policy: &Policy,
    manifest: &Manifest,
    path: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<(), StageError> {
    let result = download_inner(transport, policy, manifest, path, progress);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn download_inner(
    transport: &mut dyn Transport,
    policy: &Policy,
    manifest: &Manifest,
    path: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<(), StageError> {
    let expected = &manifest.archive;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::File::create(path)?;
    let mut hasher = Sha256::new()?;
    let mut received: u64 = 0;
    let mut write_error = None;
    let fetched = net::fetch_into(
        transport,
        policy,
        &expected.url,
        expected.size_bytes,
        &mut |chunk| {
            if let Err(error) = file.write_all(chunk) {
                write_error = Some(error);
                // Any error stops the transfer; the real cause is kept in `write_error`.
                return Err(NetError::Transport(0));
            }
            hasher.update(chunk);
            received += chunk.len() as u64;
            progress(received);
            Ok(())
        },
    );
    if let Some(error) = write_error {
        return Err(StageError::Io(error));
    }
    match fetched {
        Ok(_) => {}
        Err(NetError::TooLarge) => return Err(UpdateError::ChecksumMismatch.into()),
        Err(_) => return Err(UpdateError::NetworkError.into()),
    }
    file.sync_all()?;
    if received != expected.size_bytes || sha256::to_hex(&hasher.finish()) != expected.sha256 {
        return Err(UpdateError::ChecksumMismatch.into());
    }
    Ok(())
}

/// Extracts `archive` into `dest`, which must not exist, checking every entry against
/// `files[]`. On failure `dest` is deleted.
pub(crate) fn extract(archive: &Path, manifest: &Manifest, dest: &Path) -> Result<(), StageError> {
    // Created before anything can fail, so the cleanup below only deletes what this call made.
    fs::create_dir(dest)?;
    let result = extract_inner(archive, manifest, dest);
    if result.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    result
}

fn extract_inner(archive: &Path, manifest: &Manifest, dest: &Path) -> Result<(), StageError> {
    let invalid = || StageError::Update(UpdateError::ArchiveInvalid);
    let mut zip = ZipArchive::new(fs::File::open(archive)?).map_err(|_| invalid())?;
    // `ZipArchive` keeps only the last of two records with one name, so refuse duplicates here,
    // with any local header that disagrees with its central record, overlaps another entry or is
    // missing from the central directory.
    zip.validate_header_consistency().map_err(|_| invalid())?;
    // Recheck the allowed names at extraction, even for a caller supplying a parsed manifest.
    if !manifest.files_are_safe() {
        return Err(invalid());
    }
    let mut expected: HashMap<&str, (u64, &str)> = manifest
        .files
        .iter()
        .map(|file| (file.path.as_str(), (file.size_bytes, file.sha256.as_str())))
        .collect();
    if zip.len() != expected.len() {
        return Err(invalid());
    }
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|_| invalid())?;
        let name = entry.name().map_err(|_| invalid())?.into_owned();
        let Some((size_bytes, sha)) = expected.remove(name.as_str()) else {
            return Err(invalid());
        };
        if entry.is_dir()
            || entry.is_symlink()
            || entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || entry.size() != size_bytes
        {
            return Err(invalid());
        }
        if name == CLI_PATH {
            // Only create this directory ourselves. Never reuse a pre-existing link or directory.
            fs::create_dir(dest.join("cli"))?;
        }
        let mut out = fs::File::create_new(super::tx::join_rel(dest, &name))?;
        let mut hasher = Sha256::new()?;
        let mut written: u64 = 0;
        let mut buffer = vec![0u8; 64 * 1024];
        // One byte past the declared size is enough to see that the entry lies about it.
        let mut limited = (&mut entry).take(size_bytes + 1);
        loop {
            // A read error here is a corrupt entry (bad deflate stream or CRC), not a disk error.
            let read = limited.read(&mut buffer).map_err(|_| invalid())?;
            if read == 0 {
                break;
            }
            written += read as u64;
            if written > size_bytes {
                return Err(invalid());
            }
            hasher.update(&buffer[..read]);
            out.write_all(&buffer[..read])?;
        }
        out.sync_all()?;
        if written != size_bytes || sha256::to_hex(&hasher.finish()) != sha {
            return Err(invalid());
        }
    }
    Ok(())
}

/// Downloads, verifies and stages the build `verified` offers, persisting the exact signed
/// manifest and signature beside `files\`, raising the channel's marks in `persisted` and saving
/// them to `updates\state.json` once the build is verified.
///
/// Returns `updates\staged\<version>\`. Any other staged build is deleted on success, so at most
/// one waits.
pub(crate) fn stage(
    transport: &mut dyn Transport,
    policy: &Policy,
    verified: &VerifiedManifest,
    data_dir: &Path,
    persisted: &mut PersistedState,
    progress: &mut dyn FnMut(u64),
    verifying: &mut dyn FnMut(),
) -> Result<PathBuf, StageError> {
    let manifest = &verified.manifest;
    // Named from the SemVer-checked version, not the manifest's file name, which may still hold
    // characters or device names that Windows treats specially.
    let archive = download_dir(data_dir).join(format!("{}.zip.partial", manifest.version));
    download(transport, policy, manifest, &archive, progress)?;
    verifying();
    let staged = staged_dir(data_dir);
    fs::create_dir_all(&staged)?;
    let partial = staged.join(format!("{}.partial", manifest.version));
    remove_if_present(&partial)?;
    let extracted = (|| -> Result<(), StageError> {
        fs::create_dir(&partial)?;
        extract(&archive, manifest, &staged_payload_dir(&partial))?;
        write_synced_new(&staged_manifest_path(&partial), &verified.raw_json)?;
        write_synced_new(
            &staged_signature_path(&partial),
            verified.signature.as_bytes(),
        )?;
        Ok(())
    })();
    let _ = fs::remove_file(&archive);
    if let Err(error) = extracted {
        let _ = fs::remove_dir_all(&partial);
        return Err(error);
    }

    // ADR 0036 §1: the marks rise only once the build is verified, and before it counts as
    // staged, so a staged build is never older than the marks.
    let mut raised = persisted.clone();
    raised.accept(manifest);
    if let Err(error) = store::save(&store::state_path(data_dir), &raised) {
        let _ = fs::remove_dir_all(&partial);
        return Err(match error {
            store::StoreError::Io(error) => StageError::Io(error),
            _ => StageError::Io(io::Error::other("updates\\state.json could not be saved")),
        });
    }
    *persisted = raised;

    // The marks now cover this build, so an older staged build would sit below them (ADR 0036
    // §1). Delete every other entry before the rename, which can still fail, and on any failure
    // delete the extracted folder too; a retry stages the same version again.
    let target = staged_build_dir(data_dir, &manifest.version);
    let promoted = (|| -> io::Result<()> {
        let mut first_error = None;
        for entry in fs::read_dir(&staged)? {
            let result = entry.and_then(|entry| {
                let path = entry.path();
                if path != partial {
                    remove_if_present(&path)
                } else {
                    Ok(())
                }
            });
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        rename_with_retry(&partial, &target)
    })();
    if let Err(error) = promoted {
        let _ = fs::remove_dir_all(&partial);
        return Err(StageError::Promotion(error));
    }
    Ok(target)
}

/// Windows refuses to rename a folder while another process holds a file in it open, which an
/// antivirus scan of the executables just written does for a moment (`ERROR_ACCESS_DENIED` or
/// `ERROR_SHARING_VIOLATION`).
fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt: u64 = 0;
    loop {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(windows) && attempt < 5 && matches!(error.raw_os_error(), Some(5 | 32)) =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(200 * attempt));
            }
            result => return result,
        }
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// On a committed channel change, forget the old offer and its fallback even if a
/// locked file survives cleanup. No directory alone authorizes installation.
pub(crate) fn discard_other_channel(
    lock: &super::lock::UpdateLock,
    updater: &mut UpdaterState,
    data_dir: &Path,
    selected: super::manifest::Channel,
) -> Result<(), UpdateError> {
    let _lease = lock.begin_mutation(data_dir)?;
    if updater
        .pending_channel()
        .is_some_and(|old| old != super::check::channel_name(selected))
    {
        updater.discard().map_err(|_| UpdateError::InProgress)?;
        remove_if_present(&staged_dir(data_dir)).map_err(|e| StageError::Io(e).update_error())?;
    }
    Ok(())
}

/// Runs [`stage`] through `updater`: `available` → `downloading` → `verifying` → `staged`, or
/// `error` with the failure's code.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_stage(
    lock: &super::lock::UpdateLock,
    updater: &mut UpdaterState,
    transport: &mut dyn Transport,
    policy: &Policy,
    verified: &VerifiedManifest,
    data_dir: &Path,
    persisted: &mut PersistedState,
    publish: &mut dyn FnMut(&UpdaterState),
) -> Result<PathBuf, UpdateError> {
    let manifest = &verified.manifest;
    let _lease = lock.begin_mutation(data_dir)?;
    // The offer was checked against a snapshot. Another session may have raised
    // the replay floor or recorded a failed automatic install in the meantime.
    if store::load(&store::state_path(data_dir)).map_err(|_| UpdateError::FileError)? != *persisted
        || updater.target() != Some(&super::check::build_ref(manifest))
    {
        return Err(UpdateError::InProgress);
    }
    updater
        .begin_download(manifest.archive.size_bytes)
        .map_err(|refused| refused.update_error().unwrap_or(UpdateError::InProgress))?;
    publish(updater);
    let result = {
        // The two callbacks never nest, so the cell is never borrowed twice.
        let cell = std::cell::RefCell::new((&mut *updater, &mut *publish));
        stage(
            transport,
            policy,
            verified,
            data_dir,
            persisted,
            &mut |received| {
                let (state, publish) = &mut *cell.borrow_mut();
                let _ = state.record_progress(received);
                publish(state);
            },
            &mut || {
                let (state, publish) = &mut *cell.borrow_mut();
                let _ = state.finish_download();
                publish(state);
            },
        )
    };
    match result {
        Ok(path) => {
            updater
                .finish_verification()
                .expect("a verified build was being checked");
            Ok(path)
        }
        Err(error) => {
            if matches!(error, StageError::Promotion(_)) {
                updater.forget_retained();
            }
            let code = error.update_error();
            // `record_progress` or `finish_download` may already have moved to `error`.
            let _ = updater.fail(code);
            Err(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::machine::Phase;
    use super::super::manifest::{Archive, Channel, File, SchemaCeilings};
    use super::super::net::RELEASES;
    use super::super::net::tests::Scripted;
    use super::*;
    use zip::write::SimpleFileOptions;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-updater-stage-{name}-{}-{unique}",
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

    const URL: &str = "https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/powertamer-0.3.0-windows-x64.zip";

    fn hex(data: &[u8]) -> String {
        sha256::to_hex(&sha256::digest(data))
    }

    fn zip_of(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for (name, data, method) in entries {
            writer
                .start_file(
                    *name,
                    SimpleFileOptions::default().compression_method(*method),
                )
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    const CORE: &[u8] = b"core binary bytes";
    const UI: &[u8] = b"ui binary bytes, a little longer";

    fn good_zip() -> Vec<u8> {
        zip_of(&[
            ("powertamer.exe", CORE, CompressionMethod::Deflated),
            ("powertamer-ui.exe", UI, CompressionMethod::Stored),
        ])
    }

    fn manifest_for(archive: &[u8]) -> Manifest {
        Manifest {
            schema_version: 1,
            channel: Channel::Stable,
            arch: "x64".into(),
            version: "0.3.0".into(),
            label: "v0.3.0".into(),
            published_at_utc: "2026-12-18T00:00:00Z".into(),
            archive: Archive {
                filename: "powertamer-0.3.0-windows-x64.zip".into(),
                url: URL.into(),
                size_bytes: archive.len() as u64,
                sha256: hex(archive),
            },
            files: vec![
                File {
                    path: "powertamer.exe".into(),
                    size_bytes: CORE.len() as u64,
                    sha256: hex(CORE),
                },
                File {
                    path: "powertamer-ui.exe".into(),
                    size_bytes: UI.len() as u64,
                    sha256: hex(UI),
                },
            ],
            min_supported_upgrade_from: "0.1.0".into(),
            elevated_helper_protocol_version: 1,
            schema_ceilings: SchemaCeilings {
                config: 1,
                journal: 1,
            },
            capabilities: Vec::new(),
        }
    }

    fn verified_for(manifest: Manifest) -> VerifiedManifest {
        let raw_json = serde_json::to_vec(&serde_json::json!({
            "schema_version": manifest.schema_version,
            "channel": match manifest.channel {
                Channel::Stable => "stable",
                Channel::Dev => "dev",
            },
            "arch": manifest.arch,
            "version": manifest.version,
            "label": manifest.label,
            "published_at_utc": manifest.published_at_utc,
            "archive": {
                "filename": manifest.archive.filename,
                "url": manifest.archive.url,
                "size_bytes": manifest.archive.size_bytes,
                "sha256": manifest.archive.sha256,
            },
            "files": manifest.files.iter().map(|file| serde_json::json!({
                "path": file.path,
                "size_bytes": file.size_bytes,
                "sha256": file.sha256,
            })).collect::<Vec<_>>(),
            "min_supported_upgrade_from": manifest.min_supported_upgrade_from,
            "elevated_helper_protocol_version": manifest.elevated_helper_protocol_version,
            "schema_ceilings": {
                "config": manifest.schema_ceilings.config,
                "journal": manifest.schema_ceilings.journal,
            },
            "capabilities": manifest.capabilities,
        }))
        .unwrap();
        VerifiedManifest {
            manifest,
            raw_json,
            signature: "test-signature".into(),
        }
    }

    fn stage_with(
        dir: &TempDir,
        served: &[u8],
        manifest: &Manifest,
        persisted: &mut PersistedState,
    ) -> Result<PathBuf, StageError> {
        let verified = verified_for_ref(manifest);
        let mut transport = Scripted::default().body(URL, served);
        stage(
            &mut transport,
            &RELEASES,
            &verified,
            &dir.0,
            persisted,
            &mut |_| {},
            &mut || {},
        )
    }

    fn verified_for_ref(manifest: &Manifest) -> VerifiedManifest {
        verified_for(Manifest {
            schema_version: manifest.schema_version,
            channel: manifest.channel,
            arch: manifest.arch.clone(),
            version: manifest.version.clone(),
            label: manifest.label.clone(),
            published_at_utc: manifest.published_at_utc.clone(),
            archive: Archive {
                filename: manifest.archive.filename.clone(),
                url: manifest.archive.url.clone(),
                size_bytes: manifest.archive.size_bytes,
                sha256: manifest.archive.sha256.clone(),
            },
            files: manifest
                .files
                .iter()
                .map(|file| File {
                    path: file.path.clone(),
                    size_bytes: file.size_bytes,
                    sha256: file.sha256.clone(),
                })
                .collect(),
            min_supported_upgrade_from: manifest.min_supported_upgrade_from.clone(),
            elevated_helper_protocol_version: manifest.elevated_helper_protocol_version,
            schema_ceilings: SchemaCeilings {
                config: manifest.schema_ceilings.config,
                journal: manifest.schema_ceilings.journal,
            },
            capabilities: manifest.capabilities.clone(),
        })
    }

    fn code(result: Result<PathBuf, StageError>) -> UpdateError {
        result.unwrap_err().update_error()
    }

    #[test]
    fn local_file_errors_name_their_cause() {
        let full = StageError::Io(io::Error::from(io::ErrorKind::StorageFull));
        assert_eq!(full.update_error(), UpdateError::DiskFull);
        let quota = StageError::Io(io::Error::from(io::ErrorKind::QuotaExceeded));
        assert_eq!(quota.update_error(), UpdateError::DiskFull);
        let denied = StageError::Io(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(denied.update_error(), UpdateError::FileError);
        let held = StageError::Io(io::Error::other("a file another process holds open"));
        assert_eq!(held.update_error(), UpdateError::FileError);
        if cfg!(windows) {
            for raw in [39, 112, 1295] {
                let error = StageError::Io(io::Error::from_raw_os_error(raw));
                assert_eq!(error.update_error(), UpdateError::DiskFull, "{raw}");
            }
        }
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_a_file_error() {
        let dir = TempDir::new("unwritable");
        // A file where `updates\` should be: no folder can be created under it.
        fs::write(store::updates_dir(&dir.0), b"not a folder").unwrap();
        let archive = good_zip();
        let mut persisted = PersistedState::default();
        assert_eq!(
            code(stage_with(
                &dir,
                &archive,
                &manifest_for(&archive),
                &mut persisted
            )),
            UpdateError::FileError
        );
        assert_eq!(persisted, PersistedState::default());
    }

    #[test]
    fn only_the_signed_cli_path_can_be_staged_below_the_root() {
        let cli = b"cli binary bytes";
        for (path, data, valid) in [
            (CLI_PATH, cli.as_slice(), true),
            (CLI_PATH, b"bad binary bytes".as_slice(), false),
            ("cli/other.exe", cli.as_slice(), false),
            ("CLI/pwrtmr.exe", cli.as_slice(), false),
            ("cli/../pwrtmr.exe", cli.as_slice(), false),
        ] {
            let dir = TempDir::new("cli");
            let archive = zip_of(&[
                ("powertamer.exe", CORE, CompressionMethod::Stored),
                ("powertamer-ui.exe", UI, CompressionMethod::Stored),
                (path, data, CompressionMethod::Deflated),
            ]);
            let mut manifest = manifest_for(&archive);
            manifest.files.push(File {
                path: path.into(),
                size_bytes: cli.len() as u64,
                sha256: hex(cli),
            });
            let mut persisted = PersistedState::default();
            assert_eq!(manifest.files_are_safe(), path == CLI_PATH);
            let result = stage_with(&dir, &archive, &manifest, &mut persisted);
            if valid {
                let staged = result.unwrap();
                assert_eq!(
                    fs::read(staged_payload_dir(&staged).join(CLI_PATH)).unwrap(),
                    cli
                );
                assert!(staged_manifest_path(&staged).is_file());
                assert!(staged_signature_path(&staged).is_file());
            } else {
                assert!(result.is_err(), "{path}");
                assert_untouched(&dir, &persisted);
            }
        }
    }

    #[test]
    fn stages_a_verified_build_and_raises_the_marks() {
        let dir = TempDir::new("good");
        let archive = good_zip();
        let manifest = manifest_for(&archive);
        let mut persisted = PersistedState::default();
        let target = stage_with(&dir, &archive, &manifest, &mut persisted).unwrap();
        assert_eq!(target, staged_build_dir(&dir.0, "0.3.0"));
        assert_eq!(
            fs::read(staged_payload_dir(&target).join("powertamer.exe")).unwrap(),
            CORE
        );
        assert_eq!(
            fs::read(staged_payload_dir(&target).join("powertamer-ui.exe")).unwrap(),
            UI
        );
        assert!(staged_manifest_path(&target).is_file());
        assert!(staged_signature_path(&target).is_file());
        let marks = persisted.channel(Channel::Stable);
        assert_eq!(marks.highest_accepted_version.as_deref(), Some("0.3.0"));
        assert_eq!(
            store::load(&store::state_path(&dir.0)).unwrap(),
            persisted,
            "the raised marks are saved"
        );
        // Nothing but the staged build is left behind.
        let left: Vec<_> = fs::read_dir(staged_dir(&dir.0))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, ["0.3.0"]);
        assert_eq!(fs::read_dir(download_dir(&dir.0)).unwrap().count(), 0);
    }

    #[test]
    fn a_new_staged_build_replaces_the_old_one() {
        let dir = TempDir::new("replace");
        fs::create_dir_all(staged_build_dir(&dir.0, "0.2.5")).unwrap();
        fs::write(
            staged_build_dir(&dir.0, "0.2.5").join("powertamer.exe"),
            b"old",
        )
        .unwrap();
        let archive = good_zip();
        stage_with(
            &dir,
            &archive,
            &manifest_for(&archive),
            &mut PersistedState::default(),
        )
        .unwrap();
        assert!(!staged_build_dir(&dir.0, "0.2.5").exists());
    }

    /// A failure leaves no staged build, no download and no raised marks.
    fn assert_untouched(dir: &TempDir, persisted: &PersistedState) {
        assert_eq!(persisted, &PersistedState::default());
        assert!(!store::state_path(&dir.0).exists());
        let staged = fs::read_dir(staged_dir(&dir.0)).map_or(0, |d| d.count());
        assert_eq!(staged, 0);
        let downloads = fs::read_dir(download_dir(&dir.0)).map_or(0, |d| d.count());
        assert_eq!(downloads, 0);
    }

    #[test]
    fn a_wrong_size_or_hash_is_a_checksum_mismatch() {
        let archive = good_zip();
        let manifest = manifest_for(&archive);
        let mut longer = archive.clone();
        longer.push(0);
        let mut flipped = archive.clone();
        flipped[0] ^= 1;
        for served in [&archive[..archive.len() - 1], &longer, &flipped] {
            let dir = TempDir::new("checksum");
            let mut persisted = PersistedState::default();
            assert_eq!(
                code(stage_with(&dir, served, &manifest, &mut persisted)),
                UpdateError::ChecksumMismatch
            );
            assert_untouched(&dir, &persisted);
        }
    }

    #[test]
    fn a_failed_download_is_a_network_error() {
        let dir = TempDir::new("network");
        let archive = good_zip();
        let mut transport = Scripted::default().error(URL, NetError::Transport(12002));
        let mut persisted = PersistedState::default();
        let verified = verified_for_ref(&manifest_for(&archive));
        let result = stage(
            &mut transport,
            &RELEASES,
            &verified,
            &dir.0,
            &mut persisted,
            &mut |_| {},
            &mut || {},
        );
        assert_eq!(code(result), UpdateError::NetworkError);
        assert_untouched(&dir, &persisted);
    }

    /// An archive whose own hash matches the manifest, but whose entries do not match `files[]`.
    fn assert_archive_invalid(entries: &[(&str, &[u8], CompressionMethod)]) {
        let dir = TempDir::new("invalid");
        let archive = zip_of(entries);
        let mut manifest = manifest_for(&archive);
        manifest.archive.size_bytes = archive.len() as u64;
        manifest.archive.sha256 = hex(&archive);
        let mut persisted = PersistedState::default();
        assert_eq!(
            code(stage_with(&dir, &archive, &manifest, &mut persisted)),
            UpdateError::ArchiveInvalid,
            "{:?}",
            entries.iter().map(|e| e.0).collect::<Vec<_>>()
        );
        assert_untouched(&dir, &persisted);
    }

    #[test]
    fn entries_must_match_files_exactly() {
        use CompressionMethod::{Deflated, Stored};
        // Missing file.
        assert_archive_invalid(&[("powertamer.exe", CORE, Deflated)]);
        // Extra file.
        assert_archive_invalid(&[
            ("powertamer.exe", CORE, Deflated),
            ("powertamer-ui.exe", UI, Stored),
            ("extra.dll", b"x", Stored),
        ]);
        // A file from another build (mixed versions).
        assert_archive_invalid(&[
            ("powertamer.exe", b"core binary bytez", Deflated),
            ("powertamer-ui.exe", UI, Stored),
        ]);
        // Wrong size.
        assert_archive_invalid(&[
            ("powertamer.exe", b"core", Deflated),
            ("powertamer-ui.exe", UI, Stored),
        ]);
        // Wrong case.
        assert_archive_invalid(&[
            ("PowerTamer.exe", CORE, Deflated),
            ("powertamer-ui.exe", UI, Stored),
        ]);
    }

    #[test]
    fn a_duplicate_entry_is_refused() {
        // The writer refuses duplicate names, so rename the second entry in the raw bytes.
        let mut archive = zip_of(&[
            ("powertamer.exe", CORE, CompressionMethod::Stored),
            ("powertamer.exf", CORE, CompressionMethod::Stored),
        ]);
        let needle = b"powertamer.exf";
        let mut at = 0;
        while let Some(found) = archive[at..]
            .windows(needle.len())
            .position(|window| window == needle)
        {
            archive[at + found + needle.len() - 1] = b'e';
            at += found + needle.len();
        }
        let dir = TempDir::new("duplicate");
        let mut manifest = manifest_for(&archive);
        // One expected file, so the entry count alone cannot catch the second record.
        manifest.files.truncate(1);
        let mut persisted = PersistedState::default();
        assert_eq!(
            code(stage_with(&dir, &archive, &manifest, &mut persisted)),
            UpdateError::ArchiveInvalid
        );
        assert_untouched(&dir, &persisted);
    }

    #[test]
    fn a_link_entry_is_refused() {
        // The link's target text is the expected file's bytes, so only the link check refuses it.
        let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        writer
            .add_symlink(
                "powertamer.exe",
                std::str::from_utf8(CORE).unwrap(),
                SimpleFileOptions::default(),
            )
            .unwrap();
        writer
            .start_file("powertamer-ui.exe", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(UI).unwrap();
        let archive = writer.finish().unwrap().into_inner();
        let dir = TempDir::new("link");
        let mut persisted = PersistedState::default();
        assert_eq!(
            code(stage_with(
                &dir,
                &archive,
                &manifest_for(&archive),
                &mut persisted
            )),
            UpdateError::ArchiveInvalid
        );
        assert_untouched(&dir, &persisted);
    }

    #[test]
    fn traversal_streams_and_folders_are_refused() {
        use CompressionMethod::Stored;
        for name in [
            "../powertamer.exe",
            "bin/powertamer.exe",
            "/powertamer.exe",
            "C:\\powertamer.exe",
            "powertamer.exe:stream",
        ] {
            assert_archive_invalid(&[(name, CORE, Stored), ("powertamer-ui.exe", UI, Stored)]);
        }
    }

    #[test]
    fn a_corrupt_archive_is_invalid() {
        let dir = TempDir::new("corrupt");
        let archive = b"this is not a zip archive".to_vec();
        let mut persisted = PersistedState::default();
        assert_eq!(
            code(stage_with(
                &dir,
                &archive,
                &manifest_for(&archive),
                &mut persisted
            )),
            UpdateError::ArchiveInvalid
        );
        assert_untouched(&dir, &persisted);
    }

    fn offer(updater: &mut UpdaterState, manifest: &Manifest) {
        updater.begin_check().unwrap();
        updater
            .finish_check(
                super::super::machine::CheckOutcome::Available(super::super::check::build_ref(
                    manifest,
                )),
                "2026-12-18T12:00:00Z".into(),
            )
            .unwrap();
    }

    fn lock() -> super::super::lock::UpdateLock {
        super::super::lock::UpdateLock::new(Box::new(
            crate::gate::test_support::FakeConfigLock::new(),
        ))
    }

    fn replace(
        dir: &TempDir,
        updater: &mut UpdaterState,
        persisted: &mut PersistedState,
        manifest: &Manifest,
        bytes: &[u8],
    ) -> Result<PathBuf, UpdateError> {
        offer(updater, manifest);
        let verified = verified_for_ref(manifest);
        run_stage(
            &lock(),
            updater,
            &mut Scripted::default().body(URL, bytes),
            &RELEASES,
            &verified,
            &dir.0,
            persisted,
            &mut |_| {},
        )
    }

    #[test]
    fn only_verified_replacement_retires_the_staged_build_and_raises_marks() {
        let dir = TempDir::new("replace");
        let archive = good_zip();
        let mut manifest = manifest_for(&archive);
        let mut state = UpdaterState::default();
        let mut persisted = PersistedState::default();
        let old = replace(&dir, &mut state, &mut persisted, &manifest, &archive).unwrap();
        let marks = persisted.clone();
        let path = store::state_path(&dir.0);
        manifest.version = "0.4.0".into();
        manifest.label = "v0.4.0".into();
        manifest.published_at_utc = "2026-12-19T00:00:00Z".into();
        for (served, candidate, code) in [
            (&archive[1..], &manifest, UpdateError::ChecksumMismatch),
            (
                &b"bad"[..],
                &Manifest {
                    version: "0.4.0".into(),
                    ..manifest_for(b"bad")
                },
                UpdateError::ArchiveInvalid,
            ),
        ] {
            assert_eq!(
                replace(&dir, &mut state, &mut persisted, candidate, served),
                Err(code)
            );
            assert_eq!(state.phase(), Phase::Error);
            state.clear().unwrap();
            assert_eq!(state.phase(), Phase::Staged);
            assert_eq!(state.target().unwrap().version, "0.3.0");
            assert_eq!(
                fs::read(staged_payload_dir(&old).join("powertamer.exe")).unwrap(),
                CORE
            );
            assert_eq!(store::load(&path).unwrap(), marks);
        }
        let new = replace(&dir, &mut state, &mut persisted, &manifest, &archive).unwrap();
        assert!(!old.exists());
        assert_eq!(
            fs::read(staged_payload_dir(&new).join("powertamer.exe")).unwrap(),
            CORE
        );
        assert_eq!(state.target().unwrap().version, "0.4.0");
        assert_ne!(persisted, marks);
        assert_eq!(store::load(&path).unwrap(), persisted);
    }

    #[cfg(windows)]
    #[test]
    fn locked_old_file_after_marks_does_not_resurrect_a_stale_build() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("locked-old");
        let bytes = good_zip();
        let mut manifest = manifest_for(&bytes);
        let mut state = UpdaterState::default();
        let mut persisted = PersistedState::default();
        let old = replace(&dir, &mut state, &mut persisted, &manifest, &bytes).unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(staged_payload_dir(&old).join("powertamer.exe"))
            .unwrap();
        manifest.version = "0.4.0".into();
        manifest.label = "v0.4.0".into();
        assert_eq!(
            replace(&dir, &mut state, &mut persisted, &manifest, &bytes),
            Err(UpdateError::FileError)
        );
        state.clear().unwrap();
        assert_eq!(state.phase(), Phase::Idle);
        assert!(state.target().is_none());
        drop(held);
        let mut restarted = store::load(&store::state_path(&dir.0)).unwrap();
        assert_eq!(
            restarted
                .channel(Channel::Stable)
                .highest_accepted_version
                .as_deref(),
            Some("0.4.0")
        );
        let mut state = UpdaterState::default();
        replace(&dir, &mut state, &mut restarted, &manifest, &bytes).unwrap();
        assert!(!old.exists());
        assert_eq!(state.phase(), Phase::Staged);
    }

    #[cfg(windows)]
    #[test]
    fn post_mark_cleanup_deletes_unlocked_builds_even_when_another_entry_is_locked() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("locked-multi");
        let bytes = good_zip();
        let mut manifest = manifest_for(&bytes);
        let mut state = UpdaterState::default();
        let mut persisted = PersistedState::default();
        let old = replace(&dir, &mut state, &mut persisted, &manifest, &bytes).unwrap();
        let locked_dir = staged_dir(&dir.0).join("0.2.0-leftover");
        fs::create_dir_all(&locked_dir).unwrap();
        let locked_file = locked_dir.join("held.bin");
        fs::write(&locked_file, b"locked").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked_file)
            .unwrap();

        manifest.version = "0.4.0".into();
        manifest.label = "v0.4.0".into();
        assert_eq!(
            replace(&dir, &mut state, &mut persisted, &manifest, &bytes),
            Err(UpdateError::FileError)
        );
        // Even with one entry locked, the unlocked older build must not survive below the marks.
        assert!(!old.exists());
        assert!(locked_dir.exists());
        state.clear().unwrap();
        assert_eq!(state.phase(), Phase::Idle);
        drop(held);
    }

    #[test]
    fn post_mark_failure_reoffers_the_same_version_and_blocks_older_replays() {
        use super::super::manifest::{self, Decision};
        use super::super::semver::SemVer;
        let dir = TempDir::new("post-mark-decision");
        let bytes = good_zip();
        let mut manifest = manifest_for(&bytes);
        let mut persisted = PersistedState::default();
        persisted.accept(&manifest);
        manifest.version = "0.4.0".into();
        manifest.label = "v0.4.0".into();
        manifest.published_at_utc = "2026-12-19T00:00:00Z".into();
        persisted.accept(&manifest);
        store::save(&store::state_path(&dir.0), &persisted).unwrap();

        let reloaded = store::load(&store::state_path(&dir.0)).unwrap();
        let running = SemVer::parse("0.2.0").unwrap();
        let floor = SemVer::parse("0.1.0").unwrap();
        assert_eq!(
            manifest::decide(
                &manifest,
                &running,
                reloaded.channel(Channel::Stable),
                &floor,
                (1, 1),
                false,
            ),
            Ok(Decision::Available)
        );
        let mut older = manifest_for(&bytes);
        older.version = "0.3.0".into();
        older.published_at_utc = "2026-12-18T00:00:00Z".into();
        assert_eq!(
            manifest::decide(
                &older,
                &running,
                reloaded.channel(Channel::Stable),
                &floor,
                (1, 1),
                false,
            ),
            Err(UpdateError::RollbackBlocked)
        );
    }

    #[test]
    fn stage_and_discard_refuse_while_exclusive_update_lock_is_held() {
        let dir = TempDir::new("locked-ops");
        let bytes = good_zip();
        let mut manifest = manifest_for(&bytes);
        let mut state = UpdaterState::default();
        let mut persisted = PersistedState::default();
        let staged = replace(&dir, &mut state, &mut persisted, &manifest, &bytes).unwrap();

        let lock = lock();
        let exclusive = lock.acquire_exclusive().unwrap();
        assert_eq!(
            discard_other_channel(&lock, &mut state, &dir.0, Channel::Dev),
            Err(UpdateError::InProgress)
        );
        assert_eq!(state.phase(), Phase::Staged);
        assert!(staged.exists());

        manifest.version = "0.4.0".into();
        manifest.label = "v0.4.0".into();
        offer(&mut state, &manifest);
        let before = state.clone();
        let marks = persisted.clone();
        let mut transport = Scripted::default().body(URL, &bytes);
        let verified = verified_for_ref(&manifest);
        assert_eq!(
            run_stage(
                &lock,
                &mut state,
                &mut transport,
                &RELEASES,
                &verified,
                &dir.0,
                &mut persisted,
                &mut |_| {},
            ),
            Err(UpdateError::InProgress)
        );
        assert_eq!(state, before);
        assert_eq!(persisted, marks);
        assert!(transport.requested.is_empty());
        assert!(staged.exists());
        drop(exclusive);
    }

    #[test]
    fn channel_change_discards_the_hidden_fallback_even_after_failure() {
        let dir = TempDir::new("channel");
        let bytes = good_zip();
        let mut manifest = manifest_for(&bytes);
        let mut state = UpdaterState::default();
        let mut persisted = PersistedState::default();
        let old = replace(&dir, &mut state, &mut persisted, &manifest, &bytes).unwrap();
        let lock = lock();
        discard_other_channel(&lock, &mut state, &dir.0, Channel::Stable).unwrap();
        assert!(old.exists());
        manifest.version = "0.4.0".into();
        assert!(replace(&dir, &mut state, &mut persisted, &manifest, &bytes[1..]).is_err());
        discard_other_channel(&lock, &mut state, &dir.0, Channel::Dev).unwrap();
        assert!(!old.exists());
        assert_eq!(state.phase(), Phase::Idle);
        assert_eq!(state.pending_channel(), None);
        assert_eq!(
            persisted
                .channel(Channel::Stable)
                .highest_accepted_version
                .as_deref(),
            Some("0.3.0")
        );
    }

    #[cfg(windows)]
    #[test]
    fn another_session_cannot_stage_or_discard_during_a_write() {
        use super::super::lock::UpdateLock;
        let dir = TempDir::new("session-contention");
        let first = UpdateLock::open(&dir.0);
        let second = UpdateLock::open(&dir.0);
        let bytes = good_zip();
        let manifest = manifest_for(&bytes);
        let mut state = UpdaterState::default();
        let mut persisted = PersistedState::default();
        let old = replace(&dir, &mut state, &mut persisted, &manifest, &bytes).unwrap();
        let writing = first.begin_mutation(&dir.0).unwrap();
        assert!(second.acquire_shared().is_ok());
        assert!(second.acquire_exclusive().is_err());
        assert_eq!(
            discard_other_channel(&second, &mut state, &dir.0, Channel::Dev),
            Err(UpdateError::InProgress)
        );
        assert!(old.exists());
        assert_eq!(state.phase(), Phase::Staged);
        let mut other = UpdaterState::default();
        assert_eq!(
            replace(&dir, &mut other, &mut persisted, &manifest, &bytes),
            Err(UpdateError::InProgress)
        );
        assert_eq!(other.phase(), Phase::Available);
        drop(writing);
        discard_other_channel(&second, &mut state, &dir.0, Channel::Dev).unwrap();
        assert!(!old.exists());
        assert!(second.acquire_exclusive().is_ok());
    }

    #[test]
    fn stale_offer_cannot_overwrite_another_sessions_marks() {
        let dir = TempDir::new("stale-offer");
        let bytes = good_zip();
        let mut manifest = manifest_for(&bytes);
        let mut current = PersistedState::default();
        current.accept(&manifest);
        store::save(&store::state_path(&dir.0), &current).unwrap();
        manifest.version = "0.2.0".into();
        let mut state = UpdaterState::default();
        assert_eq!(
            replace(
                &dir,
                &mut state,
                &mut PersistedState::default(),
                &manifest,
                &bytes
            ),
            Err(UpdateError::InProgress)
        );
        assert_eq!(state.phase(), Phase::Available);
        assert_eq!(store::load(&store::state_path(&dir.0)).unwrap(), current);
        assert!(!staged_dir(&dir.0).exists());
    }

    #[test]
    fn run_stage_moves_the_updater_to_staged() {
        let dir = TempDir::new("machine");
        let archive = good_zip();
        let manifest = manifest_for(&archive);
        let mut updater = UpdaterState::new(None);
        updater.begin_check().unwrap();
        updater
            .finish_check(
                super::super::machine::CheckOutcome::Available(super::super::check::build_ref(
                    &manifest,
                )),
                "2026-12-18T12:00:00Z".into(),
            )
            .unwrap();
        let mut transport = Scripted::default().body(URL, &archive);
        let mut persisted = PersistedState::default();
        let mut seen = Vec::new();
        let verified = verified_for_ref(&manifest);
        run_stage(
            &lock(),
            &mut updater,
            &mut transport,
            &RELEASES,
            &verified,
            &dir.0,
            &mut persisted,
            &mut |state| seen.push(state.phase()),
        )
        .unwrap();
        assert_eq!(updater.phase(), Phase::Staged);
        // The caller sees `downloading` while the archive arrives, then `verifying`.
        assert_eq!(seen.first(), Some(&Phase::Downloading));
        assert_eq!(seen.last(), Some(&Phase::Verifying));
    }

    #[test]
    fn run_stage_reports_the_failure_code() {
        let dir = TempDir::new("machine-fail");
        let archive = good_zip();
        let manifest = manifest_for(&archive);
        let mut updater = UpdaterState::new(None);
        updater.begin_check().unwrap();
        updater
            .finish_check(
                super::super::machine::CheckOutcome::Available(super::super::check::build_ref(
                    &manifest,
                )),
                "2026-12-18T12:00:00Z".into(),
            )
            .unwrap();
        let mut transport = Scripted::default().body(URL, &archive[1..]);
        let mut persisted = PersistedState::default();
        let verified = verified_for_ref(&manifest);
        assert_eq!(
            run_stage(
                &lock(),
                &mut updater,
                &mut transport,
                &RELEASES,
                &verified,
                &dir.0,
                &mut persisted,
                &mut |_| {},
            ),
            Err(UpdateError::ChecksumMismatch)
        );
        assert_eq!(updater.phase(), Phase::Error);
    }

    #[test]
    fn verify_staged_rejects_missing_tampered_wrong_channel_and_replayed_builds() {
        const KEY: &str = "RWR1mbkJ1i/DfC+g8lQ2Z6C9IjKrmr4pTj6g2NvZ7xmCF8sT006tJWHs";
        const STABLE: &str = r#"{"schema_version":1,"channel":"stable","arch":"x64","version":"0.3.0","label":"v0.3.0","published_at_utc":"2026-12-18T00:00:00Z","archive":{"filename":"powertamer-0.3.0-windows-x64.zip","url":"https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/powertamer-0.3.0-windows-x64.zip","size_bytes":10,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"files":[{"path":"powertamer.exe","size_bytes":5,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],"min_supported_upgrade_from":"0.1.0","elevated_helper_protocol_version":1,"schema_ceilings":{"config":1,"journal":1}}"#;
        const STABLE_SIG: &str = "untrusted comment: test signature
RUR1mbkJ1i/DfGOX6q15T1vsNv6PrO6zVjtuRZLQmCiVce5dbwj+lo6N32tfwuxjp82/wg3MXavgrjaWYqoZVC2O6ezhhoq7RQ0=
trusted comment: timestamp:1766016000\tfile:stable.json\tprehashed
6s9bOUQSjGiMczVXmu3QR8cuXJmF+K+JxwF7NLujiy/1zWuLusaPpBCziJ36MzlkkBSOWC9AYJYz+2ize06QAw==";

        let dir = TempDir::new("verify-staged-sig");
        let build_dir = staged_build_dir(&dir.0, "0.3.0");
        let running = SemVer::parse("0.2.0").unwrap();
        let floor = SemVer::parse("0.1.0").unwrap();
        let empty = State::default();
        let inputs = |channel, state, keys| VerifyStagedInputs {
            channel,
            running: &running,
            state,
            stable_base_floor: &floor,
            supported_ceilings: (1, 1),
            confirmed_channel_switch: false,
            confirmed_downgrade: false,
            trusted_keys: keys,
        };

        // Missing folder/manifest fails closed.
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Stable, &empty, &[KEY])).unwrap_err(),
            UpdateError::ArchiveInvalid
        );

        fs::create_dir_all(staged_payload_dir(&build_dir)).unwrap();
        fs::write(staged_manifest_path(&build_dir), STABLE.as_bytes()).unwrap();
        // Missing signature fails closed.
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Stable, &empty, &[KEY])).unwrap_err(),
            UpdateError::ArchiveInvalid
        );

        fs::write(staged_signature_path(&build_dir), b"bad sig").unwrap();
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Stable, &empty, &[KEY])).unwrap_err(),
            UpdateError::SignatureInvalid
        );

        fs::write(staged_signature_path(&build_dir), STABLE_SIG.as_bytes()).unwrap();
        // Empty trusted keys fails closed.
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Stable, &empty, &[])).unwrap_err(),
            UpdateError::SignatureInvalid
        );
        // Wrong channel fails closed.
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Dev, &empty, &[KEY])).unwrap_err(),
            UpdateError::ArchiveInvalid
        );
        // Replay below high-water mark fails closed.
        let higher = State {
            highest_accepted_version: Some("0.4.0".into()),
            highest_published_at_utc: None,
        };
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Stable, &higher, &[KEY])).unwrap_err(),
            UpdateError::RollbackBlocked
        );
        // Valid signature & marks, but payload hash disagrees -> ChecksumMismatch.
        fs::write(
            staged_payload_dir(&build_dir).join("powertamer.exe"),
            b"wrong",
        )
        .unwrap();
        assert_eq!(
            verify_staged(&dir.0, "0.3.0", inputs(Channel::Stable, &empty, &[KEY])).unwrap_err(),
            UpdateError::ChecksumMismatch
        );
        // Same running version (Decision::UpToDate) must be rejected.
        let same_running = SemVer::parse("0.3.0").unwrap();
        assert_eq!(
            verify_staged(
                &dir.0,
                "0.3.0",
                VerifyStagedInputs {
                    channel: Channel::Stable,
                    running: &same_running,
                    state: &empty,
                    stable_base_floor: &floor,
                    supported_ceilings: (1, 1),
                    confirmed_channel_switch: false,
                    confirmed_downgrade: false,
                    trusted_keys: &[KEY],
                }
            )
            .unwrap_err(),
            UpdateError::RollbackBlocked
        );
    }

    #[test]
    fn verify_payload_tree_checks_cli_and_rejects_extra_or_missing_files() {
        let dir = TempDir::new("verify-payload");
        let payload = staged_payload_dir(&staged_build_dir(&dir.0, "0.3.0"));
        fs::create_dir_all(payload.join("cli")).unwrap();
        let cli = b"cli binary bytes";
        fs::write(payload.join("powertamer.exe"), CORE).unwrap();
        fs::write(payload.join("powertamer-ui.exe"), UI).unwrap();
        fs::write(payload.join(CLI_PATH), cli).unwrap();
        let archive = good_zip();
        let mut manifest = manifest_for(&archive);
        manifest.files.push(File {
            path: CLI_PATH.into(),
            size_bytes: cli.len() as u64,
            sha256: hex(cli),
        });
        assert_eq!(verify_payload_tree(&payload, &manifest), Ok(()));

        // Extra file at root is rejected.
        let extra = payload.join("extra.dll");
        fs::write(&extra, b"x").unwrap();
        assert_eq!(
            verify_payload_tree(&payload, &manifest),
            Err(UpdateError::ArchiveInvalid)
        );
        fs::remove_file(&extra).unwrap();

        // Extra file inside cli/ is rejected.
        let extra_cli = payload.join("cli").join("other.exe");
        fs::write(&extra_cli, b"x").unwrap();
        assert_eq!(
            verify_payload_tree(&payload, &manifest),
            Err(UpdateError::ArchiveInvalid)
        );
        fs::remove_file(&extra_cli).unwrap();

        // Tampered file fails with ChecksumMismatch.
        fs::write(payload.join(CLI_PATH), b"cli binary byteZ").unwrap();
        assert_eq!(
            verify_payload_tree(&payload, &manifest),
            Err(UpdateError::ChecksumMismatch)
        );
        fs::write(payload.join(CLI_PATH), cli).unwrap();

        // Missing file fails with ArchiveInvalid.
        fs::remove_file(payload.join("powertamer-ui.exe")).unwrap();
        assert_eq!(
            verify_payload_tree(&payload, &manifest),
            Err(UpdateError::ArchiveInvalid)
        );
    }
}
