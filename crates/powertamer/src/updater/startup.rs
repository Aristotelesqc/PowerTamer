//! Ordinary and candidate startup under update.lock (ADR 0009 §3).
use super::{
    install,
    install_env::{self, HkcuUninstallRegistry},
    lock::{LockError, UpdateLease, UpdateLock},
    sha256,
    tx::{self, Transaction, TxPhase},
};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

pub(super) fn registered_root(data: &Path) -> Option<PathBuf> {
    install_env::resolve_registered_install_dir(data, &HkcuUninstallRegistry)
}

pub(super) fn is_current(expected: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    matches!(
        (install_env::final_path(&exe), install_env::final_path(expected)),
        (Ok(a), Ok(b))
            if install_env::normalize_for_compare(&a) == install_env::normalize_for_compare(&b)
    )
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
            sha256::file_size_and_sha256(&tx::join_rel(root, &file.path))
                .is_ok_and(|(size, hash)| size == file.size_bytes && hash == file.sha256)
        })
}

pub(super) fn cleanup_stale_supervisor(data: &Path, install: &Path) {
    // A normal launch without a transaction never calls load_tx. Apply the
    // same junction checks before removing even a single stale file.
    if tx::validate_roots(data, install).is_err() {
        return;
    }
    let _ = std::fs::remove_file(tx::supervisor_exe_path(data));
    let _ = std::fs::remove_dir(tx::supervisor_dir(data));
}

fn exit(error: LockError) -> ExitCode {
    match error {
        LockError::Held => ExitCode::SUCCESS,
        LockError::Io { .. } => ExitCode::FAILURE,
    }
}

pub(crate) fn enter(
    args: &crate::UpdateStartup,
    uses_default_dirs: bool,
) -> Result<Option<UpdateLease>, ExitCode> {
    if let Some(id) = &args.verify_tx_id {
        if !uses_default_dirs {
            return Err(ExitCode::FAILURE);
        }
        let data = crate::paths::default_data_dir().map_err(|_| ExitCode::FAILURE)?;
        let lock = UpdateLock::open(&data);
        if !matches!(lock.acquire_shared(), Err(LockError::Held))
            || candidate(&data, id, TxPhase::Verifying).is_none()
        {
            return Err(ExitCode::FAILURE);
        }
        return Ok(None);
    }
    // Custom config, journal or log paths do not isolate installed binaries.
    // Portable binaries are excluded by the registered image comparison below.
    let data = crate::paths::default_data_dir().map_err(|_| ExitCode::FAILURE)?;
    let Some(root) = registered_root(&data) else {
        return Ok(None);
    };
    if !is_current(&root.join("powertamer.exe")) {
        return Ok(None);
    }
    let lock = UpdateLock::open(&data);
    let mut retries_left = 3u32;
    loop {
        let shared = lock.acquire_shared().map_err(exit)?;
        if !tx::tx_path(&data)
            .try_exists()
            .map_err(|_| ExitCode::FAILURE)?
        {
            cleanup_stale_supervisor(&data, &root);
            return Ok(Some(shared));
        }
        drop(shared);
        match lock.acquire_exclusive() {
            Ok(exclusive) => {
                if let Some(record) = tx::load_tx(&data, &root).map_err(|_| ExitCode::FAILURE)? {
                    match record.phase {
                        TxPhase::Committed | TxPhase::Staging => {
                            tx::recover_incomplete_tx(&data, &root)
                                .map_err(|_| ExitCode::FAILURE)?;
                        }
                        _ => {
                            if !tx::verified_supervisor(&record)
                                || install_env::other_session_active(&root)
                            {
                                return Err(ExitCode::FAILURE);
                            }
                            install::spawn_recovery(&record, &exclusive)
                                .map_err(|_| ExitCode::FAILURE)?;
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
                cleanup_stale_supervisor(&data, &root);
                return Ok(Some(shared));
            }
            Err(LockError::Held) if retries_left > 0 => {
                retries_left -= 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => return Err(exit(err)),
        }
    }
}
