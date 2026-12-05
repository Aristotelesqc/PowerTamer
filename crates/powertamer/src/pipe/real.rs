//! The resident pipe's published state and asynchronous config boundary.

mod config;
#[cfg(test)]
pub(super) mod tests;

use super::*;
use crate::events::{DisplayState, Observation, PowerSource, UnknownSource, UserPresence};
use crate::keep_awake::{Evidence, Freshness, ObservedContext, SavedSetting};
use crate::log::{FieldValue, Logger};
use crate::platform::keep_awake::SectionRefresh;
use crate::section_settings::*;
use config::{Values, WRITABLE};
use std::collections::BTreeMap;
use tokio::sync::{Semaphore, oneshot, watch};

pub(crate) use config::Config;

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
    pub keep_awake_active: Option<bool>,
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
    stop: oneshot::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

impl Pipe {
    pub(crate) fn start(
        session: Option<u32>,
        config: Option<Config>,
        observations: watch::Receiver<Observations>,
        competitors: watch::Receiver<Option<ObservedContext>>,
        refresh: Option<SectionRefresh>,
        tray_saved: Arc<Notify>,
        logger: Arc<Logger>,
    ) -> io::Result<Self> {
        let (stop, stopped) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("section-pipe".into())
            .spawn(move || {
                let result = (|| -> io::Result<()> {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?;
                    let name = windows_pipe::pipe_name(session);
                    let result = runtime.block_on(async {
                        match race(
                            async {
                                let initial = observations.borrow().clone();
                                let store = tokio::task::spawn_blocking(move || {
                                    RealStore::new(config, &initial, refresh)
                                })
                                .await?;
                                let server = Arc::new(Mutex::new(Server::new(store)));
                                serve_resident(
                                    &name,
                                    session,
                                    server,
                                    observations,
                                    competitors,
                                    tray_saved,
                                )
                                .await
                            },
                            stopped,
                        )
                        .await
                        {
                            First::Left(result) => result,
                            First::Right(_) => Ok(()),
                        }
                    });
                    // Close the pipe without waiting for a dispatched filesystem operation.
                    // The config adapter keeps its lease for as long as that operation can run.
                    runtime.shutdown_background();
                    result
                })();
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
        Ok(Self { stop, thread })
    }

    pub(crate) fn stop(self, ending_session: bool) {
        let _ = self.stop.send(());
        if !ending_session {
            let _ = self.thread.join();
        }
    }
}

async fn serve_resident(
    name: &str,
    session: Option<u32>,
    server: SharedServer<RealStore>,
    mut observations: watch::Receiver<Observations>,
    mut competitors: watch::Receiver<Option<ObservedContext>>,
    tray_saved: Arc<Notify>,
) -> io::Result<()> {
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
                if state.backend.competitors != current {
                    state.backend.competitors = current;
                    state.publish_observation(Section::KeepAwake);
                }
            }
            if competitors.changed().await.is_err() {
                pending::<()>().await;
            }
        }
    };
    let refresh_config = async {
        let (config, lane) = {
            let state = server.lock().unwrap();
            (
                state.backend.config.clone(),
                state.backend.write_lane.clone(),
            )
        };
        if let Some(config) = config {
            loop {
                tray_saved.notified().await;
                let permit = lane.acquire().await.expect("resident config lane is open");
                let config = config.clone();
                if let Ok(Ok(values)) =
                    tokio::task::spawn_blocking(move || config.load(Section::KeepAwake)).await
                {
                    let mut state = server.lock().unwrap();
                    if state.backend.refresh_settings(Section::KeepAwake, values) {
                        let snapshot = state.backend.snapshot(Section::KeepAwake);
                        state.publish(snapshot, None);
                    }
                }
                drop(permit);
            }
        }
        pending::<()>().await;
    };
    match race(
        serve_shared(name, session, server.clone()),
        race(
            publish_observations,
            race(publish_competitors, refresh_config),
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
}

struct SectionState {
    revision: u64,
    settings: Overrides,
    unavailable: Option<&'static str>,
}

struct RealStore {
    config: Option<Arc<Config>>,
    write_lane: Arc<Semaphore>,
    sections: BTreeMap<Section, SectionState>,
    observations: Observations,
    competitors: Option<Vec<Value>>,
    refresh: Option<SectionRefresh>,
}

impl RealStore {
    fn new(
        config: Option<Config>,
        observations: &Observations,
        refresh: Option<SectionRefresh>,
    ) -> Self {
        let sections = Section::ACTIVE
            .into_iter()
            .chain(Section::RESERVED)
            .map(|section| {
                let (settings, unavailable) = match section {
                    Section::Status => (Values::new(), Some("read_only_section")),
                    section if WRITABLE.contains(&section) => match &config {
                        Some(config) => match config.load(section) {
                            Ok(settings) => (settings, None),
                            Err(_) => (Values::new(), Some("config_unreadable")),
                        },
                        None => (Values::new(), Some("config_unavailable")),
                    },
                    _ => (Values::new(), Some("module_unimplemented")),
                };
                (
                    section,
                    SectionState {
                        revision: 1,
                        settings: with_provenance(settings, &Overrides::new(), 1),
                        unavailable,
                    },
                )
            })
            .collect();
        Self {
            config: config.map(Arc::new),
            write_lane: Arc::new(Semaphore::new(1)),
            sections,
            observations: observations.clone(),
            competitors: None,
            refresh,
        }
    }

    fn snapshot(&self, section: Section) -> SectionSnapshot {
        let state = &self.sections[&section];
        let mut desired = resolve(
            section,
            state.revision,
            &state.settings,
            state.unavailable,
            true,
        );
        if state.unavailable.is_some() {
            for setting in desired.values.values_mut() {
                setting.value = Value::Null;
            }
        }
        let observed_context = match section {
            Section::Status | Section::Tiers => self.observations.context(),
            Section::KeepAwake => object(json!({
                "active": self.observations.keep_awake_active,
                "competing_keep_awake": self.competitors,
            })),
            _ => Default::default(),
        };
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
            effective_tier_and_control: TierControl {
                effective_tier: Tier::Unavailable,
                control_mode: ControlMode::Unavailable,
                tiers_enabled: section == Section::Tiers && desired.values["enabled"].value == true,
                passive_yielded: false,
                cause_code: "tier_engine_unimplemented".into(),
                manual_override: None,
                remote_stream_leases: Vec::new(),
                simulated: false,
            },
            desired_settings: desired,
            verified_applied_settings: Vec::new(),
            actions: actions(section, state.unavailable),
        }
    }

    fn observe(&mut self, mut current: Observations) -> Vec<Section> {
        let mut changed = Vec::new();
        if current.keep_awake_active != self.observations.keep_awake_active {
            changed.push(Section::KeepAwake);
        }
        let active = current.keep_awake_active;
        current.keep_awake_active = self.observations.keep_awake_active;
        if current != self.observations {
            changed.extend([Section::Status, Section::Tiers]);
        }
        current.keep_awake_active = active;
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

    fn demand(&self, section: Section) {
        if section == Section::KeepAwake
            && let Some(refresh) = &self.refresh
        {
            refresh.request();
        }
    }
}

impl Sections for RealStore {
    const MODE: Mode = Mode::Real;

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
                    self.demand(section);
                    self.snapshot(section)
                })
                .collect(),
        })
    }

    fn patch(&mut self, params: PatchParams) -> RpcResult<Mutation<Self>> {
        let section = section_from_name(&params.section)?;
        let state = &self.sections[&section];
        if let Some(reason) = state.unavailable {
            return Err(unavailable(reason));
        }
        check_revision(state.revision, params.expected_revision)?;
        let config = self
            .config
            .clone()
            .ok_or_else(|| unavailable("config_unavailable"))?;
        let permit = self
            .write_lane
            .clone()
            .try_acquire_owned()
            .map_err(|_| RpcError::new(ErrorCode::QueueFull))?;
        let before = state.settings.clone();
        Ok(Mutation::Deferred(Box::new(move || {
            let outcome = persist(&config, section, params, before);
            Box::new(move |server, request| {
                let _permit = permit;
                let backend = &mut server.backend;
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
                        server.changed(request, server.backend.snapshot(section))
                    }
                    Write::ExternalChange { values, expected } => {
                        backend.refresh_settings(section, values);
                        let snapshot = backend.snapshot(section);
                        let result = check_revision(snapshot.revision, Some(expected));
                        server.publish(snapshot, None);
                        result.map(|()| Value::Null)
                    }
                }
            })
        })))
    }

    fn action(&mut self, params: ActionParams) -> RpcResult<Mutation<Self>> {
        let snapshot = self.snapshot(section_from_name(&params.section)?);
        self.patch(action_patch(&snapshot, params)?)
    }
}

enum Write {
    Saved(Overrides),
    ExternalChange { values: Values, expected: u64 },
}

fn persist(
    config: &Config,
    section: Section,
    params: PatchParams,
    before: Overrides,
) -> RpcResult<Write> {
    let _lease = config.lock_live(section).map_err(config_error)?;
    let disk = config.load(section).map_err(config_error)?;
    if let Some(expected) = params.expected_revision
        && disk != values_only(&before)
    {
        return Ok(Write::ExternalChange {
            values: disk,
            expected,
        });
    }
    let mut candidate = with_provenance(disk, &before, 0);
    apply_patch(
        section,
        params.patches,
        params.profile_id,
        0,
        &mut candidate,
    )?;
    config
        .save(section, values_only(&candidate))
        .map_err(config_error)?;
    Ok(Write::Saved(candidate))
}

fn config_error(error: io::Error) -> RpcError {
    let reason = match error.kind() {
        io::ErrorKind::WouldBlock => "config_locked",
        io::ErrorKind::InvalidData => "config_unreadable",
        _ => "config_io_failed",
    };
    RpcError::with_details(ErrorCode::Degraded, json!({"reason": reason}))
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

fn evidence_context<T>(evidence: Evidence<T>, value: Value) -> Value {
    let (freshness, at) = match evidence.freshness {
        Freshness::Pending => ("pending", None),
        Freshness::Unavailable => ("unavailable", None),
        Freshness::ObservedAt(at) => ("observed", Some(at)),
        Freshness::StaleAt(at) => ("stale", Some(at)),
    };
    json!({"value": value, "source": evidence.source, "confidence": evidence.confidence, "freshness": freshness, "observed_at_utc_ms": at})
}
