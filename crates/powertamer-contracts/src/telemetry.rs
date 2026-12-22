//! Live observation contract of ADR 0037 §3: signal identifiers, per-signal admission, the
//! `hardware.describe` result and the `telemetry.sample` payload, in fixed units (percent 0–100,
//! MHz, bytes, degrees Celsius). Display units are the window's concern (#406).
//!
//! A missing reading is absent or `unavailable`, never zero or an older value shown as fresh:
//! [`SignalReading::validate`] enforces it for both cores and the mock.
//!
//! Subscription lifetime on a connection (replacement, unsubscribe, a `subscription_id` in each
//! sample, an accepted interval in every delivered signal) waits for ADR 0040 (#471) and is not
//! in this module yet.

use serde::{Deserialize, Serialize};

/// Signal identifiers of ADR 0037 §3's first set. Clients send them as strings; an identifier
/// this core does not list in `telemetry_signals` is `unsupported`, never a parse error.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum Signal {
    #[serde(rename = "cpu.load")]
    CpuLoad,
    #[serde(rename = "cpu.frequency")]
    CpuFrequency,
    #[serde(rename = "cpu.parking")]
    CpuParking,
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "system.counts")]
    SystemCounts,
    #[serde(rename = "gpu.engines")]
    GpuEngines,
    #[serde(rename = "gpu.memory")]
    GpuMemory,
    #[serde(rename = "gpu.temperature")]
    GpuTemperature,
}

impl Signal {
    pub const ALL: [Signal; 8] = [
        Signal::CpuLoad,
        Signal::CpuFrequency,
        Signal::CpuParking,
        Signal::Memory,
        Signal::SystemCounts,
        Signal::GpuEngines,
        Signal::GpuMemory,
        Signal::GpuTemperature,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Signal::CpuLoad => "cpu.load",
            Signal::CpuFrequency => "cpu.frequency",
            Signal::CpuParking => "cpu.parking",
            Signal::Memory => "memory",
            Signal::SystemCounts => "system.counts",
            Signal::GpuEngines => "gpu.engines",
            Signal::GpuMemory => "gpu.memory",
            Signal::GpuTemperature => "gpu.temperature",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|signal| signal.id() == id)
    }
}

/// Most entries one `signals` array may hold (the first set has eight).
pub const MAX_REQUESTED_SIGNALS: usize = 16;
/// Longest signal name a request may carry; names are echoed in the result.
pub const MAX_SIGNAL_NAME_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionState {
    Accepted,
    /// Listed in `telemetry_signals`, but its source cannot serve it now (a reason is given).
    Unavailable,
    /// Not listed in `telemetry_signals` on this machine.
    Unsupported,
}

/// One entry per requested signal in the subscription result (ADR 0037 §3).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignalAdmission {
    /// The identifier exactly as the client sent it, known or not.
    pub signal: String,
    pub state: AdmissionState,
    /// Language-neutral code when not accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub const REASON_NOT_LISTED: &str = "not_listed";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionError {
    /// Empty, too long, or the same identifier twice.
    InvalidSignals,
}

/// Decides each requested signal's state. `listed` is the core's `telemetry_signals`;
/// `unavailable` gives the reason a listed signal cannot be served now, or `None` to accept it.
/// An unlisted signal is `unsupported`; a listed one whose source became unavailable after
/// `welcome` is `unavailable` with its reason (the boundary the #407 review asked to test).
pub fn admit(
    requested: &[String],
    listed: &[Signal],
    unavailable: impl Fn(Signal) -> Option<&'static str>,
) -> Result<Vec<SignalAdmission>, AdmissionError> {
    if requested.is_empty() || requested.len() > MAX_REQUESTED_SIGNALS {
        return Err(AdmissionError::InvalidSignals);
    }
    // A name is echoed in the result, so it is bounded: no empty, overlong or control text.
    if requested.iter().any(|id| {
        id.is_empty() || id.len() > MAX_SIGNAL_NAME_BYTES || id.chars().any(char::is_control)
    }) {
        return Err(AdmissionError::InvalidSignals);
    }
    for (index, id) in requested.iter().enumerate() {
        if requested[..index].contains(id) {
            return Err(AdmissionError::InvalidSignals);
        }
    }
    Ok(requested
        .iter()
        .map(|id| {
            let (state, reason) = match Signal::parse(id).filter(|signal| listed.contains(signal)) {
                None => (
                    AdmissionState::Unsupported,
                    Some(REASON_NOT_LISTED.to_owned()),
                ),
                Some(signal) => match unavailable(signal) {
                    Some(reason) => (AdmissionState::Unavailable, Some(reason.to_owned())),
                    None => (AdmissionState::Accepted, None),
                },
            };
            SignalAdmission {
                signal: id.clone(),
                state,
                reason,
            }
        })
        .collect())
}

/// A logical processor, addressed as Windows does.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct LogicalProcessorRef {
    pub group: u16,
    pub number: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcessorGroupInfo {
    pub number: u16,
    pub maximum: u8,
    pub active: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoreInfo {
    pub package: u32,
    /// Higher means more performant (Microsoft's definition); 0 on every core of a symmetric CPU.
    pub efficiency_class: u8,
    pub smt: bool,
    pub logical: Vec<LogicalProcessorRef>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheKind {
    Unified,
    Instruction,
    Data,
    Trace,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CacheInfo {
    pub level: u8,
    pub kind: CacheKind,
    pub size_bytes: u64,
    pub logical: Vec<LogicalProcessorRef>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remote {
    Yes,
    No,
    /// DXGI cannot tell (`DXGI_ADAPTER_FLAG_REMOTE` is reserved); never guessed.
    Unknown,
}

/// A graphics adapter. `description` travels only on the local pipe (ADR 0037 §5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdapterInfo {
    /// The adapter LUID as 16 hexadecimal digits, high part first; strings avoid precision loss
    /// in the window's JavaScript.
    pub luid: String,
    pub description: String,
    pub software: bool,
    pub remote: Remote,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_video_memory_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_system_memory_bytes: Option<u64>,
}

pub fn format_luid(high: i32, low: u32) -> String {
    format!("{:08x}{low:08x}", high as u32)
}

/// Result of `hardware.describe`. Reading it starts no sampler (ADR 0037 §3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HardwareDescription {
    pub generation: u64,
    pub groups: Vec<ProcessorGroupInfo>,
    pub packages: u32,
    pub cores: Vec<CoreInfo>,
    pub caches: Vec<CacheInfo>,
    pub adapters: Vec<AdapterInfo>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingState {
    Fresh,
    Stale,
    Unavailable,
    Incomplete,
}

/// One value for one logical processor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerLogical {
    pub group: u16,
    pub number: u8,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CpuLoad {
    pub total_percent: f64,
    /// Present when `include_per_core` was requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_logical: Option<Vec<PerLogical>>,
}

/// Effective frequency, as Task Manager computes its speed (ADR 0037 §1). Not capped at the
/// nominal frequency.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CpuFrequency {
    pub average_mhz: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_logical: Option<Vec<PerLogical>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CpuParking {
    pub parked: Vec<LogicalProcessorRef>,
}

/// Bytes. A field the core could not read is absent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_total_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_available_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_in_use_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_charge_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_limit_bytes: Option<u64>,
    /// Windows' `SystemCache`: standby list plus system working set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_cache_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paged_pool_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonpaged_pool_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemCounts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineLoad {
    /// Windows' engine type name (`3D`, `Copy`, `Video Decode`, ...), language-neutral.
    pub engine_type: String,
    /// The busiest engine of this type (ADR 0037 §1 aggregation), 0–100.
    pub percent: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdapterEngines {
    pub luid: String,
    pub engines: Vec<EngineLoad>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdapterMemoryUse {
    pub luid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_used_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_used_bytes: Option<u64>,
}

/// One adapter's temperature, or the reason it has none (`hybrid_adapter_withheld`, ...).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdapterTemperature {
    pub luid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub celsius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A signal and its values; the variant always matches the signal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "signal", content = "values")]
pub enum SignalValues {
    #[serde(rename = "cpu.load")]
    CpuLoad(Option<CpuLoad>),
    #[serde(rename = "cpu.frequency")]
    CpuFrequency(Option<CpuFrequency>),
    #[serde(rename = "cpu.parking")]
    CpuParking(Option<CpuParking>),
    #[serde(rename = "memory")]
    Memory(Option<MemoryValues>),
    #[serde(rename = "system.counts")]
    SystemCounts(Option<SystemCounts>),
    #[serde(rename = "gpu.engines")]
    GpuEngines(Option<Vec<AdapterEngines>>),
    #[serde(rename = "gpu.memory")]
    GpuMemory(Option<Vec<AdapterMemoryUse>>),
    #[serde(rename = "gpu.temperature")]
    GpuTemperature(Option<Vec<AdapterTemperature>>),
}

impl SignalValues {
    pub fn signal(&self) -> Signal {
        match self {
            SignalValues::CpuLoad(_) => Signal::CpuLoad,
            SignalValues::CpuFrequency(_) => Signal::CpuFrequency,
            SignalValues::CpuParking(_) => Signal::CpuParking,
            SignalValues::Memory(_) => Signal::Memory,
            SignalValues::SystemCounts(_) => Signal::SystemCounts,
            SignalValues::GpuEngines(_) => Signal::GpuEngines,
            SignalValues::GpuMemory(_) => Signal::GpuMemory,
            SignalValues::GpuTemperature(_) => Signal::GpuTemperature,
        }
    }

    fn has_values(&self) -> bool {
        match self {
            SignalValues::CpuLoad(v) => v.is_some(),
            SignalValues::CpuFrequency(v) => v.is_some(),
            SignalValues::CpuParking(v) => v.is_some(),
            SignalValues::Memory(v) => v.is_some(),
            SignalValues::SystemCounts(v) => v.is_some(),
            SignalValues::GpuEngines(v) => v.is_some(),
            SignalValues::GpuMemory(v) => v.is_some(),
            SignalValues::GpuTemperature(v) => v.is_some(),
        }
    }

    /// Values that say something: at least one field or adapter row. An empty parked list is
    /// content (no processor parked); an empty memory object or adapter list is not.
    fn has_content(&self) -> bool {
        match self {
            SignalValues::Memory(Some(m)) => {
                m.physical_total_bytes.is_some()
                    || m.physical_available_bytes.is_some()
                    || m.physical_in_use_bytes.is_some()
                    || m.commit_charge_bytes.is_some()
                    || m.commit_limit_bytes.is_some()
                    || m.system_cache_bytes.is_some()
                    || m.paged_pool_bytes.is_some()
                    || m.nonpaged_pool_bytes.is_some()
            }
            SignalValues::SystemCounts(Some(c)) => {
                c.processes.is_some() || c.threads.is_some() || c.handles.is_some()
            }
            SignalValues::GpuEngines(Some(adapters)) => {
                !adapters.is_empty() && adapters.iter().all(|a| !a.engines.is_empty())
            }
            SignalValues::GpuMemory(Some(adapters)) => {
                !adapters.is_empty()
                    && adapters
                        .iter()
                        .all(|a| a.dedicated_used_bytes.is_some() || a.shared_used_bytes.is_some())
            }
            SignalValues::GpuTemperature(Some(adapters)) => !adapters.is_empty(),
            _ => true,
        }
    }
}

/// One delivered signal in a `telemetry.sample`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignalReading {
    pub state: ReadingState,
    /// Language-neutral code; required unless `fresh`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The core's monotonic time of the reading.
    pub mono_ms: u64,
    /// Where the value came from (`pdh`, `cpu_sets`, `performance_info`, `dxgi`, `d3dkmt`, `mock`).
    pub source: String,
    #[serde(flatten)]
    pub data: SignalValues,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadingError {
    /// `unavailable` carries values, or another state carries none or only empty values.
    ValuesMismatch,
    /// A state other than `fresh` without a reason, or an empty reason or source.
    MissingReason,
    /// A `fresh` reading with a reason.
    UnexpectedReason,
    /// A malformed LUID, or a logical processor or adapter named twice.
    InvalidReference,
    /// A percent outside 0–100, a negative or non-finite number.
    OutOfRange,
}

impl SignalReading {
    pub fn signal(&self) -> Signal {
        self.data.signal()
    }

    /// The rules of ADR 0037 §3 that both cores and the mock must keep.
    pub fn validate(&self) -> Result<(), ReadingError> {
        let has_values = self.data.has_values() && self.data.has_content();
        match self.state {
            ReadingState::Unavailable if has_values => return Err(ReadingError::ValuesMismatch),
            ReadingState::Fresh | ReadingState::Stale | ReadingState::Incomplete if !has_values => {
                return Err(ReadingError::ValuesMismatch);
            }
            _ => {}
        }
        match (self.state, self.reason.as_deref()) {
            (ReadingState::Fresh, Some(_)) => return Err(ReadingError::UnexpectedReason),
            (ReadingState::Fresh, None) => {}
            (_, None | Some("")) => return Err(ReadingError::MissingReason),
            _ => {}
        }
        if self.source.trim().is_empty() {
            return Err(ReadingError::MissingReason);
        }
        if !self.references_are_valid() {
            return Err(ReadingError::InvalidReference);
        }
        let percent = |v: f64| v.is_finite() && (0.0..=100.0).contains(&v);
        let positive = |v: f64| v.is_finite() && v >= 0.0;
        let ok = match &self.data {
            SignalValues::CpuLoad(Some(load)) => {
                percent(load.total_percent)
                    && load
                        .per_logical
                        .iter()
                        .flatten()
                        .all(|entry| percent(entry.value))
            }
            SignalValues::CpuFrequency(Some(freq)) => {
                positive(freq.average_mhz)
                    && freq
                        .per_logical
                        .iter()
                        .flatten()
                        .all(|entry| positive(entry.value))
            }
            SignalValues::GpuEngines(Some(adapters)) => adapters
                .iter()
                .all(|adapter| adapter.engines.iter().all(|engine| percent(engine.percent))),
            SignalValues::GpuTemperature(Some(adapters)) => {
                adapters.iter().all(|adapter| match adapter.celsius {
                    Some(celsius) => celsius.is_finite() && adapter.reason.is_none(),
                    None => adapter.reason.as_deref().is_some_and(|r| !r.is_empty()),
                })
            }
            _ => true,
        };
        if ok {
            Ok(())
        } else {
            Err(ReadingError::OutOfRange)
        }
    }

    /// LUIDs are 16 lowercase hex digits and name each adapter once; per-logical lists are
    /// not empty and name each processor once.
    fn references_are_valid(&self) -> bool {
        fn luids<'a>(luids: impl Iterator<Item = &'a str>) -> bool {
            let mut seen = std::collections::BTreeSet::new();
            luids.into_iter().all(|luid| {
                luid.len() == 16
                    && luid
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    && seen.insert(luid)
            })
        }
        fn logical(list: &Option<Vec<PerLogical>>) -> bool {
            let Some(list) = list else {
                return true;
            };
            let mut seen = std::collections::BTreeSet::new();
            !list.is_empty()
                && list
                    .iter()
                    .all(|entry| seen.insert((entry.group, entry.number)))
        }
        match &self.data {
            SignalValues::CpuLoad(Some(load)) => logical(&load.per_logical),
            SignalValues::CpuFrequency(Some(freq)) => logical(&freq.per_logical),
            SignalValues::GpuEngines(Some(a)) => luids(a.iter().map(|x| x.luid.as_str())),
            SignalValues::GpuMemory(Some(a)) => luids(a.iter().map(|x| x.luid.as_str())),
            SignalValues::GpuTemperature(Some(a)) => luids(a.iter().map(|x| x.luid.as_str())),
            _ => true,
        }
    }
}

/// Payload of a `telemetry.sample` event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TelemetrySample {
    /// The `hardware.describe` generation these readings belong to; a client re-reads the
    /// description when it changes.
    pub hardware_generation: u64,
    pub signals: Vec<SignalReading>,
    /// ADR 0006 §2 drop-oldest counters, present after a drop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_events_since_last: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_events_total: Option<u64>,
}

#[cfg(test)]
mod tests;
