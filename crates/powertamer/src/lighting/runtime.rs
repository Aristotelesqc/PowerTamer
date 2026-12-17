//! The lighting worker: one thread, one attempt per event, never on the message loop and
//! never able to delay monitor off or restore (ADR 0032 sections 1, 5 and 6).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::client::{Client, ClientError, LoadOutcome, Timeouts};
use super::config::{self, LightingConfig};
use super::resolve::{Controller, Observed};
use crate::events::DisplayState;
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::log::{FieldValue, Logger};

/// How long the core waits for the final restore at shutdown.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(2500);
const STATE_SCHEMA: u32 = 1;

enum Event {
    Display(DisplayState),
    Shutdown(Sender<()>),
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

pub struct LightingHandle {
    tx: Sender<Event>,
}

impl LightingHandle {
    /// Starts the worker when the integration is enabled or a restore is owed.
    pub fn start(config_dir: &Path, journal_dir: &Path, logger: Arc<Logger>) -> Option<Self> {
        let config = match LightingConfig::load(&config::config_path(config_dir)) {
            Ok(config) => config,
            Err(err) => {
                logger.warn(
                    "lighting_config_rejected",
                    &[("reason", FieldValue::Str(&format!("{err:?}")))],
                );
                LightingConfig::default()
            }
        };
        let state_path = journal_dir.join("lighting-state.json");
        let owed = read_state(&state_path);
        if !config.enabled && owed.owed_base.is_none() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("powertamer-lighting".to_owned())
            .spawn(move || {
                let mut engine = Engine::new(config, state_path, RealBackend, logger);
                engine.startup(owed);
                while let Ok(event) = rx.recv() {
                    match event {
                        Event::Display(state) => engine.on_display(state),
                        Event::Shutdown(ack) => {
                            engine.shutdown();
                            let _ = ack.send(());
                            break;
                        }
                    }
                }
            });
        spawned.ok().map(|_| Self { tx })
    }

    /// Non-blocking: forwards a console display state change.
    pub fn display_state(&self, state: DisplayState) {
        let _ = self.tx.send(Event::Display(state));
    }
}

impl Drop for LightingHandle {
    fn drop(&mut self) {
        let (ack_tx, ack_rx) = mpsc::channel();
        if self.tx.send(Event::Shutdown(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(SHUTDOWN_WAIT);
        }
    }
}

trait Backend {
    fn load(&mut self, port: u16, name: &str) -> Result<LoadOutcome, ClientError>;
}

struct RealBackend;

impl Backend for RealBackend {
    fn load(&mut self, port: u16, name: &str) -> Result<LoadOutcome, ClientError> {
        Client::connect(port, Timeouts::default())?.load_profile(name)
    }
}

struct Engine<B: Backend> {
    config: LightingConfig,
    controller: Controller,
    observed: Observed,
    state_path: PathBuf,
    backend: B,
    logger: Arc<Logger>,
}

fn read_state(path: &Path) -> OwedState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<OwedState>(&text).ok())
        .filter(|state| state.schema_version == STATE_SCHEMA)
        .unwrap_or_default()
}

impl<B: Backend> Engine<B> {
    fn new(config: LightingConfig, state_path: PathBuf, backend: B, logger: Arc<Logger>) -> Self {
        Self {
            config,
            controller: Controller::default(),
            observed: Observed::default(),
            state_path,
            backend,
            logger,
        }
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

    /// Core start: restore once if a previous run left the lighting away from the base.
    fn startup(&mut self, owed: OwedState) {
        let Some(base) = owed.owed_base else { return };
        let port = owed.port.unwrap_or(self.config.port);
        match self.backend.load(port, &base) {
            Ok(_) => {
                self.write_state(None);
                self.log("lighting_owed_restore", "ok");
            }
            Err(err) => self.log("lighting_owed_restore", err.code()),
        }
    }

    fn on_display(&mut self, state: DisplayState) {
        match state {
            DisplayState::Off => self.observed.display_off = true,
            DisplayState::On => self.observed.display_off = false,
            DisplayState::Dimmed => return,
        }
        if let Some(target) = self.controller.next(&self.config, &self.observed) {
            self.apply(&target);
        }
    }

    fn apply(&mut self, target: &str) {
        let is_base = self.config.base_profile.as_deref() == Some(target);
        if !is_base {
            let base = self.config.base_profile.clone().unwrap_or_default();
            // Write ahead: a crash after the load must still be able to restore.
            if !self.write_state(Some(&base)) {
                self.log("lighting_load", "journal_unavailable");
                return;
            }
        }
        match self.backend.load(self.config.port, target) {
            Ok(outcome) => {
                self.controller.record_loaded(target, &self.config);
                if is_base {
                    self.write_state(None);
                }
                let code = match outcome {
                    LoadOutcome::Verified => "verified",
                    LoadOutcome::RequestedUnverified => "requested_unverified",
                    LoadOutcome::Mismatch(_) => "active_profile_differs",
                };
                self.log("lighting_load", code);
            }
            Err(err) => {
                self.log("lighting_load", err.code());
                self.logger.warn(
                    "lighting_load_failed",
                    &[("detail", FieldValue::Str(&err.to_string()))],
                );
            }
        }
    }

    /// Final restore on quit, bounded by the client timeouts.
    fn shutdown(&mut self) {
        if !self.controller.restore_owed() {
            return;
        }
        if let Some(base) = self.config.base_profile.clone() {
            self.apply(&base);
        }
    }

    fn log(&self, event: &str, outcome: &str) {
        self.logger
            .info(event, &[("outcome", FieldValue::Str(outcome))]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::config::{Rule, Trigger};
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Fake {
        calls: Rc<RefCell<Vec<String>>>,
        fail: Rc<RefCell<bool>>,
    }

    impl Backend for Fake {
        fn load(&mut self, _port: u16, name: &str) -> Result<LoadOutcome, ClientError> {
            if *self.fail.borrow() {
                return Err(ClientError::Protocol("down"));
            }
            self.calls.borrow_mut().push(name.to_owned());
            Ok(LoadOutcome::RequestedUnverified)
        }
    }

    type Shared = (Rc<RefCell<Vec<String>>>, Rc<RefCell<bool>>);

    fn engine(dir: &str) -> (Engine<Fake>, Shared, PathBuf) {
        let path = std::env::temp_dir().join(format!("pt-lighting-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let state = path.join("lighting-state.json");
        let _ = std::fs::remove_file(&state);
        let config = LightingConfig {
            enabled: true,
            base_profile: Some("Jour".into()),
            rules: vec![Rule {
                trigger: Trigger::DisplayOff,
                profile: "Nuit".into(),
            }],
            ..LightingConfig::default()
        };
        let calls = Rc::new(RefCell::new(Vec::new()));
        let fail = Rc::new(RefCell::new(false));
        let backend = Fake {
            calls: Rc::clone(&calls),
            fail: Rc::clone(&fail),
        };
        let engine = Engine::new(
            config,
            state.clone(),
            backend,
            Arc::new(Logger::open(&path).unwrap()),
        );
        (engine, (calls, fail), state)
    }

    #[test]
    fn off_then_on_loads_night_then_day_and_clears_state() {
        let (mut engine, (calls, _), state) = engine("cycle");
        engine.on_display(DisplayState::Off);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        engine.on_display(DisplayState::Dimmed);
        engine.on_display(DisplayState::Off);
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn unreachable_openrgb_keeps_restore_owed_and_retries_on_next_event() {
        let (mut engine, (calls, fail), state) = engine("fail");
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
        *fail.borrow_mut() = false;
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn restart_with_owed_restore_loads_base_once() {
        let (mut engine, (calls, _), state) = engine("restart");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _) = engine_with_state("restart2", &state);
        next.startup(owed);
        assert_eq!(*next_calls.borrow(), vec!["Jour"]);
        assert_eq!(calls.borrow().len(), 1);
    }

    fn engine_with_state(dir: &str, state: &Path) -> (Engine<Fake>, Shared, PathBuf) {
        let (mut engine, shared, _) = engine(dir);
        engine.state_path = state.to_path_buf();
        (engine, shared, state.to_path_buf())
    }

    #[test]
    fn shutdown_restores_only_when_owed() {
        let (mut engine, (calls, _), _) = engine("shutdown");
        engine.shutdown();
        assert!(calls.borrow().is_empty());
        engine.on_display(DisplayState::Off);
        engine.shutdown();
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
    }

    #[test]
    fn startup_display_on_sends_nothing() {
        let (mut engine, (calls, _), _) = engine("startup");
        engine.on_display(DisplayState::On);
        assert!(calls.borrow().is_empty());
    }
}
