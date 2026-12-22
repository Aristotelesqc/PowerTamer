use super::history::HistoryEntry;
use super::*;

const CPU: SourceId = SourceId(0);
const CPU_DETAIL: [u16; 4] = [17, 25, 49, 5];

const SUMMARY: Signals = Signals::of(0);
const EXTENDED: Signals = Signals(0b11);

struct CpuSample;

impl Sample for CpuSample {
    type View<'a> = (u16, Option<&'a [u16]>);

    fn view(&self, signals: Signals) -> Self::View<'_> {
        let average = CPU_DETAIL.iter().sum::<u16>() / CPU_DETAIL.len() as u16;
        (average, signals.contains(1).then_some(&CPU_DETAIL))
    }

    fn history_value(&self) -> HistoryValue {
        HistoryValue::Aggregate(f64::from(self.view(SUMMARY).0))
    }
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn collection() -> Collection<CpuSample> {
    let mut result = Collection::default();
    result.register(CPU, ms(100)).unwrap();
    result
}

fn periodic(owner: Owner, interval: u64, signals: Signals) -> Demand {
    Demand {
        source: CPU,
        owner,
        cadence: Cadence::Every(ms(interval)),
        signals,
        fresh_for: ms(800),
    }
}

#[test]
fn there_is_no_work_before_demand_or_after_last_consumer_leaves() {
    let mut collection = collection();
    let now = Instant::now();
    assert_eq!(collection.next_wake(now), None);
    let demand = collection
        .request(periodic(Owner::Core, 500, SUMMARY), now)
        .unwrap();
    assert_eq!(collection.next_wake(now), Some(now));
    let flight = collection.start_due(now).unwrap();
    // While the first call runs, the only wake is its timeout (no reading to go stale).
    assert_eq!(collection.next_wake(now), Some(now + DEFAULT_CALL_TIMEOUT));
    collection.release(demand);
    assert!(!collection.is_current(flight));
    assert_eq!(collection.next_wake(now), None);
    assert!(!collection.finish(flight, now, now, Some(CpuSample)));
    assert_eq!(collection.observe(demand, now), Observation::Absent);
}

#[test]
fn resubscribing_after_last_release_keeps_the_source_cooldown() {
    let mut collection = Collection::default();
    collection.register(CPU, ms(1_000)).unwrap();
    let now = Instant::now();
    let demand = periodic(Owner::Core, 1_000, SUMMARY);
    let first = collection.request(demand, now).unwrap();
    let acquisition = collection.start_due(now).unwrap();
    assert!(collection.finish(acquisition, now, now, Some(CpuSample)));
    collection.release(first);
    assert_eq!(collection.next_wake(now), None);

    let later = now + ms(1);
    let replacement = collection.request(demand, later).unwrap();
    assert_eq!(collection.observe(replacement, later), Observation::Absent);
    assert!(collection.start_due(later).is_none());
    let due = now + ms(1_000);
    assert_eq!(collection.next_wake(later), Some(due));
    assert!(collection.start_due(due).is_some());
}

#[test]
fn overlapping_consumers_share_reads_and_keep_independent_delivery_and_detail() {
    let mut collection = collection();
    let now = Instant::now();
    let slow = collection
        .request(periodic(Owner::Connection(1), 1_000, SUMMARY), now)
        .unwrap();
    let fast = collection
        .request(periodic(Owner::Core, 250, EXTENDED), now)
        .unwrap();
    let first = collection.start_due(now).unwrap();
    assert_eq!(first.signals, EXTENDED);
    assert!(collection.start_due(now).is_none());
    assert!(collection.finish(first, now, now, Some(CpuSample)));
    assert!(collection.delivered(slow, now));
    assert!(collection.delivered(fast, now));
    assert_eq!(
        collection.observe(slow, now),
        Observation::Fresh {
            at: now,
            value: (24, None)
        }
    );
    assert_eq!(
        collection.observe(fast, now),
        Observation::Fresh {
            at: now,
            value: (24, Some(CPU_DETAIL.as_slice()))
        }
    );

    let next = now + ms(250);
    assert_eq!(collection.next_wake(now), Some(next));
    let second = collection.start_due(next).unwrap();
    assert!(collection.finish(second, next, next, Some(CpuSample)));
    assert!(collection.delivered(fast, next));
    assert!(!collection.delivered(slow, next));
    assert!(!collection.delivered(fast, next));

    collection.release(fast);
    let slowed = next + ms(1_000);
    // The slow subscriber may take the newer reading one second after its last delivery,
    // which wakes the driver; that reading then turns stale (800 ms after it) before the
    // slow subscriber's next read.
    let paced = now + ms(1_000);
    assert_eq!(collection.next_wake(next), Some(paced));
    assert!(collection.delivered(slow, paced));
    let stale = next + ms(800);
    assert_eq!(collection.next_wake(paced), Some(stale));
    assert!(collection.delivered(slow, stale));
    assert_eq!(collection.next_wake(stale), Some(slowed));
    assert_eq!(collection.start_due(slowed).unwrap().signals, SUMMARY);
}

#[test]
fn a_replacement_connection_cannot_reuse_or_publish_cancelled_work() {
    let mut collection = collection();
    let now = Instant::now();
    let old = collection
        .request(periodic(Owner::Connection(11), 800, SUMMARY), now)
        .unwrap();
    let stale_work = collection.start_due(now).unwrap();
    collection.disconnect(11);
    let new = collection
        .request(periodic(Owner::Connection(12), 800, SUMMARY), now)
        .unwrap();
    assert_eq!(collection.observe(old, now), Observation::Absent);
    assert_eq!(collection.observe(new, now), Observation::Absent);
    // The cancelled call still holds the source; the new demand waits at most its timeout.
    assert_eq!(collection.next_wake(now), Some(now + DEFAULT_CALL_TIMEOUT));
    assert!(collection.start_due(now).is_none());
    assert!(!collection.finish(stale_work, now, now, Some(CpuSample)));

    let due = now + ms(800);
    assert_eq!(collection.next_wake(now), Some(due));
    let fresh = collection.start_due(due).unwrap();
    assert!(!collection.finish(stale_work, now, due, Some(CpuSample)));
    assert!(collection.finish(fresh, due, due, None));
    assert_eq!(
        collection.observe(new, due),
        Observation::Unavailable {
            at: due,
            reason: REASON_SOURCE_FAILED
        }
    );
    // A failure never ages into stale (ADR 0037 §3).
    assert_eq!(
        collection.observe(new, due + ms(801)),
        Observation::Unavailable {
            at: due,
            reason: REASON_SOURCE_FAILED
        }
    );
}

#[test]
fn suspend_clears_measurement_baselines_and_only_current_demand_resumes() {
    let mut collection = collection();
    let now = Instant::now();
    let subscriber = collection
        .request(periodic(Owner::Connection(1), 500, SUMMARY), now)
        .unwrap();
    let first = collection.start_due(now).unwrap();
    assert!(collection.finish(first, now, now, Some(CpuSample)));
    assert!(collection.delivered(subscriber, now));

    let later = now + ms(500);
    let started = collection.start_due(later).unwrap();
    collection.suspend(later);
    assert_eq!(collection.observe(subscriber, later), Observation::Absent);
    assert_eq!(collection.next_wake(later), None);
    assert!(!collection.finish(started, later, later, Some(CpuSample)));
    collection.disconnect(1);
    collection.resume();
    assert_eq!(collection.next_wake(later), None);
}

#[test]
fn resume_reprimes_current_demand_within_the_source_limit() {
    let mut collection = collection();
    let now = Instant::now();
    let subscriber = collection
        .request(periodic(Owner::Core, 100, SUMMARY), now)
        .unwrap();
    let first = collection.start_due(now).unwrap();
    assert!(collection.finish(first, now, now, Some(CpuSample)));

    let resumed_at = now + ms(2);
    collection.suspend(now + ms(1));
    collection.resume();
    assert_eq!(
        collection.observe(subscriber, resumed_at),
        Observation::Absent
    );
    assert!(collection.start_due(resumed_at).is_none());
    let due = now + ms(100);
    assert_eq!(collection.next_wake(resumed_at), Some(due));
    let next = collection.start_due(due).unwrap();
    assert!(collection.finish(next, due, due, Some(CpuSample)));
    assert!(collection.delivered(subscriber, due));
}

#[test]
fn one_shots_share_a_fresh_read_without_starting_a_timer() {
    let mut collection = collection();
    let now = Instant::now();
    let mut demand = periodic(Owner::Core, 500, SUMMARY);
    demand.cadence = Cadence::Once {
        deadline: now + ms(500),
    };
    let first = collection.request(demand, now).unwrap();
    let second = collection.request(demand, now).unwrap();
    let acquisition = collection.start_due(now).unwrap();
    assert!(collection.finish(acquisition, now, now, Some(CpuSample)));
    assert!(collection.delivered(first, now));
    assert!(collection.delivered(second, now));
    assert!(!collection.delivered(first, now));
    collection.release(first);
    collection.release(second);
    assert_eq!(collection.next_wake(now), None);

    // A one-shot not answered by its deadline reports `source_timeout` once, then goes.
    let expired = collection.request(demand, now).unwrap();
    let due = now + ms(100);
    let _started = collection.start_due(due).unwrap();
    let late = now + ms(501);
    assert_eq!(
        collection.observe(expired, late),
        Observation::Unavailable {
            at: now + ms(500),
            reason: REASON_SOURCE_TIMEOUT
        }
    );
    assert!(collection.delivered(expired, late));
    assert!(!collection.delivered(expired, late));
    assert!(collection.start_due(late).is_none());
    assert_eq!(collection.observe(expired, late), Observation::Absent);
    assert!(!collection.has_demand(CPU));
}

#[test]
fn admission_limits_cadence_and_a_blocked_source_holds_only_itself() {
    let mut collection = collection();
    let now = Instant::now();
    // Faster than the source allows: accepted at the source's interval.
    let fast = collection
        .request(periodic(Owner::Core, 99, EXTENDED), now)
        .unwrap();
    assert_eq!(collection.accepted_interval(fast), Some(ms(100)));
    collection.release(fast);
    assert_eq!(
        collection.request(periodic(Owner::Core, 100, Signals::default()), now),
        Err(AdmissionError::NoSignal)
    );
    for index in 0..6u16 {
        let source = SourceId(index);
        if source != CPU {
            collection.register(source, ms(100)).unwrap();
        }
        let demand = Demand {
            source,
            ..periodic(Owner::Core, 100, SUMMARY)
        };
        collection.request(demand, now).unwrap();
    }
    // Every source starts, one call each, whatever the others do.
    let flights: Vec<_> = (0..6).map(|_| collection.start_due(now).unwrap()).collect();
    assert!(collection.start_due(now).is_none());
    assert!(collection.finish(flights[0], now, now, Some(CpuSample)));
    let later = now + ms(100);
    let again = collection.start_due(later).unwrap();
    assert_eq!(again.source, flights[0].source);
    assert!(collection.start_due(later).is_none());
}

#[test]
fn history_starts_without_backfill_and_records_only_accepted_aggregates_and_gaps() {
    let mut collection = collection();
    let now = Instant::now();
    let live = collection
        .request(periodic(Owner::Connection(1), 500, EXTENDED), now)
        .unwrap();
    let first = collection.start_due(now).unwrap();
    let later = now + ms(10);
    collection.retain_history(live, later).unwrap();
    assert!(collection.finish(first, now, later, Some(CpuSample)));
    assert!(
        collection
            .read_history(live, later)
            .unwrap()
            .entries
            .is_empty()
    );

    let at = now + ms(500);
    let next = collection.start_due(at).unwrap();
    assert!(collection.finish(next, at, at, Some(CpuSample)));
    let failure_at = at + ms(500);
    let next = collection.start_due(failure_at).unwrap();
    assert!(collection.finish(next, failure_at, failure_at, None));
    let suspended_at = failure_at + ms(500);
    let cancelled = collection.start_due(suspended_at).unwrap();
    let other_source = SourceId(1);
    collection.register(other_source, ms(100)).unwrap();
    let other = collection
        .request(
            Demand {
                source: other_source,
                ..periodic(Owner::Core, 500, SUMMARY)
            },
            suspended_at,
        )
        .unwrap();
    collection.retain_history(other, suspended_at).unwrap();
    collection.suspend(suspended_at);
    collection.suspend(suspended_at);
    assert!(!collection.finish(cancelled, suspended_at, suspended_at, Some(CpuSample)));

    assert_eq!(
        collection.read_history(live, suspended_at),
        Some(HistorySnapshot {
            entries: vec![
                HistoryEntry {
                    at,
                    value: HistoryValue::Aggregate(24.0)
                },
                HistoryEntry {
                    at: failure_at,
                    value: HistoryValue::Unavailable
                },
                HistoryEntry {
                    at: suspended_at,
                    value: HistoryValue::Suspended
                },
            ],
            truncated: false,
        })
    );
    assert_eq!(
        collection.read_history(other, suspended_at),
        Some(HistorySnapshot {
            entries: vec![HistoryEntry {
                at: suspended_at,
                value: HistoryValue::Suspended
            }],
            truncated: false,
        })
    );
    assert_eq!(collection.next_wake(suspended_at), None);
}

#[test]
fn history_is_shared_then_released_by_its_last_live_history_owner() {
    let mut collection = collection();
    let now = Instant::now();
    let demand = |owner| periodic(owner, 500, SUMMARY);
    let first = collection
        .request(demand(Owner::Connection(1)), now)
        .unwrap();
    let second = collection
        .request(demand(Owner::Connection(2)), now)
        .unwrap();
    let live_only = collection.request(demand(Owner::Core), now).unwrap();
    assert!(collection.read_history(live_only, now).is_none());

    collection.retain_history(first, now).unwrap();
    let bytes = collection.history_bytes();
    collection.retain_history(second, now).unwrap();
    assert_eq!(collection.history_bytes(), bytes);
    let flight = collection.start_due(now).unwrap();
    assert!(collection.finish(flight, now, now, Some(CpuSample)));
    let next_wake = collection.next_wake(now);
    assert_eq!(
        collection.read_history(first, now),
        collection.read_history(second, now)
    );
    assert_eq!(collection.next_wake(now), next_wake);

    collection.disconnect(1);
    assert_eq!(collection.read_history(first, now), None);
    assert_eq!(
        collection.read_history(second, now).unwrap().entries.len(),
        1
    );
    collection.disconnect(2);
    assert_eq!(collection.history_bytes(), 0);
    assert_eq!(collection.next_wake(now), next_wake);
    collection.retain_history(live_only, now).unwrap();
    assert!(
        collection
            .read_history(live_only, now)
            .unwrap()
            .entries
            .is_empty()
    );
}

#[test]
fn history_is_bounded_by_count_age_and_shared_memory_budget() {
    let mut collection = collection();
    let now = Instant::now();
    let live = collection
        .request(periodic(Owner::Core, 100, SUMMARY), now)
        .unwrap();
    collection.retain_history(live, now).unwrap();
    for tick in 0..=300 {
        let at = now + ms(tick * 100);
        let flight = collection.start_due(at).unwrap();
        assert!(collection.finish(flight, at, at, Some(CpuSample)));
    }
    let recent = collection.read_history(live, now + ms(30_000)).unwrap();
    assert!(recent.truncated);
    assert_eq!(recent.entries.len(), 300);
    assert_eq!(recent.entries[0].at, now + ms(100));
    assert_eq!(recent.entries[299].at, now + ms(30_000));

    let aged = collection.read_history(live, now + ms(300_100)).unwrap();
    assert!(aged.truncated);
    assert_eq!(aged.entries.len(), 299);
    let expired = collection.read_history(live, now + ms(330_000)).unwrap();
    assert!(expired.truncated && expired.entries.is_empty());

    let now = now + ms(330_000);
    for index in 1..MAX_SOURCES as u16 {
        let source = SourceId(index);
        collection.register(source, ms(100)).unwrap();
        let mut demand = periodic(Owner::Core, 100, SUMMARY);
        demand.source = source;
        let id = collection.request(demand, now).unwrap();
        let prior_bytes = collection.history_bytes();
        let ring_bytes = History::new(now).bytes();
        let result = collection.retain_history(id, now);
        if prior_bytes + ring_bytes <= HISTORY_BUDGET {
            assert_eq!(result, Ok(()));
        } else {
            assert_eq!(result, Err(HistoryError::Capacity));
            assert_eq!(collection.read_history(id, now), None);
        }
        assert!(collection.history_bytes() <= HISTORY_BUDGET);
    }
}

#[test]
fn one_shots_cannot_start_a_history_ring() {
    let mut collection = collection();
    let now = Instant::now();
    let once = collection
        .request(
            Demand {
                cadence: Cadence::Once {
                    deadline: now + ms(500),
                },
                ..periodic(Owner::Core, 500, SUMMARY)
            },
            now,
        )
        .unwrap();
    assert_eq!(
        collection.retain_history(once, now),
        Err(HistoryError::RequiresLiveDemand)
    );
    collection.release(once);
    assert_eq!(
        collection.retain_history(once, now),
        Err(HistoryError::UnknownDemand)
    );
    assert_eq!(collection.history_bytes(), 0);
}
