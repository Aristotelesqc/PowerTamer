//! Single event-driven worker for competitor probes and keep-awake diagnostics.

use super::{
    execution_sample, log_competitors, log_execution_state, log_failure, read_competitors,
};
use crate::keep_awake::{
    ExecutionObservation, Freshness, ObservedContext, PowerFailure, SystemExecutionState,
};
use crate::log::{FieldValue, Logger};
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex, Weak};
use tokio::sync::watch;

const MAX_DIAGNOSTICS: usize = 32;

#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub execution: ExecutionObservation,
    pub point: &'static str,
}

pub(super) enum Diagnostic {
    Failure(PowerFailure),
    Execution(Sample),
    MessageFallback { catalog: String, code: String },
}

#[derive(Default)]
struct Work {
    generation: u64,
    in_progress: bool,
    pending: Option<Sample>,
    section_requested: bool,
    request_may_be_held: bool,
    latest: Option<ObservedContext>,
    published: Option<watch::Sender<Option<ObservedContext>>>,
    unread: bool,
    diagnostics: VecDeque<Diagnostic>,
    dropped_diagnostics: u64,
    closed: bool,
}

impl Work {
    fn schedule(&mut self, sample: Sample) {
        self.generation = self.generation.wrapping_add(1);
        self.in_progress = true;
        self.pending = Some(sample);
        self.section_requested = false;
        self.request_may_be_held = matches!(
            sample.execution.value,
            SystemExecutionState::UnknownWhileOursActive
        );
        self.unread = false;
        self.publish_stale();
    }

    fn publish_stale(&self) {
        if let (Some(published), Some(latest)) = (&self.published, &self.latest) {
            let mut retained = latest.clone();
            mark_context_stale(&mut retained);
            published.send_replace(Some(retained));
        }
    }
}

#[derive(Default)]
struct Shared {
    work: Mutex<Work>,
    wake: Condvar,
}

impl Shared {
    fn run(
        &self,
        mut read: impl FnMut(Sample) -> ObservedContext,
        mut publish: impl FnMut(Sample, &ObservedContext),
        mut report: impl FnMut(VecDeque<Diagnostic>, u64),
    ) {
        loop {
            let (sample, section_read, generation, diagnostics, dropped) = {
                let mut work = self
                    .wake
                    .wait_while(self.work.lock().unwrap(), |work| {
                        !work.closed
                            && work.pending.is_none()
                            && !work.section_requested
                            && work.diagnostics.is_empty()
                    })
                    .unwrap();
                let sample = work.pending.take();
                let diagnostics = std::mem::take(&mut work.diagnostics);
                if work.closed && diagnostics.is_empty() {
                    return;
                }
                (
                    sample,
                    std::mem::take(&mut work.section_requested).then_some(work.request_may_be_held),
                    work.generation,
                    diagnostics,
                    std::mem::take(&mut work.dropped_diagnostics),
                )
            };
            report(diagnostics, dropped);
            if sample.is_some() || section_read.is_some() {
                {
                    let work = self.work.lock().unwrap();
                    if work.closed || work.generation != generation {
                        continue;
                    }
                }
                let sample = sample
                    .unwrap_or_else(|| execution_sample(section_read.unwrap(), "section_read"));
                let result = read(sample);
                {
                    let mut work = self.work.lock().unwrap();
                    if work.closed || work.generation != generation {
                        continue;
                    }
                    work.in_progress = false;
                    work.latest = Some(result.clone());
                    work.unread = true;
                    if let Some(published) = &work.published {
                        published.send_replace(Some(result.clone()));
                    }
                }
                publish(sample, &result);
            }
        }
    }
}

pub(super) struct Sampler(Arc<Shared>);

pub(crate) struct SectionRefresh(Weak<Shared>);

impl SectionRefresh {
    pub(crate) fn request(&self) {
        if let Some(shared) = self.0.upgrade() {
            let mut work = shared.work.lock().unwrap();
            if !std::mem::take(&mut work.unread) && !work.in_progress && !work.closed {
                work.generation = work.generation.wrapping_add(1);
                work.in_progress = true;
                work.section_requested = true;
                work.publish_stale();
                shared.wake.notify_one();
            }
        }
    }
}

impl Sampler {
    pub(super) fn start(
        logger: Arc<Logger>,
        published: watch::Sender<Option<ObservedContext>>,
    ) -> io::Result<Self> {
        Self::spawn(move |shared| {
            shared.work.lock().unwrap().published = Some(published);
            shared.run(
                |sample| {
                    log_execution_state(&logger, sample);
                    read_competitors(sample.execution, &logger)
                },
                |sample, context| log_competitors(&logger, context, sample.point),
                |diagnostics, dropped| {
                    if dropped != 0 {
                        logger.warn(
                            "keep_awake_diagnostics_dropped",
                            &[("count", FieldValue::U64(dropped))],
                        );
                    }
                    for diagnostic in diagnostics {
                        match diagnostic {
                            Diagnostic::Failure(failure) => log_failure(&logger, failure),
                            Diagnostic::Execution(sample) => log_execution_state(&logger, sample),
                            Diagnostic::MessageFallback { catalog, code } => logger.warn(
                                "message_fallback",
                                &[
                                    ("locale", FieldValue::Str(&catalog)),
                                    ("reason", FieldValue::Str(&code)),
                                ],
                            ),
                        }
                    }
                },
            );
        })
    }

    fn spawn(run: impl FnOnce(Arc<Shared>) + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("keep-awake-sampler".into())
            .spawn(move || run(worker))?;
        Ok(Self(shared))
    }

    pub(super) fn schedule(&self, sample: Sample) {
        self.0.work.lock().unwrap().schedule(sample);
        self.0.wake.notify_one();
    }

    pub(super) fn refresh_handle(&self) -> SectionRefresh {
        SectionRefresh(Arc::downgrade(&self.0))
    }

    /// Return a fresh result once, then retain stale evidence during the next probe.
    #[cfg(test)]
    pub(super) fn read_or_schedule(&self, sample: Sample) -> Option<ObservedContext> {
        let (mut latest, unread) = {
            let mut work = self.0.work.lock().unwrap();
            let unread = std::mem::take(&mut work.unread);
            if !unread && !work.in_progress {
                work.schedule(sample);
                self.0.wake.notify_one();
            }
            (work.latest.clone()?, unread)
        };
        if !unread {
            mark_context_stale(&mut latest);
        }
        Some(latest)
    }

    pub(super) fn cancel_sample(&self) {
        let mut work = self.0.work.lock().unwrap();
        work.generation = work.generation.wrapping_add(1);
        work.in_progress = false;
        work.pending = None;
        work.section_requested = false;
        work.latest = None;
        work.unread = false;
        if let Some(published) = &work.published {
            published.send_replace(None);
        }
    }

    pub(super) fn report(&self, diagnostic: Diagnostic) {
        let mut work = self.0.work.lock().unwrap();
        if work.diagnostics.len() == MAX_DIAGNOSTICS {
            work.diagnostics.pop_front();
            work.dropped_diagnostics = work.dropped_diagnostics.saturating_add(1);
        }
        work.diagnostics.push_back(diagnostic);
        self.0.wake.notify_one();
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        let mut work = self.0.work.lock().unwrap();
        work.closed = true;
        work.pending = None;
        work.section_requested = false;
        work.latest = None;
        self.0.wake.notify_one();
        // A redirected profile can stall a file read. Leave the worker detached.
    }
}

fn mark_context_stale(context: &mut ObservedContext) {
    for tool in &mut context.competing_keep_awake {
        mark_stale(&mut tool.process.freshness);
        if let Some(setting) = &mut tool.setting {
            mark_stale(&mut setting.freshness);
        }
    }
}

fn mark_stale(freshness: &mut Freshness) {
    if let Freshness::ObservedAt(utc_ms) = *freshness {
        *freshness = Freshness::StaleAt(utc_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keep_awake::{Evidence, SavedSetting, SettingsFile, SystemExecutionState};
    use crate::platform::keep_awake::Runtime;
    use std::sync::mpsc;
    use std::time::Duration;

    const DEADLINE: Duration = Duration::from_secs(3);

    fn sample(point: &'static str, status: i32) -> Sample {
        Sample {
            execution: ExecutionObservation::execution(SystemExecutionState::Unavailable(status)),
            point,
        }
    }

    #[test]
    fn sampler_coalesces_and_discards_superseded_results_while_a_read_is_blocked() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (published_tx, published_rx) = mpsc::channel();
        let sampler = Sampler::spawn(move |shared| {
            shared.run(
                |sample| {
                    started_tx.send(sample.point).unwrap();
                    if sample.point == "first" {
                        release_rx.recv_timeout(DEADLINE).unwrap();
                    }
                    ObservedContext::unobserved(sample.execution, Freshness::Unavailable)
                },
                |sample, _| published_tx.send(sample.point).unwrap(),
                |_, _| {},
            );
        })
        .unwrap();

        sampler.schedule(sample("first", -1));
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "first");
        sampler.schedule(sample("superseded", -2));
        sampler.schedule(sample("latest", -3));
        assert!(
            sampler
                .read_or_schedule(sample("section_read", -4))
                .is_none()
        );
        release_tx.send(()).unwrap();

        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "latest");
        assert_eq!(published_rx.recv_timeout(DEADLINE).unwrap(), "latest");
        let latest = sampler
            .read_or_schedule(sample("section_read", -4))
            .unwrap();
        assert_eq!(
            latest.system_execution_state.value,
            SystemExecutionState::Unavailable(-3)
        );
        let retained = sampler
            .read_or_schedule(sample("section_read", -4))
            .unwrap();
        assert_eq!(
            retained.system_execution_state,
            latest.system_execution_state
        );
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "section_read");
        assert_eq!(published_rx.recv_timeout(DEADLINE).unwrap(), "section_read");
    }

    #[test]
    fn context_reads_retain_stale_evidence_during_refresh_and_reset_on_cancel() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (published_tx, published_rx) = mpsc::channel();
        let sampler = Sampler::spawn(move |shared| {
            shared.run(
                |sample| {
                    started_tx.send(sample.point).unwrap();
                    release_rx.recv_timeout(DEADLINE).unwrap();
                    ObservedContext::read(
                        sample.execution.value,
                        || {
                            let processes = if sample.point == "startup" {
                                vec!["PowerToys.Awake.exe".to_owned()]
                            } else {
                                Vec::new()
                            };
                            Some(processes)
                        },
                        |file| {
                            (file == SettingsFile::PowerToysAwake).then(|| {
                                r#"{"name":"Awake","version":"1.0","properties":{"mode":1}}"#
                                    .to_owned()
                            })
                        },
                    )
                },
                |sample, _| published_tx.send(sample.point).unwrap(),
                |_, _| {},
            );
        })
        .unwrap();
        let startup = sample("startup", -1);
        sampler.schedule(startup);
        let mut runtime = Runtime {
            request: super::super::KeepAwake::new(
                super::super::Win32PowerRequests,
                String::new(),
                None,
            ),
            locale: "en",
            apply_failure: None,
            reason_failure: None,
            observed_context: ObservedContext::unobserved(startup.execution, Freshness::Pending),
            sampler: Some(sampler),
        };
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "startup");
        assert_eq!(
            runtime.read_observed_context().competing_keep_awake[0]
                .process
                .freshness,
            Freshness::Pending
        );
        release_tx.send(()).unwrap();
        assert_eq!(published_rx.recv_timeout(DEADLINE).unwrap(), "startup");

        let first = runtime.read_observed_context().competing_keep_awake[0];
        let setting = first.setting.unwrap();
        let Freshness::ObservedAt(process_at) = first.process.freshness else {
            panic!("expected fresh process evidence");
        };
        let Freshness::ObservedAt(setting_at) = setting.freshness else {
            panic!("expected fresh settings evidence");
        };
        assert_eq!(first.process.value, Some(true));
        assert!(matches!(setting.value, SavedSetting::PowerToys { .. }));

        let second = runtime.read_observed_context().competing_keep_awake[0];
        assert_eq!(
            second.process,
            Evidence {
                freshness: Freshness::StaleAt(process_at),
                ..first.process
            }
        );
        assert_eq!(
            second.setting,
            Some(Evidence {
                freshness: Freshness::StaleAt(setting_at),
                ..setting
            })
        );
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "section_read");
        assert_eq!(
            runtime.read_observed_context().competing_keep_awake[0],
            second
        );
        release_tx.send(()).unwrap();
        assert_eq!(published_rx.recv_timeout(DEADLINE).unwrap(), "section_read");

        let refreshed = runtime.read_observed_context().competing_keep_awake[0];
        assert_eq!(refreshed.process.value, Some(false));
        assert!(matches!(
            refreshed.process.freshness,
            Freshness::ObservedAt(_)
        ));

        runtime.schedule_sample("power_change");
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "power_change");
        let during_power_change = runtime.read_observed_context().competing_keep_awake[0];
        assert_eq!(during_power_change.process.value, Some(false));
        assert!(matches!(
            during_power_change.process.freshness,
            Freshness::StaleAt(_)
        ));

        runtime.sampler.as_ref().unwrap().cancel_sample();
        let cancelled = runtime.read_observed_context().competing_keep_awake[0];
        assert_eq!(cancelled.process.freshness, Freshness::Pending);
        assert_eq!(cancelled.setting.unwrap().freshness, Freshness::Pending);
        release_tx.send(()).unwrap();
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "section_read");
        release_tx.send(()).unwrap();
        assert_eq!(published_rx.recv_timeout(DEADLINE).unwrap(), "section_read");
    }

    #[test]
    fn sampler_drop_returns_without_waiting_and_discards_queued_reads() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (dropped_tx, dropped_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::channel();
        let sampler = Sampler::spawn(move |shared| {
            shared.run(
                |sample| {
                    started_tx.send(sample.point).unwrap();
                    release_rx.recv_timeout(DEADLINE).unwrap();
                    ObservedContext::unobserved(sample.execution, Freshness::Unavailable)
                },
                |_, _| panic!("closed sampler published a result"),
                |_, _| {},
            );
            finished_tx.send(()).unwrap();
        })
        .unwrap();
        sampler.schedule(sample("blocked", -1));
        assert_eq!(started_rx.recv_timeout(DEADLINE).unwrap(), "blocked");
        sampler.schedule(sample("queued", -2));
        let dropping = std::thread::spawn(move || {
            drop(sampler);
            dropped_tx.send(()).unwrap();
        });
        let dropped = dropped_rx.recv_timeout(DEADLINE);
        let _ = release_tx.send(());
        dropping.join().unwrap();
        dropped.unwrap();
        finished_rx.recv_timeout(DEADLINE).unwrap();
        assert!(started_rx.try_recv().is_err());
    }
}
