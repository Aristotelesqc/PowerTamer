//! Shared acquisition and delivery policy (ADR 0013, ADR 0037). The driver supplies
//! monotonic time and runs provider calls on bounded workers (`driver`). This module
//! creates no timers, threads or provider sessions.
//!
//! One source is one native acquisition (a PDH query, a CPU-set read, a memory read).
//! A demand names the source's signals it needs as a [`Signals`] set; the union of the
//! current demands is acquired, and a reading serves a demand whose signals it covers.
//! Telemetry freshness here never changes the tier engine's own windows and
//! confirmations (ADR 0004 §§2–5, ADR 0013 §2).

pub mod driver;
mod history;
pub mod sources;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use history::{BUDGET as HISTORY_BUDGET, History};
pub use history::{HistoryError, HistorySnapshot, HistoryValue};

const MAX_SOURCES: usize = 32;
const MAX_SUBSCRIPTIONS: usize = 64;
/// Places kept for the core's own consumers (tier engine, fans): connections may hold at most
/// `MAX_SUBSCRIPTIONS - CORE_RESERVE` demands.
const CORE_RESERVE: usize = 16;
/// How long a provider call may stay in flight before a demand without an earlier reading
/// reports `source_timeout`. A source can set its own with [`Collection::set_call_timeout`].
const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// Language-neutral reason codes the registry itself produces.
pub const REASON_SOURCE_TIMEOUT: &str = "source_timeout";
pub const REASON_SOURCE_FAILED: &str = "source_failed";
/// The executor could not hand the call to a worker (no provider, thread or channel).
pub const REASON_WORKER_UNAVAILABLE: &str = "worker_unavailable";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SourceId(pub u16);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct DemandId(u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    Core,
    Connection(u64),
}

/// A set of a source's signals, one bit each (bit 0 to 31). The source defines the bits.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Signals(pub u32);

impl Signals {
    pub const fn of(bit: u8) -> Self {
        assert!(bit < 32, "a source has at most 32 signals");
        Self(1 << bit)
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn covers(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn contains(self, bit: u8) -> bool {
        bit < 32 && self.0 & (1 << bit) != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Cadence {
    Once { deadline: Instant },
    Every(Duration),
}

#[derive(Clone, Copy, Debug)]
pub struct Demand {
    pub source: SourceId,
    pub owner: Owner,
    pub cadence: Cadence,
    pub signals: Signals,
    pub fresh_for: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionError {
    UnknownSource,
    InvalidLimit,
    DuplicateSource,
    /// No place left: connections reached their share, or the registry is full.
    Capacity,
    /// The demand names no signal.
    NoSignal,
}

impl AdmissionError {
    /// The language-neutral reason a refused signal reports (ADR 0037 §3).
    pub const fn reason(self) -> &'static str {
        match self {
            AdmissionError::Capacity => "capacity",
            AdmissionError::UnknownSource => "source_unavailable",
            AdmissionError::InvalidLimit | AdmissionError::NoSignal => "invalid_demand",
            AdmissionError::DuplicateSource => "duplicate_source",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Acquisition {
    pub source: SourceId,
    pub signals: Signals,
    number: u64,
    generation: u64,
    /// Changes only on a hard invalidation (suspend, explicit invalidation, last demand
    /// gone); a re-prime for a grown signal set keeps it, so a call in flight still counts.
    epoch: u64,
    hardware_generation: u64,
    started: Instant,
}

impl Acquisition {
    /// The source generation. A provider re-primes its rate counters when it differs from the
    /// generation of its previous call (suspend, resume, invalidation, a grown signal set).
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// The hardware description generation this acquisition belongs to.
    pub const fn hardware_generation(&self) -> u64 {
        self.hardware_generation
    }

    pub const fn started(&self) -> Instant {
        self.started
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Observation<T> {
    Absent,
    Stale { at: Instant },
    Unavailable { at: Instant, reason: &'static str },
    Fresh { at: Instant, value: T },
}

/// The state of one signal inside a fresh reading. A source sets `Incomplete` or
/// `Unavailable` for a signal it could not read while its other signals stay fresh.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignalState {
    Fresh,
    Incomplete(&'static str),
    Unavailable(&'static str),
}

/// The provider defines the payload and how to omit unrequested detail. The registry
/// retains at most one latest observation per source and never queues per-client samples.
pub trait Sample {
    type View<'a>
    where
        Self: 'a;

    fn view(&self, signals: Signals) -> Self::View<'_>;

    /// An explicitly supported numeric aggregate for this source's history series. One
    /// aggregate per source until #32 needs more (ADR 0037 §5).
    fn history_value(&self) -> HistoryValue {
        HistoryValue::Missing
    }

    /// The state of signal `bit` in this reading.
    fn signal_state(&self, _bit: u8) -> SignalState {
        SignalState::Fresh
    }
}

struct Reading<T> {
    acquisition: Acquisition,
    at: Instant,
    value: Result<T, &'static str>,
}

struct Source<T> {
    shortest_period: Duration,
    /// Slowest-acceptable floor set when the source misses its budget (ADR 0037 §4).
    floor: Duration,
    call_timeout: Duration,
    generation: u64,
    epoch: u64,
    last_started: Option<Instant>,
    in_flight: Option<Acquisition>,
    latest: Option<Reading<T>>,
    history: Option<History>,
}

impl<T> Source<T> {
    fn invalidate(&mut self) {
        self.generation += 1;
        self.epoch += 1;
        self.latest = None;
        // A cancelled worker still occupies its slot until it returns. A replacement
        // demand cannot start a competing call against the same provider.
    }

    /// A new generation for the provider (ADR 0004 §5 re-prime) that keeps the latest
    /// reading and the call in flight: both still serve the demands whose signals they cover,
    /// so a subscriber is never starved by others adding and dropping signals.
    fn reprime(&mut self) {
        self.generation += 1;
    }

    /// The latest reading if it covers `signals`.
    fn covering(&self, signals: Signals) -> Option<&Reading<T>> {
        self.latest
            .as_ref()
            .filter(|reading| reading.acquisition.signals.covers(signals))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Delivered {
    Value,
    Stale,
    Unavailable,
}

struct Subscriber {
    demand: Demand,
    last_delivery: Option<(Instant, u64, Delivered)>,
    /// When a value or an unavailable state was last delivered: the caller's rate applies
    /// between those only, so a stale notice does not hold back the recovered value.
    last_paced_at: Option<Instant>,
    retain_history: bool,
}

/// Registry for sources whose payloads are represented by `T`. Use an enum for
/// `T` when sources produce different payload shapes.
pub struct Collection<T> {
    sources: BTreeMap<SourceId, Source<T>>,
    demands: BTreeMap<DemandId, Subscriber>,
    next_id: u64,
    suspended: bool,
    hardware_generation: u64,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Self {
            sources: BTreeMap::new(),
            demands: BTreeMap::new(),
            next_id: 0,
            suspended: false,
            hardware_generation: 0,
        }
    }
}

impl<T: Sample> Collection<T> {
    pub fn register(
        &mut self,
        id: SourceId,
        shortest_period: Duration,
    ) -> Result<(), AdmissionError> {
        if shortest_period.is_zero() {
            return Err(AdmissionError::InvalidLimit);
        }
        if self.sources.contains_key(&id) {
            return Err(AdmissionError::DuplicateSource);
        }
        if self.sources.len() >= MAX_SOURCES {
            return Err(AdmissionError::Capacity);
        }
        self.sources.insert(
            id,
            Source {
                shortest_period,
                floor: shortest_period,
                call_timeout: DEFAULT_CALL_TIMEOUT,
                generation: 0,
                epoch: 0,
                last_started: None,
                in_flight: None,
                latest: None,
                history: None,
            },
        );
        Ok(())
    }

    fn validate_demand(&self, demand: &Demand, now: Instant) -> Result<(), AdmissionError> {
        if !self.sources.contains_key(&demand.source) {
            return Err(AdmissionError::UnknownSource);
        }
        if demand.signals.is_empty() {
            return Err(AdmissionError::NoSignal);
        }
        if demand.fresh_for.is_zero()
            || matches!(demand.cadence, Cadence::Once { deadline } if deadline <= now)
        {
            return Err(AdmissionError::InvalidLimit);
        }
        Ok(())
    }

    pub fn request(&mut self, demand: Demand, now: Instant) -> Result<DemandId, AdmissionError> {
        self.validate_demand(&demand, now)?;
        self.expire(now);
        // A period shorter than the source allows is accepted at the source's interval, never
        // refused (ADR 0040 §4): `accepted_interval` reports it, and freshness follows it.
        if self.demands.len() >= MAX_SUBSCRIPTIONS {
            return Err(AdmissionError::Capacity);
        }
        if matches!(demand.owner, Owner::Connection(_))
            && self
                .demands
                .values()
                .filter(|entry| matches!(entry.demand.owner, Owner::Connection(_)))
                .count()
                >= MAX_SUBSCRIPTIONS - CORE_RESERVE
        {
            return Err(AdmissionError::Capacity);
        }
        // A grown signal set needs a re-primed acquisition: the provider sees a new generation.
        // The latest reading stays for the demands it covers (they keep their state and turn
        // stale on time); it never covers the new signals, so it is not served for them.
        let current = self.signals_of(demand.source);
        if !current.is_empty() && !current.covers(demand.signals) {
            self.sources
                .get_mut(&demand.source)
                .expect("registered source")
                .reprime();
        }
        let id = DemandId(self.allocate_id());
        self.demands.insert(
            id,
            Subscriber {
                demand,
                last_delivery: None,
                last_paced_at: None,
                retain_history: false,
            },
        );
        Ok(id)
    }

    /// Admits each demand on its own (ADR 0040 §3 admission per signal): a refused demand
    /// holds nothing, and the others proceed. Callers coalesce a part's signals into one
    /// demand per source, so a telemetry part holds at most one place per source.
    pub fn request_each(
        &mut self,
        demands: &[Demand],
        now: Instant,
    ) -> Vec<Result<DemandId, AdmissionError>> {
        demands
            .iter()
            .map(|demand| self.request(*demand, now))
            .collect()
    }

    /// Replaces every demand held by `Owner::Connection(connection)` (ADR 0040 §3):
    /// validates the whole request before mutating anything, updates each source still named
    /// in place (preserving its latest reading, history and epoch; re-priming if its signals
    /// grow), releases sources no longer named, and only then admits new sources. Capacity is
    /// therefore counted net of the connection's own prior demands.
    pub fn replace_connection(
        &mut self,
        connection: u64,
        demands: &[Demand],
        now: Instant,
    ) -> Result<Vec<Result<DemandId, AdmissionError>>, AdmissionError> {
        let owner = Owner::Connection(connection);
        let mut seen = BTreeMap::new();
        for (index, demand) in demands.iter().enumerate() {
            if demand.owner != owner {
                return Err(AdmissionError::InvalidLimit);
            }
            if seen.insert(demand.source, index).is_some() {
                return Err(AdmissionError::DuplicateSource);
            }
            self.validate_demand(demand, now)?;
        }

        self.expire(now);

        let mut kept: BTreeMap<SourceId, DemandId> = BTreeMap::new();
        let mut release = Vec::new();
        for (&id, subscriber) in &self.demands {
            if subscriber.demand.owner != owner {
                continue;
            }
            if seen.contains_key(&subscriber.demand.source)
                && !kept.contains_key(&subscriber.demand.source)
            {
                kept.insert(subscriber.demand.source, id);
            } else {
                release.push(id);
            }
        }

        let mut results: Vec<Option<Result<DemandId, AdmissionError>>> = vec![None; demands.len()];
        for (&source, &id) in &kept {
            let index = seen[&source];
            let demand = demands[index];
            let current = self.signals_of(source);
            if !current.is_empty() && !current.covers(demand.signals) {
                self.sources
                    .get_mut(&source)
                    .expect("registered source")
                    .reprime();
            }
            let was_retaining = {
                let subscriber = self.demands.get_mut(&id).expect("existing demand");
                subscriber.demand = demand;
                subscriber.last_delivery = None;
                subscriber.last_paced_at = None;
                if !matches!(demand.cadence, Cadence::Every(_)) && subscriber.retain_history {
                    subscriber.retain_history = false;
                    true
                } else {
                    false
                }
            };
            if was_retaining {
                self.drop_history_if_unused(source);
            }
            results[index] = Some(Ok(id));
        }

        for id in release {
            self.release(id);
        }

        for (index, demand) in demands.iter().enumerate() {
            if results[index].is_none() {
                results[index] = Some(self.request(*demand, now));
            }
        }

        Ok(results
            .into_iter()
            .map(|entry| entry.expect("every demand resolved"))
            .collect())
    }

    /// The union of the current demands' signals for `source`.
    pub fn signals_of(&self, source: SourceId) -> Signals {
        self.demands
            .values()
            .filter(|entry| entry.demand.source == source)
            .fold(Signals::default(), |all, entry| {
                all.union(entry.demand.signals)
            })
    }

    pub fn has_demand(&self, source: SourceId) -> bool {
        self.demands
            .values()
            .any(|entry| entry.demand.source == source)
    }

    /// Sets the slowest-acceptable period for a source that misses its budget; demands then
    /// get readings at this period or slower (ADR 0037 §4).
    pub fn set_floor(&mut self, source: SourceId, floor: Duration) {
        if let Some(entry) = self.sources.get_mut(&source) {
            entry.floor = floor.max(entry.shortest_period);
        }
    }

    pub fn set_call_timeout(&mut self, source: SourceId, timeout: Duration) {
        if let Some(entry) = self.sources.get_mut(&source)
            && !timeout.is_zero()
        {
            entry.call_timeout = timeout;
        }
    }

    /// The interval at which this demand receives readings: its own period or the source's
    /// floor, whichever is slower. `None` for a one-shot or unknown demand.
    pub fn accepted_interval(&self, id: DemandId) -> Option<Duration> {
        let subscriber = self.demands.get(&id)?;
        let Cadence::Every(period) = subscriber.demand.cadence else {
            return None;
        };
        let source = self.sources.get(&subscriber.demand.source)?;
        Some(period.max(source.floor))
    }

    /// Invalidates one source: work in flight is discarded and the next call re-primes.
    pub fn invalidate_source(&mut self, source: SourceId) {
        if let Some(entry) = self.sources.get_mut(&source) {
            entry.invalidate();
        }
        for subscriber in self
            .demands
            .values_mut()
            .filter(|entry| entry.demand.source == source)
        {
            subscriber.last_delivery = None;
            subscriber.last_paced_at = None;
        }
    }

    pub fn hardware_generation(&self) -> u64 {
        self.hardware_generation
    }

    /// A new hardware description (topology or adapter change). Every source is invalidated,
    /// and a result acquired under the old generation is rejected, never relabelled.
    pub fn advance_hardware_generation(&mut self) -> u64 {
        self.hardware_generation += 1;
        for source in self.sources.values_mut() {
            source.invalidate();
        }
        for subscriber in self.demands.values_mut() {
            subscriber.last_delivery = None;
            subscriber.last_paced_at = None;
        }
        self.hardware_generation
    }

    pub fn release(&mut self, id: DemandId) {
        if let Some(subscriber) = self.demands.remove(&id) {
            let source = subscriber.demand.source;
            if subscriber.retain_history {
                self.drop_history_if_unused(source);
            }
            self.invalidate_unused(source);
        }
    }

    fn drop_history_if_unused(&mut self, source: SourceId) {
        if !self
            .demands
            .values()
            .any(|entry| entry.demand.source == source && entry.retain_history)
            && let Some(entry) = self.sources.get_mut(&source)
        {
            entry.history = None;
        }
    }

    /// Existing live demand may opt into a shared aggregate ring. Starts empty.
    pub fn retain_history(&mut self, id: DemandId, now: Instant) -> Result<(), HistoryError> {
        let subscriber = self.demands.get(&id).ok_or(HistoryError::UnknownDemand)?;
        if !matches!(subscriber.demand.cadence, Cadence::Every(_)) {
            return Err(HistoryError::RequiresLiveDemand);
        }
        let source = subscriber.demand.source;
        if self.sources[&source].history.is_none() {
            let ring = History::new(now);
            if self.history_bytes() + ring.bytes() > HISTORY_BUDGET {
                return Err(HistoryError::Capacity);
            }
            self.sources
                .get_mut(&source)
                .expect("registered source")
                .history = Some(ring);
        }
        self.demands
            .get_mut(&id)
            .expect("admitted demand")
            .retain_history = true;
        Ok(())
    }

    /// Reads retained aggregates without changing cadence, demand or acquisition.
    pub fn read_history(&mut self, id: DemandId, now: Instant) -> Option<HistorySnapshot> {
        let subscriber = self.demands.get(&id).filter(|entry| entry.retain_history)?;
        let ring = self
            .sources
            .get_mut(&subscriber.demand.source)?
            .history
            .as_mut()?;
        Some(ring.read(now))
    }

    fn history_bytes(&self) -> usize {
        self.sources
            .values()
            .filter_map(|source| source.history.as_ref())
            .map(History::bytes)
            .sum()
    }

    pub fn disconnect(&mut self, generation: u64) {
        self.release_matching(|demand| demand.owner == Owner::Connection(generation));
    }

    pub fn suspend(&mut self, now: Instant) {
        if self.suspended {
            return;
        }
        self.suspended = true;
        for source in self.sources.values_mut() {
            source.invalidate();
            if let Some(history) = source.history.as_mut() {
                history.push(now, now, HistoryValue::Suspended);
            }
        }
        for subscriber in self.demands.values_mut() {
            subscriber.last_delivery = None;
            subscriber.last_paced_at = None;
        }
    }

    /// ADR 0013 §2 re-primes current demand on resume. The acquisition deadline
    /// still uses the last start time, preserving the source's cooldown.
    pub fn resume(&mut self) {
        self.suspended = false;
    }

    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    /// The next useful wake: an acquisition deadline, a one-shot expiry, the moment a
    /// delivered reading turns stale, or a call's timeout while no reading exists. A busy
    /// source is not polled; its result wakes the driver.
    pub fn next_wake(&self, now: Instant) -> Option<Instant> {
        self.next_wake_where(now, |_| true)
    }

    /// Like [`Self::next_wake`], ignoring sources `ready` refuses: a stopping worker reports
    /// its exit, which wakes the driver, so its source needs no wake of its own.
    pub fn next_wake_where(
        &self,
        now: Instant,
        ready: impl Fn(SourceId) -> bool,
    ) -> Option<Instant> {
        if self.suspended {
            return None;
        }
        let expiry = self
            .demands
            .values()
            .filter_map(|entry| match entry.demand.cadence {
                Cadence::Once { deadline } => Some(deadline),
                Cadence::Every(_) => None,
            })
            .filter(|&deadline| deadline > now)
            .min();
        let work = self.next_source(now, ready).map(|(_, at, _)| at);
        let staleness =
            self.demands
                .values()
                .filter_map(|entry| {
                    let source = self.sources.get(&entry.demand.source)?;
                    let covering = source.covering(entry.demand.signals);
                    // A reading not delivered yet because of the caller's rate becomes deliverable
                    // one accepted interval after the last paced delivery.
                    if let (
                        Some(reading),
                        Some((_, number, _)),
                        Some(paced),
                        Cadence::Every(period),
                    ) = (
                        covering,
                        entry.last_delivery,
                        entry.last_paced_at,
                        entry.demand.cadence,
                    ) && number != reading.acquisition.number
                        && let Some(at) = paced.checked_add(period.max(source.floor))
                        && at > now
                    {
                        let stale = reading
                            .value
                            .is_ok()
                            .then(|| reading.at.checked_add(self.fresh_for(&entry.demand)))
                            .flatten();
                        return Some(stale.map_or(at, |stale| stale.min(at)));
                    }
                    match (covering, entry.last_delivery) {
                        // A delivered value turns stale at `fresh_for`, even while a call is
                        // blocked in a driver. A failure never turns stale.
                        (Some(reading), Some((_, number, kind)))
                            if reading.value.is_ok()
                                && !(number == reading.acquisition.number
                                    && kind == Delivered::Stale) =>
                        {
                            reading.at.checked_add(self.fresh_for(&entry.demand))
                        }
                        (Some(_), _) => None,
                        // No reading yet: the call's timeout ends the wait with `source_timeout`.
                        (None, last) => source
                            .in_flight
                            .and_then(|flight| flight.started.checked_add(source.call_timeout))
                            .filter(|_| !matches!(last, Some((_, _, Delivered::Unavailable)))),
                    }
                })
                .filter(|&at| at > now)
                .min();
        expiry.into_iter().chain(work).chain(staleness).min()
    }

    pub fn start_due(&mut self, now: Instant) -> Option<Acquisition> {
        self.start_due_where(now, |_| true)
    }

    /// Starts the next due acquisition among the sources `ready` accepts (a source whose
    /// worker is still stopping is skipped, so a worker is never doubled).
    pub fn start_due_where(
        &mut self,
        now: Instant,
        ready: impl Fn(SourceId) -> bool,
    ) -> Option<Acquisition> {
        self.expire(now);
        let (id, due, signals) = self.next_source(now, ready)?;
        if due > now {
            return None;
        }
        let number = self.allocate_id();
        let hardware_generation = self.hardware_generation;
        let source = self.sources.get_mut(&id)?;
        let acquisition = Acquisition {
            source: id,
            signals,
            number,
            generation: source.generation,
            epoch: source.epoch,
            hardware_generation,
            started: now,
        };
        source.last_started = Some(now);
        source.in_flight = Some(acquisition);
        Some(acquisition)
    }

    /// Providers may use this to observe cancellation before starting further native work.
    pub fn is_current(&self, acquisition: Acquisition) -> bool {
        !self.suspended
            && acquisition.hardware_generation == self.hardware_generation
            && self.sources.get(&acquisition.source).is_some_and(|source| {
                source.epoch == acquisition.epoch && source.in_flight == Some(acquisition)
            })
    }

    /// `None` records a provider failure with [`REASON_SOURCE_FAILED`]. Old generations,
    /// older hardware generations and inconsistent timestamps never replace a current
    /// observation.
    pub fn finish(
        &mut self,
        acquisition: Acquisition,
        at: Instant,
        now: Instant,
        value: Option<T>,
    ) -> bool {
        self.complete(acquisition, at, now, value.ok_or(REASON_SOURCE_FAILED))
    }

    /// Records a provider failure with its own reason code.
    pub fn fail(
        &mut self,
        acquisition: Acquisition,
        at: Instant,
        now: Instant,
        reason: &'static str,
    ) -> bool {
        self.complete(acquisition, at, now, Err(reason))
    }

    fn complete(
        &mut self,
        acquisition: Acquisition,
        at: Instant,
        now: Instant,
        value: Result<T, &'static str>,
    ) -> bool {
        self.expire(now);
        let current = self.is_current(acquisition);
        let Some(source) = self.sources.get_mut(&acquisition.source) else {
            return false;
        };
        if source.in_flight != Some(acquisition) {
            return false;
        }
        source.in_flight = None;
        if !current || at < acquisition.started || at > now {
            return false;
        }
        if let Some(history) = source.history.as_mut() {
            let observed = value
                .as_ref()
                .map_or(HistoryValue::Unavailable, Sample::history_value);
            history.push(at, now, observed);
        }
        source.latest = Some(Reading {
            acquisition,
            at,
            value,
        });
        true
    }

    pub fn observe(&self, id: DemandId, now: Instant) -> Observation<T::View<'_>> {
        let Some(subscriber) = self.demands.get(&id) else {
            return Observation::Absent;
        };
        let demand = &subscriber.demand;
        let Some(source) = self.sources.get(&demand.source) else {
            return Observation::Absent;
        };
        if self.suspended {
            // Nothing is observed while suspended: a call cancelled by the suspend does not
            // time out, and the next reading comes from a re-primed call after resume.
            return Observation::Absent;
        }
        if let Cadence::Once { deadline } = demand.cadence
            && deadline <= now
        {
            // A one-shot not answered by its deadline ends as `source_timeout`, once (plan
            // slice D); an answered one has nothing more to say.
            return if subscriber.last_delivery.is_none() {
                Observation::Unavailable {
                    at: deadline,
                    reason: REASON_SOURCE_TIMEOUT,
                }
            } else {
                Observation::Absent
            };
        }
        let Some(reading) = source.covering(demand.signals) else {
            // A call blocked in a driver with no earlier reading ends as unavailable.
            if let Some(flight) = source.in_flight
                && let Some(deadline) = flight.started.checked_add(source.call_timeout)
                && now >= deadline
            {
                return Observation::Unavailable {
                    at: deadline,
                    reason: REASON_SOURCE_TIMEOUT,
                };
            }
            return Observation::Absent;
        };
        match &reading.value {
            // Only a value ages into `stale`; a failure stays unavailable (ADR 0037 §3).
            Ok(_) if now.saturating_duration_since(reading.at) >= self.fresh_for(demand) => {
                Observation::Stale { at: reading.at }
            }
            Ok(value) => Observation::Fresh {
                at: reading.at,
                value: value.view(demand.signals),
            },
            Err(reason) => Observation::Unavailable {
                at: reading.at,
                reason,
            },
        }
    }

    /// The state of each of the demand's signals: `None` when there is no fresh reading.
    pub fn signal_states(&self, id: DemandId, now: Instant) -> Option<Vec<(u8, SignalState)>> {
        let subscriber = self.demands.get(&id)?;
        if !matches!(self.observe(id, now), Observation::Fresh { .. }) {
            return None;
        }
        let reading = self
            .sources
            .get(&subscriber.demand.source)?
            .latest
            .as_ref()?;
        let value = reading.value.as_ref().ok()?;
        Some(
            (0u8..32)
                .filter(|&bit| subscriber.demand.signals.contains(bit))
                .map(|bit| (bit, value.signal_state(bit)))
                .collect(),
        )
    }

    /// Returns true once for each deliverable acquisition at the caller's own rate, and once
    /// when a delivered reading turns stale or a call times out without a reading.
    /// Callers pull the latest result and release a one-shot once it has been consumed.
    pub fn delivered(&mut self, id: DemandId, now: Instant) -> bool {
        let kind = match self.observe(id, now) {
            Observation::Fresh { .. } => Delivered::Value,
            Observation::Unavailable { .. } => Delivered::Unavailable,
            Observation::Stale { .. } => Delivered::Stale,
            Observation::Absent => return false,
        };
        let Some(subscriber) = self.demands.get_mut(&id) else {
            return false;
        };
        let source = self.sources.get(&subscriber.demand.source);
        let floor = source.map_or(Duration::ZERO, |source| source.floor);
        // A timeout without a reading has no acquisition number of its own.
        let number = source
            .and_then(|source| source.latest.as_ref())
            .map_or(0, |reading| reading.acquisition.number);
        if let Some((_, last_number, last_kind)) = subscriber.last_delivery {
            let same = last_number == number;
            let skip = match kind {
                // A reading turning stale is reported once, at once.
                Delivered::Stale => same && last_kind == Delivered::Stale,
                _ => {
                    // A change of state (a recovery from stale or unavailable) goes out at
                    // once (ADR 0040 §4); the caller's rate paces values between themselves.
                    let changed = last_kind != kind;
                    (same && last_kind == kind)
                        || (!changed
                            && matches!((subscriber.demand.cadence, subscriber.last_paced_at),
                                (Cadence::Every(period), Some(at))
                                    if now.saturating_duration_since(at) < period.max(floor)))
                        || matches!(subscriber.demand.cadence, Cadence::Once { .. })
                            && !(last_kind == Delivered::Unavailable && kind == Delivered::Value)
                }
            };
            if skip {
                return false;
            }
        }
        subscriber.last_delivery = Some((now, number, kind));
        if kind != Delivered::Stale {
            subscriber.last_paced_at = Some(now);
        }
        true
    }

    fn allocate_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn next_source(
        &self,
        now: Instant,
        ready: impl Fn(SourceId) -> bool,
    ) -> Option<(SourceId, Instant, Signals)> {
        if self.suspended {
            return None;
        }
        self.sources
            .iter()
            .filter_map(|(&id, source)| {
                // One call in flight per source; a blocked source holds only itself.
                if source.in_flight.is_some() || !ready(id) {
                    return None;
                }
                let mut period = None;
                let mut signals = Signals::default();
                for subscriber in self
                    .demands
                    .values()
                    .filter(|entry| entry.demand.source == id)
                {
                    let demand = &subscriber.demand;
                    let interval = match demand.cadence {
                        Cadence::Every(interval) => interval,
                        Cadence::Once { deadline } => {
                            if deadline <= now
                                || subscriber.last_delivery.is_some()
                                || Self::has_fresh_reading(demand, source, now)
                            {
                                continue;
                            }
                            source.shortest_period
                        }
                    };
                    period = Some(period.map_or(interval, |prior: Duration| prior.min(interval)));
                    signals = signals.union(demand.signals);
                }
                let period = period?.max(source.floor);
                let due = match source.last_started {
                    Some(start) => start.checked_add(period)?,
                    None => now,
                };
                Some((id, due, signals))
            })
            .min_by_key(|&(id, due, _)| (due, id))
    }

    /// How often the source is really read for its periodic demands: the fastest period asked,
    /// no faster than the source's current floor (ADR 0040 §4). `None` without one.
    fn acquisition_interval(&self, source: SourceId) -> Option<Duration> {
        let fastest = self
            .demands
            .values()
            .filter(|entry| entry.demand.source == source)
            .filter_map(|entry| match entry.demand.cadence {
                Cadence::Every(period) => Some(period),
                Cadence::Once { .. } => None,
            })
            .min()?;
        Some(fastest.max(self.sources.get(&source)?.floor))
    }

    /// Age at which a reading turns stale for `demand`. Periodic telemetry: twice the interval
    /// the source is read at, whatever the subscriber asked for (ADR 0040 §4). Core consumers
    /// and one-shots keep the freshness they gave (ADR 0004 §§2-5).
    fn fresh_for(&self, demand: &Demand) -> Duration {
        match (demand.owner, demand.cadence) {
            (Owner::Connection(_), Cadence::Every(_)) => self
                .acquisition_interval(demand.source)
                .map_or(demand.fresh_for, |interval| interval.saturating_mul(2)),
            _ => demand.fresh_for,
        }
    }

    /// For a one-shot: whether the latest reading already answers it.
    fn has_fresh_reading(demand: &Demand, source: &Source<T>, now: Instant) -> bool {
        source
            .covering(demand.signals)
            .is_some_and(|reading| now.saturating_duration_since(reading.at) < demand.fresh_for)
    }

    /// Releases expired one-shots, except one whose `source_timeout` is not delivered yet.
    fn expire(&mut self, now: Instant) {
        let released: Vec<_> = self
            .demands
            .iter()
            .filter_map(|(&id, subscriber)| {
                let Cadence::Once { deadline } = subscriber.demand.cadence else {
                    return None;
                };
                let pending = subscriber.last_delivery.is_none()
                    && matches!(self.observe(id, now), Observation::Unavailable { .. });
                (deadline <= now && !pending).then_some(id)
            })
            .collect();
        for id in released {
            self.release(id);
        }
    }

    fn release_matching(&mut self, predicate: impl Fn(&Demand) -> bool) {
        let released: Vec<_> = self
            .demands
            .iter()
            .filter_map(|(&id, subscriber)| predicate(&subscriber.demand).then_some(id))
            .collect();
        for id in released {
            self.release(id);
        }
    }

    fn invalidate_unused(&mut self, id: SourceId) {
        if !self
            .demands
            .values()
            .any(|subscriber| subscriber.demand.source == id)
            && let Some(source) = self.sources.get_mut(&id)
        {
            source.invalidate();
        }
    }
}

#[cfg(test)]
mod tests;
