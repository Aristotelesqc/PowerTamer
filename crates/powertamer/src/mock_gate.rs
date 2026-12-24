//! Mock launch admission, which an install closes before it drains (ADR 0028 §4, ADR 0038 §3).

use std::process::Child;
use std::sync::{Mutex, MutexGuard};

/// The mock launches of this core. An install closes the gate first and only then looks for
/// mocks, so no launch can slip in between.
#[derive(Default)]
pub(crate) struct MockGate {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Installs that hold the gate closed.
    closed: usize,
    /// Launches between their admission and the end of their protocol.
    launching: usize,
    /// Mock cores and windows this core started. Dropping a `Child` does not end its process.
    started: Vec<Child>,
}

impl State {
    /// Forgets the processes that have ended. One that cannot be queried counts as running.
    fn any_running(&mut self) -> bool {
        self.started
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
        !self.started.is_empty()
    }
}

impl MockGate {
    pub(crate) const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                closed: 0,
                launching: 0,
                started: Vec::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Admits one launch, or returns `None` while an install holds the gate closed.
    pub(crate) fn begin_launch(&'static self) -> Option<LaunchPermit> {
        let mut state = self.state();
        if state.closed > 0 {
            return None;
        }
        state.launching += 1;
        drop(state);
        Some(LaunchPermit { gate: self })
    }

    /// Closes the gate until the returned guard is dropped. Returns `None`, with the gate open
    /// again, while a mock is starting or running. `other_mock_running` looks for an installed
    /// mock this core did not start, such as one an earlier core left open.
    pub(crate) fn close(
        &'static self,
        other_mock_running: impl FnOnce() -> bool,
    ) -> Option<LaunchesClosed> {
        let mut state = self.state();
        state.closed += 1;
        let busy = state.launching > 0 || state.any_running();
        drop(state);
        let closed = LaunchesClosed { gate: self };
        (!busy && !other_mock_running()).then_some(closed)
    }
}

/// One launch in progress.
pub(crate) struct LaunchPermit {
    gate: &'static MockGate,
}

impl LaunchPermit {
    /// Keeps the handle of a process this launch started, whether or not the launch succeeds.
    pub(crate) fn track(&self, child: Child) {
        let mut state = self.gate.state();
        state.any_running();
        state.started.push(child);
    }
}

impl Drop for LaunchPermit {
    fn drop(&mut self) {
        self.gate.state().launching -= 1;
    }
}

/// Mock launches are refused while this exists.
pub(crate) struct LaunchesClosed {
    gate: &'static MockGate,
}

impl Drop for LaunchesClosed {
    fn drop(&mut self) {
        self.gate.state().closed -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn gate() -> &'static MockGate {
        Box::leak(Box::default())
    }

    fn running_child() -> Child {
        Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn a_closed_gate_refuses_launches_until_every_install_ends() {
        let gate = gate();
        let first = gate.close(|| false).unwrap();
        let second = gate.close(|| false).unwrap();
        assert!(gate.begin_launch().is_none());
        drop(first);
        assert!(gate.begin_launch().is_none());
        drop(second);
        assert!(gate.begin_launch().is_some());
    }

    #[test]
    fn a_mock_that_is_starting_refuses_the_install_and_reopens_the_gate() {
        let gate = gate();
        let permit = gate.begin_launch().unwrap();
        assert!(gate.close(|| panic!("already refused")).is_none());
        // The refused install left the gate open.
        assert!(gate.begin_launch().is_some());
        drop(permit);
        assert!(gate.close(|| false).is_some());
    }

    #[test]
    fn a_started_mock_refuses_the_install_until_it_ends() {
        let gate = gate();
        let mut child = running_child();
        let pid = child.id();
        let permit = gate.begin_launch().unwrap();
        // A process that ended is forgotten; the one still running decides.
        let mut ended = running_child();
        ended.kill().unwrap();
        ended.wait().unwrap();
        permit.track(ended);
        assert!(child.try_wait().unwrap().is_none());
        permit.track(child);
        drop(permit);
        assert!(gate.close(|| false).is_none());

        let mut state = gate.state();
        assert_eq!(state.started.len(), 1);
        assert_eq!(state.started[0].id(), pid);
        state.started[0].kill().unwrap();
        state.started[0].wait().unwrap();
        drop(state);
        assert!(gate.close(|| false).is_some());
        assert!(gate.state().started.is_empty());
    }

    #[test]
    fn a_mock_from_an_earlier_core_refuses_the_install_with_launches_closed() {
        let gate = gate();
        // The look-up runs with the gate closed, so a new launch cannot slip in behind it.
        assert!(
            gate.close(|| {
                assert!(gate.begin_launch().is_none());
                true
            })
            .is_none()
        );
        assert!(gate.begin_launch().is_some());
    }
}
