//! The resident pipe's published state and asynchronous config boundary.

mod config;
#[cfg(test)]
pub(super) mod tests;

use super::*;
use crate::events::{DisplayState, Observation, PowerSource, UnknownSource, UserPresence};
use crate::i18n::LocalePreference;
use crate::keep_awake::{Evidence, Freshness, ObservedContext, PowerFailure, SavedSetting};
use crate::lighting::config::LightingConfig;
use crate::lighting::runtime::{LightingLink, Status as LightingStatus};
use crate::log::{FieldValue, Logger};
use crate::monitors::facts::MonitorFacts;
use crate::monitors::identity::{DiscoverySnapshot, MonitorDetails};
use crate::platform::keep_awake::SectionRefresh;
use crate::section_settings::*;
use crate::updater::{
    handoff::Resident,
    service::{self, Service},
};
use config::{SaveError, Values, WRITABLE};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot, watch};

pub(crate) use config::Config;
#[cfg(test)]
pub(crate) use config::SECTION_SCHEMA_VERSION;

type Window = Arc<dyn SectionWindow>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ApplyOutcome {
    Completed(Result<(), PowerFailure>),
    NotApplied(&'static str),
    Uncertain(&'static str),
}

pub(crate) trait SectionWindow: Send + Sync {
    // The config permit serializes admission with other local writers.
    fn available(&self) -> bool;
    fn apply(&self, enabled: bool) -> ApplyOutcome;
    fn locale_changed(&self, preference: LocalePreference);
    fn quitting(&self) -> bool {
        false
    }
    fn updating_draining(&self) -> bool {
        false
    }
    fn quit_allowed(&self) -> Result<(), &'static str> {
        Err("module_unimplemented")
    }
    fn request_quit(
        &self,
        _params: crate::quit::QuitParams,
    ) -> Result<crate::quit::PipeQuitTicket, crate::quit::QuitRefusal> {
        Err(crate::quit::QuitRefusal::PostFailed)
    }
}

pub(crate) struct TraySave {
    pub enabled: bool,
    pub permit: OwnedSemaphorePermit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeepAwakeObservation {
    pub active: Option<bool>,
    pub session_enabled: Option<bool>,
    pub failure: Option<PowerFailure>,
    pub reason_failure: Option<PowerFailure>,
    pub write_generation: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Observations {
    pub locked: Option<bool>,
    pub console_connected: Option<bool>,
    pub remote_connected: Option<bool>,
    pub logged_on: Option<bool>,
    pub display_state: Option<DisplayState>,
    pub power_source: Option<PowerSource>,
    pub user_presence: Option<UserPresence>,
    pub suspended: Option<bool>,
    pub keep_awake: KeepAwakeObservation,
    /// Latest monitor discovery result. `None` until the first discovery runs.
    pub monitors: Option<MonitorsObservation>,
}

/// Monitor topology as last discovered by the monitor worker pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MonitorsObservation {
    /// The snapshot and the display-only details of each of its monitors, in the same order.
    Observed(DiscoverySnapshot, Vec<MonitorDetails>),
    /// Win32 error code of the failed enumeration.
    Failed(u32),
}

impl MonitorsObservation {
    /// When `previous` observed the same topology, keeps what it knew and this observation has not
    /// read again yet: every detail except the facts a display change can alter while there are
    /// none, then the facts of a WMI answer still to come.
    pub(crate) fn keep_details_of(&mut self, previous: Option<&Self>) {
        let (Self::Observed(snapshot, details), Some(Self::Observed(old, old_details))) =
            (self, previous)
        else {
            return;
        };
        if snapshot != old {
            return;
        }
        for (detail, old) in details.iter_mut().zip(old_details) {
            if let Some((facts, old)) = detail.facts.as_mut().zip(old.facts.as_ref()) {
                facts.keep_wmi_of(old);
            }
        }
        if details.is_empty() {
            *details = old_details
                .iter()
                .cloned()
                .map(|detail| MonitorDetails {
                    facts: detail.facts.map(MonitorFacts::without_live_state),
                    ..detail
                })
                .collect();
        }
    }

    pub(crate) fn from_result(
        result: Result<(&DiscoverySnapshot, &[MonitorDetails]), u32>,
    ) -> Self {
        match result {
            Ok((snapshot, details)) => Self::Observed(snapshot.clone(), details.to_vec()),
            Err(code) => Self::Failed(code),
        }
    }
}

/// Read-only `monitors.observed_context`: the discovered monitors and the displays whose physical
/// mapping is ambiguous. Lists are `null` until a discovery succeeds.
pub(crate) fn monitors_context(
    observation: Option<&MonitorsObservation>,
) -> serde_json::Map<String, Value> {
    object(match observation {
        None => json!({"discovery": "pending", "discovery_error": null,
            "monitors": null, "ambiguous_displays": null}),
        Some(MonitorsObservation::Failed(code)) => json!({"discovery": "failed",
            "discovery_error": code, "monitors": null, "ambiguous_displays": null}),
        Some(MonitorsObservation::Observed(snapshot, details)) => json!({
            "discovery": "observed",
            "discovery_error": null,
            "monitors": snapshot.monitors.iter().enumerate().map(|(index, monitor)| {
                let detail = details.get(index).cloned().unwrap_or_default();
                let physical_size = detail.physical_size_mm();
                let facts = detail.facts.as_ref();
                json!({
                    "resource_id": monitor.resource_id,
                    "display_name": monitor.display_name,
                    "edid_model_id": monitor.edid_model_id,
                    "physical_monitor_count": monitor.physical_monitor_count,
                    "monitor_name": detail.monitor_name.as_deref().or_else(|| {
                        Some(facts?.name.as_ref()?.value.as_str())
                    }),
                    "adapter_name": detail.adapter_name,
                    "desktop_mode": detail.desktop_mode.map(|mode| json!({
                        "x": mode.x, "y": mode.y, "width": mode.width, "height": mode.height,
                        "refresh_hz": mode.refresh_hz, "rotation": mode.rotation,
                    })),
                    "physical_size_mm": physical_size.map(|size| json!({
                        "width": size.width, "height": size.height,
                    })),
                    "facts": facts.map(MonitorFacts::to_contract),
                })
            }).collect::<Vec<_>>(),
            "ambiguous_displays": snapshot.ambiguous.iter().map(|display| json!({
                "display_name": display.display_name,
                "physical_monitor_count": display.physical_monitor_count,
                "reason": display.reason,
            })).collect::<Vec<_>>(),
        }),
    })
}

impl Observations {
    pub(crate) fn record(&mut self, observation: Observation) {
        match observation {
            Observation::SessionLock { .. } => self.locked = Some(true),
            Observation::SessionUnlock { .. } => self.locked = Some(false),
            Observation::ConsoleConnect { .. } => self.console_connected = Some(true),
            Observation::ConsoleDisconnect { .. } => self.console_connected = Some(false),
            Observation::RemoteConnect { .. } => self.remote_connected = Some(true),
            Observation::RemoteDisconnect { .. } => self.remote_connected = Some(false),
            Observation::SessionLogon { .. } => self.logged_on = Some(true),
            Observation::SessionLogoff { .. } => {
                self.logged_on = Some(false);
                self.locked = None;
                self.user_presence = None;
            }
            Observation::DisplayState(display) => self.display_state = Some(display),
            Observation::PowerSource(source) => self.power_source = Some(source),
            Observation::UserPresence(presence) => self.user_presence = Some(presence),
            Observation::Suspend | Observation::ResumeSystem | Observation::ResumeAutomatic => {
                self.suspended = Some(matches!(observation, Observation::Suspend));
                self.display_state = None;
                self.user_presence = None;
            }
            Observation::Unknown {
                source: UnknownSource::ConsoleDisplayState,
                ..
            } => self.display_state = None,
            Observation::Unknown {
                source: UnknownSource::PowerSource,
                ..
            } => self.power_source = None,
            Observation::Unknown {
                source: UnknownSource::UserPresence,
                ..
            } => self.user_presence = None,
            _ => {}
        }
    }

    fn context(&self) -> serde_json::Map<String, Value> {
        object(json!({
            "presence": self.user_presence.map_or("unknown", UserPresence::as_str),
            "input_origin": "unknown_origin",
            "display_state": self.display_state.map_or("unknown", DisplayState::as_str),
            "power_source": self.power_source.map_or("unknown", PowerSource::as_str),
            "session_locked": self.locked,
            "console_connected": self.console_connected,
            "remote_connected": self.remote_connected,
            "session_logged_on": self.logged_on,
            "suspended": self.suspended,
            "energy_saver": null, "active_scheme": null,
            "away_inhibitors": null, "cpu_metrics": null, "external_owners": null,
            "pdh_sampler_state": "unavailable", "sampling_suspended": true,
        }))
    }
}

fn object(value: Value) -> serde_json::Map<String, Value> {
    match value {
        Value::Object(object) => object,
        _ => unreachable!("static object literal"),
    }
}

pub(crate) struct Pipe {
    stop: Option<oneshot::Sender<bool>>,
    stopping: Arc<AtomicBool>,
    ui_clients: UiClients,
    thread: std::thread::JoinHandle<()>,
    pub tray_saved: mpsc::UnboundedSender<TraySave>,
}

impl Pipe {
    pub(crate) fn ui_client_pids(&self) -> Vec<u32> {
        self.ui_clients
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|&(_, pid)| pid)
            .collect()
    }
    #[allow(clippy::too_many_arguments)] // one handle per core service the pipe exposes
    pub(crate) fn start(
        session: Option<u32>,
        config: Option<Arc<Config>>,
        observations: watch::Receiver<Observations>,
        competitors: watch::Receiver<Option<ObservedContext>>,
        refresh: Option<SectionRefresh>,
        window: Window,
        lighting: Option<oneshot::Receiver<Option<LightingLink>>>,
        updater_activate: Option<oneshot::Receiver<()>>,
        logger: Arc<Logger>,
        resident: Arc<Resident>,
    ) -> io::Result<Self> {
        Self::start_named(
            (windows_pipe::pipe_name(session), session),
            config,
            observations,
            competitors,
            refresh,
            window,
            lighting,
            updater_activate,
            Some(resident),
            logger,
        )
    }

    #[allow(clippy::too_many_arguments)] // see `start`
    fn start_named(
        (name, session): (String, Option<u32>),
        config: Option<Arc<Config>>,
        observations: watch::Receiver<Observations>,
        competitors: watch::Receiver<Option<ObservedContext>>,
        refresh: Option<SectionRefresh>,
        window: Window,
        lighting: Option<oneshot::Receiver<Option<LightingLink>>>,
        updater_activate: Option<oneshot::Receiver<()>>,
        resident: Option<Arc<Resident>>,
        logger: Arc<Logger>,
    ) -> io::Result<Self> {
        let (stop, stopped) = oneshot::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stopping = stopping.clone();
        let ui_clients: UiClients = Arc::default();
        let worker_ui_clients = Arc::clone(&ui_clients);
        let (tray_saved, tray_updates) = mpsc::unbounded_channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _entered = runtime.enter();
            windows_pipe::listen(&name, true)?
        };
        let thread = std::thread::Builder::new()
            .name("section-pipe".into())
            .spawn(move || {
                let service_logger = Arc::clone(&logger);
                let (result, ending_session) = runtime.block_on(async {
                    match race(
                        async move {
                            // Bind the listener for readiness but never dispatch requests
                            // before the supervisor has durably committed the verified build.
                            let lighting = match lighting {
                                Some(ready) => {
                                    ready.await.map_err(|_| io::ErrorKind::Interrupted)?
                                }
                                None => None,
                            };
                            let store = tokio::task::spawn_blocking(move || {
                                let mut store =
                                    RealStore::new(config, observations, refresh, window);
                                store.stopping = worker_stopping;
                                store.lighting = lighting;
                                store.updater = resident.map(|resident| {
                                    Service::deferred_with_logger(resident, Some(service_logger))
                                });
                                store
                            })
                            .await?;
                            let server = Arc::new(Mutex::new(Server::new(store)));
                            serve_resident(
                                &name,
                                session,
                                listener,
                                server,
                                competitors,
                                tray_updates,
                                worker_ui_clients,
                                updater_activate,
                            )
                            .await
                        },
                        stopped,
                    )
                    .await
                    {
                        First::Left(result) => (result, false),
                        First::Right(ending) => (Ok(()), ending.unwrap_or(true)),
                    }
                });
                // Drop listener tasks on shutdown. A dispatched filesystem operation owns
                // its lease and may outlive the bounded ordinary drain.
                if ending_session {
                    runtime.shutdown_background();
                } else {
                    runtime.shutdown_timeout(Duration::from_millis(
                        crate::workers::END_SESSION_BUDGET_MS,
                    ));
                }
                if let Err(error) = result {
                    logger.error(
                        "section_pipe_failed",
                        &[(
                            "os_error",
                            FieldValue::I64(i64::from(error.raw_os_error().unwrap_or(-1))),
                        )],
                    );
                }
            })?;
        Ok(Self {
            stop: Some(stop),
            stopping,
            ui_clients,
            thread,
            tray_saved,
        })
    }

    pub(crate) fn begin_shutdown(&mut self, ending_session: bool) {
        self.stopping.store(true, Ordering::Release);
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(ending_session);
        }
    }

    pub(crate) fn stop(mut self, ending_session: bool) {
        self.begin_shutdown(ending_session);
        if !ending_session {
            let _ = self.thread.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn serve_resident(
    name: &str,
    session: Option<u32>,
    listener: NamedPipeServer,
    server: SharedServer<RealStore>,
    mut competitors: watch::Receiver<Option<ObservedContext>>,
    mut tray_updates: mpsc::UnboundedReceiver<TraySave>,
    ui_clients: UiClients,
    updater_activate: Option<oneshot::Receiver<()>>,
) -> io::Result<()> {
    let publish_updates = async {
        let has_updater = server.lock().unwrap().backend.updater.is_some();
        if !has_updater {
            return pending::<()>().await;
        }
        if let Some(ready) = updater_activate
            && ready.await.is_err()
        {
            return pending::<()>().await;
        }
        let deferred = server.lock().unwrap().backend.updater.take();
        let Some(mut service) = deferred else {
            return pending::<()>().await;
        };
        if service.is_deferred() {
            let Ok(activated) = tokio::task::spawn_blocking(move || {
                service.activate();
                service
            })
            .await
            else {
                return pending::<()>().await;
            };
            service = activated;
        }
        let channels = {
            let mut state = server.lock().unwrap();
            let mode = state.backend.update_mode();
            let readable = state.backend.sections[&Section::General]
                .unavailable
                .is_none();
            if readable {
                service.start(service::Request::Startup, mode);
            }
            let channels = (service.events.clone(), service.finished.take().unwrap());
            state.backend.updater = Some(service);
            state.publish_observation(Section::General);
            channels
        };
        let (mut events, mut finished) = channels;
        loop {
            let result = race(events.changed(), finished.recv()).await;
            let mut state = server.lock().unwrap();
            let u = state.backend.updater.as_mut().unwrap();
            match result {
                First::Left(Ok(())) => u.progress(events.borrow_and_update().clone()),
                First::Right(Some(completion)) => {
                    events.borrow_and_update();
                    u.complete(completion)
                }
                _ => break,
            }
            state.publish_observation(Section::General);
        }
        pending::<()>().await
    };
    let mut observations = server.lock().unwrap().backend.latest_observations.clone();
    let publish_observations = async {
        loop {
            let current = observations.borrow_and_update().clone();
            {
                let mut state = server.lock().unwrap();
                for section in state.backend.observe(current) {
                    state.publish_observation(section);
                }
            }
            if observations.changed().await.is_err() {
                pending::<()>().await;
            }
        }
    };
    let publish_competitors = async {
        loop {
            let current = competitors
                .borrow_and_update()
                .as_ref()
                .map(competitor_context);
            {
                let mut state = server.lock().unwrap();
                let changed = match (state.backend.competitors.as_deref(), current.as_deref()) {
                    (Some(previous), Some(next)) => {
                        previous.len() != next.len()
                            || !previous
                                .iter()
                                .zip(next)
                                .all(|(a, b)| same_competitor_fields(a, b))
                    }
                    (None, None) => false,
                    _ => true,
                };
                state.backend.competitors = current;
                if changed {
                    state.publish_observation(Section::KeepAwake);
                }
            }
            if competitors.changed().await.is_err() {
                pending::<()>().await;
            }
        }
    };
    let mut lighting = server
        .lock()
        .unwrap()
        .backend
        .lighting
        .as_ref()
        .map(|link| link.status.clone());
    let publish_lighting = async {
        let Some(status) = lighting.as_mut() else {
            return pending::<()>().await;
        };
        loop {
            if status.changed().await.is_err() {
                pending::<()>().await;
            }
            status.borrow_and_update();
            server
                .lock()
                .unwrap()
                .publish_observation(Section::Lighting);
        }
    };
    let publish_tray_saves = async {
        while let Some(TraySave { enabled, permit }) = tray_updates.recv().await {
            let _permit = permit;
            let mut state = server.lock().unwrap();
            let live_changed = state.backend.sync_keep_awake();
            let values = Values::from([("enabled".into(), json!(enabled))]);
            if state.backend.refresh_settings(Section::KeepAwake, values) {
                let snapshot = state.backend.snapshot(Section::KeepAwake);
                state.publish(snapshot, None);
            } else if live_changed {
                state.publish_observation(Section::KeepAwake);
            }
        }
        pending::<()>().await;
    };
    match race(
        supervise_bound(name, listener, |slot| {
            run_slot_with_ui(slot, session, server.clone(), Some(Arc::clone(&ui_clients)))
        }),
        race(
            publish_observations,
            race(
                publish_competitors,
                race(publish_tray_saves, race(publish_lighting, publish_updates)),
            ),
        ),
    )
    .await
    {
        First::Left(result) => result,
        First::Right(_) => unreachable!("publication tasks wait until the pipe stops"),
    }
}

impl Server<RealStore> {
    fn publish_observation(&mut self, section: Section) {
        self.backend.sections.get_mut(&section).unwrap().revision += 1;
        self.publish(self.backend.snapshot(section), None);
    }

    fn publish_tiers_projection(&mut self, previously_enabled: bool, request: &Request) {
        if self.backend.tiers_enabled() != previously_enabled {
            for section in Section::ACTIVE.into_iter().chain(Section::RESERVED) {
                if section != Section::Tiers {
                    self.backend.sections.get_mut(&section).unwrap().revision += 1;
                    self.publish(
                        self.backend.snapshot(section),
                        Some(request.correlation_id.clone()),
                    );
                }
            }
        }
    }
}

struct SectionState {
    revision: u64,
    settings: Overrides,
    unavailable: Option<&'static str>,
}

impl SectionState {
    fn load(config: Option<&Config>, section: Section) -> Self {
        let (settings, unavailable) = match section {
            Section::Status => (Values::new(), Some("read_only_section")),
            section if WRITABLE.contains(&section) => match config {
                Some(config) => match config.load_startup(section) {
                    Ok(settings) => (settings, None),
                    Err(_) => (Values::new(), Some("config_unreadable")),
                },
                None => (Values::new(), Some("config_unavailable")),
            },
            _ => (Values::new(), Some("module_unimplemented")),
        };
        Self {
            revision: 1,
            settings: with_provenance(settings, &Overrides::new(), 1),
            unavailable,
        }
    }

    fn desired(&self, section: Section) -> DesiredSettings {
        let mut desired = resolve(section, self.revision, &self.settings, self.unavailable);
        if self.unavailable.is_some() {
            for setting in desired.values.values_mut() {
                setting.value = Value::Null;
            }
        }
        desired
    }

    fn enabled(&self) -> bool {
        self.settings
            .get("enabled")
            .is_some_and(|(value, _)| *value == true)
    }
}

/// No tier is active: the engine does not run yet.
fn tier_control(tiers_enabled: bool) -> TierControl {
    TierControl {
        effective_tier: Tier::Unavailable,
        control_mode: ControlMode::Unavailable,
        tiers_enabled,
        passive_yielded: false,
        cause_code: "tier_engine_unimplemented".into(),
        manual_override: None,
        remote_stream_leases: Vec::new(),
        simulated: false,
    }
}

/// `section.get` without the pipe: what the files say, with nothing that only a running core knows
/// (ADR 0035 §3). A running core replaces its files in one step, so this never reads half of one.
pub(crate) fn saved_section(config_dir: std::path::PathBuf, params: &Value) -> RpcResult<Value> {
    struct Unlocked;
    impl crate::gate::ConfigLockLease for Unlocked {}

    let params: GetParams = parse(params)?;
    let section = section_from_name(&params.section)?;
    let config = Config::new(config_dir, Arc::new(Unlocked));
    let state = SectionState::load(Some(&config), section);
    let snapshot = SectionSnapshot {
        section,
        revision: state.revision,
        observed_context: Default::default(),
        capability: Capability {
            scope: scope(section),
            write_role: match state.unavailable {
                Some("module_unimplemented") => WriteRole::Unsupported,
                _ => WriteRole::ReadOnlyYielding,
            },
            unavailable_reason: Some(state.unavailable.unwrap_or("requires_core").to_owned()),
            owner_hint: None,
            simulated: false,
        },
        effective_tier_and_control: tier_control(
            SectionState::load(Some(&config), Section::Tiers).enabled(),
        ),
        desired_settings: state.desired(section),
        verified_applied_settings: Vec::new(),
        actions: actions(section, Some(state.unavailable.unwrap_or("requires_core"))),
    };
    let mut value = to_value(snapshot)?;
    value["source"] = json!("saved");
    Ok(value)
}

struct RealStore {
    updater: Option<Service>,
    config: Option<Arc<Config>>,
    sections: BTreeMap<Section, SectionState>,
    observations: Observations,
    pending_keep_awake_generation: Option<u64>,
    stopping: Arc<AtomicBool>,
    latest_observations: watch::Receiver<Observations>,
    window: Window,
    competitors: Option<Vec<Value>>,
    refresh: Option<SectionRefresh>,
    lighting: Option<LightingLink>,
}

impl RealStore {
    fn new(
        config: Option<Arc<Config>>,
        latest_observations: watch::Receiver<Observations>,
        refresh: Option<SectionRefresh>,
        window: Window,
    ) -> Self {
        let sections = Section::ACTIVE
            .into_iter()
            .chain(Section::RESERVED)
            .map(|section| (section, SectionState::load(config.as_deref(), section)))
            .collect();
        let observations = latest_observations.borrow().clone();
        Self {
            config,
            sections,
            observations,
            updater: None,
            pending_keep_awake_generation: None,
            stopping: Arc::default(),
            latest_observations,
            window,
            competitors: None,
            refresh,
            lighting: None,
        }
    }

    fn update_mode(&self) -> crate::updater::manifest::UpdateMode {
        service::mode(
            self.sections[&Section::General]
                .settings
                .get("update_mode")
                .map(|v| &v.0),
        )
    }

    fn snapshot(&self, section: Section) -> SectionSnapshot {
        let state = &self.sections[&section];
        let mut desired = state.desired(section);
        let observed_context = match section {
            Section::Status | Section::Tiers => self.observations.context(),
            Section::KeepAwake => object(json!({
                "active": self.observations.keep_awake.active,
                "session_enabled": self.observations.keep_awake.session_enabled,
                "apply_error": self.observations.keep_awake.failure.map(|failure| failure.code),
                "reason_error": self.observations.keep_awake.reason_failure.map(|failure| failure.code),
                "apply_pending": self.pending_keep_awake_generation.is_some(),
                "competing_keep_awake": self.competitors,
            })),
            Section::General => object(json!({
                "locale_scope": LOCALE_SCOPE,
                "updates": self.updater.as_ref().map(|u|u.view.clone()).unwrap_or_else(running_updates_context),
            })),
            Section::Monitors => monitors_context(self.observations.monitors.as_ref()),
            Section::Lighting => self
                .lighting
                .as_ref()
                .map_or_else(LightingStatus::default, |link| link.status.borrow().clone())
                .to_context(),
            _ => Default::default(),
        };
        let mut action_list = actions(section, state.unavailable);
        if section == Section::General
            && state.unavailable.is_none()
            && let Some(service) = &self.updater
        {
            if let Some(mode) = desired.values.get_mut("update_mode") {
                mode.conflict_or_skip_reason =
                    service.reason("updates.set_mode").map(str::to_owned);
            }
            for action in &mut action_list {
                if UPDATE_ACTIONS.contains(&action.action_id.as_str())
                    || action.action_id == SOURCE_INSTALL_ACTION
                {
                    action.unavailable_reason =
                        service.reason(&action.action_id).map(str::to_owned);
                    action.allowed = action.unavailable_reason.is_none();
                }
            }
        }
        let updating_draining = self.window.updating_draining();
        let quitting = self.window.quitting();
        if section == Section::Status {
            let availability = self.window.quit_allowed();
            for action in &mut action_list {
                if action.action_id == "core.quit" {
                    action.allowed = availability.is_ok();
                    action.unavailable_reason = availability.err().map(str::to_owned);
                }
            }
        } else if updating_draining {
            for action in &mut action_list {
                if action.allowed {
                    action.allowed = false;
                    action.unavailable_reason = Some("update_in_progress".to_owned());
                }
            }
        } else if quitting {
            for action in &mut action_list {
                if action.allowed {
                    action.allowed = false;
                    action.unavailable_reason = Some("quit_in_progress".to_owned());
                }
            }
        }
        SectionSnapshot {
            section,
            revision: state.revision,
            observed_context,
            capability: Capability {
                scope: scope(section),
                write_role: match state.unavailable {
                    None => WriteRole::AuthorizedWriter,
                    Some("module_unimplemented") => WriteRole::Unsupported,
                    Some(_) => WriteRole::ReadOnlyYielding,
                },
                unavailable_reason: state.unavailable.map(str::to_owned),
                owner_hint: None,
                simulated: false,
            },
            effective_tier_and_control: tier_control(self.tiers_enabled()),
            desired_settings: desired,
            verified_applied_settings: Vec::new(),
            actions: action_list,
        }
    }

    fn tiers_enabled(&self) -> bool {
        self.sections[&Section::Tiers].enabled()
    }

    fn sync_keep_awake(&mut self) -> bool {
        let current = self.latest_observations.borrow().keep_awake;
        let previous = std::mem::replace(&mut self.observations.keep_awake, current);
        let was_pending = self.pending_keep_awake_generation.take().is_some();
        was_pending
            || previous.active != current.active
            || previous.session_enabled != current.session_enabled
            || previous.failure != current.failure
            || previous.reason_failure != current.reason_failure
    }

    fn await_keep_awake_observation(&mut self, generation: u64) {
        let latest = self.latest_observations.borrow().keep_awake;
        if latest.write_generation == generation {
            // The window finished after the deadline but before this publication.
            self.observations.keep_awake = latest;
            self.pending_keep_awake_generation = None;
        } else {
            self.observations.keep_awake.active = None;
            self.observations.keep_awake.session_enabled = None;
            self.observations.keep_awake.failure = None;
            self.observations.keep_awake.reason_failure = None;
            self.pending_keep_awake_generation = Some(generation);
        }
    }

    fn observe(&mut self, mut current: Observations) -> Vec<Section> {
        let mut changed = Vec::new();
        // Live setting writes are published with the saved preference by their completion path.
        let mut keep_awake = self.observations.keep_awake;
        if self.pending_keep_awake_generation == Some(current.keep_awake.write_generation) {
            keep_awake = current.keep_awake;
            self.pending_keep_awake_generation = None;
            changed.push(Section::KeepAwake);
        } else if self.pending_keep_awake_generation.is_none()
            && current.keep_awake.write_generation == keep_awake.write_generation
            && current.keep_awake != keep_awake
        {
            keep_awake = current.keep_awake;
            changed.push(Section::KeepAwake);
        }
        // The details also hold working state that the section does not publish.
        if current.monitors != self.observations.monitors
            && monitors_context(current.monitors.as_ref())
                != monitors_context(self.observations.monitors.as_ref())
        {
            changed.push(Section::Monitors);
        }
        current.keep_awake = self.observations.keep_awake;
        let monitors = std::mem::replace(&mut current.monitors, self.observations.monitors.clone());
        if current != self.observations {
            changed.extend([Section::Status, Section::Tiers]);
        }
        current.keep_awake = keep_awake;
        current.monitors = monitors;
        self.observations = current;
        changed
    }

    fn refresh_settings(&mut self, section: Section, values: Values) -> bool {
        let state = self.sections.get_mut(&section).unwrap();
        if state.unavailable.is_none() && values == values_only(&state.settings) {
            return false;
        }
        state.revision += 1;
        state.settings = with_provenance(values, &state.settings, state.revision);
        state.unavailable = None;
        true
    }

    fn notify_locale_changed(&self, section: Section) {
        if section == Section::General {
            let saved = self.sections[&section]
                .settings
                .get("locale")
                .and_then(|(value, _)| value.as_str());
            self.window
                .locale_changed(LocalePreference::from_saved(saved));
        }
    }

    fn demand(&self, section: Section) {
        if self.window.quitting() {
            return;
        }
        if section == Section::Lighting
            && let Some(lighting) = &self.lighting
        {
            lighting.refresh();
        }
        if section == Section::KeepAwake
            && let Some(refresh) = &self.refresh
        {
            refresh.request();
        }
    }
}

impl RealStore {
    /// `lighting.refresh` and `lighting.capture` ask the lighting worker; the result arrives
    /// through the published status (ADR 0032 section 7).
    fn lighting_action(
        &mut self,
        snapshot: &SectionSnapshot,
        params: ActionParams,
    ) -> RpcResult<Mutation<Self>> {
        let allowed = snapshot
            .actions
            .iter()
            .find(|action| action.action_id == params.action_id)
            .ok_or_else(|| unavailable("unknown_action"))?;
        if !allowed.allowed {
            return Err(unavailable(
                allowed
                    .unavailable_reason
                    .as_deref()
                    .unwrap_or("action_unavailable"),
            ));
        }
        // No lighting action depends on the snapshot the page holds, and every status publish
        // bumps the revision, so the revision is not checked: the page fills in the base profile
        // with a separate patch, which checks its own.
        let link = self
            .lighting
            .clone()
            .ok_or_else(|| unavailable("lighting_unavailable"))?;
        match params.action_id.as_str() {
            "lighting.refresh" => link.refresh(),
            "lighting.retry" => link.retry(),
            _ => {
                let name = params
                    .params
                    .as_object()
                    .filter(|args| args.len() == 1)
                    .and_then(|args| args.get("name"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
                if !link.capture(name) {
                    return Err(RpcError::new(ErrorCode::InvalidParams));
                }
            }
        }
        Ok(Mutation::Deferred(Box::new(move || {
            Box::new(move |server, request| {
                server.changed(request, server.backend.snapshot(Section::Lighting))
            })
        })))
    }
}

impl Sections for RealStore {
    const MODE: Mode = Mode::Real;

    fn quitting(&self) -> bool {
        self.window.quitting()
    }

    fn updating_draining(&self) -> bool {
        self.window.updating_draining()
    }

    fn get(&self, params: GetParams) -> RpcResult<SectionSnapshot> {
        let section = section_from_name(&params.section)?;
        self.demand(section);
        Ok(self.snapshot(section))
    }

    fn list(&self, params: ListParams) -> RpcResult<SectionList> {
        Ok(SectionList {
            sections: list_sections(params)?
                .into_iter()
                .map(|section| {
                    // Lighting probes OpenRGB; only the page itself asks for that (on mount).
                    if section != Section::Lighting {
                        self.demand(section);
                    }
                    self.snapshot(section)
                })
                .collect(),
        })
    }

    fn patch(&mut self, params: PatchParams) -> RpcResult<Mutation<Self>> {
        let section = section_from_name(&params.section)?;
        if section == Section::General
            && params.patches.contains_key("update_mode")
            && let Some(service) = &self.updater
        {
            if let Some(reason) = service.reason("updates.set_mode") {
                return Err(unavailable(reason));
            }
            let mut remaining = params.patches.clone();
            remaining.remove("update_mode");
            if !remaining.is_empty() {
                authorize_patch(section, &remaining)?;
            }
        } else {
            authorize_patch(section, &params.patches)?;
        }
        if self.window.updating_draining() {
            return Err(unavailable("update_in_progress"));
        }
        if self.window.quitting() {
            return Err(unavailable("quit_in_progress"));
        }
        if self.stopping.load(Ordering::Acquire) {
            return Err(config_error(
                io::ErrorKind::Interrupted.into(),
                WriteOutcome::NotPersisted,
            ));
        }
        let state = &self.sections[&section];
        if let Some(reason) = state.unavailable {
            return Err(unavailable(reason));
        }
        check_revision(state.revision, params.expected_revision)?;
        let config = self
            .config
            .clone()
            .ok_or_else(|| unavailable("config_unavailable"))?;
        let permit = config
            .try_write()
            .ok_or_else(|| RpcError::new(ErrorCode::QueueFull))?;
        if section == Section::KeepAwake && !self.window.available() {
            return Err(RpcError::new(ErrorCode::QueueFull));
        }
        let before = state.settings.clone();
        let apply_generation = self
            .latest_observations
            .borrow()
            .keep_awake
            .write_generation
            + 1;
        let window = self.window.clone();
        let stopping = self.stopping.clone();
        Ok(Mutation::Deferred(Box::new(move || {
            let outcome = persist(&config, section, params, before, &stopping);
            let apply_outcome = match &outcome {
                Ok(Write::Saved(settings)) if section == Section::KeepAwake => {
                    let enabled = settings
                        .get("enabled")
                        .is_some_and(|(value, _)| *value == true);
                    if stopping.load(Ordering::Acquire) {
                        ApplyOutcome::NotApplied("keep_awake_apply_unavailable")
                    } else {
                        window.apply(enabled)
                    }
                }
                _ => ApplyOutcome::Completed(Ok(())),
            };
            Box::new(move |server, request| {
                let _permit = permit;
                let backend = &mut server.backend;
                let previously_enabled = backend.tiers_enabled();
                match outcome? {
                    Write::Saved(mut settings) => {
                        let state = backend.sections.get_mut(&section).unwrap();
                        state.revision += 1;
                        for (_, revision) in settings.values_mut() {
                            if *revision == 0 {
                                *revision = state.revision;
                            }
                        }
                        state.settings = settings;
                        if section == Section::Lighting
                            && let Some(lighting) = &backend.lighting
                        {
                            lighting.configure(LightingConfig::from_values(&values_only(
                                &backend.sections[&section].settings,
                            )));
                        }
                        if section == Section::KeepAwake {
                            if matches!(apply_outcome, ApplyOutcome::Uncertain(_)) {
                                backend.await_keep_awake_observation(apply_generation);
                            } else {
                                backend.sync_keep_awake();
                            }
                        }
                        let result = server.changed(request, server.backend.snapshot(section));
                        server.backend.notify_locale_changed(section);
                        server.publish_tiers_projection(previously_enabled, request);
                        let (reason, os_error, write_outcome) = match apply_outcome {
                            ApplyOutcome::Completed(Ok(())) => return result,
                            ApplyOutcome::Completed(Err(failure)) => (
                                failure.code,
                                failure.error_code,
                                WriteOutcome::PersistedApplyFailed,
                            ),
                            ApplyOutcome::NotApplied(reason) => {
                                (reason, 0, WriteOutcome::PersistedApplyFailed)
                            }
                            ApplyOutcome::Uncertain(reason) => (reason, 0, WriteOutcome::Uncertain),
                        };
                        Err(RpcError::with_details(
                            ErrorCode::Degraded,
                            json!({
                                "reason": reason, "os_error": os_error, "preference_saved": true,
                                "active": server.backend.observations.keep_awake.active,
                            }),
                        )
                        .with_write_outcome(write_outcome))
                    }
                    Write::ExternalChange { values, expected } => {
                        backend.refresh_settings(section, values);
                        let snapshot = backend.snapshot(section);
                        let result = check_revision(snapshot.revision, Some(expected))
                            .map_err(not_persisted);
                        server.publish(snapshot, None);
                        server.backend.notify_locale_changed(section);
                        server.publish_tiers_projection(previously_enabled, request);
                        result.map(|()| Value::Null)
                    }
                    Write::PersistenceUncertain { values, error } => {
                        // Read-back was attempted under the same live config lease.
                        let changed = if let Some(values) = values {
                            backend.refresh_settings(section, values)
                        } else {
                            let state = backend.sections.get_mut(&section).unwrap();
                            state.unavailable = Some("config_unreadable");
                            state.revision += 1;
                            true
                        };
                        if changed {
                            server.publish(server.backend.snapshot(section), None);
                            server.backend.notify_locale_changed(section);
                            server.publish_tiers_projection(previously_enabled, request);
                        }
                        Err(error)
                    }
                }
            })
        })))
    }

    fn action(&mut self, params: ActionParams) -> RpcResult<Mutation<Self>> {
        let section = section_from_name(&params.section)?;
        if section == Section::Status && params.action_id == "core.quit" {
            let revision = self.sections[&Section::Status].revision;
            check_revision(revision, params.expected_revision)?;
            let quit_params: crate::quit::QuitParams = serde_json::from_value(params.params)
                .map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
            return self
                .window
                .request_quit(quit_params)
                .map(Mutation::Quit)
                .map_err(|refusal| unavailable(refusal.unavailable_reason()));
        }
        if self.window.updating_draining() {
            return Err(unavailable("update_in_progress"));
        }
        if self.window.quitting() {
            return Err(unavailable("quit_in_progress"));
        }
        let snapshot = self.snapshot(section);
        if section == Section::Lighting
            && matches!(
                params.action_id.as_str(),
                "lighting.refresh" | "lighting.retry" | "lighting.capture"
            )
        {
            return self.lighting_action(&snapshot, params);
        }
        if section == Section::General && params.action_id == SOURCE_INSTALL_ACTION {
            let action = snapshot
                .actions
                .iter()
                .find(|a| a.action_id == params.action_id)
                .ok_or_else(|| unavailable("unknown_action"))?;
            if !action.allowed {
                return Err(unavailable(
                    action
                        .unavailable_reason
                        .as_deref()
                        .unwrap_or("action_unavailable"),
                ));
            }
            if params.expected_revision.is_none() {
                return Err(RpcError::new(ErrorCode::InvalidParams));
            }
            check_revision(snapshot.revision, params.expected_revision)?;
            let parsed: service::SourceInstallParams = serde_json::from_value(params.params)
                .map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
            parsed
                .validate()
                .map_err(|_| RpcError::new(ErrorCode::InvalidParams))?;
            let service = self
                .updater
                .as_mut()
                .ok_or_else(|| unavailable("module_unimplemented"))?;
            if let Err(reason) = service.check_source_install_target(&parsed) {
                return Err(unavailable(reason));
            }
            service.start_source_install(parsed);
            self.sections.get_mut(&section).unwrap().revision += 1;
            return Ok(Mutation::Deferred(Box::new(move || {
                Box::new(move |server, request| {
                    server.changed(request, server.backend.snapshot(section))
                })
            })));
        }
        if section == Section::General
            && matches!(
                params.action_id.as_str(),
                "updates.check_now" | "updates.install_and_restart"
            )
        {
            let action = snapshot
                .actions
                .iter()
                .find(|a| a.action_id == params.action_id)
                .ok_or_else(|| unavailable("unknown_action"))?;
            if !action.allowed {
                return Err(unavailable(
                    action
                        .unavailable_reason
                        .as_deref()
                        .unwrap_or("action_unavailable"),
                ));
            }
            check_revision(snapshot.revision, params.expected_revision)?;
            let mode = self.update_mode();
            let service = self
                .updater
                .as_mut()
                .ok_or_else(|| unavailable("module_unimplemented"))?;
            let request = match params.action_id.as_str() {
                "updates.check_now" if params.params == json!({}) => service::Request::Check,
                "updates.install_and_restart"
                    if params.expected_revision.is_some()
                        && service.view["target"].is_object()
                        && params.params == json!({"target":service.view["target"]}) =>
                {
                    service::Request::Install
                }
                _ => return Err(RpcError::new(ErrorCode::InvalidParams)),
            };
            service.start(request, mode);
            self.sections.get_mut(&section).unwrap().revision += 1;
            return Ok(Mutation::Deferred(Box::new(move || {
                Box::new(move |server, request| {
                    server.changed(request, server.backend.snapshot(section))
                })
            })));
        }
        self.patch(action_patch(&snapshot, params)?)
    }
}

enum Write {
    Saved(Overrides),
    ExternalChange {
        values: Values,
        expected: u64,
    },
    PersistenceUncertain {
        values: Option<Values>,
        error: RpcError,
    },
}

fn persist(
    config: &Config,
    section: Section,
    params: PatchParams,
    before: Overrides,
    stopping: &AtomicBool,
) -> RpcResult<Write> {
    let ensure_running = || {
        if stopping.load(Ordering::Acquire) {
            Err(io::Error::from(io::ErrorKind::Interrupted))
        } else {
            Ok(())
        }
    };
    ensure_running().map_err(|error| config_error(error, WriteOutcome::NotPersisted))?;
    let _lease = config
        .lock_live(section)
        .map_err(|error| config_error(error, WriteOutcome::NotPersisted))?;
    let disk = config
        .load(section)
        .map_err(|error| config_error(error, WriteOutcome::NotPersisted))?;
    if let Some(expected) = params.expected_revision
        && disk != values_only(&before)
    {
        return Ok(Write::ExternalChange {
            values: disk,
            expected,
        });
    }
    let mut candidate = with_provenance(disk.clone(), &before, 0);
    apply_patch(
        section,
        params.patches,
        params.profile_id,
        0,
        &mut candidate,
    )
    .map_err(not_persisted)?;
    match config.save_verified(section, &disk, values_only(&candidate), ensure_running) {
        Ok(_) => Ok(Write::Saved(candidate)),
        Err(SaveError::BeforeReplace(error)) => {
            Err(config_error(error, WriteOutcome::NotPersisted))
        }
        Err(SaveError::Replace { error, read_back }) => Ok(Write::PersistenceUncertain {
            values: read_back,
            error: config_error(error, WriteOutcome::Uncertain),
        }),
    }
}

fn not_persisted(error: RpcError) -> RpcError {
    error.with_write_outcome(WriteOutcome::NotPersisted)
}

fn config_error(error: io::Error, outcome: WriteOutcome) -> RpcError {
    let reason = match error.kind() {
        io::ErrorKind::WouldBlock => "config_locked",
        io::ErrorKind::InvalidData => "config_unreadable",
        io::ErrorKind::Interrupted => "config_write_interrupted",
        _ => "config_io_failed",
    };
    let details = if outcome == WriteOutcome::NotPersisted {
        json!({"reason": reason, "preference_saved": false})
    } else {
        json!({"reason": reason})
    };
    RpcError::with_details(ErrorCode::Degraded, details).with_write_outcome(outcome)
}

fn values_only(settings: &Overrides) -> Values {
    settings
        .iter()
        .map(|(key, (value, _))| (key.clone(), value.clone()))
        .collect()
}

fn with_provenance(values: Values, previous: &Overrides, revision: u64) -> Overrides {
    values
        .into_iter()
        .map(|(key, value)| {
            let source = previous
                .get(&key)
                .filter(|(old, _)| *old == value)
                .map_or(revision, |(_, source)| *source);
            (key, (value, source))
        })
        .collect()
}

fn competitor_context(context: &ObservedContext) -> Vec<Value> {
    context.competing_keep_awake.iter().map(|tool| {
        let setting = tool.setting.map(|evidence| {
            let value = match evidence.value {
                SavedSetting::Unknown => Value::Null,
                SavedSetting::PowerToys { mode, keep_display_on } => json!({"mode":mode, "keep_display_on":keep_display_on}),
                SavedSetting::ProcessLasso { per_process_pc, per_process_display } => json!({"per_process_pc":per_process_pc, "per_process_display":per_process_display}),
            };
            evidence_context(evidence, value)
        });
        let detection_source = match (tool.process.value == Some(true), tool.setting.is_some_and(|setting| setting.value != SavedSetting::Unknown)) {
            (true, true) => Some("process_and_config"),
            (true, false) => Some("process"),
            (false, true) => Some("config_file"),
            (false, false) => None,
        };
        json!({
            "tool_id": tool.tool_id, "detection_source": detection_source,
            "active": null, "process": evidence_context(tool.process, json!(tool.process.value)), "setting": setting,
        })
    }).collect()
}

fn same_competitor_fields(previous: &Value, current: &Value) -> bool {
    match (previous.as_object(), current.as_object()) {
        (Some(previous), Some(current)) => {
            previous.len() == current.len()
                && previous.iter().all(|(field, value)| {
                    current
                        .get(field)
                        .is_some_and(|updated| match field.as_str() {
                            "observed_at_utc_ms" => true,
                            // Each refresh marks the retained evidence stale, then publishes the
                            // new sample. That round trip alone must not advance the revision.
                            "freshness" => freshness_class(value) == freshness_class(updated),
                            "process" | "setting" => same_competitor_fields(value, updated),
                            _ => value == updated,
                        })
                })
        }
        _ => previous == current,
    }
}

fn freshness_class(freshness: &Value) -> Option<&str> {
    match freshness.as_str() {
        Some("observed" | "stale") => Some("sampled"),
        other => other,
    }
}

fn evidence_context<T>(evidence: Evidence<T>, value: Value) -> Value {
    let (freshness, at) = match evidence.freshness {
        Freshness::Pending => ("pending", None),
        Freshness::Unavailable => ("unavailable", None),
        Freshness::ObservedAt(at) => ("observed", Some(at)),
        Freshness::StaleAt(at) => ("stale", Some(at)),
    };
    json!({"value": value, "source": evidence.source, "confidence": evidence.confidence, "freshness": freshness, "observed_at_utc_ms": at})
}
