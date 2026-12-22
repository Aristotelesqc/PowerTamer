use super::test_support::ManualExecutor;
use super::*;
use crate::clock::test_support::FakeClock;
use crate::collection::{
    Cadence, Demand, HistoryValue, Observation, Owner, REASON_SOURCE_TIMEOUT, SignalState,
};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const CPU: SourceId = SourceId(0);
const GPU: SourceId = SourceId(1);
const LOAD: Signals = Signals::of(0);
const FREQUENCY: Signals = Signals::of(1);

impl Sample for u32 {
    type View<'a> = u32;

    fn view(&self, _signals: Signals) -> u32 {
        *self
    }

    fn history_value(&self) -> HistoryValue {
        HistoryValue::Aggregate(f64::from(*self))
    }

    /// A value of 0 marks the frequency signal unavailable while load stays fresh.
    fn signal_state(&self, bit: u8) -> SignalState {
        if bit == 1 && *self == 0 {
            SignalState::Unavailable("counter_missing")
        } else {
            SignalState::Fresh
        }
    }
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn driver() -> (Driver<u32, ManualExecutor>, FakeClock) {
    let clock = FakeClock::new(0);
    let mut collection = Collection::default();
    collection.register(CPU, ms(500)).unwrap();
    collection.register(GPU, ms(500)).unwrap();
    let driver = Driver::new(
        collection,
        ManualExecutor::default(),
        Arc::new(clock.clone()),
    );
    (driver, clock)
}

fn every(source: SourceId, owner: Owner, signals: Signals) -> Demand {
    Demand {
        source,
        owner,
        cadence: Cadence::Every(ms(1_000)),
        signals,
        fresh_for: ms(2_000),
    }
}

#[test]
fn time_origin_maps_both_ways() {
    let clock = FakeClock::new(0);
    clock.advance_ms(7_000);
    let origin = TimeOrigin::new(&clock);
    let start = origin.now(&clock);
    clock.advance_ms(1_234);
    let later = origin.now(&clock);
    assert_eq!(later - start, ms(1_234));
    assert_eq!(origin.mono_ms(later), 8_234);
    assert_eq!(origin.instant(8_234), later);
}

#[test]
fn zero_demand_starts_no_worker_timer_or_call() {
    let (mut driver, _clock) = driver();
    assert_eq!(driver.step(), None);
    assert_eq!(driver.executor().starts, 0);
    assert!(driver.executor().pending.is_empty());
}

#[test]
fn a_worker_starts_with_demand_and_stops_when_it_ends() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let id = driver
        .collection
        .request(every(CPU, Owner::Connection(1), LOAD), now)
        .unwrap();
    driver.step();
    assert_eq!(driver.executor().starts, 1);
    assert_eq!(driver.executor().pending.len(), 1);
    driver.executor.complete(CPU, 0, Ok(40));
    let wake = driver.step();
    assert!(driver.collection.delivered(id, driver.now()));
    assert_eq!(wake, Some(now + ms(1_000)));

    clock.advance_ms(1_000);
    driver.step();
    driver.executor.complete(CPU, 1_000, Ok(41));
    driver.collection.release(id);
    assert_eq!(driver.step(), None);
    assert!(driver.executor().stopping(CPU));
    driver.executor.exit(CPU);
    assert_eq!(driver.step(), None);
    assert!(!driver.executor().running(CPU));
}

#[test]
fn a_blocked_call_reports_stale_then_never_doubles_its_worker() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let id = driver
        .collection
        .request(every(CPU, Owner::Connection(1), LOAD), now)
        .unwrap();
    driver.step();
    driver.executor.complete(CPU, 0, Ok(30));
    driver.step();
    assert!(driver.collection.delivered(id, driver.now()));

    // The next call blocks in the driver: no completion arrives.
    clock.advance_ms(1_000);
    driver.step();
    assert_eq!(driver.executor().pending.len(), 1);
    let wake = driver.step();
    assert_eq!(
        wake,
        Some(now + ms(2_000)),
        "wake when the reading turns stale"
    );
    clock.advance_ms(1_000);
    driver.step();
    assert_eq!(
        driver.collection.observe(id, driver.now()),
        Observation::Stale { at: now }
    );
    assert!(driver.collection.delivered(id, driver.now()));
    assert!(!driver.collection.delivered(id, driver.now()));
    // Still one call and one worker for the source.
    clock.advance_ms(5_000);
    driver.step();
    assert_eq!(driver.executor().pending.len(), 1);
    assert_eq!(driver.executor().starts, 1);
}

#[test]
fn a_blocked_first_call_ends_with_source_timeout() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let id = driver
        .collection
        .request(every(GPU, Owner::Connection(1), LOAD), now)
        .unwrap();
    let wake = driver.step();
    assert_eq!(wake, Some(now + ms(5_000)));
    assert_eq!(
        driver.collection.observe(id, driver.now()),
        Observation::Absent
    );
    clock.advance_ms(5_000);
    driver.step();
    assert_eq!(
        driver.collection.observe(id, driver.now()),
        Observation::Unavailable {
            at: now + ms(5_000),
            reason: REASON_SOURCE_TIMEOUT
        }
    );
    assert!(driver.collection.delivered(id, driver.now()));
    assert!(!driver.collection.delivered(id, driver.now()));
    assert_eq!(driver.step(), None, "no wake loop on a reported timeout");
}

#[test]
fn a_result_from_an_older_hardware_generation_is_rejected() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let id = driver
        .collection
        .request(every(CPU, Owner::Core, LOAD), now)
        .unwrap();
    driver.step();
    let generation = driver.executor().pending[0].0.hardware_generation();
    // The topology changes while the call is in flight.
    driver.collection.advance_hardware_generation();
    clock.advance_ms(10);
    driver.executor.complete(CPU, 10, Ok(99));
    driver.step();
    assert_eq!(
        driver.collection.observe(id, driver.now()),
        Observation::Absent
    );
    // The next call carries the new generation and a new source generation (re-prime).
    clock.advance_ms(1_000);
    driver.step();
    let (next, request) = driver.executor().pending[0];
    assert_eq!(next.hardware_generation(), generation + 1);
    assert_eq!(request.generation, next.generation());
    driver.executor.complete(CPU, 1_010, Ok(5));
    driver.step();
    assert!(matches!(
        driver.collection.observe(id, driver.now()),
        Observation::Fresh { value: 5, .. }
    ));
}

#[test]
fn a_grown_signal_set_reprimes_and_partial_signals_keep_their_state() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let load = driver
        .collection
        .request(every(CPU, Owner::Connection(1), LOAD), now)
        .unwrap();
    driver.step();
    let first = driver.executor().pending[0].1;
    driver.executor.complete(CPU, 0, Ok(20));
    driver.step();
    // A second subscriber adds frequency: the source is invalidated and re-primed.
    let both = driver
        .collection
        .request(every(CPU, Owner::Connection(2), LOAD.union(FREQUENCY)), now)
        .unwrap();
    assert_eq!(driver.collection.observe(load, now), Observation::Absent);
    clock.advance_ms(1_000);
    driver.step();
    let second = driver.executor().pending[0].1;
    assert_ne!(second.generation, first.generation);
    assert_eq!(second.signals, LOAD.union(FREQUENCY));
    // Frequency is unavailable on this machine; load is fresh.
    driver.executor.complete(CPU, 1_000, Ok(0));
    driver.step();
    assert_eq!(
        driver.collection.signal_states(both, driver.now()),
        Some(vec![
            (0, SignalState::Fresh),
            (1, SignalState::Unavailable("counter_missing"))
        ])
    );
}

#[test]
fn a_source_over_budget_runs_slower_and_says_so() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let id = driver
        .collection
        .request(every(GPU, Owner::Connection(1), LOAD), now)
        .unwrap();
    assert_eq!(driver.collection.accepted_interval(id), Some(ms(1_000)));
    driver.collection.set_floor(GPU, ms(5_000));
    assert_eq!(driver.collection.accepted_interval(id), Some(ms(5_000)));
    driver.step();
    driver.executor.complete(GPU, 0, Ok(1));
    assert_eq!(driver.step(), Some(now + ms(5_000)));
    clock.advance_ms(1_000);
    driver.step();
    assert!(driver.executor().pending.is_empty());
}

#[test]
fn connections_cannot_take_the_core_reserve() {
    let (mut driver, _clock) = driver();
    let now = driver.now();
    for index in 2..32u16 {
        driver
            .collection
            .register(SourceId(index), ms(500))
            .unwrap();
    }
    // Eight connections times five sources fit.
    let mut admitted = Vec::new();
    for connection in 0..8u64 {
        let demands: Vec<_> = (0..5u16)
            .map(|source| every(SourceId(source), Owner::Connection(connection), LOAD))
            .collect();
        for result in driver.collection.request_each(&demands, now) {
            admitted.push(result.unwrap());
        }
    }
    assert_eq!(admitted.len(), 40);
    // Connections may hold 48; the 49th is refused with a reason, the core still fits.
    let extra: Vec<_> = (0..9u16)
        .map(|source| every(SourceId(10 + source), Owner::Connection(9), LOAD))
        .collect();
    let results = driver.collection.request_each(&extra, now);
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 8);
    let refused = results.iter().find_map(|r| r.err()).unwrap();
    assert_eq!(refused.reason(), "capacity");
    assert!(
        driver
            .collection
            .request(every(SourceId(30), Owner::Core, LOAD), now)
            .is_ok()
    );
    // A refused demand holds nothing.
    assert!(!driver.collection.has_demand(SourceId(18)));
}

#[test]
fn suspend_stops_calls_and_resume_reprimes() {
    let (mut driver, clock) = driver();
    let now = driver.now();
    let id = driver
        .collection
        .request(every(CPU, Owner::Core, LOAD), now)
        .unwrap();
    driver.step();
    let before = driver.executor().pending[0].1.generation;
    driver.collection.suspend(now);
    driver.executor.complete(CPU, 0, Ok(7));
    assert_eq!(driver.step(), None);
    assert_eq!(driver.collection.observe(id, now), Observation::Absent);
    driver.collection.resume();
    clock.advance_ms(1_000);
    driver.step();
    assert_ne!(driver.executor().pending[0].1.generation, before);
}

struct Blocking {
    gate: Arc<Mutex<Option<mpsc::Receiver<()>>>>,
    closed: Arc<AtomicUsize>,
}

impl Provider<u32> for Blocking {
    fn acquire(&mut self, _request: Request) -> Result<u32, &'static str> {
        if let Some(gate) = self.gate.lock().unwrap().take() {
            let _ = gate.recv();
        }
        Ok(1)
    }

    fn close(&mut self) {
        self.closed.fetch_add(1, Ordering::SeqCst);
    }
}

fn wait_for(executor: &mut ThreadExecutor<u32>, mut done: impl FnMut(&Event<u32>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if executor.poll().iter().any(&mut done) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no event within 5 s");
}

/// The thread layer: a stop never waits for a call blocked in a driver, the worker ends on
/// its own once the call returns, and the source never gets a second worker meanwhile.
#[test]
fn threads_end_on_their_own_and_are_never_doubled() {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(0));
    let (open, gate) = mpsc::channel();
    let gate = Arc::new(Mutex::new(Some(gate)));
    let closed = Arc::new(AtomicUsize::new(0));
    let spawned = Arc::new(AtomicUsize::new(0));
    let mut executor = ThreadExecutor::new(Arc::clone(&clock), Arc::new(|| {}));
    {
        let (gate, closed, spawned) = (gate.clone(), closed.clone(), spawned.clone());
        executor.register(
            CPU,
            Box::new(move || {
                spawned.fetch_add(1, Ordering::SeqCst);
                Box::new(Blocking {
                    gate: gate.clone(),
                    closed: closed.clone(),
                })
            }),
        );
    }
    let mut collection: Collection<u32> = Collection::default();
    collection.register(CPU, ms(500)).unwrap();
    let now = Instant::now();
    collection
        .request(every(CPU, Owner::Core, LOAD), now)
        .unwrap();
    let acquisition = collection.start_due(now).unwrap();
    let request = Request {
        signals: LOAD,
        generation: acquisition.generation(),
    };
    executor.dispatch(acquisition, request);
    executor.stop(CPU);
    assert!(executor.stopping(CPU));
    // A dispatch while stopping is refused, not queued behind the stop.
    executor.dispatch(acquisition, request);
    assert_eq!(spawned.load(Ordering::SeqCst), 1);
    assert_eq!(executor.worker_count(), 1);
    open.send(()).unwrap();
    wait_for(&mut executor, |event| matches!(event, Event::Exited(CPU)));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
    assert_eq!(executor.worker_count(), 0);
}
