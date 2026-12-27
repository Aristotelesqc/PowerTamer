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
    // which wakes the driver. The source is now read once a second, so the next read comes
    // before that reading turns stale (2 s after it, ADR 0040 §4).
    let paced = now + ms(1_000);
    assert_eq!(collection.next_wake(next), Some(paced));
    assert!(collection.delivered(slow, paced));
    assert_eq!(collection.next_wake(paced), Some(slowed));
    assert_eq!(collection.start_due(slowed).unwrap().signals, SUMMARY);
    let stale = next + ms(2_000);
    assert_eq!(collection.next_wake(slowed), Some(stale));
    assert_eq!(
        collection.observe(slow, stale),
        Observation::Stale { at: next }
    );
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

#[test]
fn telemetry_freshness_follows_source_floor_even_below_period_and_core_stays_independent() {
    let mut collection = Collection::default();
    collection.register(CPU, ms(1_000)).unwrap();
    let t0 = Instant::now();
    let make_demand = |owner, interval_ms| Demand {
        source: CPU,
        owner,
        cadence: Cadence::Every(ms(interval_ms)),
        signals: SUMMARY,
        fresh_for: ms(2_000),
    };
    let slow = collection
        .request(make_demand(Owner::Connection(1), 5_000), t0)
        .unwrap();
    let fast = collection
        .request(make_demand(Owner::Connection(2), 1_000), t0)
        .unwrap();
    let core = collection
        .request(make_demand(Owner::Core, 1_000), t0)
        .unwrap();

    collection.set_floor(CPU, ms(3_000));
    assert_eq!(collection.accepted_interval(slow), Some(ms(5_000)));
    assert_eq!(collection.accepted_interval(fast), Some(ms(3_000)));

    let first = collection.start_due(t0).unwrap();
    assert!(collection.finish(first, t0, t0, Some(CpuSample)));
    assert!(collection.delivered(slow, t0));
    assert!(collection.delivered(fast, t0));
    assert!(collection.delivered(core, t0));

    let at_2s = t0 + ms(2_000);
    assert!(matches!(
        collection.observe(slow, at_2s),
        Observation::Fresh { at, .. } if at == t0
    ));
    assert!(matches!(
        collection.observe(fast, at_2s),
        Observation::Fresh { at, .. } if at == t0
    ));
    assert_eq!(
        collection.observe(core, at_2s),
        Observation::Stale { at: t0 }
    );
    assert!(collection.delivered(core, at_2s));

    // Next call starts at t = 3 s and blocks without a newer reading.
    let at_3s = t0 + ms(3_000);
    let _blocked = collection.start_due(at_3s).unwrap();
    let at_6s = t0 + ms(6_000);
    assert_eq!(collection.next_wake(at_3s), Some(at_6s));
    assert!(matches!(
        collection.observe(slow, at_6s - ms(1)),
        Observation::Fresh { at, .. } if at == t0
    ));
    assert_eq!(
        collection.observe(slow, at_6s),
        Observation::Stale { at: t0 }
    );
    assert_eq!(
        collection.observe(fast, at_6s),
        Observation::Stale { at: t0 }
    );
    assert!(collection.delivered(slow, at_6s));
    assert!(!collection.delivered(slow, at_6s));
    assert!(collection.delivered(fast, at_6s));
}

#[test]
fn replace_connection_at_full_capacity_preserves_source_and_counts_net_capacity() {
    let mut collection = Collection::default();
    for index in 0..8u16 {
        collection.register(SourceId(index), ms(100)).unwrap();
    }
    let now = Instant::now();
    let demand_for = |connection, source, signals| Demand {
        source: SourceId(source),
        owner: Owner::Connection(connection),
        cadence: Cadence::Every(ms(1_000)),
        signals,
        fresh_for: ms(2_000),
    };

    // Fill all 48 connection slots (8 connections * 6 sources).
    let mut conn0_ids = Vec::new();
    let mut conn1_source0 = None;
    for connection in 0..8u64 {
        for source in 0..6u16 {
            let id = collection
                .request(demand_for(connection, source, SUMMARY), now)
                .unwrap();
            if connection == 0 {
                conn0_ids.push(id);
            } else if connection == 1 && source == 0 {
                conn1_source0 = Some(id);
            }
        }
    }
    let conn1_source0 = conn1_source0.unwrap();
    assert_eq!(collection.demands.len(), MAX_SUBSCRIPTIONS - CORE_RESERVE);
    assert_eq!(
        collection.request(demand_for(9, 6, SUMMARY), now),
        Err(AdmissionError::Capacity)
    );

    // Populate latest, history, and an in-flight call on SourceId(0).
    let first = collection.start_due(now).unwrap();
    assert_eq!(first.source, SourceId(0));
    collection.retain_history(conn0_ids[0], now).unwrap();
    assert!(collection.finish(first, now, now, Some(CpuSample)));
    let next_at = now + ms(1_000);
    let second = collection.start_due(next_at).unwrap();
    assert_eq!(second.source, SourceId(0));
    assert!(collection.finish(second, next_at, next_at, Some(CpuSample)));
    let in_flight = collection.start_due(next_at + ms(1_000)).unwrap();
    assert_eq!(in_flight.source, SourceId(0));
    let epoch_before = collection.sources[&SourceId(0)].epoch;
    let generation_before = collection.sources[&SourceId(0)].generation;

    // Grow SourceId(0)'s signals in place while keeping all 48 connection slots occupied.
    let mut replace_grow: Vec<_> = (0..6u16)
        .map(|source| {
            let signals = if source == 0 { EXTENDED } else { SUMMARY };
            demand_for(0, source, signals)
        })
        .collect();
    let results = collection
        .replace_connection(0, &replace_grow, next_at + ms(1_000))
        .unwrap();
    assert_eq!(results.len(), 6);
    assert_eq!(results[0], Ok(conn0_ids[0]));
    assert!(results.iter().all(Result::is_ok));
    assert_eq!(collection.demands.len(), MAX_SUBSCRIPTIONS - CORE_RESERVE);
    assert_eq!(collection.sources[&SourceId(0)].epoch, epoch_before);
    assert!(collection.is_current(in_flight));
    assert_eq!(
        collection.sources[&SourceId(0)].generation,
        generation_before + 1
    );
    assert!(matches!(
        collection.observe(conn1_source0, next_at + ms(1_000)),
        Observation::Fresh { .. }
    ));
    assert_eq!(
        collection
            .read_history(conn0_ids[0], next_at + ms(1_000))
            .unwrap()
            .entries
            .len(),
        2
    );

    // Swap SourceId(5) for SourceId(6) at full capacity (48 -> 47 -> 48).
    replace_grow[5] = demand_for(0, 6, SUMMARY);
    let swapped = collection
        .replace_connection(0, &replace_grow, next_at + ms(1_000))
        .unwrap();
    assert!(swapped.iter().all(Result::is_ok));
    assert!(collection.has_demand(SourceId(6)));
    assert_eq!(collection.demands.len(), MAX_SUBSCRIPTIONS - CORE_RESERVE);

    // Adding a 7th source while still at 48/48 keeps the existing sources and refuses only the extra.
    replace_grow.push(demand_for(0, 7, SUMMARY));
    let overflow = collection
        .replace_connection(0, &replace_grow, next_at + ms(1_000))
        .unwrap();
    assert_eq!(overflow[0], Ok(conn0_ids[0]));
    assert_eq!(overflow[6], Err(AdmissionError::Capacity));
    assert!(!collection.has_demand(SourceId(7)));
}

#[test]
fn replace_connection_validation_failure_leaves_existing_demand_intact() {
    let mut collection = collection();
    let other_source = SourceId(1);
    collection.register(other_source, ms(100)).unwrap();
    let now = Instant::now();
    let existing = collection
        .request(periodic(Owner::Connection(1), 500, SUMMARY), now)
        .unwrap();
    let flight = collection.start_due(now).unwrap();
    assert!(collection.finish(flight, now, now, Some(CpuSample)));
    assert!(collection.delivered(existing, now));
    let epoch_before = collection.sources[&CPU].epoch;
    let generation_before = collection.sources[&CPU].generation;

    let valid = periodic(Owner::Connection(1), 500, EXTENDED);
    let invalid_cases = [
        (
            vec![periodic(Owner::Connection(1), 500, Signals::default())],
            AdmissionError::NoSignal,
        ),
        (
            vec![Demand {
                source: SourceId(99),
                ..valid
            }],
            AdmissionError::UnknownSource,
        ),
        (
            vec![Demand {
                fresh_for: Duration::ZERO,
                ..valid
            }],
            AdmissionError::InvalidLimit,
        ),
        (
            vec![Demand {
                cadence: Cadence::Once { deadline: now },
                ..valid
            }],
            AdmissionError::InvalidLimit,
        ),
        (
            vec![periodic(Owner::Connection(2), 500, EXTENDED)],
            AdmissionError::InvalidLimit,
        ),
        (
            vec![valid, periodic(Owner::Connection(1), 500, SUMMARY)],
            AdmissionError::DuplicateSource,
        ),
        (
            vec![
                valid,
                Demand {
                    source: other_source,
                    ..periodic(Owner::Connection(1), 500, Signals::default())
                },
            ],
            AdmissionError::NoSignal,
        ),
    ];

    for (attempt, expected) in invalid_cases {
        assert_eq!(
            collection.replace_connection(1, &attempt, now),
            Err(expected)
        );
        assert_eq!(collection.demands.len(), 1);
        assert_eq!(collection.signals_of(CPU), SUMMARY);
        assert_eq!(collection.sources[&CPU].epoch, epoch_before);
        assert_eq!(collection.sources[&CPU].generation, generation_before);
        assert!(matches!(
            collection.observe(existing, now),
            Observation::Fresh { .. }
        ));
    }
}

#[test]
fn replace_connection_with_one_shot_drops_unowned_history_ring() {
    let mut collection = collection();
    let now = Instant::now();
    let live = collection
        .request(periodic(Owner::Connection(1), 500, SUMMARY), now)
        .unwrap();
    collection.retain_history(live, now).unwrap();
    assert!(collection.history_bytes() > 0);
    let flight = collection.start_due(now).unwrap();
    assert!(collection.finish(flight, now, now, Some(CpuSample)));
    let epoch_before = collection.sources[&CPU].epoch;

    let once = Demand {
        cadence: Cadence::Once {
            deadline: now + ms(1_000),
        },
        ..periodic(Owner::Connection(1), 500, SUMMARY)
    };
    let result = collection.replace_connection(1, &[once], now).unwrap();
    assert_eq!(result, vec![Ok(live)]);
    assert_eq!(collection.history_bytes(), 0);
    assert_eq!(collection.read_history(live, now), None);
    assert_eq!(collection.sources[&CPU].epoch, epoch_before);
    assert!(matches!(
        collection.observe(live, now),
        Observation::Fresh { .. }
    ));
}

#[test]
fn telemetry_turns_stale_at_twice_the_interval_the_source_is_really_read_at() {
    let mut collection = Collection::default();
    collection.register(CPU, ms(1_000)).unwrap();
    let t0 = Instant::now();
    let demand = |connection, interval| Demand {
        source: CPU,
        owner: Owner::Connection(connection),
        cadence: Cadence::Every(ms(interval)),
        signals: SUMMARY,
        fresh_for: ms(2_000),
    };
    let slow = collection.request(demand(1, 5_000), t0).unwrap();
    let fast = collection.request(demand(2, 1_000), t0).unwrap();
    let first = collection.start_due(t0).unwrap();
    assert!(collection.finish(first, t0, t0, Some(CpuSample)));
    assert!(collection.delivered(slow, t0));

    // Read every second for the fast client: stale at 2 s for both (the example of ADR 0040 §4).
    let fresh = |collection: &Collection<CpuSample>, at| {
        matches!(collection.observe(slow, at), Observation::Fresh { .. })
    };
    assert!(fresh(&collection, t0 + ms(1_999)));
    assert!(!fresh(&collection, t0 + ms(2_000)));

    // Alone, the slow client has the source read every 5 s: one normal cycle is never stale.
    assert_eq!(collection.replace_connection(2, &[], t0), Ok(Vec::new()));
    assert_eq!(collection.observe(fast, t0), Observation::Absent);
    let due = t0 + ms(5_000);
    assert!(fresh(&collection, t0 + ms(2_000)));
    assert_eq!(collection.next_wake(t0), Some(due));
    assert!(fresh(&collection, due));
    let _blocked = collection.start_due(due).unwrap();
    assert_eq!(collection.next_wake(due), Some(t0 + ms(10_000)));
    assert!(fresh(&collection, t0 + ms(9_999)));
    assert!(!fresh(&collection, t0 + ms(10_000)));

    // A fast client comes back: the source is read every second again.
    collection.request(demand(3, 1_000), due).unwrap();
    assert!(!fresh(&collection, due));

    // A one-shot does not change how often the source is read.
    collection.disconnect(3);
    let once = Demand {
        cadence: Cadence::Once {
            deadline: due + ms(500),
        },
        ..demand(4, 1_000)
    };
    collection.request(once, due).unwrap();
    assert!(fresh(&collection, due));
}
