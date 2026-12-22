//! Shared acquisition and delivery policy (ADR 0013). The core drive loop supplies
//! monotonic time and runs provider calls on bounded workers. This module creates
//! no timers, threads or provider sessions.

mod history;
pub mod sources;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use history::{BUDGET as HISTORY_BUDGET, History};
pub use history::{HistoryError, HistorySnapshot, HistoryValue};

const MAX_SOURCES: usize = 32;
const MAX_SUBSCRIPTIONS: usize = 64;
const MAX_IN_FLIGHT: usize = 4;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SourceId(pub u16);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct DemandId(u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    Core,
    Connection(u64),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Detail {
    Summary,
    Extended,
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
    pub detail: Detail,
    pub fresh_for: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionError {
    UnknownSource,
    InvalidLimit,
    DuplicateSource,
    Capacity,
    CadenceUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Acquisition {
    pub source: SourceId,
    pub detail: Detail,
    number: u64,
    generation: u64,
    started: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Observation<T> {
    Absent,
    Stale { at: Instant },
    Unavailable { at: Instant },
    Fresh { at: Instant, value: T },
}

/// The provider defines the payload and how to omit unrequested detail. The registry
/// retains at most one latest observation per source and never queues per-client samples.
pub trait Sample {
    type View<'a>
    where
        Self: 'a;

    fn view(&self, detail: Detail) -> Self::View<'_>;

    /// An explicitly supported numeric aggregate for this source's history series.
    fn history_value(&self) -> HistoryValue {
        HistoryValue::Missing
    }
}

struct Reading<T> {
    acquisition: Acquisition,
    at: Instant,
    value: Option<T>,
}

struct Source<T> {
    shortest_period: Duration,
    generation: u64,
    last_started: Option<Instant>,
    in_flight: Option<Acquisition>,
    latest: Option<Reading<T>>,
    history: Option<History>,
}

impl<T> Source<T> {
    fn invalidate(&mut self) {
        self.generation += 1;
        self.latest = None;
        // A cancelled worker still occupies its slot until it returns. A replacement
        // demand cannot start a competing call against the same provider.
    }
}

struct Subscriber {
    demand: Demand,
    last_delivery: Option<(Instant, u64)>,
    retain_history: bool,
}

/// Registry for sources whose payloads are represented by `T`. Use an enum for
/// `T` when sources produce different payload shapes.
pub struct Collection<T> {
    sources: BTreeMap<SourceId, Source<T>>,
    demands: BTreeMap<DemandId, Subscriber>,
    next_id: u64,
    suspended: bool,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Self {
            sources: BTreeMap::new(),
            demands: BTreeMap::new(),
            next_id: 0,
            suspended: false,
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
                generation: 0,
                last_started: None,
                in_flight: None,
                latest: None,
                history: None,
            },
        );
        Ok(())
    }

    pub fn request(&mut self, demand: Demand, now: Instant) -> Result<DemandId, AdmissionError> {
        self.expire(now);
        let source = self
            .sources
            .get(&demand.source)
            .ok_or(AdmissionError::UnknownSource)?;
        if demand.fresh_for.is_zero()
            || matches!(demand.cadence, Cadence::Once { deadline } if deadline <= now)
        {
            return Err(AdmissionError::InvalidLimit);
        }
        if matches!(demand.cadence, Cadence::Every(period) if period < source.shortest_period) {
            return Err(AdmissionError::CadenceUnavailable);
        }
        if self.demands.len() >= MAX_SUBSCRIPTIONS {
            return Err(AdmissionError::Capacity);
        }
        let id = DemandId(self.allocate_id());
        self.demands.insert(
            id,
            Subscriber {
                demand,
                last_delivery: None,
                retain_history: false,
            },
        );
        Ok(id)
    }

    pub fn release(&mut self, id: DemandId) {
        if let Some(subscriber) = self.demands.remove(&id) {
            let source = subscriber.demand.source;
            if subscriber.retain_history
                && !self
                    .demands
                    .values()
                    .any(|entry| entry.demand.source == source && entry.retain_history)
                && let Some(source) = self.sources.get_mut(&source)
            {
                source.history = None;
            }
            self.invalidate_unused(source);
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
        }
    }

    /// ADR 0013 §2 re-primes current demand on resume. The acquisition deadline
    /// still uses the last start time, preserving the source's cooldown.
    pub fn resume(&mut self) {
        self.suspended = false;
    }

    /// The next useful wake is either an acquisition deadline or a one-shot expiry.
    /// A full worker pool waits for completion instead of polling a busy worker.
    pub fn next_wake(&self, now: Instant) -> Option<Instant> {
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
            .min();
        let work = self.next_source(now).map(|(_, at, _)| at);
        expiry.into_iter().chain(work).min()
    }

    pub fn start_due(&mut self, now: Instant) -> Option<Acquisition> {
        self.expire(now);
        let (id, due, detail) = self.next_source(now)?;
        if due > now {
            return None;
        }
        let number = self.allocate_id();
        let source = self.sources.get_mut(&id)?;
        let acquisition = Acquisition {
            source: id,
            detail,
            number,
            generation: source.generation,
            started: now,
        };
        source.last_started = Some(now);
        source.in_flight = Some(acquisition);
        Some(acquisition)
    }

    /// Providers may use this to observe cancellation before starting further native work.
    pub fn is_current(&self, acquisition: Acquisition) -> bool {
        !self.suspended
            && self.sources.get(&acquisition.source).is_some_and(|source| {
                source.generation == acquisition.generation && source.in_flight == Some(acquisition)
            })
    }

    /// `None` records a provider failure. Old generations and inconsistent timestamps
    /// never replace a current observation.
    pub fn finish(
        &mut self,
        acquisition: Acquisition,
        at: Instant,
        now: Instant,
        value: Option<T>,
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
        if matches!(demand.cadence, Cadence::Once { deadline } if deadline <= now) {
            return Observation::Absent;
        }
        let Some(reading) = self
            .sources
            .get(&demand.source)
            .and_then(|source| source.latest.as_ref())
            .filter(|reading| reading.acquisition.detail >= demand.detail)
        else {
            return Observation::Absent;
        };
        if now.saturating_duration_since(reading.at) >= demand.fresh_for {
            return Observation::Stale { at: reading.at };
        }
        match &reading.value {
            Some(value) => Observation::Fresh {
                at: reading.at,
                value: value.view(demand.detail),
            },
            None => Observation::Unavailable { at: reading.at },
        }
    }

    /// Returns true once for each deliverable acquisition at the caller's own rate.
    /// Callers pull the latest result and release a one-shot once it has been consumed.
    pub fn delivered(&mut self, id: DemandId, now: Instant) -> bool {
        if !matches!(
            self.observe(id, now),
            Observation::Fresh { .. } | Observation::Unavailable { .. }
        ) {
            return false;
        }
        let Some(subscriber) = self.demands.get_mut(&id) else {
            return false;
        };
        let Some(reading) = self
            .sources
            .get(&subscriber.demand.source)
            .and_then(|source| source.latest.as_ref())
        else {
            return false;
        };
        if let Some((at, number)) = subscriber.last_delivery
            && (number == reading.acquisition.number
                || matches!(subscriber.demand.cadence,
                    Cadence::Every(period) if now.saturating_duration_since(at) < period)
                || matches!(subscriber.demand.cadence, Cadence::Once { .. }))
        {
            return false;
        }
        subscriber.last_delivery = Some((now, reading.acquisition.number));
        true
    }

    fn allocate_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn next_source(&self, now: Instant) -> Option<(SourceId, Instant, Detail)> {
        if self.suspended
            || self
                .sources
                .values()
                .filter(|source| source.in_flight.is_some())
                .count()
                >= MAX_IN_FLIGHT
        {
            return None;
        }
        self.sources
            .iter()
            .filter_map(|(&id, source)| {
                if source.in_flight.is_some() {
                    return None;
                }
                let mut period = None;
                let mut detail = Detail::Summary;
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
                    detail = detail.max(demand.detail);
                }
                let period = period?;
                let due = match source.last_started {
                    Some(start) => start.checked_add(period)?,
                    None => now,
                };
                Some((id, due, detail))
            })
            .min_by_key(|&(id, due, _)| (due, id))
    }

    fn has_fresh_reading(demand: &Demand, source: &Source<T>, now: Instant) -> bool {
        source.latest.as_ref().is_some_and(|reading| {
            reading.acquisition.detail >= demand.detail
                && now.saturating_duration_since(reading.at) < demand.fresh_for
        })
    }

    fn expire(&mut self, now: Instant) {
        self.release_matching(
            |demand| matches!(demand.cadence, Cadence::Once { deadline } if deadline <= now),
        );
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
