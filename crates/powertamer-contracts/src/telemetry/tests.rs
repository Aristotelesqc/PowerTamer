use super::*;
use crate::{SubscribeParams, Subscription, WelcomeCapabilities};
use serde_json::{Value, json};

fn fixtures() -> Value {
    serde_json::from_str(include_str!("../../tests/fixtures/telemetry.json")).unwrap()
}

/// Decodes `value` as `T` and checks that encoding it again gives the same JSON.
fn round_trip<T: Serialize + for<'de> Deserialize<'de>>(value: &Value) -> T {
    let decoded: T = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(&serde_json::to_value(&decoded).unwrap(), value);
    decoded
}

#[test]
fn contract_examples_round_trip() {
    let f = fixtures();
    let caps: WelcomeCapabilities = round_trip(&f["welcome_capabilities"]);
    assert_eq!(caps.telemetry_signals.len(), 4);
    let params: SubscribeParams = round_trip(&f["subscribe_params"]);
    assert_eq!(params.signals.as_ref().unwrap().len(), 3);
    let subscription: Subscription = round_trip(&f["subscription"]);
    assert_eq!(subscription.accepted_interval_ms, Some(1000));
    let hardware: HardwareDescription = round_trip(&f["hardware_description"]);
    assert_eq!(hardware.cores[0].efficiency_class, 1);
    assert_eq!(hardware.adapters[1].remote, Remote::No);
    let sample: TelemetrySample = round_trip(&f["telemetry_sample"]);
    assert_eq!(sample.signals.len(), 8);
    let order: Vec<_> = sample.signals.iter().map(SignalReading::signal).collect();
    assert_eq!(order, Signal::ALL);
    for reading in &sample.signals {
        reading
            .validate()
            .unwrap_or_else(|e| panic!("{:?}: {e:?}", reading.signal()));
    }
}

#[test]
fn existing_wire_shapes_are_unchanged() {
    // A core without telemetry sends no new field; an older client's subscribe still parses.
    let caps = WelcomeCapabilities {
        max_frame_bytes: 1,
        sections: vec![],
        supports_leases: false,
        supports_telemetry: false,
        telemetry_signals: Vec::new(),
        simulated: false,
    };
    assert!(
        serde_json::to_value(&caps)
            .unwrap()
            .get("telemetry_signals")
            .is_none()
    );
    let params: SubscribeParams =
        serde_json::from_value(json!({"topics": ["section.changed"]})).unwrap();
    assert!(params.signals.is_none());
    let subscription: Subscription =
        serde_json::from_value(json!({"subscription_id": "1", "topics": ["section.changed"]}))
            .unwrap();
    let encoded = serde_json::to_value(&subscription).unwrap();
    assert_eq!(
        encoded,
        json!({"subscription_id": "1", "topics": ["section.changed"]})
    );
}

#[test]
fn signal_identifiers_match_adr_0037() {
    let ids: Vec<_> = Signal::ALL.iter().map(|s| s.id()).collect();
    assert_eq!(
        ids,
        [
            "cpu.load",
            "cpu.frequency",
            "cpu.parking",
            "memory",
            "system.counts",
            "gpu.engines",
            "gpu.memory",
            "gpu.temperature"
        ]
    );
    for signal in Signal::ALL {
        assert_eq!(Signal::parse(signal.id()), Some(signal));
        assert_eq!(serde_json::to_value(signal).unwrap(), json!(signal.id()));
    }
    assert_eq!(Signal::parse("cpu.temperature"), None);
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// The #407 review boundary: an unlisted signal is `unsupported`; a listed one whose source
/// became unavailable after `welcome` is `unavailable` with its reason.
#[test]
fn unlisted_and_unavailable_are_distinct() {
    let listed = [Signal::CpuLoad, Signal::GpuEngines];
    let result = admit(
        &ids(&["cpu.load", "gpu.engines", "gpu.temperature", "fan.speed"]),
        &listed,
        |signal| (signal == Signal::GpuEngines).then_some("source_unavailable"),
    )
    .unwrap();
    let states: Vec<_> = result
        .iter()
        .map(|a| (a.signal.as_str(), a.state, a.reason.as_deref()))
        .collect();
    assert_eq!(
        states,
        [
            ("cpu.load", AdmissionState::Accepted, None),
            (
                "gpu.engines",
                AdmissionState::Unavailable,
                Some("source_unavailable")
            ),
            (
                "gpu.temperature",
                AdmissionState::Unsupported,
                Some(REASON_NOT_LISTED)
            ),
            (
                "fan.speed",
                AdmissionState::Unsupported,
                Some(REASON_NOT_LISTED)
            ),
        ]
    );
}

#[test]
fn malformed_signal_lists_are_refused() {
    let listed = Signal::ALL;
    assert_eq!(
        admit(&[], &listed, |_| None),
        Err(AdmissionError::InvalidSignals)
    );
    assert_eq!(
        admit(&ids(&["memory", "memory"]), &listed, |_| None),
        Err(AdmissionError::InvalidSignals)
    );
    let many: Vec<String> = (0..=MAX_REQUESTED_SIGNALS)
        .map(|i| format!("s{i}"))
        .collect();
    assert_eq!(
        admit(&many, &listed, |_| None),
        Err(AdmissionError::InvalidSignals)
    );
}

fn reading(state: ReadingState, reason: Option<&str>, data: SignalValues) -> SignalReading {
    SignalReading {
        state,
        reason: reason.map(str::to_owned),
        mono_ms: 1,
        source: "mock".into(),
        data,
    }
}

#[test]
fn a_missing_reading_is_never_a_value() {
    let load = |v: f64| {
        SignalValues::CpuLoad(Some(CpuLoad {
            total_percent: v,
            per_logical: None,
        }))
    };
    // Unavailable with values, or fresh without, is refused.
    assert_eq!(
        reading(ReadingState::Unavailable, Some("x"), load(0.0)).validate(),
        Err(ReadingError::ValuesMismatch)
    );
    assert_eq!(
        reading(ReadingState::Fresh, None, SignalValues::CpuLoad(None)).validate(),
        Err(ReadingError::ValuesMismatch)
    );
    assert_eq!(
        reading(ReadingState::Unavailable, None, SignalValues::Memory(None)).validate(),
        Err(ReadingError::MissingReason)
    );
    assert_eq!(
        reading(ReadingState::Stale, None, load(5.0)).validate(),
        Err(ReadingError::MissingReason)
    );
    assert!(
        reading(
            ReadingState::Unavailable,
            Some("x"),
            SignalValues::Memory(None)
        )
        .validate()
        .is_ok()
    );
}

#[test]
fn units_are_checked() {
    let load = |v: f64| {
        SignalValues::CpuLoad(Some(CpuLoad {
            total_percent: v,
            per_logical: None,
        }))
    };
    assert_eq!(
        reading(ReadingState::Fresh, None, load(100.5)).validate(),
        Err(ReadingError::OutOfRange)
    );
    assert_eq!(
        reading(ReadingState::Fresh, None, load(f64::NAN)).validate(),
        Err(ReadingError::OutOfRange)
    );
    // Effective frequency is not capped at the nominal frequency.
    let freq = SignalValues::CpuFrequency(Some(CpuFrequency {
        average_mhz: 6000.0,
        per_logical: Some(vec![PerLogical {
            group: 0,
            number: 0,
            value: 6200.0,
        }]),
    }));
    assert!(reading(ReadingState::Fresh, None, freq).validate().is_ok());
    let negative = SignalValues::CpuFrequency(Some(CpuFrequency {
        average_mhz: -1.0,
        per_logical: None,
    }));
    assert_eq!(
        reading(ReadingState::Fresh, None, negative).validate(),
        Err(ReadingError::OutOfRange)
    );
    // A temperature is either a value or a reason, per adapter.
    let both = SignalValues::GpuTemperature(Some(vec![AdapterTemperature {
        luid: format_luid(0, 1),
        celsius: Some(40.0),
        reason: Some("hybrid_adapter_withheld".into()),
    }]));
    assert_eq!(
        reading(ReadingState::Fresh, None, both).validate(),
        Err(ReadingError::OutOfRange)
    );
    let neither = SignalValues::GpuTemperature(Some(vec![AdapterTemperature {
        luid: format_luid(0, 1),
        celsius: None,
        reason: None,
    }]));
    assert_eq!(
        reading(ReadingState::Fresh, None, neither).validate(),
        Err(ReadingError::OutOfRange)
    );
}

#[test]
fn luid_is_sixteen_hex_digits_high_part_first() {
    assert_eq!(format_luid(0, 0xa1b2), "000000000000a1b2");
    assert_eq!(format_luid(1, 2), "0000000100000002");
    assert_eq!(format_luid(-1, u32::MAX), "ffffffffffffffff");
}

#[test]
fn a_reading_names_its_signal_once() {
    // The signal comes from the values' tag, so a reading cannot disagree with itself.
    let raw =
        json!({"state": "fresh", "mono_ms": 1, "source": "mock", "signal": "memory", "values": {}});
    let parsed: SignalReading = serde_json::from_value(raw).unwrap();
    assert_eq!(parsed.signal(), Signal::Memory);
    let bad = json!({"state": "fresh", "mono_ms": 1, "source": "mock", "signal": "cpu.load", "values": {"total_percent": "high"}});
    assert!(serde_json::from_value::<SignalReading>(bad).is_err());
}

/// ADR 0006 §2 frame limit at 1,024 logical processors: the description and a sample with
/// per-processor load and frequency both fit.
#[test]
fn large_machines_fit_in_one_frame() {
    let logical: Vec<LogicalProcessorRef> = (0u16..16)
        .flat_map(|group| (0u8..64).map(move |number| LogicalProcessorRef { group, number }))
        .collect();
    let cores = logical
        .chunks(2)
        .map(|pair| CoreInfo {
            package: u32::from(pair[0].group / 4),
            efficiency_class: 1,
            smt: true,
            logical: pair.to_vec(),
        })
        .collect();
    let description = HardwareDescription {
        generation: u64::MAX,
        groups: (0u16..16)
            .map(|number| ProcessorGroupInfo {
                number,
                maximum: 64,
                active: 64,
            })
            .collect(),
        packages: 4,
        cores,
        caches: (0u16..16)
            .map(|group| CacheInfo {
                level: 3,
                kind: CacheKind::Unified,
                size_bytes: 1 << 26,
                logical: logical
                    .iter()
                    .filter(|lp| lp.group == group)
                    .copied()
                    .collect(),
            })
            .collect(),
        adapters: Vec::new(),
    };
    let size = serde_json::to_vec(&description).unwrap().len();
    assert!(size < crate::MAX_FRAME_BYTES, "description: {size} bytes");

    let values = |base: f64| -> Vec<PerLogical> {
        logical
            .iter()
            .map(|lp| PerLogical {
                group: lp.group,
                number: lp.number,
                value: base + 0.123_456,
            })
            .collect()
    };
    let sample = TelemetrySample {
        hardware_generation: u64::MAX,
        signals: vec![
            reading(
                ReadingState::Fresh,
                None,
                SignalValues::CpuLoad(Some(CpuLoad {
                    total_percent: 50.0,
                    per_logical: Some(values(50.0)),
                })),
            ),
            reading(
                ReadingState::Fresh,
                None,
                SignalValues::CpuFrequency(Some(CpuFrequency {
                    average_mhz: 5000.0,
                    per_logical: Some(values(5000.0)),
                })),
            ),
            reading(
                ReadingState::Fresh,
                None,
                SignalValues::CpuParking(Some(CpuParking {
                    parked: logical.clone(),
                })),
            ),
        ],
        dropped_events_since_last: Some(u64::MAX),
        dropped_events_total: Some(u64::MAX),
    };
    let size = serde_json::to_vec(&sample).unwrap().len();
    assert!(size < crate::MAX_FRAME_BYTES, "sample: {size} bytes");
}
