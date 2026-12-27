//! Ordinary and candidate startup under update.lock (ADR 0009 §3).
use super::{
    install,
    install_env::{self, HkcuUninstallRegistry},
    lock::{LockError, UpdateLease, UpdateLock},
    manifest::UpdateError,
    sha256,
    tx::{self, Transaction, TxChannel, TxPhase},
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

/// The shared `update.lock` lease of an installed mock core, or of the launcher that starts one
/// (ADR 0028 §4, ADR 0038 §2). `Ok(None)` when `exe` is not in the registered install folder.
///
/// An `update-tx.json` left by an interrupted swap refuses it like a swap in progress: a mock must
/// not run from a half-replaced folder, nor hold the lock the real core needs to repair it at its
/// next start (ADR 0009 §3 step 6). A mock never repairs it itself.
#[cfg(powertamer_mock)]
pub(crate) fn acquire_installed_shared() -> Result<Option<UpdateLease>, LockError> {
    let exe = std::env::current_exe().map_err(io_error)?;
    let data = crate::paths::default_data_dir().map_err(|_| LockError::Io { code: 0 })?;
    acquire_installed_shared_at(&exe, &data, &HkcuUninstallRegistry)
}

#[cfg(powertamer_mock)]
fn io_error(err: std::io::Error) -> LockError {
    LockError::Io {
        code: err
            .raw_os_error()
            .and_then(|code| u32::try_from(code).ok())
            .unwrap_or(0),
    }
}

#[cfg(powertamer_mock)]
fn acquire_installed_shared_at(
    exe: &Path,
    data: &Path,
    registry: &dyn install_env::UninstallRegistry,
) -> Result<Option<UpdateLease>, LockError> {
    let Some(root) = install_env::registered_folder_of(exe, registry) else {
        return Ok(None);
    };
    // A junction at `updates\` or `update.lock` would put the lock somewhere nobody else looks.
    tx::check_under_root(data, &super::lock::update_lock_path(data)).map_err(io_error)?;
    let lease = UpdateLock::open(data).acquire_shared()?;
    if tx::tx_path(data).try_exists().map_err(io_error)? && may_hold_a_swap(&root, data) {
        return Err(LockError::Held);
    }
    Ok(Some(lease))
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
    let Ok(exe) = std::env::current_exe() else {
        return Ok(None);
    };
    let Some(root) = install_env::registered_folder_of(&exe, &HkcuUninstallRegistry) else {
        return Ok(None);
    };
    if !is_current(&root.join("powertamer.exe")) {
        return Ok(None);
    }
    enter_installed(&data, &root, may_hold_a_swap(&root, &data)).map(Some)
}

/// Whether a transaction left in `updates\` may be about this install folder. Only a proven other
/// volume rules that out, since a swap is a rename (ADR 0034 §1).
fn may_hold_a_swap(root: &Path, data: &Path) -> bool {
    install_env::is_on_updates_volume(root, data).unwrap_or(true)
}

/// Takes the shared lease of an installed core, after repairing an interrupted swap.
///
/// An install on another volume than `updates\` holds the lock like any other (ADR 0034 §1). With
/// `may_hold_a_swap` false, a transaction left there belongs to another install folder, so it is
/// neither repaired nor a reason not to start.
fn enter_installed(
    data: &Path,
    root: &Path,
    may_hold_a_swap: bool,
) -> Result<UpdateLease, ExitCode> {
    let lock = UpdateLock::open(data);
    if !may_hold_a_swap {
        return lock.acquire_shared().map_err(exit);
    }
    let mut retries_left = 3u32;
    loop {
        let shared = lock.acquire_shared().map_err(exit)?;
        if !tx::tx_path(data)
            .try_exists()
            .map_err(|_| ExitCode::FAILURE)?
        {
            cleanup_stale_supervisor(data, root);
            return Ok(shared);
        }
        drop(shared);
        match lock.acquire_exclusive() {
            Ok(exclusive) => {
                if let Some(record) = tx::load_tx(data, root).map_err(|_| ExitCode::FAILURE)? {
                    match record.phase {
                        TxPhase::Committed | TxPhase::Staging => {
                            tx::recover_incomplete_tx(data, root).map_err(|_| ExitCode::FAILURE)?;
                            if record.phase == TxPhase::Staging
                                && record.channel == TxChannel::Local
                            {
                                install::update_state_after_source_swap_failure(
                                    data,
                                    &record,
                                    UpdateError::FileError,
                                    Some("interrupted_before_swap"),
                                );
                            }
                        }
                        _ => {
                            if !tx::verified_supervisor(&record)
                                || install_env::other_session_active(root)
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
                if tx::tx_path(data)
                    .try_exists()
                    .map_err(|_| ExitCode::FAILURE)?
                {
                    return Err(ExitCode::FAILURE);
                }
                cleanup_stale_supervisor(data, root);
                return Ok(shared);
            }
            Err(LockError::Held) if retries_left > 0 => {
                retries_left -= 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => return Err(exit(err)),
        }
    }
}

#[cfg(all(test, powertamer_mock))]
mod tests {
    use super::*;
    use std::io;

    struct FixedRegistry(Option<PathBuf>);

    impl install_env::UninstallRegistry for FixedRegistry {
        fn read_install_location(&self) -> io::Result<Option<String>> {
            Ok(self.0.as_ref().map(|dir| format!("\"{}\"", dir.display())))
        }

        fn read_display_version(&self) -> io::Result<Option<String>> {
            panic!("a mock never reads the displayed version")
        }

        fn write_display_version(&self, _display_version: &str) -> io::Result<()> {
            panic!("a mock never writes the uninstall entry")
        }
    }

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let id = powertamer_contracts::windows_pipe::new_instance_id().unwrap();
            let root = std::env::temp_dir().join(format!("powertamer-mock-lease-{id}"));
            for dir in ["app", "elsewhere", "data"] {
                std::fs::create_dir_all(root.join(dir)).unwrap();
            }
            Self { root }
        }

        fn data(&self) -> PathBuf {
            self.root.join("data")
        }

        fn acquire(&self, folder: &str) -> Result<Option<UpdateLease>, LockError> {
            acquire_installed_shared_at(
                &self.root.join(folder).join("powertamer.exe"),
                &self.data(),
                &FixedRegistry(Some(self.root.join("app"))),
            )
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn an_installed_mock_blocks_a_swap_until_it_ends() {
        let fixture = Fixture::new();
        let lease = fixture.acquire("app").unwrap().expect("installed");
        let lock = UpdateLock::open(&fixture.data());
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        assert!(lock.acquire_shared().is_ok());
        drop(lease);
        assert!(lock.acquire_exclusive().is_ok());
    }

    #[test]
    fn a_swap_in_progress_refuses_an_installed_mock() {
        let fixture = Fixture::new();
        let lock = UpdateLock::open(&fixture.data());
        let swap = lock.acquire_exclusive().unwrap();
        assert_eq!(fixture.acquire("app").err(), Some(LockError::Held));
        // A copy outside the install folder is not affected (ADR 0029 §4).
        assert!(fixture.acquire("elsewhere").unwrap().is_none());
        drop(swap);
        assert!(fixture.acquire("app").unwrap().is_some());
    }

    #[test]
    fn an_interrupted_swap_refuses_an_installed_mock_and_leaves_its_repair_possible() {
        let fixture = Fixture::new();
        let record = tx::tx_path(&fixture.data());
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        std::fs::write(&record, b"{}").unwrap();
        assert_eq!(fixture.acquire("app").err(), Some(LockError::Held));
        // The refused mock keeps nothing, so the real core can take the lock and repair.
        let lock = UpdateLock::open(&fixture.data());
        assert!(lock.acquire_exclusive().is_ok());
        assert_eq!(std::fs::read(&record).unwrap(), b"{}");
    }

    #[test]
    fn a_core_on_another_volume_holds_the_lock_and_leaves_a_foreign_transaction() {
        let fixture = Fixture::new();
        let data = fixture.data();
        let app = fixture.root.join("app");
        let lock = UpdateLock::open(&data);
        let record = tx::tx_path(&data);
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        std::fs::write(&record, b"{}").unwrap();

        // On the same volume, it must not run over a swap it cannot read.
        assert!(enter_installed(&data, &app, true).is_err());
        let lease = enter_installed(&data, &app, false).unwrap();
        assert_eq!(lock.acquire_exclusive().err(), Some(LockError::Held));
        assert_eq!(std::fs::read(&record).unwrap(), b"{}");
        drop(lease);

        let installer = lock.acquire_exclusive().unwrap();
        assert!(enter_installed(&data, &app, false).is_err());
        drop(installer);
        std::fs::remove_file(&record).unwrap();
        assert!(enter_installed(&data, &app, true).is_ok());
    }

    #[test]
    fn a_volume_that_cannot_be_read_never_hides_an_interrupted_swap() {
        let fixture = Fixture::new();
        let app = fixture.root.join("app");
        assert!(may_hold_a_swap(&app, &fixture.data()));
        // Nothing to compare with yet, as at a first start: treated like the same volume.
        let missing = fixture.root.join("missing");
        assert!(install_env::is_on_updates_volume(&app, &missing).is_err());
        assert!(may_hold_a_swap(&app, &missing));
    }

    #[test]
    fn a_build_that_is_not_installed_creates_no_lock() {
        let fixture = Fixture::new();
        assert!(fixture.acquire("elsewhere").unwrap().is_none());
        let exe = fixture.root.join("app").join("powertamer.exe");
        assert!(
            acquire_installed_shared_at(&exe, &fixture.data(), &FixedRegistry(None))
                .unwrap()
                .is_none()
        );
        assert!(!fixture.data().join("updates").exists());
    }

    #[test]
    fn an_unusable_lock_path_refuses_an_installed_mock() {
        let fixture = Fixture::new();
        // `updates` is a file, so `updates\update.lock` can be neither created nor opened.
        std::fs::write(fixture.data().join("updates"), b"").unwrap();
        assert!(matches!(fixture.acquire("app"), Err(LockError::Io { .. })));
    }

    #[test]
    fn a_junction_in_place_of_updates_refuses_an_installed_mock() {
        let fixture = Fixture::new();
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(fixture.data().join("updates"))
            .arg(fixture.root.join("elsewhere"))
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        assert!(matches!(fixture.acquire("app"), Err(LockError::Io { .. })));
        assert!(!fixture.root.join("elsewhere").join("update.lock").exists());
        std::fs::remove_dir(fixture.data().join("updates")).unwrap();
    }
}

#[cfg(test)]
mod source_recovery_tests {
    use super::*;
    use crate::updater::{
        store,
        tx::{RecoveryDisposition, TxChannel, TxPhase},
    };

    #[test]
    fn staging_local_recovery_records_failed_source_install_result() {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root =
            std::env::temp_dir().join(format!("pt-startup-src-rec-{}-{id}", std::process::id()));
        let data = root.join("data");
        let app = root.join("app");
        let digest = "b".repeat(64);
        let stage_dir = tx::source_stage_dir(&data, &digest);
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&stage_dir).unwrap();
        let new_core = b"new-core";
        std::fs::write(app.join("powertamer.exe"), b"old-core").unwrap();
        std::fs::write(stage_dir.join("powertamer.exe"), new_core).unwrap();

        store::save(&store::state_path(&data), &store::PersistedState::default()).unwrap();
        let record = Transaction {
            schema_version: tx::TX_SCHEMA_VERSION,
            tx_id: "src-interrupted".into(),
            channel: TxChannel::Local,
            from_channel: Some("local".into()),
            from_version: "0.1.0-local".into(),
            from_label: "v0.1.0-local".into(),
            to_version: "0.1.0-local".into(),
            to_label: "v0.1.0-local".into(),
            package_digest: Some(digest.clone()),
            to_commit: Some("1111111111111111111111111111111111111111".into()),
            source_digest: Some("a".repeat(64)),
            install_dir: app.clone(),
            staged_dir: stage_dir.clone(),
            prev_dir: tx::prev_dir(&data),
            supervisor_path: tx::supervisor_exe_path(&data),
            config_backup_path: None,
            old_files: Vec::new(),
            new_files: vec![tx::FileRecord {
                path: "powertamer.exe".into(),
                size_bytes: new_core.len() as u64,
                sha256: sha256::to_hex(&sha256::digest(new_core)),
            }],
            phase: TxPhase::Staging,
            recovery_disposition: RecoveryDisposition::RollBack,
            keep_awake_handoff: false,
        };
        tx::save_tx(&tx::tx_path(&data), &record).unwrap();

        let lease = enter_installed(&data, &app, true).expect("recovery should succeed");
        drop(lease);

        assert!(!tx::tx_path(&data).exists());
        assert!(!stage_dir.exists());
        let state = store::load(&store::state_path(&data)).unwrap();
        let last = state.last_source_install.as_ref().unwrap();
        assert_eq!(last.outcome, "failed");
        assert_eq!(last.error_code.as_deref(), Some("update_file_error"));
        assert_eq!(last.reason.as_deref(), Some("interrupted_before_swap"));
        assert_eq!(last.package_digest.as_deref(), Some(digest.as_str()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
