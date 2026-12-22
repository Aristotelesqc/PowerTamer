//! Drives the collection registry (ADR 0013 §2, #469): one time origin for the registry,
//! the provider timestamps and the pipe's `mono_ms`; provider calls on one worker per source,
//! started at the first admitted demand and ended once demand returns to zero; a worker
//! blocked in a driver is never joined and never doubled.
//!
//! The scheduling is pure: [`Driver::step`] takes no lock and never sleeps, and the
//! [`Executor`] trait lets tests run providers synchronously under a fake clock.
//! [`ThreadExecutor`] is the thread layer. Wiring into the core's event loop comes with the
//! real-core slice of #397.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use super::{
    Acquisition, Collection, REASON_SOURCE_FAILED, REASON_WORKER_UNAVAILABLE, Sample, Signals,
    SourceId,
};
use crate::clock::Clock;
use std::panic::AssertUnwindSafe;

/// Maps the core clock's monotonic milliseconds to `Instant`s, so the registry (which uses
/// `Instant`) and everything stamped with `Clock::now_monotonic_ms` share one origin.
#[derive(Clone, Copy, Debug)]
pub struct TimeOrigin {
    origin: Instant,
    base_ms: u64,
}

impl TimeOrigin {
    pub fn new(clock: &dyn Clock) -> Self {
        Self {
            origin: Instant::now(),
            base_ms: clock.now_monotonic_ms(),
        }
    }

    /// The `Instant` for a monotonic reading of the same clock.
    pub fn instant(&self, mono_ms: u64) -> Instant {
        self.origin + Duration::from_millis(mono_ms.saturating_sub(self.base_ms))
    }

    pub fn now(&self, clock: &dyn Clock) -> Instant {
        self.instant(clock.now_monotonic_ms())
    }

    /// The monotonic milliseconds of an `Instant` taken from this origin (`mono_ms` on the pipe).
    pub fn mono_ms(&self, at: Instant) -> u64 {
        let elapsed = u64::try_from(at.saturating_duration_since(self.origin).as_millis())
            .unwrap_or(u64::MAX);
        self.base_ms.saturating_add(elapsed)
    }
}

/// What a provider is asked to read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    pub signals: Signals,
    /// Differs from the previous call's after suspend, resume, invalidation or a grown signal
    /// set: the provider re-primes its rate counters (ADR 0004 §5).
    pub generation: u64,
}

/// A native reader on its worker. `close` releases its handles (PDH query, adapter) when
/// demand returns to zero.
pub trait Provider<T>: Send {
    fn acquire(&mut self, request: Request) -> Result<T, &'static str>;

    fn close(&mut self) {}
}

/// A provider's answer, stamped with the core clock when the call returned.
pub struct Completion<T> {
    pub source: SourceId,
    pub acquisition: Acquisition,
    pub at_ms: u64,
    pub outcome: Result<T, &'static str>,
}

pub enum Event<T> {
    Done(Completion<T>),
    /// The worker closed its provider and ended.
    Exited(SourceId),
}

/// Runs provider calls. `dispatch` never blocks; results come back through `poll`.
pub trait Executor<T> {
    /// Starts the source's worker if it has none, and gives it the call. `false` when the call
    /// could not be handed over; the driver then records it as failed, so the source is
    /// never left with a call in flight that nothing will complete.
    fn dispatch(&mut self, acquisition: Acquisition, request: Request) -> bool;
    /// Asks the worker to close its provider and end after its current call.
    fn stop(&mut self, source: SourceId);
    /// True while the source's worker is ending: no new call goes to it.
    fn stopping(&self, source: SourceId) -> bool;
    fn running(&self, source: SourceId) -> bool;
    fn poll(&mut self) -> Vec<Event<T>>;
}

pub struct Driver<T: Sample, E: Executor<T>> {
    pub collection: Collection<T>,
    executor: E,
    origin: TimeOrigin,
    clock: Arc<dyn Clock>,
}

impl<T: Sample, E: Executor<T>> Driver<T, E> {
    pub fn new(collection: Collection<T>, executor: E, clock: Arc<dyn Clock>) -> Self {
        let origin = TimeOrigin::new(clock.as_ref());
        Self {
            collection,
            executor,
            origin,
            clock,
        }
    }

    pub fn origin(&self) -> TimeOrigin {
        self.origin
    }

    pub fn now(&self) -> Instant {
        self.origin.now(self.clock.as_ref())
    }

    pub fn executor(&self) -> &E {
        &self.executor
    }

    /// Takes finished calls, starts due ones, stops workers that no demand needs, and returns
    /// the next wake (`None`: nothing to do until a demand or a result arrives).
    pub fn step(&mut self) -> Option<Instant> {
        // Poll first, then read the clock, so no completion is stamped after `now`.
        let events = self.executor.poll();
        let now = self.now();
        for event in events {
            if let Event::Done(done) = event {
                let at = self.origin.instant(done.at_ms).min(now);
                match done.outcome {
                    Ok(value) => {
                        self.collection
                            .finish(done.acquisition, at, now, Some(value));
                    }
                    Err(reason) => {
                        self.collection.fail(done.acquisition, at, now, reason);
                    }
                }
            }
        }
        loop {
            let executor = &self.executor;
            let Some(acquisition) = self
                .collection
                .start_due_where(now, |source| !executor.stopping(source))
            else {
                break;
            };
            let request = Request {
                signals: acquisition.signals,
                generation: acquisition.generation(),
            };
            if !self.executor.dispatch(acquisition, request) {
                // Clears the call; the next attempt waits one period (`last_started` is `now`).
                self.collection
                    .fail(acquisition, now, now, REASON_WORKER_UNAVAILABLE);
            }
        }
        let idle: Vec<SourceId> = self
            .collection
            .sources
            .keys()
            .copied()
            .filter(|&source| {
                // Suspend closes every provider's handles; resume starts fresh workers.
                (!self.collection.has_demand(source) || self.collection.is_suspended())
                    && self.executor.running(source)
                    && !self.executor.stopping(source)
            })
            .collect();
        for source in idle {
            self.executor.stop(source);
        }
        let executor = &self.executor;
        self.collection
            .next_wake_where(now, |source| !executor.stopping(source))
    }

    /// Asks every worker to close its provider and end, for the core's shutdown. Nothing is
    /// joined: a worker blocked in a driver ends on its own once its call returns.
    pub fn stop_all(&mut self) {
        let running: Vec<SourceId> = self
            .collection
            .sources
            .keys()
            .copied()
            .filter(|&source| self.executor.running(source))
            .collect();
        for source in running {
            self.executor.stop(source);
        }
    }
}

/// Builds a source's provider. It runs on the worker thread, so opening native handles never
/// happens on the core thread (ADR 0013 §2).
type Factory<T> = Arc<dyn Fn() -> Box<dyn Provider<T>> + Send + Sync>;

enum Job {
    Acquire(Acquisition, Request),
    Stop,
}

struct Worker {
    jobs: Sender<Job>,
    stopping: bool,
}

/// One thread per source with demand. Threads are started lazily and end on their own after
/// `stop`; nothing ever joins them, so a call blocked in a driver cannot block the core.
pub struct ThreadExecutor<T> {
    factories: BTreeMap<SourceId, Factory<T>>,
    workers: BTreeMap<SourceId, Worker>,
    results: Receiver<Event<T>>,
    sender: Sender<Event<T>>,
    clock: Arc<dyn Clock>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl<T: Send + 'static> ThreadExecutor<T> {
    /// `wake` is called from a worker after each event, so the core loop calls `step` again.
    pub fn new(clock: Arc<dyn Clock>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (sender, results) = mpsc::channel();
        Self {
            factories: BTreeMap::new(),
            workers: BTreeMap::new(),
            results,
            sender,
            clock,
            wake,
        }
    }

    pub fn register(&mut self, source: SourceId, factory: Factory<T>) {
        self.factories.insert(source, factory);
    }

    pub fn worker_count(&self) -> usize {
        self.workers.len()
    }

    fn spawn(&mut self, source: SourceId) -> Option<Sender<Job>> {
        let factory = Arc::clone(self.factories.get(&source)?);
        let (jobs, inbox) = mpsc::channel::<Job>();
        let events = self.sender.clone();
        let clock = Arc::clone(&self.clock);
        let wake = Arc::clone(&self.wake);
        let spawned = std::thread::Builder::new()
            .name(format!("collection-{}", source.0))
            .spawn(move || {
                let mut provider = factory();
                while let Ok(job) = inbox.recv() {
                    match job {
                        Job::Acquire(acquisition, request) => {
                            // A panicking provider reports a failure; the call is never lost.
                            // (Release builds use `panic = "abort"`: there a provider panic ends
                            // the core, as any other panic does.)
                            let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
                                provider.acquire(request)
                            }))
                            .unwrap_or(Err(REASON_SOURCE_FAILED));
                            let done = Completion {
                                source,
                                acquisition,
                                at_ms: clock.now_monotonic_ms(),
                                outcome,
                            };
                            if events.send(Event::Done(done)).is_err() {
                                break;
                            }
                            wake();
                        }
                        Job::Stop => break,
                    }
                }
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| provider.close()));
                if events.send(Event::Exited(source)).is_ok() {
                    wake();
                }
            });
        spawned.ok().map(|_| jobs.clone())
    }
}

impl<T: Send + 'static> Executor<T> for ThreadExecutor<T> {
    fn dispatch(&mut self, acquisition: Acquisition, request: Request) -> bool {
        let source = acquisition.source;
        let jobs = match self.workers.get(&source) {
            Some(worker) if !worker.stopping => worker.jobs.clone(),
            Some(_) => return false,
            None => {
                let Some(jobs) = self.spawn(source) else {
                    return false;
                };
                self.workers.insert(
                    source,
                    Worker {
                        jobs: jobs.clone(),
                        stopping: false,
                    },
                );
                jobs
            }
        };
        if jobs.send(Job::Acquire(acquisition, request)).is_err() {
            // The worker ended on its own; the next call starts a new one.
            self.workers.remove(&source);
            return false;
        }
        true
    }

    fn stop(&mut self, source: SourceId) {
        if let Some(worker) = self.workers.get_mut(&source)
            && !worker.stopping
        {
            worker.stopping = true;
            if worker.jobs.send(Job::Stop).is_err() {
                // The worker already ended: nothing will report its exit.
                self.workers.remove(&source);
            }
        }
    }

    fn stopping(&self, source: SourceId) -> bool {
        self.workers
            .get(&source)
            .is_some_and(|worker| worker.stopping)
    }

    fn running(&self, source: SourceId) -> bool {
        self.workers.contains_key(&source)
    }

    fn poll(&mut self) -> Vec<Event<T>> {
        let events: Vec<_> = self.results.try_iter().collect();
        for event in &events {
            if let Event::Exited(source) = event {
                self.workers.remove(source);
            }
        }
        events
    }
}

/// Synchronous executor for tests: a call completes when the test says so.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use std::collections::BTreeSet;

    #[derive(Default)]
    pub(crate) struct ManualExecutor {
        pub(crate) pending: Vec<(Acquisition, Request)>,
        pub(crate) events: Vec<Event<u32>>,
        pub(crate) running: BTreeSet<SourceId>,
        pub(crate) stopping: BTreeSet<SourceId>,
        pub(crate) starts: usize,
        /// Sources whose calls cannot be handed over (no provider, thread or channel).
        pub(crate) refuse: BTreeSet<SourceId>,
    }

    impl Executor<u32> for ManualExecutor {
        fn dispatch(&mut self, acquisition: Acquisition, request: Request) -> bool {
            if self.refuse.contains(&acquisition.source) {
                return false;
            }
            if self.running.insert(acquisition.source) {
                self.starts += 1;
            }
            self.pending.push((acquisition, request));
            true
        }

        fn stop(&mut self, source: SourceId) {
            self.stopping.insert(source);
        }

        fn stopping(&self, source: SourceId) -> bool {
            self.stopping.contains(&source)
        }

        fn running(&self, source: SourceId) -> bool {
            self.running.contains(&source)
        }

        fn poll(&mut self) -> Vec<Event<u32>> {
            let events = std::mem::take(&mut self.events);
            for event in &events {
                if let Event::Exited(source) = event {
                    self.running.remove(source);
                    self.stopping.remove(source);
                }
            }
            events
        }
    }

    impl ManualExecutor {
        /// Completes the oldest pending call of `source` at `at_ms`.
        pub(crate) fn complete(
            &mut self,
            source: SourceId,
            at_ms: u64,
            outcome: Result<u32, &'static str>,
        ) {
            let index = self
                .pending
                .iter()
                .position(|(acquisition, _)| acquisition.source == source)
                .expect("pending call");
            let (acquisition, _) = self.pending.remove(index);
            self.events.push(Event::Done(Completion {
                source,
                acquisition,
                at_ms,
                outcome,
            }));
        }

        /// The worker of `source` finished its stop.
        pub(crate) fn exit(&mut self, source: SourceId) {
            self.events.push(Event::Exited(source));
        }
    }
}

#[cfg(test)]
mod tests;
