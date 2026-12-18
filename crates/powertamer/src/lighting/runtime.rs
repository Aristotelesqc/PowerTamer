//! The lighting worker: one thread, one attempt per event, never on the message loop and
//! never able to delay monitor off or restore (ADR 0032 sections 1, 5 and 6).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::client::{Client, ClientError, LoadOutcome, Timeouts, valid_profile_name};
use super::config::LightingConfig;
use super::resolve::{Controller, Observed};
use crate::events::DisplayState;
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::log::{FieldValue, Logger};

/// How long the core waits for the final restore at shutdown.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(2500);
/// A refresh asked less than this after the previous one is skipped.
const REFRESH_MIN_INTERVAL: Duration = Duration::from_secs(3);
const STATE_SCHEMA: u32 = 1;

enum Event {
    Display(DisplayState),
    Configure(LightingConfig),
    Refresh,
    Retry,
    Capture(String),
    Shutdown(Sender<()>),
}

/// What the Lighting page shows about the OpenRGB side (`lighting.observed_context`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `unknown` until the first probe, then `reachable`, `unreachable`, `unsupported_version`
    /// or `error`.
    pub server: &'static str,
    pub protocol_version: Option<u32>,
    pub active_profile_supported: bool,
    pub profiles: Option<Vec<String>>,
    /// Outcome code of the last load: `verified`, `requested_unverified`,
    /// `active_profile_differs` or an error code.
    pub last_load: Option<&'static str>,
    pub restore_owed: bool,
    /// The last capture request: its number, its name and its error code. The number grows
    /// with every request, so a repeated name and outcome still reads as a new result.
    pub last_capture: Option<Capture>,
}

/// Outcome of one capture request (`lighting.capture`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub seq: u64,
    pub name: String,
    pub error: Option<&'static str>,
}

impl Status {
    pub fn to_context(&self) -> serde_json::Map<String, Value> {
        let Value::Object(map) = json!({
            "server": if self.server.is_empty() { "unknown" } else { self.server },
            "protocol_version": self.protocol_version,
            "active_profile_supported": self.active_profile_supported,
            "profiles": self.profiles,
            "last_load": self.last_load,
            "restore_owed": self.restore_owed,
            "last_capture": self.last_capture.as_ref().map(|capture| json!({
                "seq": capture.seq, "name": capture.name, "error": capture.error,
            })),
        }) else {
            unreachable!("static object literal")
        };
        map
    }
}

/// Owed-restore record (ADR 0032 section 5). Written before any load that leaves the base
/// profile and cleared once the base profile is loaded again.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwedState {
    schema_version: u32,
    owed_base: Option<String>,
    port: Option<u16>,
}

/// Cloneable access for the section pipe: configure, request actions and observe the status.
#[derive(Clone)]
pub struct LightingLink {
    tx: Sender<Event>,
    pub status: watch::Receiver<Status>,
}

impl LightingLink {
    pub fn configure(&self, config: LightingConfig) {
        let _ = self.tx.send(Event::Configure(config));
    }

    /// Asks for a fresh probe of the OpenRGB server (throttled by the worker).
    pub fn refresh(&self) {
        let _ = self.tx.send(Event::Refresh);
    }

    /// Asks for one more attempt at an owed restore (the page's Retry action).
    pub fn retry(&self) {
        let _ = self.tx.send(Event::Retry);
    }

    /// Asks OpenRGB to save its current lighting under `name`. Explicit user action only.
    pub fn capture(&self, name: &str) -> bool {
        valid_profile_name(name) && self.tx.send(Event::Capture(name.to_owned())).is_ok()
    }
}

pub struct LightingHandle {
    link: LightingLink,
    /// Cleared when Windows ends the session: the owed restore then stays in the journal.
    restore_at_exit: bool,
}

impl LightingHandle {
    /// Starts the worker. It stays idle until it is enabled or a restore is owed.
    pub fn start(config: LightingConfig, journal_dir: &Path, logger: Arc<Logger>) -> Option<Self> {
        let state_path = journal_dir.join("lighting-state.json");
        let owed = read_state(&state_path);
        let (tx, rx) = mpsc::channel();
        let (status_tx, status_rx) = watch::channel(Status::default());
        let spawned = std::thread::Builder::new()
            .name("powertamer-lighting".to_owned())
            .spawn(move || {
                let mut engine = Engine::new(config, state_path, RealBackend, logger, status_tx);
                engine.startup(owed);
                while let Ok(event) = rx.recv() {
                    match event {
                        Event::Display(state) => engine.on_display(state),
                        Event::Configure(config) => engine.configure(config),
                        Event::Refresh => engine.refresh(),
                        Event::Retry => engine.retry(),
                        Event::Capture(name) => engine.capture(&name),
                        Event::Shutdown(ack) => {
                            engine.shutdown();
                            let _ = ack.send(());
                            break;
                        }
                    }
                }
            });
        spawned.ok().map(|_| Self {
            link: LightingLink {
                tx,
                status: status_rx,
            },
            restore_at_exit: true,
        })
    }

    pub fn link(&self) -> LightingLink {
        self.link.clone()
    }

    /// Non-blocking: forwards a console display state change.
    pub fn display_state(&self, state: DisplayState) {
        let _ = self.link.tx.send(Event::Display(state));
    }

    /// Windows is shutting down, restarting or logging off: nothing is sent to OpenRGB at exit
    /// and the exit does not wait for it. An owed restore stays in the journal and is paid at
    /// the next start once the display state is known (ADR 0032 §6).
    pub fn keep_debt_for_next_start(&mut self) {
        self.restore_at_exit = false;
    }
}

impl Drop for LightingHandle {
    fn drop(&mut self) {
        if !self.restore_at_exit {
            return;
        }
        let (ack_tx, ack_rx) = mpsc::channel();
        if self.link.tx.send(Event::Shutdown(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(SHUTDOWN_WAIT);
        }
    }
}

struct Probe {
    version: u32,
    active_profile_supported: bool,
    profiles: Vec<String>,
}

trait Backend {
    fn load(&mut self, port: u16, name: &str) -> Result<LoadOutcome, ClientError>;
    fn probe(&mut self, port: u16) -> Result<Probe, ClientError>;
    fn save(&mut self, port: u16, name: &str) -> Result<(), ClientError>;
}

struct RealBackend;

impl Backend for RealBackend {
    fn load(&mut self, port: u16, name: &str) -> Result<LoadOutcome, ClientError> {
        Client::connect(port, Timeouts::default())?.load_profile(name)
    }

    fn probe(&mut self, port: u16) -> Result<Probe, ClientError> {
        let mut client = Client::connect(port, Timeouts::default())?;
        Ok(Probe {
            version: client.version(),
            active_profile_supported: client.supports_active_profile(),
            profiles: client.profile_list()?,
        })
    }

    fn save(&mut self, port: u16, name: &str) -> Result<(), ClientError> {
        Client::connect(port, Timeouts::default())?.save_profile(name)
    }
}

struct Engine<B: Backend> {
    config: LightingConfig,
    controller: Controller,
    observed: Observed,
    state_path: PathBuf,
    backend: B,
    logger: Arc<Logger>,
    status: watch::Sender<Status>,
    last_refresh: Option<Instant>,
    /// Base profile and port still owed: found in the journal at start, or left by a non-base
    /// load that may have reached OpenRGB but is not known to be in place (post-send failure or
    /// mismatch). Paid at the next display `On` (ADR 0032 section 5).
    pending_restore: Option<(String, u16)>,
}

fn outcome_code(outcome: &LoadOutcome) -> &'static str {
    match outcome {
        LoadOutcome::Verified => "verified",
        LoadOutcome::RequestedUnverified => "requested_unverified",
        LoadOutcome::Mismatch(_) => "active_profile_differs",
    }
}

fn read_state(path: &Path) -> OwedState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<OwedState>(&text).ok())
        .filter(|state| state.schema_version == STATE_SCHEMA)
        .unwrap_or_default()
}

fn server_state(error: &ClientError) -> &'static str {
    match error {
        ClientError::Connect(_) => "unreachable",
        ClientError::Unsupported => "unsupported_version",
        _ => "error",
    }
}

impl<B: Backend> Engine<B> {
    fn new(
        config: LightingConfig,
        state_path: PathBuf,
        backend: B,
        logger: Arc<Logger>,
        status: watch::Sender<Status>,
    ) -> Self {
        Self {
            config,
            controller: Controller::default(),
            observed: Observed::default(),
            state_path,
            backend,
            logger,
            status,
            last_refresh: None,
            pending_restore: None,
        }
    }

    fn update(&self, change: impl FnOnce(&mut Status)) {
        self.status.send_if_modified(|status| {
            let before = status.clone();
            change(status);
            *status != before
        });
    }

    fn write_state(&self, owed_base: Option<&str>) -> bool {
        let state = OwedState {
            schema_version: STATE_SCHEMA,
            owed_base: owed_base.map(str::to_owned),
            port: Some(self.config.port),
        };
        let Ok(json) = serde_json::to_string(&state) else {
            return false;
        };
        write_atomic_replace_file(
            &self.state_path,
            &temp_path_for(&self.state_path),
            json.as_bytes(),
        )
        .is_ok()
    }

    /// One restore attempt of the owed base profile. The debt is cleared only when OpenRGB
    /// accepted the request and did not report another active profile (ADR 0032 section 5).
    /// The page sees the outcome once the controller and the journal have moved.
    fn try_restore(&mut self, port: u16, base: &str, event: &str) -> bool {
        match self.backend.load(port, base) {
            Ok(LoadOutcome::Mismatch(_)) => {
                self.log(event, "active_profile_differs");
                self.update(|status| {
                    status.server = "reachable";
                    status.last_load = Some("active_profile_differs");
                    status.restore_owed = true;
                });
                false
            }
            Ok(outcome) => {
                self.pending_restore = None;
                self.controller.clear();
                // A journal that cannot be cleared still names the debt: a later start or
                // retry pays it again, and the page keeps showing it.
                let cleared = self.write_state(None);
                if !cleared {
                    self.log(event, "journal_clear_failed");
                }
                let code = outcome_code(&outcome);
                self.log(event, code);
                self.update(|status| {
                    status.server = "reachable";
                    status.last_load = Some(code);
                    status.restore_owed = !cleared;
                });
                true
            }
            Err(err) => {
                self.log(event, err.code());
                self.update(|status| {
                    status.server = server_state(&err);
                    status.last_load = Some(err.code());
                    status.restore_owed = true;
                });
                false
            }
        }
    }

    /// Core start: an owed restore waits for the first display state (ADR 0032 §4, priority rule 5), so
    /// nothing is sent before it is known. `on_display` pays the debt when the displays are on.
    fn startup(&mut self, owed: OwedState) {
        let port = owed.port.unwrap_or(self.config.port);
        self.pending_restore = owed.owed_base.map(|base| (base, port));
        if self.pending_restore.is_some() {
            self.update(|status| status.restore_owed = true);
        }
    }

    /// The base profile owed after a non-base load whose outcome is not known to be in place.
    fn owe_base(&mut self) {
        if let Some(base) = self.config.base_profile.clone() {
            self.pending_restore = Some((base, self.config.port));
        }
    }

    fn on_display(&mut self, state: DisplayState) {
        let off = match state {
            DisplayState::Off => true,
            DisplayState::On => false,
            DisplayState::Dimmed => return,
        };
        self.observed.display_off = Some(off);
        if !off && let Some((base, port)) = self.pending_restore.clone() {
            // One base load per event: a failed restore is retried at the next event, not
            // sent again here through the controller.
            self.try_restore(port, &base, "lighting_owed_restore");
            return;
        }
        self.evaluate();
    }

    fn evaluate(&mut self) {
        if let Some(target) = self.controller.next(&self.config, &self.observed) {
            self.apply(&target);
        }
    }

    /// One more attempt at an owed restore, on request. Only once the displays are known to be
    /// on: the display-off rule still holds while they are off, and nothing is sent before
    /// the display state is known (ADR 0032 §4).
    fn retry(&mut self) {
        if self.observed.display_off != Some(false) {
            return;
        }
        let owed = self.pending_restore.clone().or_else(|| {
            let journal = read_state(&self.state_path);
            let port = journal.port.unwrap_or(self.config.port);
            journal.owed_base.map(|base| (base, port))
        });
        if let Some((base, port)) = owed {
            self.try_restore(port, &base, "lighting_retry");
        }
    }

    /// New settings from the section. Turning the integration off restores the base profile
    /// once if PowerTamer still owns a change, including a debt found in the journal at start
    /// (ADR 0032 section 6).
    fn configure(&mut self, config: LightingConfig) {
        let owes = self.controller.restore_owed()
            || self.pending_restore.is_some()
            || read_state(&self.state_path).owed_base.is_some();
        if self.config.enabled && !config.enabled && owes {
            // At most one final load, then the integration stops: a failed one leaves the
            // debt in the journal (ADR 0032 section 6).
            self.shutdown();
            self.pending_restore = None;
        }
        if !self.config.enabled && config.enabled && self.pending_restore.is_none() {
            // Turning the integration back on takes up a debt that a failed final load left.
            let journal = read_state(&self.state_path);
            let port = journal.port.unwrap_or(config.port);
            self.pending_restore = journal.owed_base.map(|base| (base, port));
        }
        self.config = config;
        if self.config.enabled {
            self.evaluate();
        }
    }

    fn refresh(&mut self) {
        if self
            .last_refresh
            .is_some_and(|at| at.elapsed() < REFRESH_MIN_INTERVAL)
        {
            return;
        }
        self.last_refresh = Some(Instant::now());
        match self.backend.probe(self.config.port) {
            Ok(probe) => self.update(|status| {
                status.server = "reachable";
                status.protocol_version = Some(probe.version);
                status.active_profile_supported = probe.active_profile_supported;
                status.profiles = Some(probe.profiles);
            }),
            Err(err) => {
                self.log("lighting_probe", err.code());
                self.update(|status| {
                    status.server = server_state(&err);
                    status.profiles = None;
                });
            }
        }
    }

    fn capture(&mut self, name: &str) {
        let sent = self.backend.save(self.config.port, name).err().map(|err| {
            self.log("lighting_capture", err.code());
            err.code()
        });
        self.last_refresh = None;
        self.refresh();
        // A sent request is not a capture: the new name must show up in the refreshed list.
        let error = sent.or_else(|| match self.status.borrow().profiles.as_ref() {
            None => Some("not_confirmed"),
            Some(listed) if !listed.iter().any(|listed| listed == name) => Some("not_listed"),
            Some(_) => None,
        });
        self.update(|status| {
            let seq = status.last_capture.as_ref().map_or(0, |last| last.seq) + 1;
            status.last_capture = Some(Capture {
                seq,
                name: name.to_owned(),
                error,
            });
        });
    }

    fn apply(&mut self, target: &str) {
        let is_base = self.config.base_profile.as_deref() == Some(target);
        let owed_before = read_state(&self.state_path).owed_base.is_some();
        if !is_base {
            let base = self.config.base_profile.clone().unwrap_or_default();
            // Write ahead: a crash after the load must still be able to restore.
            if !self.write_state(Some(&base)) {
                self.log("lighting_load", "journal_unavailable");
                return;
            }
        }
        match self.backend.load(self.config.port, target) {
            // OpenRGB names another active profile: the target is not in place, so it is
            // neither recorded as loaded nor is any restore debt cleared. The next eligible
            // event tries again.
            Ok(LoadOutcome::Mismatch(active)) => {
                if !is_base {
                    self.owe_base();
                }
                self.log("lighting_load", "active_profile_differs");
                self.logger.warn(
                    "lighting_profile_mismatch",
                    &[("active", FieldValue::Str(&active))],
                );
                self.update(|status| {
                    status.server = "reachable";
                    status.last_load = Some("active_profile_differs");
                    status.restore_owed = true;
                });
            }
            Ok(outcome) => {
                self.controller.record_loaded(target, &self.config);
                if is_base && self.write_state(None) {
                    self.pending_restore = None;
                }
                let code = outcome_code(&outcome);
                self.log("lighting_load", code);
                let owed = self.controller.restore_owed();
                self.update(|status| {
                    status.server = "reachable";
                    status.last_load = Some(code);
                    status.restore_owed = owed;
                });
            }
            Err(err) => {
                // These fail before the load packet is written: nothing changed in OpenRGB,
                // so the write-ahead debt of this attempt is withdrawn.
                let nothing_sent = matches!(
                    err,
                    ClientError::Connect(_)
                        | ClientError::Unsupported
                        | ClientError::UnknownProfile
                        | ClientError::InvalidName
                );
                if !is_base {
                    if nothing_sent && !owed_before {
                        self.write_state(None);
                    } else if !nothing_sent {
                        // The packet may have reached OpenRGB: the base profile is owed.
                        self.owe_base();
                    }
                }
                self.log("lighting_load", err.code());
                self.logger.warn(
                    "lighting_load_failed",
                    &[("detail", FieldValue::Str(&err.to_string()))],
                );
                let owed = self.controller.restore_owed()
                    || read_state(&self.state_path).owed_base.is_some();
                self.update(|status| {
                    status.server = server_state(&err);
                    status.last_load = Some(err.code());
                    status.restore_owed = owed;
                });
            }
        }
    }

    /// Final restore on quit or disable, bounded by the client timeouts. It pays the debt that is
    /// owed, whichever base profile that was, including one found in the journal at start.
    fn shutdown(&mut self) {
        let journal = read_state(&self.state_path);
        let base = self
            .pending_restore
            .clone()
            .map(|(base, _)| base)
            .or(journal.owed_base)
            .or_else(|| {
                self.controller
                    .restore_owed()
                    .then(|| self.config.base_profile.clone())
                    .flatten()
            });
        let Some(base) = base else { return };
        let port = self
            .pending_restore
            .as_ref()
            .map(|(_, port)| *port)
            .or(journal.port)
            .unwrap_or(self.config.port);
        self.try_restore(port, &base, "lighting_shutdown_restore");
    }

    fn log(&self, event: &str, outcome: &str) {
        self.logger
            .info(event, &[("outcome", FieldValue::Str(outcome))]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Fake {
        calls: Rc<RefCell<Vec<String>>>,
        ports: Rc<RefCell<Vec<u16>>>,
        fail: Rc<RefCell<bool>>,
        mismatch: Rc<RefCell<bool>>,
        listed: Rc<RefCell<Vec<String>>>,
        save_lists: Rc<RefCell<bool>>,
        refuse: Rc<RefCell<bool>>,
    }

    impl Backend for Fake {
        fn load(&mut self, port: u16, name: &str) -> Result<LoadOutcome, ClientError> {
            self.ports.borrow_mut().push(port);
            if *self.refuse.borrow() {
                return Err(ClientError::Unsupported);
            }
            if *self.fail.borrow() {
                return Err(ClientError::Protocol("down"));
            }
            self.calls.borrow_mut().push(name.to_owned());
            if *self.mismatch.borrow() {
                return Ok(LoadOutcome::Mismatch("Nuit".into()));
            }
            Ok(LoadOutcome::RequestedUnverified)
        }

        fn probe(&mut self, _port: u16) -> Result<Probe, ClientError> {
            if *self.fail.borrow() {
                return Err(ClientError::Unsupported);
            }
            Ok(Probe {
                version: 6,
                active_profile_supported: true,
                profiles: self.listed.borrow().clone(),
            })
        }

        fn save(&mut self, _port: u16, name: &str) -> Result<(), ClientError> {
            self.calls.borrow_mut().push(format!("save:{name}"));
            if *self.save_lists.borrow() {
                self.listed.borrow_mut().push(name.to_owned());
            }
            Ok(())
        }
    }

    type Shared = (Rc<RefCell<Vec<String>>>, Rc<RefCell<bool>>);

    fn engine(dir: &str) -> (Engine<Fake>, Shared, PathBuf, watch::Receiver<Status>) {
        let path = std::env::temp_dir().join(format!("pt-lighting-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let state = path.join("lighting-state.json");
        let _ = std::fs::remove_file(&state);
        let config = LightingConfig {
            enabled: true,
            base_profile: Some("Jour".into()),
            display_off_profile: Some("Nuit".into()),
            ..LightingConfig::default()
        };
        let calls = Rc::new(RefCell::new(Vec::new()));
        let fail = Rc::new(RefCell::new(false));
        let backend = Fake {
            calls: Rc::clone(&calls),
            ports: Rc::new(RefCell::new(Vec::new())),
            fail: Rc::clone(&fail),
            mismatch: Rc::new(RefCell::new(false)),
            listed: Rc::new(RefCell::new(vec!["Jour".into(), "Nuit".into()])),
            save_lists: Rc::new(RefCell::new(true)),
            refuse: Rc::new(RefCell::new(false)),
        };
        let (status_tx, status_rx) = watch::channel(Status::default());
        let engine = Engine::new(
            config,
            state.clone(),
            backend,
            Arc::new(Logger::open(&path).unwrap()),
            status_tx,
        );
        (engine, (calls, fail), state, status_rx)
    }

    #[test]
    fn off_then_on_loads_night_then_day_and_clears_state() {
        let (mut engine, (calls, _), state, status) = engine("cycle");
        engine.on_display(DisplayState::Off);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        assert!(status.borrow().restore_owed);
        engine.on_display(DisplayState::Dimmed);
        engine.on_display(DisplayState::Off);
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
        assert!(!status.borrow().restore_owed);
    }

    #[test]
    fn unreachable_openrgb_keeps_restore_owed_and_retries_on_next_event() {
        let (mut engine, (calls, fail), state, status) = engine("fail");
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        assert_eq!(status.borrow().server, "error");
        *fail.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn restart_with_owed_restore_waits_for_the_display_state_then_loads_base_once() {
        let (mut engine, (calls, _), state, _) = engine("restart");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _, _) = engine_with_state("restart2", &state);
        next.startup(owed);
        assert!(next_calls.borrow().is_empty());
        next.on_display(DisplayState::On);
        assert_eq!(*next_calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn restart_at_night_keeps_the_debt_and_applies_the_display_off_rule() {
        let (mut engine, _, state, _) = engine("restart-night");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _, _) = engine_with_state("restart-night2", &state);
        next.startup(owed);
        next.on_display(DisplayState::Off);
        assert_eq!(*next_calls.borrow(), vec!["Nuit"]);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
    }

    #[test]
    fn a_load_that_never_left_withdraws_its_own_debt() {
        let (mut engine, _, state, _) = engine("never-left");
        *engine.backend.refuse.borrow_mut() = true;
        engine.on_display(DisplayState::Off);
        assert_eq!(read_state(&state).owed_base, None);
        *engine.backend.refuse.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        engine.on_display(DisplayState::Off);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
    }

    #[test]
    fn a_debt_from_the_journal_is_paid_at_quit_even_if_the_base_changed() {
        let (mut engine, (calls, _), state, _) = engine("quit-journal");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _, _) = engine_with_state("quit-journal2", &state);
        next.config.base_profile = None;
        next.startup(owed);
        next.shutdown();
        assert_eq!(*next_calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
        assert_eq!(calls.borrow().len(), 1);
    }

    fn engine_with_state(
        dir: &str,
        state: &Path,
    ) -> (Engine<Fake>, Shared, PathBuf, watch::Receiver<Status>) {
        let (mut engine, shared, _, status) = engine(dir);
        engine.state_path = state.to_path_buf();
        (engine, shared, state.to_path_buf(), status)
    }

    #[test]
    fn shutdown_restores_only_when_owed() {
        let (mut engine, (calls, _), _, _) = engine("shutdown");
        engine.shutdown();
        assert!(calls.borrow().is_empty());
        engine.on_display(DisplayState::Off);
        engine.shutdown();
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
    }

    #[test]
    fn wake_mismatch_keeps_restore_owed_until_a_load_is_not_contradicted() {
        let (mut engine, _, state, _) = engine("mismatch");
        let flag = Rc::clone(&engine.backend.mismatch);
        engine.on_display(DisplayState::Off);
        *flag.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        // The mismatch did not count as loaded: the next event tries again.
        *flag.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn startup_mismatch_keeps_journal_and_retries_on_display_event() {
        let (mut engine, _, state, _) = engine("startup-mismatch");
        write_owed(&engine, &state);
        let flag = Rc::clone(&engine.backend.mismatch);
        *flag.borrow_mut() = true;
        engine.startup(read_state(&state));
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        engine.on_display(DisplayState::On);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *flag.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn shutdown_mismatch_keeps_journal() {
        let (mut engine, _, state, _) = engine("shutdown-mismatch");
        let flag = Rc::clone(&engine.backend.mismatch);
        engine.on_display(DisplayState::Off);
        *flag.borrow_mut() = true;
        engine.shutdown();
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
    }

    fn write_owed(engine: &Engine<Fake>, _state: &Path) {
        assert!(engine.write_state(Some("Jour")));
    }

    #[test]
    fn startup_display_on_sends_nothing() {
        let (mut engine, (calls, _), _, _) = engine("startup");
        engine.on_display(DisplayState::On);
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn disabling_restores_the_base_profile_once() {
        let (mut engine, (calls, _), _, _) = engine("disable");
        engine.on_display(DisplayState::Off);
        engine.configure(LightingConfig::default());
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        engine.on_display(DisplayState::On);
        assert_eq!(calls.borrow().len(), 2);
    }

    #[test]
    fn enabling_while_displays_are_off_applies_the_rule() {
        let (mut engine, (calls, _), _, _) = engine("enable");
        engine.configure(LightingConfig::default());
        engine.on_display(DisplayState::Off);
        assert!(calls.borrow().is_empty());
        engine.configure(LightingConfig {
            enabled: true,
            base_profile: Some("Jour".into()),
            display_off_profile: Some("Nuit".into()),
            ..LightingConfig::default()
        });
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
    }

    #[test]
    fn refresh_reports_profiles_and_is_throttled() {
        let (mut engine, (_, fail), _, status) = engine("refresh");
        engine.refresh();
        assert_eq!(status.borrow().server, "reachable");
        assert_eq!(status.borrow().profiles.as_ref().map(Vec::len), Some(2));
        *fail.borrow_mut() = true;
        engine.refresh();
        assert_eq!(status.borrow().server, "reachable");
    }

    #[test]
    fn capture_saves_then_refreshes_and_records_the_outcome() {
        let (mut engine, (calls, _), _, status) = engine("capture");
        engine.capture("Capture 1");
        assert_eq!(*calls.borrow(), vec!["save:Capture 1"]);
        assert_eq!(capture_of(&status), Some(("Capture 1".to_owned(), None)));
    }

    #[test]
    fn capture_missing_from_the_refreshed_list_is_not_confirmed() {
        let (mut engine, _, _, status) = engine("capture-missing");
        *engine.backend.save_lists.borrow_mut() = false;
        engine.capture("Capture 1");
        assert_eq!(
            capture_of(&status),
            Some(("Capture 1".to_owned(), Some("not_listed")))
        );
    }

    #[test]
    fn capture_with_unreachable_server_is_not_confirmed() {
        let (mut engine, (_, fail), _, status) = engine("capture-down");
        *fail.borrow_mut() = true;
        engine.capture("Capture 1");
        assert_eq!(
            capture_of(&status),
            Some(("Capture 1".to_owned(), Some("not_confirmed")))
        );
    }

    #[test]
    fn a_later_list_containing_the_name_is_confirmed_by_the_next_capture() {
        let (mut engine, _, _, status) = engine("capture-later");
        *engine.backend.save_lists.borrow_mut() = false;
        engine.capture("Capture 1");
        engine.backend.listed.borrow_mut().push("Capture 1".into());
        engine.capture("Capture 1");
        assert_eq!(capture_of(&status), Some(("Capture 1".to_owned(), None)));
    }

    #[test]
    fn retry_pays_an_owed_restore_when_the_displays_are_on() {
        let (mut engine, (calls, fail), state, _) = engine("retry");
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *fail.borrow_mut() = false;
        engine.retry();
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn ambiguous_initial_off_failure_restores_on_next_wake() {
        let (mut engine, (calls, fail), state, _) = engine("ambiguous-off");
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::Off);
        // The load may have reached OpenRGB: the write-ahead debt stays.
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *fail.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn ambiguous_initial_off_failure_keeps_the_debt_while_the_wake_restore_fails() {
        let (mut engine, (calls, fail), state, _) = engine("ambiguous-off-down");
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::Off);
        engine.on_display(DisplayState::On);
        assert!(calls.borrow().is_empty());
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *fail.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn initial_off_mismatch_restores_on_next_wake() {
        let (mut engine, (calls, _), state, _) = engine("mismatch-off");
        let flag = Rc::clone(&engine.backend.mismatch);
        *flag.borrow_mut() = true;
        engine.on_display(DisplayState::Off);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *flag.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn disabling_pays_a_debt_found_in_the_journal_at_start() {
        let (mut engine, (calls, _), state, _) = engine("disable-journal");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _, _) = engine_with_state("disable-journal2", &state);
        next.startup(owed);
        next.configure(LightingConfig::default());
        assert_eq!(*next_calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
        next.on_display(DisplayState::On);
        assert_eq!(next_calls.borrow().len(), 1);
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn a_load_that_never_left_does_not_show_a_restore_pending() {
        let (mut engine, _, _, status) = engine("never-left-status");
        *engine.backend.refuse.borrow_mut() = true;
        engine.on_display(DisplayState::Off);
        assert!(!status.borrow().restore_owed);
    }

    #[test]
    fn startup_debt_then_night_load_sends_one_base_load_on_wake() {
        let (mut engine, (calls, _), state, _) = engine("startup-night-wake");
        write_owed(&engine, &state);
        engine.startup(read_state(&state));
        engine.on_display(DisplayState::Off);
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn startup_debt_is_paid_on_the_journaled_port() {
        let (mut engine, _, state, _) = engine("startup-port");
        let ports = Rc::clone(&engine.backend.ports);
        let owed = OwedState {
            schema_version: STATE_SCHEMA,
            owed_base: Some("Jour".into()),
            port: Some(7000),
        };
        engine.startup(owed);
        engine.on_display(DisplayState::On);
        assert_eq!(*ports.borrow(), vec![7000]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    fn capture_of(status: &watch::Receiver<Status>) -> Option<(String, Option<&'static str>)> {
        status
            .borrow()
            .last_capture
            .as_ref()
            .map(|capture| (capture.name.clone(), capture.error))
    }

    #[test]
    fn each_capture_gets_a_new_number_even_with_the_same_outcome() {
        let (mut engine, (_, fail), _, status) = engine("capture-seq");
        *fail.borrow_mut() = true;
        engine.capture("Capture 1");
        let first = status.borrow().last_capture.clone().unwrap();
        let mut seen = status.clone();
        seen.mark_unchanged();
        engine.capture("Capture 1");
        let second = status.borrow().last_capture.clone().unwrap();
        assert_eq!((first.seq, second.seq), (1, 2));
        assert_eq!(
            (second.name.as_str(), second.error),
            ("Capture 1", Some("not_confirmed"))
        );
        // The repeated failure is still published, so the page can end the second attempt.
        assert!(seen.has_changed().unwrap());
    }

    #[test]
    fn retry_publishes_the_restored_state() {
        let (mut engine, (calls, fail), state, status) = engine("retry-status");
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        assert!(status.borrow().restore_owed);
        assert_eq!(status.borrow().last_load, Some("protocol_error"));
        *fail.borrow_mut() = false;
        engine.retry();
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
        assert!(!status.borrow().restore_owed);
        assert_eq!(status.borrow().last_load, Some("requested_unverified"));
        // Nothing is left to pay at the next event.
        engine.on_display(DisplayState::On);
        assert_eq!(calls.borrow().len(), 2);
    }

    #[test]
    fn a_debt_found_at_start_shows_as_owed_before_the_first_display_state() {
        let (mut engine, (calls, _), state, status) = engine("startup-status");
        write_owed(&engine, &state);
        engine.startup(read_state(&state));
        assert!(status.borrow().restore_owed);
        assert!(calls.borrow().is_empty());
        engine.on_display(DisplayState::On);
        assert!(!status.borrow().restore_owed);
        assert_eq!(status.borrow().last_load, Some("requested_unverified"));
    }

    #[test]
    fn retry_sends_nothing_before_the_display_state_is_known() {
        let (mut engine, (calls, _), state, _) = engine("retry-unknown");
        write_owed(&engine, &state);
        engine.startup(read_state(&state));
        engine.retry();
        assert!(calls.borrow().is_empty());
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
    }

    #[test]
    fn enabling_before_the_display_state_is_known_sends_nothing() {
        let (mut engine, (calls, _), _, _) = engine("enable-unknown");
        engine.configure(LightingConfig::default());
        engine.configure(LightingConfig {
            enabled: true,
            base_profile: Some("Jour".into()),
            display_off_profile: Some("Nuit".into()),
            ..LightingConfig::default()
        });
        assert!(calls.borrow().is_empty());
        engine.on_display(DisplayState::Off);
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
    }

    #[test]
    fn a_failed_final_load_at_disable_is_paid_after_turning_back_on() {
        let (mut engine, (calls, fail), state, _) = engine("disable-fail");
        let config = engine.config.clone();
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.configure(LightingConfig::default());
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *fail.borrow_mut() = false;
        // Disabled: the one final load was spent, nothing more is sent.
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
        engine.configure(config);
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }
}
