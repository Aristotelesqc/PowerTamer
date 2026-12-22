//! Telemetry scenarios for the exploratory mock profile and isolated tests (ADR 0022, ADR 0037
//! §3). The conformance profile keeps the real core's capabilities and serves none of this until
//! the real core serves telemetry (#397). Serving these samples on the exploratory pipe waits for
//! ADR 0040 (#471), which decides how a telemetry subscription lives on a connection.
//!
//! The machine is fictional (a small hybrid processor and two adapters): no real device data
//! (AGENTS.md), and nothing here is a default for real hardware.

use powertamer_contracts::telemetry::{
    AdapterEngines, AdapterInfo, AdapterMemoryUse, AdapterTemperature, CacheInfo, CacheKind,
    CoreInfo, CpuFrequency, CpuLoad, CpuParking, EngineLoad, HardwareDescription,
    LogicalProcessorRef, MemoryValues, PerLogical, ProcessorGroupInfo, ReadingState, Remote,
    Signal, SignalReading, SignalValues, SystemCounts, TelemetrySample, format_luid,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TelemetryScenario {
    /// Every signal fresh.
    Normal,
    /// Each non-fresh state once: frequency unavailable, engines incomplete, counts stale, the
    /// dedicated adapter's temperature withheld as on a hybrid laptop (ADR 0041).
    Degraded,
}

const LOGICAL: u8 = 8;
const DEDICATED: (i32, u32) = (0, 0xa1b2);
const SOFTWARE: (i32, u32) = (0, 0xc3d4);
const GIB: u64 = 1 << 30;

fn lp(number: u8) -> LogicalProcessorRef {
    LogicalProcessorRef { group: 0, number }
}

/// Two performance cores with SMT and four efficiency cores, one package, one group.
pub(crate) fn hardware() -> HardwareDescription {
    let mut cores = vec![
        CoreInfo {
            package: 0,
            efficiency_class: 1,
            smt: true,
            logical: vec![lp(0), lp(1)],
        },
        CoreInfo {
            package: 0,
            efficiency_class: 1,
            smt: true,
            logical: vec![lp(2), lp(3)],
        },
    ];
    cores.extend((4..LOGICAL).map(|number| CoreInfo {
        package: 0,
        efficiency_class: 0,
        smt: false,
        logical: vec![lp(number)],
    }));
    HardwareDescription {
        generation: 1,
        groups: vec![ProcessorGroupInfo {
            number: 0,
            maximum: 64,
            active: LOGICAL,
        }],
        packages: 1,
        cores,
        caches: vec![CacheInfo {
            level: 3,
            kind: CacheKind::Unified,
            size_bytes: 12 << 20,
            logical: (0..LOGICAL).map(lp).collect(),
        }],
        adapters: vec![
            AdapterInfo {
                luid: format_luid(DEDICATED.0, DEDICATED.1),
                description: "Mock dedicated adapter".into(),
                software: false,
                remote: Remote::Unknown,
                dedicated_video_memory_bytes: Some(8 * GIB),
                shared_system_memory_bytes: Some(16 * GIB),
            },
            AdapterInfo {
                luid: format_luid(SOFTWARE.0, SOFTWARE.1),
                description: "Mock basic render adapter".into(),
                software: true,
                remote: Remote::No,
                dedicated_video_memory_bytes: None,
                shared_system_memory_bytes: Some(16 * GIB),
            },
        ],
    }
}

/// A deterministic wave in `[low, high]` so the pages move without randomness.
fn wave(tick: u64, phase: u64, low: f64, high: f64) -> f64 {
    let step = (tick + phase) % 20;
    let rise = if step < 10 { step } else { 20 - step };
    low + (high - low) * rise as f64 / 10.0
}

fn per_logical(tick: u64, low: f64, high: f64) -> Vec<PerLogical> {
    (0..LOGICAL)
        .map(|number| PerLogical {
            group: 0,
            number,
            value: wave(tick, u64::from(number) * 3, low, high),
        })
        .collect()
}

fn reading(
    state: ReadingState,
    reason: Option<&str>,
    mono_ms: u64,
    data: SignalValues,
) -> SignalReading {
    SignalReading {
        state,
        reason: reason.map(str::to_owned),
        mono_ms,
        source: "mock".into(),
        data,
    }
}

/// The sample for `tick` (one per accepted interval), with the requested signals in the order
/// given. `per_core` adds per-logical-processor values (`include_per_core`).
pub(crate) fn sample(
    scenario: TelemetryScenario,
    tick: u64,
    mono_ms: u64,
    signals: &[Signal],
    per_core: bool,
) -> TelemetrySample {
    let degraded = scenario == TelemetryScenario::Degraded;
    let fresh = ReadingState::Fresh;
    let readings = signals
        .iter()
        .map(|&signal| match signal {
            Signal::CpuLoad => {
                let values = per_logical(tick, 2.0, 95.0);
                let total = values.iter().map(|v| v.value).sum::<f64>() / f64::from(LOGICAL);
                reading(
                    fresh,
                    None,
                    mono_ms,
                    SignalValues::CpuLoad(Some(CpuLoad {
                        total_percent: total,
                        per_logical: per_core.then_some(values),
                    })),
                )
            }
            Signal::CpuFrequency if degraded => reading(
                ReadingState::Unavailable,
                Some("counter_missing"),
                mono_ms,
                SignalValues::CpuFrequency(None),
            ),
            Signal::CpuFrequency => {
                let values = per_logical(tick, 800.0, 5600.0);
                let average = values.iter().map(|v| v.value).sum::<f64>() / f64::from(LOGICAL);
                reading(
                    fresh,
                    None,
                    mono_ms,
                    SignalValues::CpuFrequency(Some(CpuFrequency {
                        average_mhz: average,
                        per_logical: per_core.then_some(values),
                    })),
                )
            }
            Signal::CpuParking => {
                // Efficiency cores park in turn.
                let parked = (4..LOGICAL)
                    .filter(|number| (tick + u64::from(*number)).is_multiple_of(3))
                    .map(lp)
                    .collect();
                reading(
                    fresh,
                    None,
                    mono_ms,
                    SignalValues::CpuParking(Some(CpuParking { parked })),
                )
            }
            Signal::Memory => {
                let in_use = (wave(tick, 0, 9.0, 14.0) * GIB as f64) as u64;
                reading(
                    fresh,
                    None,
                    mono_ms,
                    SignalValues::Memory(Some(MemoryValues {
                        physical_total_bytes: Some(32 * GIB),
                        physical_available_bytes: Some(32 * GIB - in_use),
                        physical_in_use_bytes: Some(in_use),
                        commit_charge_bytes: Some(in_use + 4 * GIB),
                        commit_limit_bytes: Some(48 * GIB),
                        system_cache_bytes: Some(10 * GIB),
                        paged_pool_bytes: Some(GIB / 2),
                        nonpaged_pool_bytes: Some(GIB / 4),
                    })),
                )
            }
            Signal::SystemCounts => {
                let counts = SignalValues::SystemCounts(Some(SystemCounts {
                    processes: Some(240 + (tick % 7) as u32),
                    threads: Some(3_100 + (tick % 50) as u32),
                    handles: Some(98_000 + (tick % 400) as u32),
                }));
                if degraded {
                    reading(
                        ReadingState::Stale,
                        Some("source_timeout"),
                        mono_ms.saturating_sub(3_000),
                        counts,
                    )
                } else {
                    reading(fresh, None, mono_ms, counts)
                }
            }
            Signal::GpuEngines => {
                let engines = vec![
                    EngineLoad {
                        engine_type: "3D".into(),
                        percent: wave(tick, 5, 0.0, 88.0),
                    },
                    EngineLoad {
                        engine_type: "Video Decode".into(),
                        percent: wave(tick, 11, 0.0, 30.0),
                    },
                ];
                let adapters = vec![AdapterEngines {
                    luid: format_luid(DEDICATED.0, DEDICATED.1),
                    engines,
                }];
                if degraded {
                    reading(
                        ReadingState::Incomplete,
                        Some("instances_missing"),
                        mono_ms,
                        SignalValues::GpuEngines(Some(adapters)),
                    )
                } else {
                    reading(
                        fresh,
                        None,
                        mono_ms,
                        SignalValues::GpuEngines(Some(adapters)),
                    )
                }
            }
            Signal::GpuMemory => reading(
                fresh,
                None,
                mono_ms,
                SignalValues::GpuMemory(Some(vec![AdapterMemoryUse {
                    luid: format_luid(DEDICATED.0, DEDICATED.1),
                    dedicated_used_bytes: Some((wave(tick, 2, 1.0, 6.0) * GIB as f64) as u64),
                    shared_used_bytes: Some(GIB / 8),
                }])),
            ),
            Signal::GpuTemperature => {
                let dedicated = if degraded {
                    AdapterTemperature {
                        luid: format_luid(DEDICATED.0, DEDICATED.1),
                        celsius: None,
                        reason: Some("hybrid_adapter_withheld".into()),
                    }
                } else {
                    AdapterTemperature {
                        luid: format_luid(DEDICATED.0, DEDICATED.1),
                        celsius: Some(wave(tick, 4, 38.0, 71.0)),
                        reason: None,
                    }
                };
                let software = AdapterTemperature {
                    luid: format_luid(SOFTWARE.0, SOFTWARE.1),
                    celsius: None,
                    reason: Some("not_reported".into()),
                };
                reading(
                    fresh,
                    None,
                    mono_ms,
                    SignalValues::GpuTemperature(Some(vec![dedicated, software])),
                )
            }
        })
        .collect();
    TelemetrySample {
        hardware_generation: hardware().generation,
        signals: readings,
        dropped_events_since_last: None,
        dropped_events_total: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reading_keeps_the_contract() {
        for scenario in [TelemetryScenario::Normal, TelemetryScenario::Degraded] {
            for tick in 0..40 {
                let s = sample(scenario, tick, 1_000 * tick + 5_000, &Signal::ALL, true);
                assert_eq!(s.signals.len(), Signal::ALL.len());
                for (reading, signal) in s.signals.iter().zip(Signal::ALL) {
                    assert_eq!(reading.signal(), signal);
                    reading
                        .validate()
                        .unwrap_or_else(|e| panic!("{scenario:?} {tick} {signal:?}: {e:?}"));
                }
            }
        }
    }

    #[test]
    fn only_requested_signals_in_requested_order() {
        let s = sample(
            TelemetryScenario::Normal,
            3,
            9_000,
            &[Signal::Memory, Signal::CpuLoad],
            false,
        );
        let order: Vec<_> = s.signals.iter().map(SignalReading::signal).collect();
        assert_eq!(order, [Signal::Memory, Signal::CpuLoad]);
        match &s.signals[1].data {
            SignalValues::CpuLoad(Some(load)) => assert!(load.per_logical.is_none()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn per_core_values_match_the_description() {
        let description = hardware();
        let logical: usize = description.cores.iter().map(|c| c.logical.len()).sum();
        let s = sample(
            TelemetryScenario::Normal,
            1,
            1_000,
            &[Signal::CpuLoad],
            true,
        );
        match &s.signals[0].data {
            SignalValues::CpuLoad(Some(load)) => {
                assert_eq!(load.per_logical.as_ref().unwrap().len(), logical);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(s.hardware_generation, description.generation);
    }

    #[test]
    fn deterministic_and_moving() {
        let a = sample(TelemetryScenario::Normal, 4, 1, &[Signal::CpuLoad], true);
        let b = sample(TelemetryScenario::Normal, 4, 1, &[Signal::CpuLoad], true);
        let c = sample(TelemetryScenario::Normal, 5, 1, &[Signal::CpuLoad], true);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn degraded_shows_each_non_fresh_state() {
        let s = sample(TelemetryScenario::Degraded, 0, 10_000, &Signal::ALL, false);
        let states: Vec<_> = s.signals.iter().map(|r| r.state).collect();
        for state in [
            ReadingState::Unavailable,
            ReadingState::Stale,
            ReadingState::Incomplete,
        ] {
            assert!(states.contains(&state), "{state:?}");
        }
        let temperature = s
            .signals
            .iter()
            .find(|r| r.signal() == Signal::GpuTemperature)
            .unwrap();
        match &temperature.data {
            SignalValues::GpuTemperature(Some(adapters)) => {
                assert_eq!(
                    adapters[0].reason.as_deref(),
                    Some("hybrid_adapter_withheld")
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn description_serializes_within_the_frame() {
        let bytes = serde_json::to_vec(&hardware()).unwrap();
        assert!(bytes.len() < powertamer_contracts::MAX_FRAME_BYTES);
        let sample = sample(TelemetryScenario::Normal, 0, 0, &Signal::ALL, true);
        assert!(serde_json::to_vec(&sample).unwrap().len() < powertamer_contracts::MAX_FRAME_BYTES);
    }
}
