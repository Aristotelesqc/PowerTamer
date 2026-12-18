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

/// How long the core waits for the final restore at a user quit. Best effort: one load can take
/// about 7 s in the worst case (1 s connect and three 2 s replies). If it does not finish, the
/// debt stays in the journal and is paid at the next start.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(2500);
const STATE_SCHEMA: u32 = 1;

enum Event {
    Display(DisplayState),
    /// Whether this session is the one shown on the physical console (ADR 0032 §6).
    Console(bool),
    /// The machine is suspending: the display state is unknown until a fresh one arrives.
    Suspend,
    Shutdown(Sender<()>),
}

/// Owed-restore record (ADR 0032 section 5). Written before any load that leaves the base
/// profile and cleared once the base profile is loaded again.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwedState {
    schema_version: u32,
    owed_base: Option<String>,
    /// Read for compatibility with journals written by earlier builds and never written: a
    /// debt is always paid on the configured port, where OpenRGB listens now.
    #[serde(default, skip_serializing)]
    port: Option<u16>,
}

pub struct LightingHandle {
    tx: Sender<Event>,
    /// Set only by a user quit. Any other exit (installer, update, Windows ending the session,
    /// a panic or a message-loop failure) keeps the owed restore in the journal for the next
    /// start, so the lights never come on at night by themselves (ADR 0032 §6).
    restore_at_exit: bool,
}

impl LightingHandle {
    /// Starts the worker when the integration is enabled or a restore is owed.
    /// `console` says whether this session is the one shown on the physical console; only that
    /// session sends anything to OpenRGB.
    pub fn start(
        config_dir: &Path,
        journal_dir: &Path,
        console: bool,
        logger: Arc<Logger>,
    ) -> Option<Self> {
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
        let owed = load_state(&state_path).unwrap_or_else(|()| {
            // Fail safe: a journal that exists but cannot be read may hold a night debt, so the
            // configured base profile is owed (ADR 0032 §5).
            logger.warn("lighting_state_unreadable", &[]);
            OwedState {
                schema_version: STATE_SCHEMA,
                owed_base: config.base_profile.clone(),
                port: None,
            }
        });
        if !config.enabled && owed.owed_base.is_none() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("powertamer-lighting".to_owned())
            .spawn(move || {
                let mut engine = Engine::new(config, state_path, RealBackend, logger);
                engine.console = console;
                engine.startup(owed);
                while let Ok(event) = rx.recv() {
                    match event {
                        Event::Display(state) => engine.on_display(state),
                        Event::Console(console) => engine.on_console(console),
                        Event::Suspend => engine.on_suspend(),
                        Event::Shutdown(ack) => {
                            engine.shutdown();
                            let _ = ack.send(());
                            break;
                        }
                    }
                }
            });
        spawned.ok().map(|_| Self {
            tx,
            restore_at_exit: false,
        })
    }

    /// Non-blocking: forwards a console display state change.
    pub fn display_state(&self, state: DisplayState) {
        let _ = self.tx.send(Event::Display(state));
    }

    /// Non-blocking: this session became, or stopped being, the one shown on the console.
    pub fn console(&self, console: bool) {
        let _ = self.tx.send(Event::Console(console));
    }

    /// Non-blocking: the machine is suspending. Nothing is sent until a fresh display state
    /// arrives after resume (ADR 0032 §4: night first).
    pub fn suspend(&self) {
        let _ = self.tx.send(Event::Suspend);
    }

    /// The user chose Quit: the owed restore is paid at exit, within `SHUTDOWN_WAIT`.
    pub fn restore_on_user_quit(&mut self) {
        self.restore_at_exit = true;
    }

    /// Windows is shutting down, restarting or logging off: nothing is sent to OpenRGB at exit
    /// and the exit does not wait for it, even after a user quit. An owed restore stays in the
    /// journal and is paid at the next start once the display state is known (ADR 0032 §6).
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
    /// Base profile still owed: found in the journal at start, or left by a non-base load that
    /// may have reached OpenRGB but is not known to be in place (post-send failure or mismatch).
    /// Paid at the next display `On`, on the configured port (ADR 0032 section 5).
    pending_restore: Option<String>,
    /// Only the session shown on the console drives the lighting (ADR 0032 §6).
    console: bool,
}

fn outcome_code(outcome: &LoadOutcome) -> &'static str {
    match outcome {
        LoadOutcome::Verified => "verified",
        LoadOutcome::RequestedUnverified => "requested_unverified",
        LoadOutcome::Mismatch(_) => "active_profile_differs",
    }
}

/// False only for errors known to happen before the load packet is written (OpenRGB did not
/// change); anything else is treated as possibly sent.
fn may_have_sent(err: &ClientError) -> bool {
    !matches!(
        err,
        ClientError::Connect(_)
            | ClientError::Unsupported
            | ClientError::UnknownProfile
            | ClientError::InvalidName
    )
}

/// A missing journal owes nothing. One that exists but cannot be read or parsed, or that has
/// another schema, is an error: the caller treats it as a debt (fail safe).
fn load_state(path: &Path) -> Result<OwedState, ()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(OwedState::default()),
        Err(_) => return Err(()),
    };
    serde_json::from_str::<OwedState>(&text)
        .ok()
        .filter(|state| state.schema_version == STATE_SCHEMA)
        .ok_or(())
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
            pending_restore: None,
            console: true,
        }
    }

    fn write_state(&self, owed_base: Option<&str>) -> bool {
        let state = OwedState {
            schema_version: STATE_SCHEMA,
            owed_base: owed_base.map(str::to_owned),
            port: None,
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
    fn try_restore(&mut self, base: &str, event: &str) -> bool {
        match self.backend.load(self.config.port, base) {
            Ok(LoadOutcome::Mismatch(_)) => {
                self.controller.forget();
                self.log(event, "active_profile_differs");
                false
            }
            Ok(outcome) => {
                self.write_state(None);
                self.log(event, outcome_code(&outcome));
                true
            }
            Err(err) => {
                if may_have_sent(&err) {
                    self.controller.forget();
                }
                self.log(event, err.code());
                false
            }
        }
    }

    /// Core start: an owed restore waits for the first display state (ADR 0032 §4, priority rule 5), so
    /// nothing is sent before it is known. `on_display` pays the debt when the displays are on.
    /// The restore target is the user's current base profile when the integration is on, so a
    /// base chosen since the debt was written is the one paid (ADR 0032 section 5).
    fn startup(&mut self, owed: OwedState) {
        let current = self
            .config
            .enabled
            .then(|| self.config.base_profile.clone())
            .flatten();
        self.pending_restore = owed.owed_base.map(|journaled| current.unwrap_or(journaled));
    }

    /// The base profile owed after a non-base load whose outcome is not known to be in place.
    fn owe_base(&mut self) {
        if let Some(base) = self.config.base_profile.clone() {
            self.pending_restore = Some(base);
        }
    }

    fn on_display(&mut self, state: DisplayState) {
        match state {
            DisplayState::Off => self.observed.display_off = Some(true),
            DisplayState::On => self.observed.display_off = Some(false),
            DisplayState::Dimmed => return,
        }
        self.evaluate();
    }

    /// A session that is not on the console sends nothing. Another session may change the
    /// lighting meanwhile, so coming back to the console sends the current target once a
    /// display state is known. Leaving the console forgets the display state: a state kept
    /// from before could be stale, and the lights must not come on while the displays are off.
    /// A display state received while in the background still counts.
    fn on_console(&mut self, console: bool) {
        if console == self.console {
            return;
        }
        self.console = console;
        if console {
            self.controller.resync();
            self.evaluate();
        } else {
            self.observed.display_off = None;
        }
    }

    /// Suspend: the display state is unknown until a fresh one arrives after resume.
    fn on_suspend(&mut self) {
        self.observed.display_off = None;
    }

    fn evaluate(&mut self) {
        if !self.console {
            return;
        }
        if self.observed.display_off == Some(false)
            && let Some(base) = self.pending_restore.clone()
        {
            if self.try_restore(&base, "lighting_owed_restore") {
                self.pending_restore = None;
                self.controller.clear();
            }
            // One base load per event: a failed restore is retried at the next event, not
            // sent again here through the controller.
            return;
        }
        if let Some(target) = self.controller.next(&self.config, &self.observed) {
            self.apply(&target);
        }
    }

    fn apply(&mut self, target: &str) {
        let is_base = self.config.base_profile.as_deref() == Some(target);
        let owed_before =
            load_state(&self.state_path).map_or(true, |state| state.owed_base.is_some());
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
                self.controller.forget();
                if !is_base {
                    self.owe_base();
                }
                self.log("lighting_load", "active_profile_differs");
                self.logger.warn(
                    "lighting_profile_mismatch",
                    &[("active", FieldValue::Str(&active))],
                );
            }
            Ok(outcome) => {
                self.controller.record_loaded(target, &self.config);
                if is_base && self.write_state(None) {
                    self.pending_restore = None;
                }
                self.log("lighting_load", outcome_code(&outcome));
            }
            Err(err) => {
                // These fail before the load packet is written: nothing changed in OpenRGB,
                // so the write-ahead debt of this attempt is withdrawn.
                let nothing_sent = !may_have_sent(&err);
                if !nothing_sent {
                    self.controller.forget();
                }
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
            }
        }
    }

    /// Final restore on quit, bounded by the client timeouts. It pays the debt that is owed,
    /// whichever base profile that was, including one found in the journal at start.
    /// A background or remote session sends nothing, even at a user quit: the debt stays in
    /// the journal for the next start on the console (ADR 0032 §6).
    fn shutdown(&mut self) {
        if !self.console {
            self.log("lighting_shutdown_restore", "not_console");
            return;
        }
        // An unreadable journal may hold a debt: the configured base profile is owed.
        let journaled = load_state(&self.state_path).map_or_else(
            |()| self.config.base_profile.clone(),
            |state| state.owed_base,
        );
        let base = self.pending_restore.clone().or(journaled).or_else(|| {
            self.controller
                .restore_owed()
                .then(|| self.config.base_profile.clone())
                .flatten()
        });
        let Some(base) = base else { return };
        if self.try_restore(&base, "lighting_shutdown_restore") {
            self.pending_restore = None;
            self.controller.clear();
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
        ports: Rc<RefCell<Vec<u16>>>,
        fail: Rc<RefCell<bool>>,
        mismatch: Rc<RefCell<bool>>,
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
            ports: Rc::new(RefCell::new(Vec::new())),
            fail: Rc::clone(&fail),
            mismatch: Rc::new(RefCell::new(false)),
            refuse: Rc::new(RefCell::new(false)),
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
    fn restart_with_owed_restore_waits_for_the_display_state_then_loads_base_once() {
        let (mut engine, (calls, _), state) = engine("restart");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _) = engine_with_state("restart2", &state);
        next.startup(owed);
        assert!(next_calls.borrow().is_empty());
        next.on_display(DisplayState::On);
        assert_eq!(*next_calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn restart_at_night_keeps_the_debt_and_applies_the_display_off_rule() {
        let (mut engine, _, state) = engine("restart-night");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _) = engine_with_state("restart-night2", &state);
        next.startup(owed);
        next.on_display(DisplayState::Off);
        assert_eq!(*next_calls.borrow(), vec!["Nuit"]);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
    }

    #[test]
    fn a_load_that_never_left_withdraws_its_own_debt() {
        let (mut engine, _, state) = engine("never-left");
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
        let (mut engine, (calls, _), state) = engine("quit-journal");
        engine.on_display(DisplayState::Off);
        let owed = read_state(&state);
        let (mut next, (next_calls, _), _) = engine_with_state("quit-journal2", &state);
        next.config.base_profile = None;
        next.startup(owed);
        next.shutdown();
        assert_eq!(*next_calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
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
    fn wake_mismatch_keeps_restore_owed_until_a_load_is_not_contradicted() {
        let (mut engine, _, state) = engine("mismatch");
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
        let (mut engine, _, state) = engine("startup-mismatch");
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
        let (mut engine, _, state) = engine("shutdown-mismatch");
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
        let (mut engine, (calls, _), _) = engine("startup");
        engine.on_display(DisplayState::On);
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn ambiguous_initial_off_failure_restores_on_next_wake() {
        let (mut engine, (calls, fail), state) = engine("ambiguous-off");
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
        let (mut engine, (calls, fail), state) = engine("ambiguous-off-down");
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
        let (mut engine, (calls, _), state) = engine("mismatch-off");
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
    fn startup_debt_then_night_load_sends_one_base_load_on_wake() {
        let (mut engine, (calls, _), state) = engine("startup-night-wake");
        write_owed(&engine, &state);
        engine.startup(read_state(&state));
        engine.on_display(DisplayState::Off);
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn a_journaled_debt_is_paid_on_the_configured_port() {
        let (mut engine, _, state) = engine("startup-port");
        engine.config.port = 7000;
        let ports = Rc::clone(&engine.backend.ports);
        let owed: OwedState =
            serde_json::from_str(r#"{"schema_version":1,"owed_base":"Jour","port":6742}"#).unwrap();
        engine.startup(owed);
        engine.on_display(DisplayState::On);
        assert_eq!(*ports.borrow(), vec![7000]);
        assert_eq!(read_state(&state).owed_base, None);
        // The port is read for compatibility, never written back.
        assert!(!std::fs::read_to_string(&state).unwrap().contains("port"));
    }

    #[test]
    fn wake_failure_after_send_does_not_skip_the_next_night_load() {
        let (mut engine, (calls, fail), _) = engine("wake-fail-night");
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        *fail.borrow_mut() = false;
        engine.on_display(DisplayState::Off);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Nuit"]);
    }

    #[test]
    fn wake_mismatch_does_not_skip_the_next_night_load() {
        let (mut engine, (calls, _), _) = engine("wake-mismatch-night");
        let flag = Rc::clone(&engine.backend.mismatch);
        engine.on_display(DisplayState::Off);
        *flag.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        *flag.borrow_mut() = false;
        engine.on_display(DisplayState::Off);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Jour", "Nuit"]);
    }

    #[test]
    fn failed_owed_restore_does_not_skip_the_next_night_load() {
        let (mut engine, (calls, fail), state) = engine("owed-fail-night");
        write_owed(&engine, &state);
        engine.startup(read_state(&state));
        engine.on_display(DisplayState::Off);
        *fail.borrow_mut() = true;
        engine.on_display(DisplayState::On);
        *fail.borrow_mut() = false;
        engine.on_display(DisplayState::Off);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Nuit"]);
    }

    #[test]
    fn a_debt_is_paid_with_the_current_base_profile() {
        let (mut engine, (calls, _), state) = engine("startup-current-base");
        assert!(engine.write_state(Some("Ancien")));
        engine.startup(read_state(&state));
        engine.on_display(DisplayState::On);
        assert_eq!(*calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn an_unreadable_journal_counts_as_a_debt_and_a_missing_one_does_not() {
        let (mut engine, (calls, _), state) = engine("unreadable");
        assert_eq!(load_state(&state), Ok(OwedState::default()));
        std::fs::write(&state, "{not json").unwrap();
        assert_eq!(load_state(&state), Err(()));
        std::fs::write(&state, r#"{"schema_version":99,"owed_base":null}"#).unwrap();
        assert_eq!(load_state(&state), Err(()));
        engine.shutdown();
        assert_eq!(*calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn a_background_session_sends_nothing() {
        let (mut engine, (calls, _), state) = engine("background");
        engine.console = false;
        engine.on_display(DisplayState::Off);
        engine.on_display(DisplayState::On);
        assert!(calls.borrow().is_empty());
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn coming_back_to_the_console_applies_the_current_target_once() {
        let (mut engine, (calls, _), _) = engine("console-back");
        engine.on_display(DisplayState::Off);
        engine.on_console(false);
        engine.on_display(DisplayState::On);
        engine.on_display(DisplayState::Off);
        engine.on_console(true);
        engine.on_console(true);
        assert_eq!(*calls.borrow(), vec!["Nuit", "Nuit"]);
    }

    #[test]
    fn coming_back_to_the_console_before_the_display_state_sends_nothing() {
        let (mut engine, (calls, _), _) = engine("console-unknown");
        engine.console = false;
        engine.on_console(true);
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn a_debt_waits_while_the_session_is_in_the_background() {
        let (mut engine, (calls, _), state) = engine("console-debt");
        write_owed(&engine, &state);
        engine.startup(read_state(&state));
        engine.console = false;
        engine.on_display(DisplayState::On);
        assert!(calls.borrow().is_empty());
        engine.on_console(true);
        assert_eq!(*calls.borrow(), vec!["Jour"]);
        assert_eq!(read_state(&state).owed_base, None);
    }

    #[test]
    fn a_quit_from_a_background_or_remote_session_sends_nothing() {
        let (mut engine, (calls, _), state) = engine("remote-quit");
        engine.on_display(DisplayState::Off);
        engine.on_console(false);
        engine.shutdown();
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
        assert_eq!(read_state(&state).owed_base.as_deref(), Some("Jour"));
    }

    #[test]
    fn only_a_user_quit_waits_for_the_final_restore() {
        let (tx, rx) = mpsc::channel();
        // Installer WM_CLOSE, update, panic: nothing is asked of the worker.
        drop(LightingHandle {
            tx: tx.clone(),
            restore_at_exit: false,
        });
        assert!(rx.try_recv().is_err());
        // A user quit followed by WM_ENDSESSION keeps the debt.
        let mut handle = LightingHandle {
            tx: tx.clone(),
            restore_at_exit: false,
        };
        handle.restore_on_user_quit();
        handle.keep_debt_for_next_start();
        drop(handle);
        assert!(rx.try_recv().is_err());
        // A user quit asks for the final restore.
        let acker = std::thread::spawn(move || match rx.recv() {
            Ok(Event::Shutdown(ack)) => ack.send(()).is_ok(),
            _ => false,
        });
        let mut handle = LightingHandle {
            tx,
            restore_at_exit: false,
        };
        handle.restore_on_user_quit();
        drop(handle);
        assert!(acker.join().unwrap());
    }

    #[test]
    fn a_display_state_kept_from_before_the_background_is_not_trusted() {
        let (mut engine, (calls, _), _) = engine("stale-display");
        engine.on_display(DisplayState::On);
        engine.on_console(false);
        // Displays went off while this session was away, and it heard nothing.
        engine.on_console(true);
        assert!(calls.borrow().is_empty());
        engine.on_display(DisplayState::Off);
        assert_eq!(*calls.borrow(), vec!["Nuit"]);
    }

    #[test]
    fn suspend_forgets_the_display_state() {
        let (mut engine, (calls, _), _) = engine("suspend");
        engine.on_display(DisplayState::On);
        engine.on_suspend();
        engine.on_console(false);
        engine.on_console(true);
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn coming_back_to_the_console_owes_no_restore_by_itself() {
        let (mut engine, (calls, _), state) = engine("resync-owes-nothing");
        engine.console = false;
        engine.on_console(true);
        engine.shutdown();
        assert!(calls.borrow().is_empty());
        assert_eq!(read_state(&state).owed_base, None);
    }

    fn read_state(path: &Path) -> OwedState {
        load_state(path).unwrap()
    }
}
