# ADR 0037: Processor and Graphics observation sources and live contract

- Status: accepted
- Date: 2026-12-19
- Accepted: 2026-12-19
- Builds on: [ADR 0004](0004-tier-state-machine.md) §5 (PDH worker contract),
  [ADR 0013](0013-collection-layer.md) (shared demand-driven collection),
  [ADR 0006](0006-contracts-protocol-mock.md) (pipe protocol, fixtures, mock),
  [ADR 0015](0015-fans.md) (sensor sources), [ADR 0023](0023-main-application-interface.md)
- Extends: [ADR 0013](0013-collection-layer.md) §1 (new rows in the source table: CPU frequency,
  parked state and topology detail, memory and system counts, vendor-neutral GPU) and §2 (the
  signal selection, accepted rate and hardware description that §2 left to #15 and #32);
  [ADR 0006](0006-contracts-protocol-mock.md) §2 (additive `events.subscribe` fields, a
  `hardware.describe` read, the `telemetry.sample` payload and a `telemetry_signals` capability)
- Supersedes: nothing. Every rule of ADR 0004 §5, ADR 0013 and ADR 0006 stands.
- Issues: #396 (this ADR), #239, #397, #398, #399, #400, #401, #402, #403, #404, #405, #406, #25,
  #32, #53, #54, #174

## Context

The owner wants Processor and Graphics pages that read state before anything else (2026-12-18):
load per core and per logical processor, the state of each core (parked, performance or
efficiency class), frequency, memory, VRAM, GPU engine load and temperatures, between Process
Lasso's CPU widget and the Performance tab of Task Manager. Tuning (#43) and process management
(#40) come later.

ADR 0013 decides one shared collection layer and already lists CPU load through PDH (ADR 0004
§5), a memory read and NVML. It lists parking and placement detail as optional and to measure,
has no vendor-neutral GPU row, and leaves signal selection and the accepted-rate response to #15
and #32. The real core has the layer's pure registry (#239) but no Windows source, and the pipe
reports `supports_telemetry: false`. Spec principle 8 requires documented APIs first and an ADR
for any undocumented one; ADR 0004 §5 already excludes `ntdll` for CPU load.

## Decision

### 1. Sources

*Amended by [ADR 0041](0041-hybrid-gpu-temperature.md#decision) (2026-12-22): on the GPU
temperature row, the core does not query the temperature of a hardware adapter that drives no
display when the driver reports `HybridDiscrete` on a mobile, slate or unknown platform role, or,
on a multi-adapter mobile or slate machine whose adapter-type query fails, when it is not the
internal panel's adapter; the adapter's entry carries `hybrid_adapter_withheld` and the signal
stays accepted. Every other row stands.*

Each source runs only for admitted demand, under ADR 0013 §2, on a bounded worker with at most
one call in flight and generation checks. All are user mode and unelevated.

| Signal | Source | Kind | Issue |
|---|---|---|---|
| CPU load per logical processor | ADR 0004 §5's PDH query on `\Processor Information(*)\% Processor Time`, unchanged: never `% Processor Utility`, never `ntdll`. | Adaptive sample | #398 |
| Effective frequency per logical processor | Same query, adding `% Processor Performance` and `Processor Frequency`; effective MHz = frequency × performance / 100, as Task Manager computes its speed. | Optional detail of the same sample | #398 |
| Parked state | `GetSystemCpuSetInformation` (`Parked` flag), read at the sample's cadence; the PDH `Parking Status` counter only as a cross-check. | Optional detail | #398 |
| Topology | `GetLogicalProcessorInformationEx` and `GetSystemCpuSetInformation`: processor groups, packages, cores, logical processors, efficiency class, caches. Read once and after invalidation (processor-group change, resume). | One-shot | #399 |
| Memory and system counts | `GlobalMemoryStatusEx` and `GetPerformanceInfo`: in use, available, commit and limit, cache, paged and non-paged pools, processes, threads, handles. | Point read per sample | #399 |
| GPU adapters and memory totals | DXGI adapter enumeration, keyed by LUID; software and remote adapters marked. | One-shot | #400 |
| GPU engine load and memory in use | `GPU Engine(*)\Utilization Percentage`, aggregated in the core per adapter LUID and engine type; `GPU Adapter Memory(*)\Dedicated Usage` and `Shared Usage`. | Adaptive sample | #400 |
| GPU temperature | `D3DKMTQueryAdapterInfo` with `KMTQAITYPE_ADAPTERPERFDATA`, where the driver reports it (WDDM 2.4 and later). | Point read per sample | #400, #403 |
| NVIDIA detail | NVML, as ADR 0013 and ADR 0015 already decide. | Unchanged | #25, #123 |

Per-process GPU engine instances are summed in the core and never leave it (ADR 0013 §5).

### 2. CPU temperature

Windows has no documented user-mode source for CPU package or core temperature. Owner decision
(2026-12-18): CPU temperatures come only from Cooling's sensor sources (ADR 0015, #125, through
the elevated helper of ADR 0007). Until such a source is enabled, the reading is unavailable and
the interface links to Cooling. No ACPI thermal zone reading, no third-party tool's shared memory
or web server, no kernel driver of PowerTamer's own for this purpose.

### 3. Live contract

*Partially superseded by and extended by [ADR 0040](0040-telemetry-subscriptions.md#decision)
(2026-12-22): a subscription that names
`telemetry.sample` without a non-empty `signals` array is refused (`invalid_params`,
`details.reason: "signals_required"`), replacing "Without it, behaviour is unchanged" below; a
signal outside `telemetry_signals` is `unsupported` with the reason `not_listed`; every delivered
signal carries its accepted interval; admission is per signal with one demand per (part, source);
a telemetry value is stale at twice its acquisition interval. ADR 0004's tier freshness is
unchanged. Every other rule of this section stands.*

- **Capability.** `welcome` capabilities gain `telemetry_signals`: the signal identifiers this
  core can serve on this machine. `supports_telemetry` is true only when the list is not empty.
  A client sends only listed signals.
- **Subscription.** `events.subscribe` (and its `telemetry.subscribe` alias) gains an optional
  `signals` array. Without it, behaviour is unchanged. `min_interval_ms` and `include_per_core`
  keep their meaning; `include_per_core` adds per-logical-processor values to the CPU signals.
  The result adds `accepted_interval_ms` and one entry per requested signal with its state
  (`accepted`, `unavailable` or `unsupported`) and a language-neutral reason.
- **Signal identifiers (first set).** `cpu.load`, `cpu.frequency`, `cpu.parking`, `memory`,
  `system.counts`, `gpu.engines`, `gpu.memory`, `gpu.temperature`. NVML and sensor signals are
  added by their own issues under the same rules.
- **Hardware description.** A read-only `hardware.describe` method returns the topology and the
  adapters with a `generation` number. It starts no sampler. Each `telemetry.sample` carries the
  current `hardware_generation`; a client re-reads the description when it changes.
- **Payload.** `telemetry.sample` carries one entry per delivered signal: its state (`fresh`,
  `stale`, `unavailable` or `incomplete`), a reason code when not fresh, the core's monotonic time
  of the reading, its source and its values in fixed units (percent 0–100, MHz, bytes, degrees
  Celsius). A missing reading is absent or unavailable, never zero or the last value presented as
  fresh. Display units (#406) are the window's concern.
- **Mock and fixtures.** The mock core serves the same capability, results and payloads from its
  scenarios, with mock provenance. Conformance fixtures cover selection, rejection of unlisted
  signals, accepted rate, reconnect, hardware generation change, drop-oldest under a slow client
  and teardown at the last consumer (ADR 0006 §5, ADR 0013 Consequences).

### 4. Cadence and footprint

- Visible pages request 1 s by default (owner decision, setting #404: 1 s, 2 s, 5 s or paused).
  Nothing is sampled faster than ADR 0013's 1 Hz bound for visible telemetry; going faster needs
  measurements and an ADR.
- Sampling starts when a page shows and stops on hide, navigation, pause or close, as ADR 0013 §2
  says for the chart. With no consumer there is no query, timer or handle.
- Each source's incremental CPU time and memory at 1 s, alone and together, is measured on the
  reference PC and shown in its pull request (#37). Provisional target: all Processor page sources
  together under 0.5 % of one logical processor at 1 s. A source that misses its budget runs at a
  slower accepted rate or reports unavailable.
- Tier evidence is not wired in this work (owner direction, 2026-12-18; #13 waits). The CPU
  source follows ADR 0004 §5 so that the tier engine can reuse it later under that section's
  separate windows and confirmations.

### 5. History and privacy

- History stays as ADR 0013 §3: aggregate series only, at most five minutes. Per-core history is
  out of scope (owner decision: per-core bars first).
- Adapter descriptions and topology travel only on the local pipe. Logs, diagnostics and exports
  keep counts and states and redact model names and identifiers, as ADR 0011 and ADR 0015 do for
  their hardware.

## Rejected

- **`NtQuerySystemInformation` for load, parking or idle states.** Undocumented classes, and
  ADR 0004 §5 already chose PDH for the same reading.
- **`CallNtPowerInformation(ProcessorInformation)` for frequency.** Its current-MHz field often
  reports the base clock; the PDH performance counter gives the effective frequency.
- **ACPI thermal zones as a CPU temperature.** They usually measure a board zone, are missing or
  fixed on many desktops, and would read as a CPU value (owner decision, option A).
- **Reading another tool's sensors (HWiNFO shared memory, LibreHardwareMonitor's web server).**
  An external dependency without a stable interface, and a second owner of the same sensors.
- **A sampler per page.** ADR 0013 already rejects it.

## Consequences

- #397 implements the contract, the mock and the fixtures; #398, #399 and #400 implement the
  sources under #239; #401 to #406 build the pages, temperatures and settings under #27.
- ADR 0013 and ADR 0006 carry a dated `Extended by` note; the index and the digest list this ADR.
- The vendor-neutral GPU baseline moves out of #174, which keeps the vendor libraries.
- Merged alone, without code.

## Claims to verify

- **PDH syntax and counters (#398).** The wildcard query returns every logical processor across
  processor groups; `% Processor Performance` and `Processor Frequency` exist on Intel and AMD,
  hybrid and symmetric CPUs; effective MHz matches Task Manager's speed under changing load.
- **Parked state (#398).** The `Parked` flag of `GetSystemCpuSetInformation` changes with core
  parking as the `Parking Status` counter and Resource Monitor report it, and reading it at 1 s
  is cheap.
- **GPU counters (#400).** The `GPU Engine` and `GPU Adapter Memory` counter sets are present on
  WDDM 2 drivers, their aggregation matches Task Manager, and their instance count and CPU cost
  stay within budget with many processes. If a counter set is missing, the signal reports
  unavailable; no undocumented fallback is used.
- **GPU temperature (#400, #403).** `KMTQAITYPE_ADAPTERPERFDATA` reports a temperature on the
  reference PC's adapters as Task Manager shows it, and an adapter whose driver does not report it
  yields unavailable.
