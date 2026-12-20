//! Ordinary and candidate startup under update.lock (ADR 0009 §3).
use super::{
    install,
    install_env::{self, HkcuUninstallRegistry, InstallEligibility, UninstallRegistry},
    lock::{LockError, UpdateLease, UpdateLock},
    sha256,
    tx::{self, Transaction, TxPhase},
};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

pub(super) fn registered_root(data: &Path) -> Option<PathBuf> {
    let recorded = HkcuUninstallRegistry.read_install_location().ok()??;
    let path = Path::new(install_env::strip_wrapping_quotes(&recorded));
    if !path.is_absolute() {
        return None;
    }
    match install_env::check_install_folder(
        &path.join("powertamer.exe"),
        data,
        &HkcuUninstallRegistry,
    ) {
        InstallEligibility::Eligible(dir) => Some(dir),
        _ => None,
    }
}

pub(super) fn is_current(expected: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    matches!((install_env::final_path(&exe),install_env::final_path(expected)),(Ok(a),Ok(b)) if a==b)
}

fn candidate(data: &Path, id: &str, phase: TxPhase) -> Option<Transaction> {
    let root = registered_root(data)?;
    let record = tx::load_tx(data, &root).ok()??;
    if !is_current(&root.join("powertamer.exe"))
        || !matches_candidate(&record, id, phase, crate::build_info::semver())
    {
        return None;
    }
    Some(record)
}

pub(super) fn matches_candidate(
    record: &Transaction,
    id: &str,
    phase: TxPhase,
    version: &str,
) -> bool {
    let root = &record.install_dir;
    record.phase == phase
        && record.tx_id == id
        && record.to_version == version
        && record.new_files.iter().all(|file| {
            sha256::file_size_and_sha256(&root.join(&file.path))
                .is_ok_and(|(size, hash)| size == file.size_bytes && hash == file.sha256)
        })
}

// A supervisor crash or failed commit also unlocks the file. Require positive
// durable evidence before authorizing any mutation, even if the lock is free.
pub(crate) fn confirm_commit(data: &Path, id: &str) -> bool {
    let Some(record) = candidate(data, id, TxPhase::Committed) else {
        return false;
    };
    tx::cleanup_committed(&record, &tx::tx_path(data));
    true
}

fn exit(error: LockError) -> ExitCode {
    match error {
        LockError::Held => ExitCode::SUCCESS,
        LockError::Io { .. } => ExitCode::FAILURE,
    }
}

pub(crate) fn enter(args: &crate::UpdateStartup) -> Result<Option<UpdateLease>, ExitCode> {
    let data = crate::paths::default_data_dir().map_err(|_| ExitCode::FAILURE)?;
    let lock = UpdateLock::open(&data);
    if let Some(id) = &args.verify_tx_id {
        if !matches!(lock.acquire_shared(), Err(LockError::Held))
            || candidate(&data, id, TxPhase::Verifying).is_none()
        {
            return Err(ExitCode::FAILURE);
        }
        return Ok(None);
    }
    let shared = lock.acquire_shared().map_err(exit)?;
    if !tx::tx_path(&data)
        .try_exists()
        .map_err(|_| ExitCode::FAILURE)?
    {
        return Ok(Some(shared));
    }
    drop(shared);
    let exclusive = lock.acquire_exclusive().map_err(exit)?;
    let root = registered_root(&data).ok_or(ExitCode::FAILURE)?;
    if !is_current(&root.join("powertamer.exe")) {
        return Err(ExitCode::FAILURE);
    }
    if let Some(record) = tx::load_tx(&data, &root).map_err(|_| ExitCode::FAILURE)? {
        match record.phase {
            TxPhase::Committed | TxPhase::Staging => {
                tx::recover_incomplete_tx(&data, &root).map_err(|_| ExitCode::FAILURE)?;
            }
            _ => {
                if !tx::verified_supervisor(&record) || install_env::other_session_active(&root) {
                    return Err(ExitCode::FAILURE);
                }
                install::spawn_recovery(&record, &exclusive).map_err(|_| ExitCode::FAILURE)?;
                return Err(ExitCode::SUCCESS);
            }
        }
    }
    drop(exclusive);
    let shared = lock.acquire_shared().map_err(exit)?;
    if tx::tx_path(&data)
        .try_exists()
        .map_err(|_| ExitCode::FAILURE)?
    {
        return Err(ExitCode::FAILURE);
    }
    Ok(Some(shared))
}
