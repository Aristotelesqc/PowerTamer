# ADR 0013: Shared demand-driven collection layer

- Status: accepted
- Date: 2026-12-05
- Builds on: [ADR 0004](0004-tier-state-machine.md), [ADR 0006](0006-contracts-protocol-mock.md)
- Issues: #112 (this ADR), #13, #25, #32, #40, #48 ([ADR 0008](0008-process-rules.md)), #68, #69

## Context

Tiers, telemetry, widgets and process rules are being built together. The unelevated
core owns one collection layer per user session. Features ask it for observations and
decide what to do with them. ADR 0004 owns tier decisions and planned ADR 0008 owns
process policy. The settings window and any widget render observations from the core.

*Amended on 2026-12-05 by [ADR 0008](0008-process-rules.md), [ADR 0014](0014-profiles.md), and
[ADR 0015](0015-fans.md):*
- *[ADR 0008](0008-process-rules.md) (§§1, 4–5, Alignment): defines rule coverage, drift/revalidation,
  privileged-scope limits, allowed match data (excluding command lines as rule selectors), and
  separates `#78` minimum recovery evidence into the mutation journal rather than §5 collection
  persistence.*
- *[ADR 0014](0014-profiles.md) (§§1–2, Alignment): adds effective tier, control, and capability
  invalidation as profile-reevaluation triggers, confirms profile selection/preview add zero
  periodic demand, and ties process collection demand to independently active process policy.*
- *[ADR 0015](0015-fans.md) (§§1–2, 6, Alignment): adds fan/sensor sources (including shared NVML),
  continuous active-curve demand, freshness, suspend teardown, bounded history, provider budgets,
  and sensor redaction.*

*Extended on 2026-12-19 by [ADR 0037](0037-processor-graphics-observation.md) (§§1–2): new
sources for CPU frequency, parked state and topology, memory and system counts, and a
vendor-neutral GPU baseline; signal selection, accepted rate and a hardware description read. All
rules of this ADR stand.*

## Decision

### 1. Sources

Use Windows notifications where they provide the needed signal. Use reads at startup,
on change, or at a one-shot deadline to establish or reconcile state. A signal with
no suitable notification can be sampled only for an active demand with a measured
cost and a bounded interval. The cost classes below describe when work runs.

| Signal | Observation and evidence | Cost class | Consumers |
|---|---|---|---|
| Session lock, console ownership, RDP, presence, power plan/source, suspend and resume | WTS and power notifications with on-demand queries as specified by [ADR 0004](0004-tier-state-machine.md), sections 2–3. That ADR's delivery and access claims remain **to measure**. | Notification + one-shot read | #13, monitor lifecycle, #32/#69 for displayed state |
| Display state and topology | Use ADR 0004's console signal for its existing policy. The documented interactive signal is `GUID_SESSION_DISPLAY_STATUS` ([research C9][display]); #69 uses it in the local console session for visibility gating. Reconcile topology on changes where needed under ADRs 0004 and 0011. Console notification delivery to the desktop core and widget visibility are **to measure**. | Notification + one-shot read | #13, monitor lifecycle, #69 |
| Idle time, return of input, Away inhibitors | `GetLastInputInfo` at decision points and one-shot idle deadlines, unattended Raw Input where armed, and on-demand inhibitor reads. Use [ADR 0004](0004-tier-state-machine.md), sections 2–3, including its **to measure** claims and conservative fallbacks. | Notification + one-shot read | #13 |
| CPU load and logical-processor topology | Keep ADR 0004 section 5's PDH counter and validation for tier evidence. Share underlying per-logical-CPU observations and derive aggregates. Read topology on demand and after invalidation. Counter behavior at mixed cadences and optional parking or CPU placement detail are **to measure**. | Adaptive sample; one-shot discovery/detail | #13, #32, #69; topology also #40/#68 |
| GPU load, power and P-state | Try the NVML read path from the [spec](../spec.md#gpu-module-optional-admin) and #25 on supported hardware. Probe only requested readings. Availability, access, accuracy and observer effect are **to measure**. | Adaptive sample, potentially changes device power | #25, #32, #69. Tier use is a later #23/#25 extension under ADR 0004. |
| RAM use and additional watts | Try a documented system memory read (`GlobalMemoryStatusEx` candidate). CPU-package or wall watts require a validated source for that measurement. Availability, units and cost are **to measure**. | Adaptive sample, only for enabled series | #32, #69 |
| Process starts, exits and current inventory | One measured lifecycle event source plus bounded snapshots for reconciliation. ETW and WMI trace notifications are candidates only. Access, delivery, identity and cost are **to measure**. | Notification + bounded snapshot | #40/#48, #68 |
| Process details | Read available identity, service, version and package metadata on demand. Signer checks are separately requested and cached by verified file identity. Access, invalidation and cost are **to measure**. | Bounded enrichment | #68, #40 for requested match evidence; reusable by #65 |
| Effective tier, keep-awake and current plan | Publish core state changes and reuse the power-context reads above. | Core event + snapshot | #32, #69, tray |

### 2. Demand and delivery

- Each consumer requests a set of signals, needed detail, and either change delivery,
  a bounded one-shot read, or an interval/freshness requirement. Use one acquisition
  path per source and device within the core. Merge overlapping requests at the
  fastest admitted interval for their shared work. Request extra counters, devices
  or enrichment only for consumers that need them. Deliver at each consumer's own
  rate. Visible telemetry starts at up to 1 Hz, subject to measurement and per-source
  limits. Use the slowest cadence that satisfies admitted demand and lengthen it
  when consumers release demand or can tolerate slower updates.
- The tier engine acquires and releases its own demand at the gates in ADR 0004.
  Preserve its per-core measurement windows, staleness, Away/Drowsy intervals and
  uncoalesced 1 s exit confirmation. Extra samples must neither count as extra tier
  confirmations nor shorten dwell. Share underlying reads with separate rate baselines
  or validated window aggregation. If those windows cannot be preserved under mixed
  demand, reduce or decline the optional demand for that source.
- In-core demand lasts for its owning feature or operation. Pipe demand is explicit
  and connection-scoped under ADR 0006 section 2. Use `events.subscribe` (or its
  telemetry alias). `min_interval_ms` limits delivery frequency and `include_per_core`
  requests per-core detail. #15 and #32 define the additive signal selection and
  accepted-rate response, including compatibility for existing options. Connection,
  handshake and ordinary state reads do not start a periodic sampler. An explicit
  catalog or history request has its own bounded lifetime. Unsubscribe, cancellation,
  disconnect or core shutdown releases the corresponding demand. Reconnect takes
  a fresh snapshot and subscribes again.
- Each widget and displayed element has its own switch. The settings chart releases
  live demand on pause, hide, navigation or close. The permanent widget is off by
  default. While enabled, it releases live demand when hidden, when confirmed
  occluded if the surface can report it, or when its console session reports
  displays Off. Unknown display state or loss of the local console suspends that
  widget's live samples. Tier or keep-awake labels can use state events alone.
- Coalesce compatible reads and deadlines within their tolerance. Run native reads
  on bounded workers, with at most one call in flight per query and generation checks
  for late completions. Slow consumers never delay sources or tier decisions. Use
  latest-value delivery for live telemetry and keep ADR 0006's bounded queues,
  telemetry drop-oldest counters, state coalescing and slow-client disconnect. A
  process event overflow marks the inventory incomplete and triggers reconciliation.
  A snapshot can repair current inventory and still leave a gap in start coverage.
  Publish timestamps, units, source and freshness. Give unavailable, stale and
  incomplete readings explicit states. A missing reading leaves a gap.
- At zero demand for a source, cancel its deadlines and retries, release its
  registrations and handles when safe, and discard its samples, buffers and cached
  detail. Invalidate work already in flight immediately. Stop sampled work on suspend,
  discard old baselines, and prime again on resume only for current demand. With no
  collection consumers there are no collection timers, background scans or provider
  sessions. The core message loop, pipe listener and independent safety and recovery
  paths remain available.

### 3. Process inventory and history

Start one inventory when the catalog or enabled rules need it. Reconcile a bounded
snapshot with events received during the snapshot. Cap inventory, event buffering,
enrichment work and cache size in #40/#68. Deduplicate by verified process
instance (PID plus creation identity), and revalidate identity before a rule acts.
A parent PID alone cannot establish a parent relationship. Reconcile on activation,
resume, detected loss and explicit refresh, with bounded work and retries. On limits
or ambiguity, mark the view incomplete and withhold new applications for affected
targets until fresh evidence is available. Without a suitable event backend, the
catalog can offer a snapshot on open or refresh and automatic start rules are
unavailable. Periodic enumeration would miss short-lived processes and would fail
#40's event-based acceptance. #48 decides reconciliation for rule drift and the
privilege split, including any proposed helper or additional observation scope.
Catalog categories and user overrides cannot grant write authority.

Record history only when a live subscriber requests it, for selected aggregate
series and tier/plan markers. A history read returns retained data without starting
a sampler. Start with at most five minutes and 300 entries per series
(including a marker stream), within a 256 KiB total ring-buffer cap per core. Evict
oldest entries as bounds are reached. Check age on insert and read. Drop each ring
when its last history consumer leaves. Read recent history within ADR 0006's frame
limit, with explicit gaps and truncation. There is no backfill, disk history,
per-core history or process/window history in the first slice.

### 4. Footprint and measurement

Keep ADR 0004 section 6's provisional limits for quiet `Active` without extra demand
(0 periodic wake-ups and at most 60 ms kernel + user CPU in 10 minutes, excluding
OS broadcasts). Preserve its tier-only sampling and CPU limits and its tier response
targets under concurrent demand. Measure the incremental cost of a visible chart
and each candidate widget at 1 Hz, and of enabled rules with the catalog closed.
Measure each separately and together, then release demand and rerun the quiet case.
An optional source that cannot meet a tier constraint or its own measured budget
runs at an agreed lower rate or reports unavailable.

#37 records the headless v0.1.0 footprint (release core, matched tray, monitor and
keep-awake settings) as the comparison baseline. This worktree contains no measured
v0.1.0 footprint. Run matched no-PowerTamer, v0.1.0 and candidate cases under the
same quiet conditions. Report private bytes (commit) and private working set
(resident memory) separately, CPU time both per logical CPU and as share of total
capacity, and attributable timer activity. Include provider, renderer and compositor
costs and wall watts where relevant. Documented tools and counter meanings are in
[research G15][footprint]. Use WPR/WPA to attribute timer and post-idle scheduling
activity, and check for background GPU VSync waits. Keep default timer resolution
without collection requests to raise it. Use matched repeats and a multi-hour soak
to check for retained memory, handles and GUI objects after demand cycles. External
profiling can use elevated tools. Set numerical active-source
memory/CPU limits from these measurements in #37 and the feature PRs. A stopped
collector has zero periodic work and releases its allocations and handles. Report
any quiet footprint regression against v0.1.0.

### 5. Privacy

Collect process identity and metadata only for the requesting feature and within
its permitted scope. Keep full executable paths used for matching and any future
#48-approved command-line inspection in transient core memory *(note: [ADR 0008](0008-process-rules.md)
§1, accepted 2026-12-05, explicitly excludes command lines as rule selectors)*. Persist only the
explicitly saved rule selectors under #48. Catalog data travels only through
scoped catalog reads on the local ADR 0006 pipe, with minimal fields and opaque
instance references where possible. Restrict account and session detail to what
the requesting feature needs and is allowed to see. Treat inaccessible fields as
unknown. Do not collect window titles, contents, input codes or lists of other apps'
windows. Visibility is a property of PowerTamer's own surface. Keep raw process
and window data out of generic telemetry, history, logs and exports. #60 may expose
aggregate counts, timing and cause codes in redacted, opt-in diagnostics. No upload
or lookup over the network.

## Rejected

- **A sampler per feature or a permanent sampler for every source.** Overlapping
  measurements add wake-ups and continue to cost power after users turn features off.
- **One fixed cadence for all consumers.** Tier confirmation deadlines, visible charts
  and occasional details need different timing.
- **Polling for automatic process-start rules or assuming a privileged provider.**
  Polling can miss short-lived targets. Provider access and cost require evidence.
- **A resident WebView2 widget or an on-disk telemetry history.** A resident web view
  increases the always-on footprint. Disk history retains machine activity beyond
  the live view.

## Consequences

- #13 and #37 validate shared CPU collection against ADR 0004 timing and footprint.
  #25 qualifies NVML readings and their observer effect. #32 and #69 reuse the feed;
  #69 chooses a lightweight surface by measurement. CPU-package and wall watts
  remain unavailable until a source qualifies.
- #15 and #38 add real/mock contract fixtures for subscribing, rate and detail changes,
  history gaps, last-consumer teardown, slow clients and reconnect. #46 owns status
  field alignment and #60 owns diagnostics. #40/#48 and #68 share the process backend.
  #48 and #78 retain policy and journal decisions for process mutations.
- Merge this ADR in its own pull request before dependent code.

### Alignment with other ADRs

- **ADR 0004:** Context, sections 1–3, 5 and 7, and Consequences use phrases such as
  “sampling stopped” and “runs only while unattended.” Those gates release tier
  demand, including under manual override and leases. Suspend and shutdown stop
  all sampling. Section 2's freshness rule and sections 3–5's reset, cadence and
  confirmation rules apply to tier evidence when other consumers still have demand.
  Section 6's quiet limits apply with extra demand off, and the tier response
  targets still apply with it on. The rejection of WMI/kernel ETW covers tier
  observation. Any process lifecycle provider must qualify separately. Spec
  principle 6's example needs the same tier-demand wording when this is accepted.
- **ADR 0006:** Section 1's `sampling_suspended`, `pdh_sampler_state` and `cpu_metrics`,
  and section 3's PDH badge conditions, need to distinguish tier evidence from a
  live telemetry feed. Read-only state does not itself imply sampling demand.
  Section 1's competing keep-awake checks remain one-shot and can reuse inventory
  when available. Section 2 needs additive signal selection, rate and capability
  negotiation, plus bounded history and scoped catalog reads. Section 4 excludes
  process identity and metadata from diagnostics. The settings Rust bridge remains
  the settings pipe client. A separate native widget, if chosen, is a read-only
  subscriber under the same pipe boundary. Keep framing, overflow and lease lifetime
  rules. Section 5 adds fixtures for the new contract and keeps mock provenance.
- **Planned ADR 0008 (#48):** Its “process-start event source, chosen from measurements,
  plus bounded reconciliation” should consume the shared backend and inventory.
  Specify which gaps and scopes are acceptable for rules, whether helper-backed
  observation is needed, rule-specific reconciliation and identity verification,
  and what match data may be requested or saved. Keep authorization, rule matching,
  policy layers, ownership, restore and Lasso migration in #48.
  *Settled on 2026-12-05 by [ADR 0008](0008-process-rules.md) (§§1, 4–5).*

## Claims to verify

- **Windows notifications (#13, #69).** Carry forward ADR 0004's verification suite
  for WTS, power, Raw Input, idle/inhibitors and timer coalescing. Compare initial and
  subsequent console and interactive display events with observed display changes
  on local, locked, RDP and resume paths. Measure widget demand teardown on Off,
  hide, minimize, reported occlusion and console handoff. Display events gate the
  widget and cannot attest to individual monitor power.
- **CPU and memory (#13, #32, #37, #69).** Check PDH syntax, priming and topology
  completeness, including more than one processor group. Compare standalone and
  mixed-rate per-core windows on pinned and migrating workloads. Time load
  detection and restore and report missed detections. Verify the topology, parking
  and optional placement fields and memory metric against Windows references under
  changing load. Measure sample, worker and rendering cost and late-call teardown.
- **GPU and watts (#25, #32, #37, #69).** Compare requested NVML readings with
  `nvidia-smi` in separate runs. Measure idle P-state, CPU and external wall watts
  with reads off and at 1 Hz, displays on and off. Check unsupported hardware and
  access failures. Qualify any other watts source by scope, units and overhead.
- **Process events and details (#40, #48, #68).** Compare candidate event streams and
  snapshots against a controlled launch/exit trace as a standard user. Measure
  latency, misses, duplicates, ordering, provider loss and background cost across
  startup, bursts, short-lived processes, PID reuse, suspend and session switches.
  Check for provider-side polling and test access to elevated and protected
  processes. Verify service and signer attribution, file replacement invalidation
  and enrichment cost. A backend must meet coverage, privilege and footprint
  requirements before rules depend on it.

## Open questions

- Are five minutes of aggregate history and 1 Hz live telemetry enough for the first
  chart and widget? Which optional details should ship first?
- What idle memory delta over v0.1.0 and what active widget CPU, memory and wall-power
  cost are acceptable once #37 supplies comparable baselines?
- If standard-user event coverage falls short, should #48 defer automatic rules for
  those targets or evaluate an opt-in helper? What process data should users be able
  to inspect or use as a saved selector? *(Settled on 2026-12-05 by [ADR 0008](0008-process-rules.md)
  §§1 and 4: scopes without qualifying event coverage stay unavailable with no polling fallback,
  and selectors are restricted to verified executable paths or explicitly chosen basenames.)*
- Which #69 surface should ship after visibility and footprint measurements, and
  is best-effort occlusion sufficient?

[display]: ../research/2026-12-04-windows-platform-behaviour.md#9-how-windows-turns-displays-off-display-state-notifications-and-lock-screen-timeout
[footprint]: ../research/2026-12-04-windows-platform-behaviour.md#15-documented-measurement-of-an-idle-background-process-on-windows-11
