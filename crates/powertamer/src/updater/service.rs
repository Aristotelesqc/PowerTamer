//! Resident update worker. The section server owns the displayed snapshot. All filesystem,
//! registry, HTTP and admission work stays off the request loop.
use super::{
    check::{self, CheckInputs, TRUSTED_KEYS, VerifiedManifest},
    handoff::Resident,
    install::{InstallPolicy, PrepareInputs},
    install_env::{self, HkcuUninstallRegistry, InstallEligibility},
    lock::UpdateLock,
    machine::{self, BuildRef, Phase, UpdaterState},
    manifest::{Channel, UpdateError, UpdateMode},
    net::{RELEASES, Transport},
    schemas,
    semver::SemVer,
    stage,
    store::{self, PersistedState},
    winhttp::WinHttpTransport,
};
use crate::{
    build_info,
    clock::{Clock, SystemClock},
};
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::watch;

/// Baseline `main` release version that confirmed `Dev -> Stable` returns may move to
/// (ADR 0009 §3, #355). Kept explicit instead of `CARGO_PKG_VERSION`, which tracks the next
/// development version on `dev` rather than the latest stable baseline.
pub(crate) const STABLE_BASE_FLOOR: &str = "0.1.0";

pub(crate) fn mode(value: Option<&Value>) -> UpdateMode {
    match value.and_then(Value::as_str) {
        Some("automatic") => UpdateMode::Automatic,
        Some("manual") => UpdateMode::Manual,
        _ => UpdateMode::Ask,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    Startup,
    Check,
    Install,
}

fn permits(mode: UpdateMode, request: Request, configured: bool) -> bool {
    configured && (request != Request::Startup || machine::checks_in_background(mode))
}

fn scan_staged_build(
    data_dir: &Path,
    inputs: stage::VerifyStagedInputs<'_>,
    verify: impl FnOnce(
        &Path,
        &str,
        stage::VerifyStagedInputs<'_>,
    ) -> Result<VerifiedManifest, UpdateError>,
) -> Option<BuildRef> {
    let dir = stage::staged_dir(data_dir);
    let entries: Vec<_> = match fs::read_dir(&dir) {
        Ok(read_dir) => read_dir.collect::<Result<Vec<_>, _>>().ok()?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(_) => return None,
    };
    if entries.len() != 1 {
        return None;
    }
    let entry = &entries[0];
    let meta = fs::symlink_metadata(entry.path()).ok()?;
    if stage::is_symlink_or_reparse(&meta) || !meta.file_type().is_dir() {
        return None;
    }
    let version = entry.file_name().into_string().ok()?;
    SemVer::parse(&version)?;
    let verified = verify(data_dir, &version, inputs).ok()?;
    Some(check::build_ref(&verified.manifest))
}

pub(crate) struct Worker {
    resident: Arc<Resident>,
    channel: Channel,
    data: PathBuf,
    root: PathBuf,
    running: SemVer,
    floor: SemVer,
    state: UpdaterState,
    saved: PersistedState,
    offer: Option<Box<VerifiedManifest>>,
    blocked: Vec<machine::Gate>,
    /// Why the last install was refused, while its build stays staged (ADR 0036 §2).
    refusal: Option<UpdateError>,
}

impl Worker {
    fn open(resident: Arc<Resident>) -> Result<Self, &'static str> {
        let channel = match build_info::channel() {
            "dev" => Channel::Dev,
            "stable" => Channel::Stable,
            _ => return Err("non_release_build"),
        };
        if !resident.installed_default() {
            return Err("not_installed");
        }
        if TRUSTED_KEYS.is_empty() {
            return Err("update_unconfigured");
        }
        let data = crate::paths::default_data_dir().map_err(|_| "not_installed")?;
        let exe = std::env::current_exe().map_err(|_| "not_installed")?;
        let root = match install_env::check_eligibility(
            build_info::channel(),
            &exe,
            &data,
            &HkcuUninstallRegistry,
        ) {
            InstallEligibility::Eligible(path) => path,
            InstallEligibility::Unavailable(reason) => return Err(reason),
        };
        let running = SemVer::parse(build_info::semver()).ok_or("non_release_build")?;
        let floor = SemVer::parse(STABLE_BASE_FLOOR).ok_or("non_release_build")?;
        let rolled_back = resident.rolled_back();
        Self::open_with_state(
            resident,
            channel,
            data,
            root,
            running,
            floor,
            rolled_back,
            TRUSTED_KEYS,
            stage::verify_staged,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn open_with_state(
        resident: Arc<Resident>,
        channel: Channel,
        data: PathBuf,
        root: PathBuf,
        running: SemVer,
        floor: SemVer,
        rolled_back: bool,
        trusted_keys: &[&str],
        verify: impl FnOnce(
            &Path,
            &str,
            stage::VerifyStagedInputs<'_>,
        ) -> Result<VerifiedManifest, UpdateError>,
    ) -> Result<Self, &'static str> {
        let _lease = UpdateLock::open(&data)
            .begin_mutation(&data)
            .map_err(|e| e.code())?;
        let saved = store::load(&store::state_path(&data)).map_err(|_| "update_file_error")?;
        let (state, blocked) = if rolled_back {
            (
                UpdaterState::after_rollback(saved.last_checked_at_utc.clone()),
                Vec::new(),
            )
        } else {
            // Data that cannot be read now only hides the staged build until the next check.
            let staged = schemas::on_disk(&data).ok().and_then(|on_disk_schemas| {
                let verify_inputs = stage::VerifyStagedInputs {
                    channel,
                    running: &running,
                    state: saved.channel(channel),
                    stable_base_floor: &floor,
                    on_disk_schemas,
                    confirmed_channel_switch: false,
                    confirmed_downgrade: false,
                    trusted_keys,
                };
                scan_staged_build(&data, verify_inputs, verify)
            });
            match staged {
                Some(build) => (
                    UpdaterState::restored_staged(build, saved.last_checked_at_utc.clone()),
                    machine::blocked_by(resident.gates()),
                ),
                None => (
                    UpdaterState::new(saved.last_checked_at_utc.clone()),
                    Vec::new(),
                ),
            }
        };
        Ok(Self {
            resident,
            channel,
            data,
            root,
            running,
            floor,
            state,
            saved,
            offer: None,
            blocked,
            refusal: None,
        })
    }

    fn context(&self) -> Value {
        let installed = BuildRef {
            version: build_info::semver().into(),
            label: build_info::label().into(),
            channel: build_info::channel().into(),
        };
        let previous = self.saved.previous.as_ref().map(|b| BuildRef {
            version: b.version.clone(),
            label: b.label.clone(),
            channel: b.channel.clone(),
        });
        let mut context = self
            .state
            .context(None, &installed, previous.as_ref(), &self.blocked);
        context["refusal_code"] = json!(self.refusal.map(UpdateError::code));
        context
    }

    /// Re-exposes a retained staged build after a failed replacement (ADR 0036 §1).
    pub(crate) fn clear(&mut self) -> bool {
        if self.state.phase() == Phase::Error
            && self.state.has_retained()
            && self.state.clear().is_ok()
        {
            self.offer = None;
            self.blocked = machine::blocked_by(self.resident.gates());
            true
        } else {
            false
        }
    }

    fn run(
        &mut self,
        request: Request,
        mode: UpdateMode,
        publish: &watch::Sender<Value>,
    ) -> Result<(), UpdateError> {
        if !permits(mode, request, !TRUSTED_KEYS.is_empty()) {
            return Ok(());
        }
        self.refusal = None;
        let lock = UpdateLock::open(&self.data);
        if request != Request::Install {
            let mut transport = match WinHttpTransport::new() {
                Ok(t) => t,
                Err(_) => {
                    self.offer = None;
                    self.state.record_error(UpdateError::NetworkError);
                    return Err(UpdateError::NetworkError);
                }
            };
            if let Err(err) = self.check(&lock, &mut transport, TRUSTED_KEYS) {
                self.offer = None;
                self.state.record_error(err);
                return Err(err);
            }
        }
        if self.state.phase() == Phase::Available
            && (request == Request::Install || machine::downloads_without_asking(mode))
        {
            let mut transport = match WinHttpTransport::new() {
                Ok(t) => t,
                Err(_) => {
                    self.offer = None;
                    self.state.record_error(UpdateError::NetworkError);
                    return Err(UpdateError::NetworkError);
                }
            };
            let Some(verified) = self.offer.as_ref() else {
                self.state.record_error(UpdateError::InProgress);
                return Err(UpdateError::InProgress);
            };
            let mut view = self.context();
            if let Err(err) = stage::run_stage(
                &lock,
                &mut self.state,
                &mut transport,
                &RELEASES,
                verified,
                &self.data,
                &mut self.saved,
                &mut |state| {
                    view["phase"] = json!(state.phase().as_str());
                    let build = check::build_ref(&verified.manifest);
                    view["progress"] = state.context(None, &build, None, &[])["progress"].take();
                    publish.send_replace(view.clone());
                },
            ) {
                self.offer = None;
                self.state.record_error(err);
                return Err(err);
            }
            self.offer = None;
        }
        self.blocked.clear();
        if self.state.phase() == Phase::Staged {
            self.blocked = machine::blocked_by(self.resident.gates());
        }
        if self.state.phase() == Phase::Staged && self.resident.can_handoff() {
            let gates = self.resident.gates();
            let policy = if request == Request::Install {
                InstallPolicy::UserConfirmed
            } else if machine::installs_without_asking(mode, &machine::blocked_by(gates))
                && self
                    .state
                    .target()
                    .is_some_and(|b| Some(&b.version) != self.saved.failed_auto_version.as_ref())
            {
                InstallPolicy::Automatic
            } else {
                return Ok(());
            };
            let exe = std::env::current_exe().map_err(|_| UpdateError::FileError)?;
            let on_disk_schemas = match schemas::on_disk(&self.data) {
                Ok(on_disk_schemas) => on_disk_schemas,
                Err(error) => {
                    self.refusal = reported_refusal(policy, error);
                    return Err(error);
                }
            };
            let id = format!("{}-{}", std::process::id(), SystemClock::new().now_utc_ms());
            self.resident
                .install(
                    &self.state,
                    PrepareInputs {
                        policy,
                        gates,
                        failed_auto_version: self.saved.failed_auto_version.as_deref(),
                        current_exe: &exe,
                        install_dir: &self.root,
                        data_dir: &self.data,
                        from_version: build_info::semver(),
                        from_label: build_info::label(),
                        tx_id: &id,
                        verify_inputs: stage::VerifyStagedInputs {
                            channel: self.channel,
                            running: &self.running,
                            state: self.saved.channel(self.channel),
                            stable_base_floor: &self.floor,
                            on_disk_schemas,
                            confirmed_channel_switch: false,
                            confirmed_downgrade: false,
                            trusted_keys: TRUSTED_KEYS,
                        },
                    },
                )
                .map_err(|r| {
                    self.refusal = reported_refusal(policy, r.error);
                    self.blocked = r.blocked_by;
                    r.error
                })?;
        }
        Ok(())
    }

    fn check(
        &mut self,
        lock: &UpdateLock,
        transport: &mut dyn Transport,
        keys: &[&str],
    ) -> Result<(), UpdateError> {
        let path = store::state_path(&self.data);
        let before = {
            let _lease = lock.begin_mutation(&self.data)?;
            store::load(&path).map_err(|_| UpdateError::FileError)?
        };
        let on_disk_schemas = schemas::on_disk(&self.data)?;
        let mut next = self.state.clone();
        let outcome = check::run_check(
            lock,
            &mut next,
            transport,
            &RELEASES,
            CheckInputs {
                channel: self.channel,
                running: &self.running,
                state: before.channel(self.channel),
                stable_base_floor: &self.floor,
                on_disk_schemas,
                confirmed_channel_switch: false,
                trusted_keys: keys,
            },
            || {
                let now = SystemClock::new().now_utc_rfc3339();
                format!("{}Z", &now[..19])
            },
        );
        let verified = match outcome {
            Ok(v) => v,
            Err(e) => {
                self.state = next;
                self.offer = None;
                return Err(e);
            }
        };
        let _lease = lock.begin_mutation(&self.data)?;
        let mut current = store::load(&path).map_err(|_| UpdateError::FileError)?;
        if current != before {
            return Err(UpdateError::InProgress);
        }
        current.last_checked_at_utc = next.last_checked_at_utc().map(str::to_owned);
        store::save(&path, &current).map_err(|_| UpdateError::FileError)?;
        self.saved = current;
        self.state = next;
        self.offer = verified;
        Ok(())
    }
}

/// The refusals worth showing: any answer to a confirmed install, and a mock that holds back an
/// Automatic one, since only the user can close it. Other Automatic refusals answer no request.
fn reported_refusal(policy: InstallPolicy, error: UpdateError) -> Option<UpdateError> {
    (policy == InstallPolicy::UserConfirmed || error == UpdateError::MockRunning).then_some(error)
}

type Completion = (Worker, Option<UpdateError>);
pub(crate) struct Service {
    pending: Option<Arc<Resident>>,
    worker: Option<Worker>,
    busy: bool,
    pub(crate) view: Value,
    pub(crate) events: watch::Receiver<Value>,
    progress: watch::Sender<Value>,
    done: tokio::sync::mpsc::UnboundedSender<Completion>,
    pub(crate) finished: Option<tokio::sync::mpsc::UnboundedReceiver<Completion>>,
}
impl Service {
    /// Creates an inert updater service that touches no lock, state file or network until
    /// [`Service::activate`] runs after `--update-verify` commits and the shared `update.lock`
    /// lease is held.
    pub(crate) fn deferred(resident: Arc<Resident>) -> Self {
        let mut view = crate::section_settings::running_updates_context();
        view["unavailable_reason"] = json!("update_in_progress");
        let (progress, events) = watch::channel(view.clone());
        let (done, finished) = tokio::sync::mpsc::unbounded_channel();
        Self {
            pending: Some(resident),
            worker: None,
            busy: false,
            view,
            events,
            progress,
            done,
            finished: Some(finished),
        }
    }

    pub(crate) fn is_deferred(&self) -> bool {
        self.pending.is_some()
    }

    /// Activates a deferred service by opening its worker. Safe to call after commit; calling it
    /// again is a no-op.
    pub(crate) fn activate(&mut self) {
        let Some(resident) = self.pending.take() else {
            return;
        };
        let (worker, view) = Self::open_with(resident, Worker::open);
        self.worker = worker;
        self.view = view;
    }

    fn activate_with(
        &mut self,
        opener: impl FnOnce(Arc<Resident>) -> Result<Worker, &'static str>,
    ) {
        let Some(resident) = self.pending.take() else {
            return;
        };
        let (worker, view) = Self::open_with(resident, opener);
        self.worker = worker;
        self.view = view;
    }

    fn open_with(
        resident: Arc<Resident>,
        opener: impl FnOnce(Arc<Resident>) -> Result<Worker, &'static str>,
    ) -> (Option<Worker>, Value) {
        match opener(resident) {
            Ok(w) => {
                let view = w.context();
                (Some(w), view)
            }
            Err(reason) => {
                let mut v = crate::section_settings::running_updates_context();
                v["unavailable_reason"] = json!(reason);
                (None, v)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test_idle(data: PathBuf) -> Self {
        let worker = Worker {
            resident: Resident::isolated(),
            channel: Channel::Stable,
            root: data.clone(),
            data,
            running: SemVer::parse("0.2.0").unwrap(),
            floor: SemVer::parse(STABLE_BASE_FLOOR).unwrap(),
            state: UpdaterState::default(),
            saved: PersistedState::default(),
            offer: None,
            blocked: Vec::new(),
            refusal: None,
        };
        let view = worker.context();
        let (progress, events) = watch::channel(view.clone());
        let (done, finished) = tokio::sync::mpsc::unbounded_channel();
        Self {
            pending: None,
            worker: Some(worker),
            busy: false,
            view,
            events,
            progress,
            done,
            finished: Some(finished),
        }
    }

    pub(crate) fn reason(&self, id: &str) -> Option<&str> {
        if let Some(r) = self.view["unavailable_reason"].as_str() {
            return Some(r);
        }
        if self.busy {
            return Some("update_in_progress");
        }
        match id {
            "updates.check_now" | "updates.set_mode" => None,
            "updates.install_and_restart" => match self.worker.as_ref() {
                Some(w) if !w.resident.can_handoff() => Some("module_unimplemented"),
                Some(w) if matches!(w.state.phase(), Phase::Available | Phase::Staged) => None,
                _ => Some("update_not_staged"),
            },
            _ => Some("module_unimplemented"),
        }
    }
    pub(crate) fn start(&mut self, request: Request, mode: UpdateMode) {
        if !permits(mode, request, self.worker.is_some()) {
            return;
        }
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        self.busy = true;
        self.view["refusal_code"] = Value::Null;
        if request != Request::Install {
            self.view["phase"] = json!("checking");
            for k in ["progress", "error_code", "target"] {
                self.view[k] = Value::Null;
            }
        }
        let progress = self.progress.clone();
        let done = self.done.clone();
        tokio::task::spawn_blocking(move || {
            let error = worker.run(request, mode, &progress).err();
            let _ = done.send((worker, error));
        });
    }
    pub(crate) fn complete(&mut self, worker: Worker, _error: Option<UpdateError>) {
        // Always derive `self.view` strictly from `worker.context()` so actions and displayed state
        // never diverge.
        self.view = worker.context();
        self.worker = Some(worker);
        self.busy = false;
    }
    #[allow(
        dead_code,
        reason = "Used to re-expose a retained staged build after a failed replacement"
    )]
    pub(crate) fn clear(&mut self) -> bool {
        if self.busy {
            return false;
        }
        let Some(worker) = self.worker.as_mut() else {
            return false;
        };
        if worker.clear() {
            self.view = worker.context();
            true
        } else {
            false
        }
    }
    pub(crate) fn progress(&mut self, view: Value) {
        if self.busy {
            self.view = view
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_checks_a_signed_fixture_and_keeps_the_last_success_on_failure() {
        let data = std::env::temp_dir().join(format!(
            "pt-service-{}-{}",
            std::process::id(),
            SystemClock::new().now_utc_ms()
        ));
        std::fs::create_dir(&data).unwrap();
        let lock = UpdateLock::open(&data);
        let mut worker = Worker {
            resident: Resident::isolated(),
            channel: Channel::Stable,
            data: data.clone(),
            root: data.clone(),
            running: SemVer::parse("0.2.0").unwrap(),
            floor: SemVer::parse("0.1.0").unwrap(),
            state: UpdaterState::default(),
            saved: PersistedState::default(),
            offer: None,
            blocked: vec![],
            refusal: None,
        };
        let (mut transport, key) = check::tests::signed_fixture();
        worker.check(&lock, &mut transport, &[key]).unwrap();
        assert_eq!(worker.state.phase(), Phase::Available);
        let saved = store::load(&store::state_path(&data)).unwrap();
        assert!(saved.last_checked_at_utc.is_some());
        assert_eq!(
            worker.check(&lock, &mut transport, &[]),
            Err(UpdateError::SignatureInvalid)
        );
        assert_eq!(saved, store::load(&store::state_path(&data)).unwrap());
        assert!(worker.offer.is_none());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_refused_install_reports_its_reason_and_keeps_the_build() {
        use UpdateError::{InProgress, MockRunning};
        let (user, automatic) = (InstallPolicy::UserConfirmed, InstallPolicy::Automatic);
        assert_eq!(reported_refusal(user, MockRunning), Some(MockRunning));
        assert_eq!(reported_refusal(user, InProgress), Some(InProgress));
        assert_eq!(reported_refusal(automatic, MockRunning), Some(MockRunning));
        assert_eq!(reported_refusal(automatic, InProgress), None);

        let data = temp_dir("refusal");
        let mut service = Service::for_test_idle(data.clone());
        assert!(service.view["refusal_code"].is_null());
        let mut worker = service.worker.take().unwrap();
        let build = BuildRef {
            version: "0.3.0".into(),
            label: "v0.3.0".into(),
            channel: "stable".into(),
        };
        worker.state = UpdaterState::restored_staged(build, None);
        worker.refusal = Some(MockRunning);
        service.complete(worker, Some(MockRunning));
        assert_eq!(service.view["phase"], "staged");
        assert_eq!(service.view["refusal_code"], "update_mock_running");
        assert!(service.view["error_code"].is_null());
        assert_eq!(service.view["target"]["version"], "0.3.0");
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn manual_and_unconfigured_never_start_background_work() {
        for m in [UpdateMode::Automatic, UpdateMode::Ask, UpdateMode::Manual] {
            assert!(!permits(m, Request::Startup, false));
            assert!(!permits(m, Request::Check, false));
            assert!(permits(m, Request::Check, true));
            assert_eq!(permits(m, Request::Startup, true), m != UpdateMode::Manual);
        }
        assert_eq!(mode(None), UpdateMode::Ask);
        assert_eq!(mode(Some(&json!("manual"))), UpdateMode::Manual);
    }

    fn temp_dir(label: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let data = std::env::temp_dir().join(format!(
            "pt-service-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&data).unwrap();
        data
    }

    #[cfg(windows)]
    #[test]
    fn deferred_service_stays_inert_under_exclusive_lock_and_opens_after_release() {
        let data = temp_dir("deferred");
        let lock = UpdateLock::open(&data);
        let exclusive = lock.acquire_exclusive().unwrap();

        let mut service = Service::deferred(Resident::isolated());
        assert!(service.is_deferred());
        assert_eq!(service.view["unavailable_reason"], "update_in_progress");
        assert_eq!(
            service.reason("updates.check_now"),
            Some("update_in_progress")
        );
        assert!(!store::state_path(&data).exists());
        assert!(!store::updates_dir(&data).join("staging.lock").exists());

        // Calling start while deferred is a no-op and never poisons the service.
        service.start(Request::Startup, UpdateMode::Automatic);
        assert!(service.is_deferred());

        // Release exclusive lock, then activate -> Worker opens cleanly.
        drop(exclusive);
        let open_data = data.clone();
        service.activate_with(move |resident| {
            Worker::open_with_state(
                resident,
                Channel::Stable,
                open_data.clone(),
                open_data,
                SemVer::parse("0.2.0").unwrap(),
                SemVer::parse(STABLE_BASE_FLOOR).unwrap(),
                false,
                &[],
                stage::verify_staged,
            )
        });
        assert!(!service.is_deferred());
        assert!(service.worker.is_some());
        assert!(service.view["unavailable_reason"].is_null());
        assert_eq!(service.view["phase"], "idle");
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn open_with_state_honors_rollback_and_restores_only_single_verified_staged_build() {
        use super::super::manifest::{Archive, File, Manifest, SchemaCeilings};

        let data = temp_dir("restore");
        let staged_root = stage::staged_dir(&data);
        let v030 = stage::staged_build_dir(&data, "0.3.0");
        fs::create_dir_all(&v030).unwrap();

        let fake_verified = || {
            VerifiedManifest {
            manifest: Manifest {
                schema_version: 1,
                channel: Channel::Stable,
                arch: "x64".into(),
                version: "0.3.0".into(),
                label: "v0.3.0".into(),
                published_at_utc: "2026-12-21T00:00:00Z".into(),
                archive: Archive {
                    filename: "powertamer-0.3.0-windows-x64.zip".into(),
                    url: "https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/powertamer-0.3.0-windows-x64.zip".into(),
                    size_bytes: 10,
                    sha256: "a".repeat(64),
                },
                files: vec![File {
                    path: "powertamer.exe".into(),
                    size_bytes: 5,
                    sha256: "a".repeat(64),
                }],
                min_supported_upgrade_from: "0.1.0".into(),
                elevated_helper_protocol_version: 1,
                schema_ceilings: SchemaCeilings {
                    config: 1,
                    journal: 1,
                },
                capabilities: Vec::new(),
            },
            raw_json: Vec::new(),
            signature: String::new(),
        }
        };

        // rolled_back == true enters Error(RollbackTriggered) even with a staged folder present.
        let rolled = Worker::open_with_state(
            Resident::isolated(),
            Channel::Stable,
            data.clone(),
            data.clone(),
            SemVer::parse("0.2.0").unwrap(),
            SemVer::parse(STABLE_BASE_FLOOR).unwrap(),
            true,
            &[],
            |_, _, _| Ok(fake_verified()),
        )
        .unwrap();
        assert_eq!(rolled.state.phase(), Phase::Error);
        assert_eq!(rolled.context()["error_code"], "update_rollback_triggered");

        // Single valid SemVer subdir passing verify restores Phase::Staged with blocked_by.
        let restored = Worker::open_with_state(
            Resident::isolated(),
            Channel::Stable,
            data.clone(),
            data.clone(),
            SemVer::parse("0.2.0").unwrap(),
            SemVer::parse(STABLE_BASE_FLOOR).unwrap(),
            false,
            &[],
            |_, version, _| {
                assert_eq!(version, "0.3.0");
                Ok(fake_verified())
            },
        )
        .unwrap();
        assert_eq!(restored.state.phase(), Phase::Staged);
        assert_eq!(restored.state.target().unwrap().version, "0.3.0");
        assert!(!restored.blocked.is_empty());

        // Real stage::verify_staged rejects an unverified folder with the signed_fixture key.
        let (_, key) = check::tests::signed_fixture();
        let unverified = Worker::open_with_state(
            Resident::isolated(),
            Channel::Stable,
            data.clone(),
            data.clone(),
            SemVer::parse("0.2.0").unwrap(),
            SemVer::parse(STABLE_BASE_FLOOR).unwrap(),
            false,
            &[key],
            stage::verify_staged,
        )
        .unwrap();
        assert_eq!(unverified.state.phase(), Phase::Idle);

        // Multiple entries stay Phase::Idle even if verifier would accept.
        fs::create_dir_all(staged_root.join("0.4.0")).unwrap();
        let multiple = Worker::open_with_state(
            Resident::isolated(),
            Channel::Stable,
            data.clone(),
            data.clone(),
            SemVer::parse("0.2.0").unwrap(),
            SemVer::parse(STABLE_BASE_FLOOR).unwrap(),
            false,
            &[],
            |_, _, _| panic!("must not verify when multiple entries exist"),
        )
        .unwrap();
        assert_eq!(multiple.state.phase(), Phase::Idle);
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn complete_derives_view_from_worker_state_and_clear_restores_retained() {
        let data = temp_dir("complete");
        let mut service = Service::for_test_idle(data.clone());
        let mut worker = service.worker.take().unwrap();
        let lock = UpdateLock::open(&data);
        let (mut transport, key) = check::tests::signed_fixture();
        worker.check(&lock, &mut transport, &[key]).unwrap();
        assert_eq!(worker.state.phase(), Phase::Available);

        // Simulate failure before begin_download (e.g. concurrent state.json drift).
        worker.offer = None;
        worker.state.record_error(UpdateError::InProgress);
        service.complete(worker, Some(UpdateError::InProgress));
        assert_eq!(service.view["phase"], "error");
        assert_eq!(service.view["error_code"], "update_in_progress");
        assert!(service.view["target"].is_null());
        assert_eq!(
            service.reason("updates.install_and_restart"),
            Some("module_unimplemented")
        );

        // Simulate a failed replacement leaving a retained staged build.
        let mut worker = service.worker.take().unwrap();
        worker.state = UpdaterState::restored_staged(
            BuildRef {
                version: "0.2.5".into(),
                label: "v0.2.5".into(),
                channel: "stable".into(),
            },
            None,
        );
        worker.state.begin_check().unwrap();
        worker
            .state
            .finish_check(
                machine::CheckOutcome::Available(BuildRef {
                    version: "0.3.0".into(),
                    label: "v0.3.0".into(),
                    channel: "stable".into(),
                }),
                "2026-12-21T00:00:00Z".into(),
            )
            .unwrap();
        worker.state.begin_download(10).unwrap();
        worker.state.fail(UpdateError::NetworkError).unwrap();
        assert_eq!(worker.state.phase(), Phase::Error);
        assert!(worker.state.has_retained());
        service.complete(worker, Some(UpdateError::NetworkError));
        assert_eq!(service.view["phase"], "error");

        // clear() re-exposes the retained staged build (ADR 0036 §1).
        assert!(service.clear());
        assert_eq!(service.view["phase"], "staged");
        assert_eq!(service.view["target"]["version"], "0.2.5");
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn stable_base_floor_allows_dev_to_stable_return_to_0_1_0() {
        use super::super::manifest::{
            self, Archive, Decision, File, Manifest, SchemaCeilings, State,
        };

        let manifest = Manifest {
            schema_version: 1,
            channel: Channel::Stable,
            arch: "x64".into(),
            version: "0.1.0".into(),
            label: "v0.1.0".into(),
            published_at_utc: "2026-12-21T00:00:00Z".into(),
            archive: Archive {
                filename: "powertamer-0.1.0-windows-x64.zip".into(),
                url: "https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.1.0/powertamer-0.1.0-windows-x64.zip".into(),
                size_bytes: 10,
                sha256: "a".repeat(64),
            },
            files: vec![File {
                path: "powertamer.exe".into(),
                size_bytes: 5,
                sha256: "a".repeat(64),
            }],
            min_supported_upgrade_from: "0.1.0".into(),
            elevated_helper_protocol_version: 1,
            schema_ceilings: SchemaCeilings {
                config: 1,
                journal: 1,
            },
            capabilities: Vec::new(),
        };
        let running = SemVer::parse("0.2.0-dev.1+abcdef0").unwrap();
        let floor = SemVer::parse(STABLE_BASE_FLOOR).unwrap();
        assert_eq!(
            manifest::decide(&manifest, &running, &State::default(), &floor, (1, 1), true,),
            Ok(Decision::Available)
        );
    }
}
