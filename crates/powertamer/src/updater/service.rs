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
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::watch;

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
        let _lease = UpdateLock::open(&data)
            .begin_mutation(&data)
            .map_err(|e| e.code())?;
        let saved = store::load(&store::state_path(&data)).map_err(|_| "update_file_error")?;
        Ok(Self {
            resident,
            channel,
            data,
            root,
            running: SemVer::parse(build_info::semver()).ok_or("non_release_build")?,
            floor: SemVer::parse(env!("CARGO_PKG_VERSION")).ok_or("non_release_build")?,
            state: UpdaterState::new(saved.last_checked_at_utc.clone()),
            saved,
            offer: None,
            blocked: Vec::new(),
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
        self.state
            .context(None, &installed, previous.as_ref(), &self.blocked)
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
        let lock = UpdateLock::open(&self.data);
        if request != Request::Install {
            let mut transport = WinHttpTransport::new().map_err(|_| UpdateError::NetworkError)?;
            self.check(&lock, &mut transport, TRUSTED_KEYS)?;
        }
        if self.state.phase() == Phase::Available
            && (request == Request::Install || machine::downloads_without_asking(mode))
        {
            let mut transport = WinHttpTransport::new().map_err(|_| UpdateError::NetworkError)?;
            let verified = self.offer.as_ref().ok_or(UpdateError::InProgress)?;
            let mut view = self.context();
            stage::run_stage(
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
            )?;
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
                            supported_ceilings: (1, 1),
                            confirmed_channel_switch: false,
                            confirmed_downgrade: false,
                            trusted_keys: TRUSTED_KEYS,
                        },
                    },
                )
                .map_err(|r| {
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
                supported_ceilings: (1, 1),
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

type Completion = (Worker, Option<UpdateError>);
pub(crate) struct Service {
    worker: Option<Worker>,
    busy: bool,
    pub(crate) view: Value,
    pub(crate) events: watch::Receiver<Value>,
    progress: watch::Sender<Value>,
    done: tokio::sync::mpsc::UnboundedSender<Completion>,
    pub(crate) finished: Option<tokio::sync::mpsc::UnboundedReceiver<Completion>>,
}
impl Service {
    pub(crate) fn new(resident: Arc<Resident>) -> Self {
        let (worker, view) = match Worker::open(resident) {
            Ok(w) => {
                let view = w.context();
                (Some(w), view)
            }
            Err(reason) => {
                let mut v = crate::section_settings::running_updates_context();
                v["unavailable_reason"] = json!(reason);
                (None, v)
            }
        };
        let (progress, events) = watch::channel(view.clone());
        let (done, finished) = tokio::sync::mpsc::unbounded_channel();
        Self {
            worker,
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
    pub(crate) fn complete(&mut self, worker: Worker, error: Option<UpdateError>) {
        self.view = worker.context();
        if let Some(error) = error
            && worker.state.phase() != Phase::Staged
        {
            self.view["phase"] = json!("error");
            self.view["error_code"] = json!(error.code());
            self.view["target"] = Value::Null;
            self.view["progress"] = Value::Null;
        }
        self.worker = Some(worker);
        self.busy = false;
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
}
