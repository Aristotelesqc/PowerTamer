//! Durable update transaction record (`update-tx.json`), `.prev` backup swap, rollback and
//! crash recovery (ADR 0009 §3, ADR 0034 §§1–2).
//!
//! Only the signed `files[]` set (plus pre-existing PowerTamer binaries being replaced) is ever
//! moved or deleted. `uninstall.exe`, `logs\`, `journal\`, `config\`, `updates\` and any user
//! files in the install folder are never touched.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::manifest::{CLI_PATH, Channel, UpdateError, valid_install_file_name, valid_sha256};
use super::semver::SemVer;
use super::sha256;
use super::stage::{staged_build_dir, staged_payload_dir};
use super::store::updates_dir;
use crate::journal::store::{temp_path_for, write_atomic_replace_file};

pub(crate) const TX_SCHEMA_VERSION: u32 = 1;

/// `updates\update-tx.json`.
pub(crate) fn tx_path(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("update-tx.json")
}

/// `updates\prev\`, holding backups of the replaced program files outside the install root
/// (ADR 0034 §1).
pub(crate) fn prev_dir(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("prev")
}

/// `updates\supervisor\`, holding the preserved copy of the known-good supervisor binary.
pub(crate) fn supervisor_dir(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("supervisor")
}

/// `updates\supervisor\powertamer.exe`.
#[allow(dead_code, reason = "Used by the supervisor handoff in milestone 2")]
pub(crate) fn supervisor_exe_path(data_dir: &Path) -> PathBuf {
    supervisor_dir(data_dir).join("powertamer.exe")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TxPhase {
    Staging,
    BackingUp,
    Swapping,
    Verifying,
    RollingBack,
    Committed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RecoveryDisposition {
    RollBack,
    ContinueCommit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileRecord {
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TxChannel {
    Stable,
    Dev,
}

impl From<Channel> for TxChannel {
    fn from(channel: Channel) -> Self {
        match channel {
            Channel::Stable => Self::Stable,
            Channel::Dev => Self::Dev,
        }
    }
}

impl From<TxChannel> for Channel {
    fn from(channel: TxChannel) -> Self {
        match channel {
            TxChannel::Stable => Self::Stable,
            TxChannel::Dev => Self::Dev,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Transaction {
    pub(crate) schema_version: u32,
    pub(crate) tx_id: String,
    pub(crate) channel: TxChannel,
    pub(crate) from_version: String,
    pub(crate) from_label: String,
    pub(crate) to_version: String,
    pub(crate) to_label: String,
    pub(crate) install_dir: PathBuf,
    pub(crate) staged_dir: PathBuf,
    pub(crate) prev_dir: PathBuf,
    pub(crate) supervisor_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) config_backup_path: Option<PathBuf>,
    pub(crate) old_files: Vec<FileRecord>,
    pub(crate) new_files: Vec<FileRecord>,
    pub(crate) phase: TxPhase,
    pub(crate) recovery_disposition: RecoveryDisposition,
    #[serde(default)]
    pub(crate) keep_awake_handoff: bool,
}

fn file_records_are_safe(records: &[FileRecord]) -> bool {
    let mut seen = HashSet::new();
    records.iter().all(|record| {
        // ADR 0034 §2. A transaction is local state, not a signed file list.
        (record.path == CLI_PATH
            || (valid_install_file_name(&record.path)
                && (record.path.eq_ignore_ascii_case("powertamer.exe")
                    || record.path.eq_ignore_ascii_case("powertamer-ui.exe"))))
            && valid_sha256(&record.sha256)
            && seen.insert(record.path.to_ascii_lowercase())
    })
}

impl Transaction {
    pub(crate) fn is_valid(&self) -> bool {
        self.schema_version == TX_SCHEMA_VERSION
            && !self.tx_id.is_empty()
            && !self
                .tx_id
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '"' | '\\' | '\0'))
            && !self.from_version.is_empty()
            && !self.from_label.is_empty()
            && SemVer::parse(&self.to_version).is_some()
            && !self.to_label.is_empty()
            && self.recovery_disposition == RecoveryDisposition::RollBack
            && self.config_backup_path.is_none()
            && self
                .new_files
                .iter()
                .any(|r| r.path.eq_ignore_ascii_case("powertamer.exe"))
            && match self.phase {
                TxPhase::Staging => self.old_files.is_empty(),
                _ => self
                    .old_files
                    .iter()
                    .any(|r| r.path.eq_ignore_ascii_case("powertamer.exe")),
            }
            && file_records_are_safe(&self.old_files)
            && file_records_are_safe(&self.new_files)
    }
}

/// Persists `tx` atomically with `FlushFileBuffers` + `MoveFileExW(MOVEFILE_WRITE_THROUGH)`.
pub(crate) fn save_tx(path: &Path, tx: &Transaction) -> io::Result<()> {
    if !tx.is_valid() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid update transaction record",
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = serde_json::to_vec_pretty(tx)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "serialize tx"))?;
    bytes.push(b'\n');
    write_atomic_replace_file(path, &temp_path_for(path), &bytes)
}

fn invalid_tx() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "unsafe update transaction path or file set",
    )
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

// Check existing components from the root down. A file can legitimately be missing
// between the two moves, but no ancestor may redirect a later rename or removal.
fn check_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(invalid_tx());
    }
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if !ancestor.has_root() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if is_link(&meta) => return Err(invalid_tx()),
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => break,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

/// Called with the data and install locations resolved independently of update-tx.json.
pub(crate) fn validate_roots(data_dir: &Path, install_dir: &Path) -> io::Result<()> {
    for path in [tx_path(data_dir), supervisor_exe_path(data_dir)] {
        check_path(&path)?;
        check_path(&temp_path_for(&path))?;
    }
    check_path(&prev_dir(data_dir))?;
    check_path(install_dir)?;
    for name in ["powertamer.exe", "powertamer-ui.exe", CLI_PATH] {
        check_path(&install_dir.join(name))?;
    }
    Ok(())
}

fn validate_paths(tx: &Transaction, data_dir: &Path, install_dir: &Path) -> io::Result<()> {
    if tx.install_dir.as_os_str() != install_dir.as_os_str()
        || tx.staged_dir.as_os_str() != staged_build_dir(data_dir, &tx.to_version).as_os_str()
        || tx.prev_dir.as_os_str() != prev_dir(data_dir).as_os_str()
        || tx.supervisor_path.as_os_str() != supervisor_exe_path(data_dir).as_os_str()
    {
        return Err(invalid_tx());
    }
    let payload = staged_payload_dir(&tx.staged_dir);
    check_path(&payload)?;
    for file in tx.old_files.iter().chain(&tx.new_files) {
        check_path(&install_dir.join(&file.path))?;
        check_path(&tx.prev_dir.join(&file.path))?;
        check_path(&payload.join(&file.path))?;
    }
    Ok(())
}

/// Reads and strictly validates `update-tx.json`. Returns `Ok(None)` if absent.
pub(crate) fn load_tx(data_dir: &Path, install_dir: &Path) -> io::Result<Option<Transaction>> {
    validate_roots(data_dir, install_dir)?;
    let path = tx_path(data_dir);
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let tx: Transaction = serde_json::from_slice(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "malformed update-tx.json"))?;
    if !tx.is_valid() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid update-tx.json",
        ));
    }
    validate_paths(&tx, data_dir, install_dir)?;
    Ok(Some(tx))
}

#[derive(Debug)]
pub(crate) enum SwapError {
    /// Failed before any new file was placed; all replaced files are back in `install_dir`.
    BeforeSwap(UpdateError),
    /// Failed during swap, and rollback cleanly restored `old_files`.
    RolledBack(UpdateError),
    /// Rollback itself could not verify every restored `old_files` entry; `update-tx.json`
    /// remains on disk for recovery.
    RollbackFailed(io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecoveryOutcome {
    None,
    CleanedStaging,
    CleanedCommitted,
    RolledBack { failed_version: String },
}

fn is_disk_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

fn io_update_error(error: &io::Error) -> UpdateError {
    if is_disk_full(error) {
        UpdateError::DiskFull
    } else {
        UpdateError::FileError
    }
}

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

fn remove_file_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn remove_dir_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn file_matches(path: &Path, record: &FileRecord) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if is_link(&meta) || !meta.file_type().is_file() || meta.len() != record.size_bytes {
        return false;
    }
    sha256::file_size_and_sha256(path)
        .is_ok_and(|(size, sha)| size == record.size_bytes && sha == record.sha256)
}

/// Check the recovery copy against the pre-swap snapshot after load_tx has bound its path.
pub(super) fn verified_supervisor(tx: &Transaction) -> bool {
    check_path(&tx.supervisor_path).is_ok()
        && tx
            .old_files
            .iter()
            .find(|r| r.path.eq_ignore_ascii_case("powertamer.exe"))
            .is_some_and(|r| file_matches(&tx.supervisor_path, r))
}

fn ensure_cli_parent(root: &Path, rel: &str) -> io::Result<()> {
    if rel == CLI_PATH {
        fs::create_dir_all(root.join("cli"))?;
    }
    Ok(())
}

fn remove_empty_cli_dir_if_unused(install_dir: &Path, old_files: &[FileRecord]) {
    if !old_files.iter().any(|file| file.path == CLI_PATH) {
        let _ = fs::remove_dir(install_dir.join("cli"));
    }
}

/// Scans only the program files slated for replacement (never `uninstall.exe`, data folders or
/// arbitrary user files) and records their current sizes and SHA-256 digests.
pub(crate) fn snapshot_old_files(
    install_dir: &Path,
    new_files: &[FileRecord],
) -> io::Result<Vec<FileRecord>> {
    let mut candidates: Vec<String> = new_files.iter().map(|f| f.path.clone()).collect();
    let mut seen: HashSet<String> = candidates.iter().map(|p| p.to_ascii_lowercase()).collect();
    // Always inspect `CLI_PATH` so an orphaned `cli/pwrtmr.exe` is cleaned up on `Dev -> Stable`.
    for standard in ["powertamer.exe", "powertamer-ui.exe", CLI_PATH] {
        if seen.insert(standard.to_ascii_lowercase()) {
            candidates.push(standard.to_owned());
        }
    }
    let mut records = Vec::new();
    for rel in candidates {
        let path = install_dir.join(&rel);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_file() => {
                let (size_bytes, sha256) = sha256::file_size_and_sha256(&path)?;
                records.push(FileRecord {
                    path: rel,
                    size_bytes,
                    sha256,
                });
            }
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "existing program entry is not a regular file",
                ));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(records)
}

fn move_file_verified(src: &Path, dst: &Path, expected: &FileRecord) -> Result<(), UpdateError> {
    if !file_matches(src, expected) {
        return Err(UpdateError::ChecksumMismatch);
    }
    let _ = remove_file_if_present(dst);
    // ADR 0034 §1 forbids cross-volume swaps; fail closed if rename fails.
    rename_with_retry(src, dst).map_err(|err| io_update_error(&err))?;
    if !file_matches(dst, expected) {
        return Err(UpdateError::ChecksumMismatch);
    }
    Ok(())
}

/// Backs up `old_files` to `tx.prev_dir` and moves verified staged `new_files` into
/// `tx.install_dir`, advancing `tx.phase` through `BackingUp -> Swapping -> Verifying`.
///
/// Any failure before `Verifying` restores the previous files and never touches `journal\`.
pub(crate) fn swap_in(tx: &mut Transaction, tx_file: &Path) -> Result<(), SwapError> {
    if tx.phase != TxPhase::Staging || !tx.is_valid() {
        return Err(SwapError::BeforeSwap(UpdateError::ArchiveInvalid));
    }
    tx.old_files = snapshot_old_files(&tx.install_dir, &tx.new_files)
        .map_err(|err| SwapError::BeforeSwap(io_update_error(&err)))?;
    if !tx
        .old_files
        .iter()
        .any(|r| r.path.eq_ignore_ascii_case("powertamer.exe"))
    {
        return Err(SwapError::BeforeSwap(UpdateError::FileError));
    }
    remove_dir_if_present(&tx.prev_dir)
        .map_err(|err| SwapError::BeforeSwap(io_update_error(&err)))?;
    fs::create_dir_all(&tx.prev_dir).map_err(|err| SwapError::BeforeSwap(io_update_error(&err)))?;

    tx.phase = TxPhase::BackingUp;
    save_tx(tx_file, tx).map_err(|err| SwapError::BeforeSwap(io_update_error(&err)))?;

    for old in &tx.old_files {
        let src = tx.install_dir.join(&old.path);
        let dst = tx.prev_dir.join(&old.path);
        if let Err(err) =
            ensure_cli_parent(&tx.prev_dir, &old.path).and_then(|()| rename_with_retry(&src, &dst))
        {
            return match rollback_to_prev(tx, tx_file) {
                Ok(()) => Err(SwapError::BeforeSwap(io_update_error(&err))),
                Err(rollback_err) => Err(SwapError::RollbackFailed(rollback_err)),
            };
        }
    }

    persist_or_rollback(tx, tx_file, TxPhase::Swapping)?;

    let payload = staged_payload_dir(&tx.staged_dir);
    let new_files = tx.new_files.clone();
    for file in &new_files {
        let src = payload.join(&file.path);
        let dst = tx.install_dir.join(&file.path);
        let placed = ensure_cli_parent(&tx.install_dir, &file.path)
            .map_err(|err| io_update_error(&err))
            .and_then(|()| move_file_verified(&src, &dst, file));
        if let Err(code) = placed {
            return match rollback_to_prev(tx, tx_file) {
                Ok(()) => Err(SwapError::RolledBack(code)),
                Err(rollback_err) => Err(SwapError::RollbackFailed(rollback_err)),
            };
        }
    }

    persist_or_rollback(tx, tx_file, TxPhase::Verifying)
}

// Once backups have moved, a failed phase write is only recoverable if the
// old set is verifiably restored. The durable earlier phase still allows retry.
fn persist_or_rollback(
    tx: &mut Transaction,
    tx_file: &Path,
    phase: TxPhase,
) -> Result<(), SwapError> {
    tx.phase = phase;
    if let Err(err) = save_tx(tx_file, tx) {
        return match rollback_to_prev(tx, tx_file) {
            Ok(()) => Err(SwapError::RolledBack(io_update_error(&err))),
            Err(rollback_err) => Err(SwapError::RollbackFailed(rollback_err)),
        };
    }
    Ok(())
}

/// Restores `tx.old_files` from `tx.prev_dir` back into `tx.install_dir`, removes newly added
/// files, and never overwrites `journal\`. Leaves `tx_file` in place if restoration cannot be
/// verified.
pub(crate) fn rollback_to_prev(tx: &mut Transaction, tx_file: &Path) -> io::Result<()> {
    tx.phase = TxPhase::RollingBack;
    let _ = save_tx(tx_file, tx);

    let old_set: HashSet<String> = tx
        .old_files
        .iter()
        .map(|f| f.path.to_ascii_lowercase())
        .collect();

    let mut first_error: Option<io::Error> = None;
    for new_file in &tx.new_files {
        if !old_set.contains(&new_file.path.to_ascii_lowercase())
            && let Err(err) = remove_file_if_present(&tx.install_dir.join(&new_file.path))
        {
            first_error.get_or_insert(err);
        }
    }

    for old in &tx.old_files {
        let dst = tx.install_dir.join(&old.path);
        if file_matches(&dst, old) {
            continue;
        }
        let bak = tx.prev_dir.join(&old.path);
        if !file_matches(&bak, old) {
            first_error.get_or_insert_with(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "backup file missing or checksum mismatch",
                )
            });
            continue;
        }
        let restored = ensure_cli_parent(&tx.install_dir, &old.path).and_then(|()| {
            remove_file_if_present(&dst)?;
            rename_with_retry(&bak, &dst)
        });
        if let Err(err) = restored {
            first_error.get_or_insert(err);
            continue;
        }
        if !file_matches(&dst, old) {
            first_error.get_or_insert_with(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "restored file checksum mismatch",
                )
            });
        }
    }

    if let Some(err) = first_error {
        return Err(err);
    }
    remove_empty_cli_dir_if_unused(&tx.install_dir, &tx.old_files);
    let _ = remove_dir_if_present(&tx.prev_dir);
    remove_file_if_present(tx_file)?;
    Ok(())
}

/// Completes cleanup after a committed update (`phase == Committed`).
#[allow(dead_code, reason = "Used by post-commit cleanup in milestone 2")]
pub(crate) fn cleanup_committed(tx: &Transaction, tx_file: &Path) {
    let _ = remove_dir_if_present(&tx.prev_dir);
    let _ = remove_dir_if_present(&tx.staged_dir);
    let _ = remove_file_if_present(tx_file);
}

/// Inspects `updates\update-tx.json` at ordinary startup (ADR 0009 §3 step 6) under `update.lock`.
///
/// Any incomplete swap phase is idempotently rolled back to verified `old_files` without touching
/// `journal\`. On rollback failure `update-tx.json` is left on disk and `Err(UpdateError::FileError)`
/// is returned so startup fails closed instead of running half-swapped binaries.
pub(crate) fn recover_incomplete_tx(
    data_dir: &Path,
    install_dir: &Path,
) -> Result<RecoveryOutcome, UpdateError> {
    let tx_file = tx_path(data_dir);
    let Some(mut tx) = load_tx(data_dir, install_dir).map_err(|_| UpdateError::FileError)? else {
        return Ok(RecoveryOutcome::None);
    };
    match tx.phase {
        TxPhase::Staging => {
            remove_file_if_present(&tx_file).map_err(|_| UpdateError::FileError)?;
            Ok(RecoveryOutcome::CleanedStaging)
        }
        TxPhase::Committed => {
            cleanup_committed(&tx, &tx_file);
            Ok(RecoveryOutcome::CleanedCommitted)
        }
        TxPhase::BackingUp | TxPhase::Swapping | TxPhase::Verifying | TxPhase::RollingBack => {
            let failed_version = tx.to_version.clone();
            rollback_to_prev(&mut tx, &tx_file).map_err(|err| io_update_error(&err))?;
            Ok(RecoveryOutcome::RolledBack { failed_version })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-updater-tx-{name}-{}-{unique}",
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

    fn rec(path: &str, bytes: &[u8]) -> FileRecord {
        FileRecord {
            path: path.into(),
            size_bytes: bytes.len() as u64,
            sha256: sha256::to_hex(&sha256::digest(bytes)),
        }
    }

    const OLD_CORE: &[u8] = b"old core v1";
    const OLD_UI: &[u8] = b"old ui v1";
    const NEW_CORE: &[u8] = b"new core v2";
    const NEW_UI: &[u8] = b"new ui v2";
    const NEW_CLI: &[u8] = b"new cli v2";

    fn setup(name: &str, with_new_cli: bool) -> (TempDir, PathBuf, Transaction, PathBuf) {
        let root = TempDir::new(name);
        let install = root.0.join("install");
        let data = root.0.join("data");
        let staged = data.join("updates").join("staged").join("0.2.0-dev.2");
        let payload = staged_payload_dir(&staged);
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(install.join("journal")).unwrap();
        fs::create_dir_all(install.join("config")).unwrap();
        fs::create_dir_all(&payload).unwrap();

        fs::write(install.join("powertamer.exe"), OLD_CORE).unwrap();
        fs::write(install.join("powertamer-ui.exe"), OLD_UI).unwrap();
        fs::write(install.join("uninstall.exe"), b"uninstaller").unwrap();
        fs::write(install.join("user-note.txt"), b"keep me").unwrap();
        fs::write(
            install.join("journal").join("session-1.json"),
            b"journal-keep",
        )
        .unwrap();
        fs::write(install.join("config").join("general.json"), b"config-keep").unwrap();

        fs::write(payload.join("powertamer.exe"), NEW_CORE).unwrap();
        fs::write(payload.join("powertamer-ui.exe"), NEW_UI).unwrap();
        let mut new_files = vec![
            rec("powertamer.exe", NEW_CORE),
            rec("powertamer-ui.exe", NEW_UI),
        ];
        if with_new_cli {
            fs::create_dir_all(payload.join("cli")).unwrap();
            fs::write(payload.join(CLI_PATH), NEW_CLI).unwrap();
            new_files.push(rec(CLI_PATH, NEW_CLI));
        }

        let tx_file = tx_path(&data);
        let tx = Transaction {
            schema_version: TX_SCHEMA_VERSION,
            tx_id: "tx-1".into(),
            channel: TxChannel::Dev,
            from_version: "0.2.0-dev.1".into(),
            from_label: "v0.2.0-dev.1".into(),
            to_version: "0.2.0-dev.2".into(),
            to_label: "v0.2.0-dev.2".into(),
            install_dir: install,
            staged_dir: staged,
            prev_dir: prev_dir(&data),
            supervisor_path: supervisor_exe_path(&data),
            config_backup_path: None,
            old_files: Vec::new(),
            new_files,
            phase: TxPhase::Staging,
            recovery_disposition: RecoveryDisposition::RollBack,
            keep_awake_handoff: false,
        };
        (root, data, tx, tx_file)
    }

    fn assert_untouched_non_program_files(install: &Path) {
        assert_eq!(
            fs::read(install.join("uninstall.exe")).unwrap(),
            b"uninstaller"
        );
        assert_eq!(fs::read(install.join("user-note.txt")).unwrap(), b"keep me");
        assert_eq!(
            fs::read(install.join("journal").join("session-1.json")).unwrap(),
            b"journal-keep"
        );
        assert_eq!(
            fs::read(install.join("config").join("general.json")).unwrap(),
            b"config-keep"
        );
    }

    #[test]
    fn nominal_swap_replaces_only_program_files_including_cli() {
        let (_root, _data, mut tx, tx_file) = setup("nominal", true);
        swap_in(&mut tx, &tx_file).unwrap();
        assert_eq!(tx.phase, TxPhase::Verifying);
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer.exe")).unwrap(),
            NEW_CORE
        );
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer-ui.exe")).unwrap(),
            NEW_UI
        );
        assert_eq!(fs::read(tx.install_dir.join(CLI_PATH)).unwrap(), NEW_CLI);
        assert_eq!(
            fs::read(tx.prev_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_eq!(
            fs::read(tx.prev_dir.join("powertamer-ui.exe")).unwrap(),
            OLD_UI
        );
        assert_untouched_non_program_files(&tx.install_dir);
    }

    #[cfg(windows)]
    #[test]
    fn locked_target_during_backup_restores_already_moved_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_root, _data, mut tx, tx_file) = setup("locked-backup", false);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(tx.install_dir.join("powertamer-ui.exe"))
            .unwrap();
        let err = swap_in(&mut tx, &tx_file).unwrap_err();
        assert!(matches!(err, SwapError::BeforeSwap(UpdateError::FileError)));
        drop(held);
        // The first binary (powertamer.exe) must have been moved back cleanly.
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer-ui.exe")).unwrap(),
            OLD_UI
        );
        assert!(!tx_file.exists());
        assert_untouched_non_program_files(&tx.install_dir);
    }

    #[test]
    fn corrupt_staged_file_during_swap_rolls_back_cleanly() {
        let (_root, _data, mut tx, tx_file) = setup("corrupt-swap", true);
        // Corrupt the staged CLI binary after manifest records were computed.
        fs::write(
            staged_payload_dir(&tx.staged_dir).join(CLI_PATH),
            b"corrupt!",
        )
        .unwrap();
        let err = swap_in(&mut tx, &tx_file).unwrap_err();
        assert!(matches!(
            err,
            SwapError::RolledBack(UpdateError::ChecksumMismatch)
        ));
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer-ui.exe")).unwrap(),
            OLD_UI
        );
        assert!(!tx.install_dir.join(CLI_PATH).exists());
        assert!(!tx.install_dir.join("cli").exists());
        assert!(!tx_file.exists());
        assert_untouched_non_program_files(&tx.install_dir);
    }

    #[test]
    fn recover_incomplete_tx_handles_every_phase() {
        // Staging -> cleaned up without touching install_dir.
        let (_r1, d1, tx1, f1) = setup("rec-staging", false);
        save_tx(&f1, &tx1).unwrap();
        assert_eq!(
            recover_incomplete_tx(&d1, &tx1.install_dir).unwrap(),
            RecoveryOutcome::CleanedStaging
        );
        assert!(!f1.exists());
        assert_eq!(
            fs::read(tx1.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );

        // Mid-BackingUp -> half in prev_dir, half still in install_dir.
        let (_r2, d2, mut tx2, f2) = setup("rec-backing-up", false);
        tx2.old_files = snapshot_old_files(&tx2.install_dir, &tx2.new_files).unwrap();
        tx2.phase = TxPhase::BackingUp;
        fs::create_dir_all(&tx2.prev_dir).unwrap();
        fs::rename(
            tx2.install_dir.join("powertamer.exe"),
            tx2.prev_dir.join("powertamer.exe"),
        )
        .unwrap();
        save_tx(&f2, &tx2).unwrap();
        assert_eq!(
            recover_incomplete_tx(&d2, &tx2.install_dir).unwrap(),
            RecoveryOutcome::RolledBack {
                failed_version: "0.2.0-dev.2".into()
            }
        );
        assert_eq!(
            fs::read(tx2.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_eq!(
            fs::read(tx2.install_dir.join("powertamer-ui.exe")).unwrap(),
            OLD_UI
        );
        assert_untouched_non_program_files(&tx2.install_dir);

        // Mid-Swapping -> one new placed, one missing, both old in prev_dir.
        let (_r3, d3, mut tx3, f3) = setup("rec-swapping", true);
        tx3.old_files = snapshot_old_files(&tx3.install_dir, &tx3.new_files).unwrap();
        tx3.phase = TxPhase::Swapping;
        fs::create_dir_all(&tx3.prev_dir).unwrap();
        fs::rename(
            tx3.install_dir.join("powertamer.exe"),
            tx3.prev_dir.join("powertamer.exe"),
        )
        .unwrap();
        fs::rename(
            tx3.install_dir.join("powertamer-ui.exe"),
            tx3.prev_dir.join("powertamer-ui.exe"),
        )
        .unwrap();
        fs::write(tx3.install_dir.join("powertamer.exe"), NEW_CORE).unwrap();
        fs::create_dir_all(tx3.install_dir.join("cli")).unwrap();
        fs::write(tx3.install_dir.join(CLI_PATH), NEW_CLI).unwrap();
        save_tx(&f3, &tx3).unwrap();
        assert_eq!(
            recover_incomplete_tx(&d3, &tx3.install_dir).unwrap(),
            RecoveryOutcome::RolledBack {
                failed_version: "0.2.0-dev.2".into()
            }
        );
        assert_eq!(
            fs::read(tx3.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_eq!(
            fs::read(tx3.install_dir.join("powertamer-ui.exe")).unwrap(),
            OLD_UI
        );
        assert!(!tx3.install_dir.join(CLI_PATH).exists());
        assert_untouched_non_program_files(&tx3.install_dir);

        // Verifying -> all new in install_dir, all old in prev_dir -> rolled back.
        let (_r4, d4, mut tx4, f4) = setup("rec-verifying", true);
        swap_in(&mut tx4, &f4).unwrap();
        assert_eq!(
            recover_incomplete_tx(&d4, &tx4.install_dir).unwrap(),
            RecoveryOutcome::RolledBack {
                failed_version: "0.2.0-dev.2".into()
            }
        );
        assert_eq!(
            fs::read(tx4.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_eq!(
            fs::read(tx4.install_dir.join("powertamer-ui.exe")).unwrap(),
            OLD_UI
        );
        assert!(!tx4.install_dir.join(CLI_PATH).exists());
        assert_untouched_non_program_files(&tx4.install_dir);

        // RollingBack -> finishes rolling back cleanly.
        let (_r5, d5, mut tx5, f5) = setup("rec-rolling-back", false);
        swap_in(&mut tx5, &f5).unwrap();
        tx5.phase = TxPhase::RollingBack;
        save_tx(&f5, &tx5).unwrap();
        assert_eq!(
            recover_incomplete_tx(&d5, &tx5.install_dir).unwrap(),
            RecoveryOutcome::RolledBack {
                failed_version: "0.2.0-dev.2".into()
            }
        );
        assert_eq!(
            fs::read(tx5.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        assert_untouched_non_program_files(&tx5.install_dir);

        // Committed -> cleans up prev/staged/tx_file and keeps new binaries.
        let (_r6, d6, mut tx6, f6) = setup("rec-committed", true);
        swap_in(&mut tx6, &f6).unwrap();
        tx6.phase = TxPhase::Committed;
        save_tx(&f6, &tx6).unwrap();
        assert_eq!(
            recover_incomplete_tx(&d6, &tx6.install_dir).unwrap(),
            RecoveryOutcome::CleanedCommitted
        );
        assert!(!f6.exists());
        assert!(!tx6.prev_dir.exists());
        assert!(!tx6.staged_dir.exists());
        assert_eq!(
            fs::read(tx6.install_dir.join("powertamer.exe")).unwrap(),
            NEW_CORE
        );
        assert_eq!(fs::read(tx6.install_dir.join(CLI_PATH)).unwrap(), NEW_CLI);
        assert_untouched_non_program_files(&tx6.install_dir);
    }

    #[test]
    fn failed_swapping_write_reports_a_failed_restore_and_keeps_the_record() {
        let (_root, data, mut tx, tx_file) = setup("failed-phase", false);
        tx.old_files = snapshot_old_files(&tx.install_dir, &tx.new_files).unwrap();
        tx.phase = TxPhase::BackingUp;
        save_tx(&tx_file, &tx).unwrap();
        fs::create_dir_all(&tx.prev_dir).unwrap();
        let core = "powertamer.exe";
        fs::rename(tx.install_dir.join(core), tx.prev_dir.join(core)).unwrap();
        fs::write(tx.prev_dir.join(core), b"damaged").unwrap();
        let blocked = temp_path_for(&tx_file);
        fs::create_dir(&blocked).unwrap();
        assert!(matches!(
            persist_or_rollback(&mut tx, &tx_file, TxPhase::Swapping),
            Err(SwapError::RollbackFailed(_))
        ));
        assert!(tx_file.exists());
        assert!(tx.prev_dir.join(core).exists());
        fs::remove_dir(blocked).unwrap();
        fs::write(tx.prev_dir.join(core), OLD_CORE).unwrap();
        assert!(matches!(
            recover_incomplete_tx(&data, &tx.install_dir).unwrap(),
            RecoveryOutcome::RolledBack { .. }
        ));
        assert_untouched_non_program_files(&tx.install_dir);
    }

    #[cfg(unix)]
    #[test]
    fn recovery_rejects_a_redirected_install_subdirectory() {
        let (_root, data, tx, tx_file) = setup("linked-cli", true);
        save_tx(&tx_file, &tx).unwrap();
        std::os::unix::fs::symlink(tx.install_dir.join("journal"), tx.install_dir.join("cli"))
            .unwrap();
        assert!(recover_incomplete_tx(&data, &tx.install_dir).is_err());
        assert!(tx_file.exists());
        assert_untouched_non_program_files(&tx.install_dir);
    }

    #[cfg(windows)]
    #[test]
    fn locked_new_cli_keeps_the_rollback_recoverable() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_root, data, mut tx, tx_file) = setup("locked-new-cli", true);
        swap_in(&mut tx, &tx_file).unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(tx.install_dir.join(CLI_PATH))
            .unwrap();
        assert!(rollback_to_prev(&mut tx, &tx_file).is_err());
        assert!(tx_file.exists());
        assert!(tx.prev_dir.exists());
        assert_eq!(
            fs::read(tx.install_dir.join("powertamer.exe")).unwrap(),
            OLD_CORE
        );
        drop(held);
        assert!(matches!(
            recover_incomplete_tx(&data, &tx.install_dir).unwrap(),
            RecoveryOutcome::RolledBack { .. }
        ));
        assert!(!tx_file.exists());
        assert!(!tx.install_dir.join(CLI_PATH).exists());
        assert_untouched_non_program_files(&tx.install_dir);
    }

    #[test]
    fn recovery_binds_paths_and_records_before_cleanup() {
        let (_root, data, mut tx, tx_file) = setup("wrong-root", true);
        swap_in(&mut tx, &tx_file).unwrap();
        tx.phase = TxPhase::Committed;
        let variants: [fn(&mut Transaction); 9] = [
            |t| t.prev_dir = t.install_dir.join("journal"),
            |t| t.install_dir = t.install_dir.join("config"),
            |t| t.staged_dir = t.install_dir.join("journal"),
            |t| t.supervisor_path = t.install_dir.join("uninstall.exe"),
            |t| t.config_backup_path = Some(t.install_dir.join("user-note.txt")),
            |t| t.old_files.clear(),
            |t| t.new_files.push(rec("uninstall.exe", b"bad")),
            |t| t.old_files.push(rec("user-note.txt", b"bad")),
            |t| t.recovery_disposition = RecoveryDisposition::ContinueCommit,
        ];
        for forge in variants {
            let mut forged = tx.clone();
            forge(&mut forged);
            fs::write(&tx_file, serde_json::to_vec(&forged).unwrap()).unwrap();
            assert!(recover_incomplete_tx(&data, &tx.install_dir).is_err());
            assert!(tx_file.exists());
            assert!(tx.prev_dir.exists());
            assert_untouched_non_program_files(&tx.install_dir);
        }
    }

    #[test]
    fn supervisor_must_match_pre_swap_core_even_when_installed_core_is_missing() {
        let (_root, data, mut tx, tx_file) = setup("supervisor", false);
        swap_in(&mut tx, &tx_file).unwrap();
        fs::remove_file(tx.install_dir.join("powertamer.exe")).unwrap();
        let loaded = load_tx(&data, &tx.install_dir).unwrap().unwrap();
        assert!(!verified_supervisor(&loaded));
        fs::create_dir_all(supervisor_dir(&data)).unwrap();
        fs::write(&tx.supervisor_path, NEW_CORE).unwrap();
        assert!(!verified_supervisor(&loaded));
        fs::write(&tx.supervisor_path, OLD_CORE).unwrap();
        assert!(verified_supervisor(&loaded));
    }

    #[test]
    fn tx_is_valid_rejects_unsafe_tx_id_characters() {
        let (_root, _data, mut tx, _file) = setup("bad-tx-id", false);
        assert!(tx.is_valid());
        for bad in ["tx id", "tx\"id", "tx\\id", "tx\0id", "tx\nid"] {
            tx.tx_id = bad.into();
            assert!(!tx.is_valid(), "expected tx_id {bad:?} to be rejected");
        }
    }
}
