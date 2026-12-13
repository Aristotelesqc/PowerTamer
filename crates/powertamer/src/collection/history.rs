//! Bounded retention for aggregate samples requested by live collection consumers.

use std::collections::VecDeque;
use std::mem::size_of;
use std::time::{Duration, Instant};

pub(super) const BUDGET: usize = 256 * 1024;
const LIMIT: usize = 300;
const MAX_AGE: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HistoryValue {
    Aggregate(f64),
    Missing,
    Unavailable,
    Incomplete,
    Suspended,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HistoryEntry {
    pub at: Instant,
    pub value: HistoryValue,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistorySnapshot {
    pub entries: Vec<HistoryEntry>,
    /// Earlier entries have been evicted by the time or count limit.
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryError {
    UnknownDemand,
    RequiresLiveDemand,
    Capacity,
}

pub(super) struct History {
    entries: VecDeque<HistoryEntry>,
    started_at: Instant,
    truncated: bool,
}

impl History {
    pub(super) fn new(started_at: Instant) -> Self {
        Self {
            entries: VecDeque::with_capacity(LIMIT),
            started_at,
            truncated: false,
        }
    }

    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>() + self.entries.capacity() * size_of::<HistoryEntry>()
    }

    pub(super) fn push(&mut self, at: Instant, now: Instant, value: HistoryValue) {
        self.prune(now);
        if at < self.started_at {
            return;
        }
        if now.saturating_duration_since(at) >= MAX_AGE {
            self.truncated = true;
            return;
        }
        if self.entries.len() == LIMIT {
            self.entries.pop_front();
            self.truncated = true;
        }
        let value = match value {
            HistoryValue::Aggregate(value) if !value.is_finite() => HistoryValue::Incomplete,
            value => value,
        };
        self.entries.push_back(HistoryEntry { at, value });
    }

    pub(super) fn read(&mut self, now: Instant) -> HistorySnapshot {
        self.prune(now);
        HistorySnapshot {
            entries: self.entries.iter().copied().collect(),
            truncated: self.truncated,
        }
    }

    fn prune(&mut self, now: Instant) {
        while self
            .entries
            .front()
            .is_some_and(|entry| now.saturating_duration_since(entry.at) >= MAX_AGE)
        {
            self.entries.pop_front();
            self.truncated = true;
        }
    }
}
