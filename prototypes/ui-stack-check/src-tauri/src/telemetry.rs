use serde::Serialize;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::ipc::Channel;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TelemetryTier {
    Active,
    Away,
    Drowsy,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySample {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub cpu_watts: f64,
    pub gpu_watts: f64,
    pub tier: TelemetryTier,
}

#[derive(Debug, Default)]
struct TelemetryControl {
    paused: bool,
    generation: u64,
}

/// Isolated prototype telemetry stream controller.
///
/// Each stream gets a monotonic generation `subscription_id` so a late stop
/// request for a superseded subscription cannot terminate a newer stream.
/// Because `run_worker` releases the mutex before invoking `emit`, a single
/// in-flight sample released just before `set_paused(true)` or `stop_stream*`
/// can still finish emitting in this isolated prototype; production uses
/// ADR 0006's subscription IDs and strict demand-driven lifetime.
pub struct TelemetryState {
    control: Arc<(Mutex<TelemetryControl>, Condvar)>,
}

impl Default for TelemetryState {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TelemetryState {
    fn drop(&mut self) {
        self.stop_stream();
    }
}

fn build_sample(seq: u64) -> TelemetrySample {
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let phase = seq as f64;
    let cpu_watts = ((18.5 + (phase * 0.45).sin() * 6.5) * 10.0).round() / 10.0;
    let gpu_watts = ((11.0 + (phase * 0.30).cos() * 4.5) * 10.0).round() / 10.0;
    let tier = match (seq / 10) % 3 {
        0 => TelemetryTier::Active,
        1 => TelemetryTier::Away,
        _ => TelemetryTier::Drowsy,
    };

    TelemetrySample {
        seq,
        timestamp_ms,
        cpu_watts,
        gpu_watts,
        tier,
    }
}

fn run_worker<F>(
    control: Arc<(Mutex<TelemetryControl>, Condvar)>,
    my_gen: u64,
    interval: Duration,
    mut emit: F,
) where
    F: FnMut(TelemetrySample) -> bool,
{
    let (lock, cvar) = &*control;
    let mut seq = 0_u64;

    loop {
        {
            let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            while ctrl.paused && ctrl.generation == my_gen {
                ctrl = cvar
                    .wait(ctrl)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            if ctrl.generation != my_gen {
                break;
            }
        }

        seq += 1;
        if !emit(build_sample(seq)) {
            break;
        }

        let deadline = Instant::now() + interval;
        let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while !ctrl.paused && ctrl.generation == my_gen {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let (next_ctrl, result) = cvar
                .wait_timeout(ctrl, deadline.saturating_duration_since(now))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            ctrl = next_ctrl;
            if result.timed_out() {
                break;
            }
        }
        if ctrl.generation != my_gen {
            break;
        }
    }
}

impl TelemetryState {
    pub fn new() -> Self {
        Self {
            control: Arc::new((Mutex::new(TelemetryControl::default()), Condvar::new())),
        }
    }

    pub fn set_paused(&self, paused: bool) {
        let (lock, cvar) = &*self.control;
        let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if ctrl.paused != paused {
            ctrl.paused = paused;
            cvar.notify_all();
        }
    }

    pub fn stop_stream(&self) {
        let (lock, cvar) = &*self.control;
        let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        ctrl.generation = ctrl.generation.wrapping_add(1);
        cvar.notify_all();
    }

    /// Stops the active stream only if it still matches `subscription_id`.
    ///
    /// Returns `false` when a newer stream has already superseded `subscription_id`
    /// or when the stream was already stopped.
    pub fn stop_stream_if_current(&self, subscription_id: u64) -> bool {
        let (lock, cvar) = &*self.control;
        let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if ctrl.generation == subscription_id {
            ctrl.generation = ctrl.generation.wrapping_add(1);
            cvar.notify_all();
            true
        } else {
            false
        }
    }

    pub fn start_stream(&self, channel: Channel<TelemetrySample>) -> u64 {
        let (subscription_id, _handle) = self.spawn_stream(Duration::from_secs(1), move |sample| {
            channel.send(sample).is_ok()
        });
        subscription_id
    }

    fn spawn_stream<F>(&self, interval: Duration, emit: F) -> (u64, JoinHandle<()>)
    where
        F: FnMut(TelemetrySample) -> bool + Send + 'static,
    {
        let my_gen = {
            let (lock, cvar) = &*self.control;
            let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            ctrl.generation = ctrl.generation.wrapping_add(1);
            cvar.notify_all();
            ctrl.generation
        };
        let control = Arc::clone(&self.control);
        let handle = std::thread::spawn(move || run_worker(control, my_gen, interval, emit));
        (my_gen, handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, TryRecvError};

    #[test]
    fn pause_emits_zero_samples_while_paused() {
        let state = TelemetryState::new();
        state.set_paused(true);

        let (tx, rx) = mpsc::channel();
        let (_, handle) = state.spawn_stream(Duration::from_millis(15), move |sample| {
            tx.send(sample).is_ok()
        });

        std::thread::sleep(Duration::from_millis(60));
        assert!(
            matches!(rx.try_recv(), Err(TryRecvError::Empty)),
            "no samples may be emitted while starting paused"
        );

        state.set_paused(false);
        let first = rx
            .recv_timeout(Duration::from_millis(500))
            .expect("resuming delivers a sample immediately");
        assert_eq!(first.seq, 1);

        state.set_paused(true);
        // Drain any sample already queued concurrently, then confirm zero samples arrive while paused.
        while rx.try_recv().is_ok() {}
        std::thread::sleep(Duration::from_millis(80));
        assert!(
            matches!(rx.try_recv(), Err(TryRecvError::Empty)),
            "no samples may be emitted after pausing"
        );

        state.stop_stream();
        handle.join().expect("worker joins cleanly");
    }

    #[test]
    fn rapid_pause_and_resume_wakes_immediately() {
        let state = TelemetryState::new();
        state.set_paused(true);

        let (tx, rx) = mpsc::channel();
        // Large interval ensures only immediate Condvar wakeups produce a sample during the test.
        let (_, handle) = state.spawn_stream(Duration::from_secs(60), move |sample| {
            tx.send(sample).is_ok()
        });

        state.set_paused(false);
        let first = rx
            .recv_timeout(Duration::from_millis(500))
            .expect("resume wakes worker immediately");
        assert_eq!(first.seq, 1);

        for _ in 0..20 {
            state.set_paused(true);
            state.set_paused(false);
        }
        state.set_paused(true);

        while rx.try_recv().is_ok() {}
        std::thread::sleep(Duration::from_millis(40));
        assert!(
            matches!(rx.try_recv(), Err(TryRecvError::Empty)),
            "worker remains paused after rapid toggle ending in paused=true"
        );

        state.stop_stream();
        handle.join().expect("worker joins cleanly");
    }

    #[test]
    fn stop_stream_exits_active_and_paused_workers_cleanly() {
        let state = TelemetryState::new();

        let (tx1, rx1) = mpsc::channel();
        let (_, active_handle) = state.spawn_stream(Duration::from_secs(60), move |sample| {
            tx1.send(sample).is_ok()
        });
        rx1.recv_timeout(Duration::from_millis(500))
            .expect("active worker emits first sample");
        state.stop_stream();
        active_handle.join().expect("active worker exits on stop");

        state.set_paused(true);
        let (tx2, _rx2) = mpsc::channel();
        let (_, paused_handle) = state.spawn_stream(Duration::from_secs(60), move |sample| {
            tx2.send(sample).is_ok()
        });
        std::thread::sleep(Duration::from_millis(20));
        state.stop_stream();
        paused_handle.join().expect("paused worker exits on stop");

        // Starting a new stream also supersedes and stops the previous worker.
        state.set_paused(false);
        let (tx3, rx3) = mpsc::channel();
        let (_, first_handle) = state.spawn_stream(Duration::from_secs(60), move |sample| {
            tx3.send(sample).is_ok()
        });
        rx3.recv_timeout(Duration::from_millis(500))
            .expect("first stream emits");

        let (tx4, rx4) = mpsc::channel();
        let (_, second_handle) = state.spawn_stream(Duration::from_secs(60), move |sample| {
            tx4.send(sample).is_ok()
        });
        first_handle
            .join()
            .expect("superseded worker exits cleanly");
        rx4.recv_timeout(Duration::from_millis(500))
            .expect("replacement stream emits");

        state.stop_stream();
        second_handle
            .join()
            .expect("replacement worker exits on stop");
    }

    #[test]
    fn late_stop_for_previous_subscription_does_not_stop_newer_stream() {
        let state = TelemetryState::new();

        let (tx1, rx1) = mpsc::channel();
        let (id_1, handle_1) = state.spawn_stream(Duration::from_millis(20), move |sample| {
            tx1.send(sample).is_ok()
        });
        rx1.recv_timeout(Duration::from_millis(500))
            .expect("first subscription emits");

        let (tx2, rx2) = mpsc::channel();
        let (id_2, handle_2) = state.spawn_stream(Duration::from_millis(20), move |sample| {
            tx2.send(sample).is_ok()
        });
        assert_ne!(id_1, id_2);
        handle_1.join().expect("first worker exits when superseded");

        let first_from_2 = rx2
            .recv_timeout(Duration::from_millis(500))
            .expect("second subscription emits");
        assert_eq!(first_from_2.seq, 1);

        assert!(
            !state.stop_stream_if_current(id_1),
            "stale subscription stop must return false"
        );

        let next_from_2 = rx2
            .recv_timeout(Duration::from_millis(500))
            .expect("newer subscription keeps streaming after stale stop");
        assert!(next_from_2.seq >= 2);

        assert!(
            state.stop_stream_if_current(id_2),
            "current subscription stop must return true"
        );
        handle_2
            .join()
            .expect("second worker exits on matching stop");
        assert!(
            !state.stop_stream_if_current(id_2),
            "repeated stop for already-stopped subscription returns false"
        );
    }
}
