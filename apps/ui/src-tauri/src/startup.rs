use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
type Outcome = Result<(), &'static str>;

#[derive(Clone)]
pub struct Startup(Arc<Mutex<Option<Sender<Outcome>>>>);

impl Startup {
    pub fn new() -> (Self, Receiver<Outcome>) {
        let (sender, receiver) = mpsc::channel();
        (Self(Arc::new(Mutex::new(Some(sender)))), receiver)
    }

    pub fn finish(&self, complete: impl FnOnce() -> Outcome) {
        let sender = self.0.lock().unwrap().take();
        if let Some(sender) = sender {
            let _ = sender.send(complete());
        }
    }

    pub fn watch(
        self,
        result: Receiver<Outcome>,
        on_failure: impl FnOnce(&str) + Send + 'static,
    ) -> io::Result<()> {
        thread::Builder::new()
            .name("ui-startup".into())
            .spawn(move || {
                if let Err(code) = self.wait(result, STARTUP_TIMEOUT) {
                    on_failure(code);
                }
            })?;
        Ok(())
    }

    fn wait(&self, result: Receiver<Outcome>, timeout: Duration) -> Outcome {
        match result.recv_timeout(timeout) {
            Ok(outcome) => outcome,
            Err(RecvTimeoutError::Timeout) => {
                self.0.lock().unwrap().take();
                Err("UI_STARTUP_TIMEOUT")
            }
            Err(RecvTimeoutError::Disconnected) => Err("UI_STARTUP_LOST"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_startup_completes_once() {
        let (startup, result) = Startup::new();
        startup.finish(|| Ok(()));
        startup.finish(|| panic!("startup already completed"));
        assert_eq!(startup.wait(result, Duration::ZERO), Ok(()));
    }

    #[test]
    fn startup_reports_a_failure_without_waiting_for_the_deadline() {
        let (startup, result) = Startup::new();
        startup.finish(|| Err("UI_FRONTEND_START_FAILED"));
        assert_eq!(
            startup.wait(result, Duration::ZERO),
            Err("UI_FRONTEND_START_FAILED")
        );
    }

    #[test]
    fn missing_startup_report_times_out() {
        let (startup, result) = Startup::new();
        assert_eq!(
            startup.wait(result, Duration::ZERO),
            Err("UI_STARTUP_TIMEOUT")
        );
        startup.finish(|| panic!("startup already timed out"));
    }
}
