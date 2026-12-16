# PowerTamer Cooling: repository context for Gemini research revision

Date: 2026-12-14. Repository: Aristotelesqc/PowerTamer.

This is a curated research handoff prepared by ChatGPT from repository files and issue/PR metadata inspected through the GitHub connector. It is not a full repository export, a new ADR, or an implementation specification. Quoted excerpts are marked; other content is a synthesis or explicitly marked recommendation. The source links are provided for provenance, but the revision should be possible without opening them. Do not claim to have inspected any repository file beyond what is actually supplied.

## 1. Snapshot and project intent

- `dev`: `80596022f6eb37c92134e54917a47b55711a6199` (branch head verified on 2026-12-14).
- PR #276: `feat/fans-ui`, `c5341979e0c67178a49a6fbb6df94c22f426fba2`, open draft. Codex's exploratory UI and TypeScript model, subsequently improved by ChatGPT.
- PR #285: `feat/cooling-v2`, `7bd8dada65ec0bd4326e249b6554a588aa800ea0`, open. Neon's alternative exploratory single-canvas UI and TypeScript model.
- Windows 11 desktop utility with a small per-user resident Rust core, event-driven power management, tiers (Active/Away/Drowsy), profiles and meta-profiles, process rules, monitoring, and optional hardware-control modules. Rust 2024 edition; AGPL-3.0-only workspace; Tauri 2 + Svelte 5 + strict TypeScript + WebView2 for on-demand UI. The core's native tray remains resident; the window process is on demand. No permanently resident Tauri tray needed.
- Owner goal: functional concept parity with Fan Control, using PowerTamer's own UX and architecture, plus improvements where justified. No copying Fan Control proprietary implementation, decompilation, reverse engineering, icons, text or exact visual appearance. Keep LHM upstream as the hardware abstraction where viable; no reimplementation of its motherboard chip code. PowerTamer owns its model, engine and profile format.
- Current owner direction: reconcile existing UI PRs, keep Cooling exploratory, then pause Cooling (P2) to prioritize shared infrastructure and reliability (P0/P1). Research now, implementation later. When resumed, port/refactor the useful prototype algorithms to the canonical pure Rust engine, connect mock and real clients through existing contracts, then progressively dogfood on real hardware. No parallel production engine, collection layer or profile store.
- Architectural precedence: accepted original ADRs (and scoped later amendments) govern. The consolidated DECISIONS.md is a non-normative navigation digest, not authority to change a rule. Research may recommend amendments, but does not enact them.

## 2. Issue map (repository observations)

| Issue | Scope | State / priority at inspection |
| --- | --- | --- |
| #119 | Fans and sensors optional module; parent, owner requirements | Open P2 |
| #120 | ADR 0015 | ADR accepted 2026-12-05 |
| #121 | Pure Rust fan engine | Open P2 |
| #122 | Backend A: generated Fan Control configurations and documented `-c` | Open P2 |
| #123 | Native NVIDIA NVML adapter | Existing planned issue |
| #124 | Corsair HXi/RMi USB HID | Existing planned issue |
| #125 | LHM NativeAOT research spike | Open P2 |
| #126 | PawnIO activation | Existing planned issue |
| #127 | Fan pages, custom sensors, controls, curves, profiles | Open P2, review |
| #239 | Shared demand-driven collection implementation | Open P1 |
| #59 | Composable profiles and meta-profiles | Open P1 |
| #109 | Reference PC deep sleep monitor recovery validation | Open P0 |
| #47 | ADR 0007 elevated helper security | Closed ADR issue; implementation gates still apply |
| #78 | Journal extension ADR | Closed ADR issue; implementation gates still apply |
| #32 | Accessible chart | Existing prerequisite |
| #202 | UI harness / RenderRail | Existing workstream |

The #121 and #122 bodies still say blocked by the ADR even though ADR 0015 is accepted. Treat this as backlog staleness, not evidence that the ADR is absent.

### #121 — verbatim issue body
Source: https://github.com/Aristotelesqc/PowerTamer/issues/121

> The pure engine of #119, backend independent: custom sensors (mix, time average and the others), curves (graph, linear, mix, trigger, flat, sync), hysteresis and response time up and down, ignore hysteresis at limits, start and stop, steps, offset, minimum, calibration, percent or RPM command mode, manual override. No hardware calls; virtual clock; tests per rule; fail toward safe cooling on stale or missing input.
>
> Blocked by the ADR.

### #122 — verbatim issue body
Source: https://github.com/Aristotelesqc/PowerTamer/issues/122

> Backend A of #119. Translate PowerTamer fan profiles into Fan Control configuration files of a tested format version, written next to (never over) the user's configurations with a backup, then loaded with the documented `FanControl.exe -c <file>`. Detect the Fan Control version; read-only with the reason on unknown versions or formats; detect out-of-band edits and ask overwrite or keep; report missing sensor identifiers and disable the affected curve; never download, replace or downgrade Fan Control; no use of its service mode or internal IPC. Synthetic fixtures only.
>
> All subtleties are in #119. Blocked by the ADR.

### #125 — verbatim issue body
Source: https://github.com/Aristotelesqc/PowerTamer/issues/125

> Research spike for backend B of #119: can LibreHardwareMonitorLib (MPL-2.0) be compiled with .NET NativeAOT into a native DLL with a small C ABI that Rust calls, reading sensors and setting a motherboard fan through PawnIO? Known risks: System.Management (WMI), HID, reflection. Deliver a report in `docs/research/` with what works, binary size, startup and idle cost, and a go or no-go. No port of LibreHardwareMonitor code to Rust (owner decision). If no-go, motherboard fans stay on the Fan Control backend.

### #127 — verbatim issue body
Source: https://github.com/Aristotelesqc/PowerTamer/issues/127

> Settings pages for #119: sensors, controls, custom sensors, curves with a granular graph editor (on the accessible chart, #32) and fan profiles in the profile pages (#59). Same model whichever backend drives a fan; ownership and read-only states shown with their reason. English and French, keyboard and Narrator, light, dark and contrast themes.
>
> Blocked by the ADR and the fan engine.

### #239 — scope summary
Source: https://github.com/Aristotelesqc/PowerTamer/issues/239

One core-owned source registry, demand admission/lifetime, freshness and generation fencing, bounded workers, deterministic fake sources. Connection-scoped subscriptions and detail/rate negotiation; shared feed for telemetry/history; optional NVML and other sources qualify separately. Tests cover overlapping demand, cancellation, disconnect, suspend, stale/late results, slow clients, no periodic collection at zero demand, no substitution of missing readings. No parallel framework. P1 enabling infrastructure, unblocks #119 as applicable.

## 3. Normative architecture and constraints (synthesis of accepted ADRs)

All paths in this section are relative to the pinned `dev` commit above. For example: https://github.com/Aristotelesqc/PowerTamer/blob/80596022f6eb37c92134e54917a47b55711a6199/docs/adr/0015-fans.md

| ADR | Path | Constraint |
| --- | --- | --- |
| 0001 | docs/adr/0001-ui-stack.md | Tauri 2, WebView2, Svelte 5, TS, native HTML/CSS, uPlot; the UI's Rust host is the sole UI-side named-pipe client. |
| 0006 | docs/adr/0006-contracts-protocol-mock.md | Thin UI, core owns policy and business logic; typed section contracts, local named pipe, validation, authorization, provenance; shared real/mock fixtures. |
| 0007 | docs/adr/0007-elevated-helper.md | Privileged roles of the same `powertamer.exe`, started when required via Task Scheduler; no permanent LocalSystem Windows service. Privileged writes must be gated. |
| 0013 | docs/adr/0013-collection-layer.md | Shared per-session acquisition; merge demand, source freshness, bounded adaptive sampling; no periodic collection with zero demand, no duplicate hardware polling. Active fan control may require continuous bounded and measured demand. Visible telemetry up to 1 Hz. |
| 0014 | docs/adr/0014-profiles.md | Immutable versioned profiles, pinned revisions, deterministic resolution, typed partial settings, provenance, required/optional groups, preview and preflight. A save or selection never grants permission to write hardware. |
| 0015 | docs/adr/0015-fans.md | Optional off-by-default Cooling module, one model, two backends, pure Rust engine, ownership, qualified recovery. See detailed section below. |
| 0016 | docs/adr/0016-persistent-mutations.md | Exact prior state, serialized journal, preflight and transaction, machine-wide gate for machine resources, restore only with current ownership evidence; conflicts fenced. |
| 0018 | docs/adr/0018-isolated-mock-instance.md | Separate mock process, isolated named pipe and storage; no authority over real hardware. |
| 0022 | docs/adr/0022-mock-profiles.md | Conformance mock uses shared contracts and mirrors integrated functionality; exploratory mock permits temporary UI-local illustrative state only after verified exploratory handshake. Stable excludes mock support. Real/conformance must not reach unpromoted experiments. No experimental IPC namespace was selected. |
| 0023 | docs/adr/0023-main-application-interface.md | Main interface, not settings-only; Windows Settings is a preference-page pattern, not a universal layout model. |
| 0026 | docs/adr/0026-component-version-selection.md | Versioned components, stable IDs/contracts, one selected version per build, gallery may inspect alternatives. RenderRail is for design/interaction/geometry, not a second domain engine. |
| 0028 | docs/adr/0028-in-app-mock-launcher.md | On mock-capable builds, developer mode gates explicit launch of isolated mock profiles. |

ADR 0006 context (verbatim excerpt):

> `powertamer-ui` runs only while the settings window is open (ADR 0001). Its Rust side is the settings UI's sole client of the core's named pipe; it holds no business logic, no policy

[Excerpt ends mid-sentence; the following rules are summarized above.]

Do not redesign PowerTamer's process model to mirror Fan Control's Session 0 service. Do not add a new tray, new profile storage, generic unverified privileged RPC, parallel polling loop, or new transport simply for Cooling. Propose narrowly scoped changes only when there is a compelling reason and clearly label them as proposed departures.

## 4. ADR 0015 — detailed accepted Cooling semantics

Source: https://github.com/Aristotelesqc/PowerTamer/blob/80596022f6eb37c92134e54917a47b55711a6199/docs/adr/0015-fans.md

### Profiles and activation (§1, synthesis)

`fans` is an ADR 0014 module profile type. Stable IDs, pinned revisions, schema migrations, typed partial settings. PowerTamer revision is source of truth for both backends. Local device/sensor bindings, adapter choices, capability evidence and consent are separate from profile revisions. `inherit`, `override`, `release` have distinct meanings. Explicit automatic control masks lower ranked fan commands. Sensor expressions, curve definitions and calibration tables replace as a whole; individual tuning fields can compose. Reject invalid dependency graph, mixed units, invalid calibration/feedback pair, unsafe limits. Equal-rank conflicts must not be averaged. Manual profile selection takes precedence per setting, then effective tier, then Away fallback for unclaimed fields in Drowsy. All tiers keep same cooling guards. Module, device control and auto bindings off by default. Sensor viewing does not authorize writes. Disabling releases owned control via recovery, not an unconditional device reset. Closing UI cancels UI demand, not active control.

### Engine contract (§2, verbatim substantive excerpt)

The pure Rust engine takes a validated resolved plan, a virtual-clock-compatible monotonic
time, normalized observations and prior acknowledged control state. It returns desired
commands and reasons. The adapter alone performs I/O and checks authority.

**Inputs and derived sensors.** A physical reading carries a local identity, quantity, unit,
source, acquisition time, expiry and validity. Normalize temperature to °C, duty to percent
and speed to RPM. Providers declare limits and resolution. Unknown identity, non-finite or
invalid values, I/O errors and readings at or past expiry are unusable. An older completion
cannot supersede a newer observation. Evaluate the acyclic dependency graph in dependency
order. A derived value expires with its earliest expiring input and preserves invalidity.

| Kind | Rule |
|---|---|
| Mix sensor | All inputs must be fresh and of the same quantity and unit. Use maximum, minimum, arithmetic mean, sum or ordered difference (first minus second, exactly two). Require a nonempty input list. |
| Time average | Integrate the last fresh value held until the next sample over a positive trailing window and divide by window duration. Require fresh, gap-free coverage of the full window. An expired segment or explicit failed sample is a gap. Use bounded storage and treat overflow as incomplete. Reset at source, plan or suspend invalidation. |
| Other derived sensors | #119 requires concept parity and leaves the rest of the inventory unnamed. **To verify** in #121/#122 against the documented features of the qualified version, using synthetic probes for semantics the documentation leaves open. Record each remaining kind with its units, input ordering, calculation, state, reset and missing-input rules and virtual-clock fixtures before advertising parity. Register each as a versioned typed kind. Unknown kinds are inert and cannot drive a fan. |

A curve emits percent of demand in the range 0–100. All referenced inputs are required.

| Curve | Rule |
|---|---|
| Graph | Two or more points at strictly increasing temperatures. Interpolate linearly between neighboring points and hold the endpoint demands outside the domain. |
| Linear | Graph with exactly two endpoints. |
| Mix | Combine nonempty child curves by max, min, mean, sum or ordered two-child difference. Clamp the finite result to 0–100. |
| Trigger | Latch between configured low and high demands. Switch high at or above the upper temperature threshold and low at or below the lower threshold, subject to filtering below. Keep the prior latch inside the band. Initialize low at or below the lower threshold and high otherwise. Require strictly ordered thresholds and low demand no greater than high demand. |
| Flat | Fixed percent demand. The fan still requires fresh independent thermal safety inputs. |
| Sync | Follow another control's last verified effective percent of demand from the current plan and ownership generation, with an expiry. Fresh verification can renew an unchanged leader command. Missing, stale, yielded or failed leader state invalidates the follower. Use each follower's own limits and transforms. Reject cycles across curves and controls. |

**Hysteresis and response time.** For graph and linear curves, keep the last accepted input
temperature as the anchor. A strictly rising or falling input becomes eligible when its
distance reaches the respective nonnegative hysteresis band. Once eligible, require it to
stay in the same eligible region relative to the anchor for the configured up or down response
time, then accept the latest input and move the anchor. Crossing out of that region or losing
input validity clears the pending timer. The first fresh reading initializes the anchor.
For triggers, move the
high threshold up and the low threshold down by the respective bands and apply the same
continuous qualification time to the relevant crossing. A zero duration takes effect on
the current evaluation. With ignore hysteresis at limits enabled, a reading at or beyond
the approached endpoint or trigger threshold qualifies in that direction using the unshifted
limit. The response timer and safety checks still apply. Flat, mix and sync have no
temperature filter of their own. They inherit any filtering in their inputs.

**Control, in evaluation order.**

1. Require fresh thermal safety inputs, a valid current plan, a live eligible fan and any
   required fan feedback. If a bound input or required feedback is missing, ambiguous, failed
   or stale, disable the dependent curve or control and flag the reason. For an owned fan
   return an immediate safe-cooling request (§5). A safety trip uses the same path. Clear
   pending timers, latches, averages that lost coverage and manual overrides for affected
   controls. Re-enter curve control only after inputs are fresh, histories are primed and
   authority and applied state are reconciled.
2. Use curve demand or a per-fan manual demand in the configured command unit. Manual override
   is an explicit session action, separate from profile selection and debug tier override.
   It bypasses the curve, offset and response filters and requires all safety checks and the
   bound curve's inputs to remain valid. Release it on explicit release, plan change for
   that fan, tier Pause/Disable, debug tier override, profile disable, module disable, safe
   start, yield, fault, suspend, exit or restart. Release re-resolves the current profile.
3. In automatic curve mode, add the signed percent offset and clamp to 0–100. Use normalized
   percent demand for the start/stop thresholds and step limits in either mode. Both thresholds
   are in 0–100. A stopped fan starts at or above its start threshold. A running fan may stop at or below its strictly
   lower stop threshold only within a verified zero-speed safety envelope. Between thresholds
   keep the previous running/stopped state. Zero-speed behavior is opt-in. Leaving the
   zero-speed envelope requires an immediate start even below the start threshold. A start
   immediately commands at least the validated spin-up duty, which it holds until paired
   feedback confirms spin within a validated deadline. A missed start or unexpected stall
   invokes safe cooling.
4. For running control, the lower bound is the greatest of the profile minimum, validated
   running minimum and active safety floor. Bound the upper command by the validated maximum.
   Limit ordinary positive and negative changes by the respective configured maximum
   percentage-point step per control tick from the last acknowledged demand. Each step is
   positive when set. An omitted step means unbounded. A start, authorized stop and safety
   action bypass the step limit. Apply the floor again after stepping. At claim or re-prime,
   seed from verified applied state or use the validated spin-up path. Never seed a running
   fan at zero based on missing feedback.
5. In percent mode, send duty in percent. In RPM mode, map percent demand to RPM by piecewise
   linear interpolation within this fan's validated strictly increasing duty/RPM table.
   Invert that mapping for a manual RPM target. The table must cover the full admitted
   running range. Zero is separate from the running table.
   Require a verified RPM command path and paired tachometer. Read-back RPM is feedback,
   and a duty estimate from the table cannot stand in for an RPM command. Reject targets
   outside the supported domain instead of extrapolating. Quantize to the adapter's admitted
   command resolution without crossing a safety bound. Skip repeat writes when the quantized
   target already matches. Record the actual acknowledgment for later steps.

Calibration is explicit and supervised on one opted-in, owned fan with a paired tachometer.
Probe prevalidated duty points from highest to lowest within the safety envelope. At each
point, wait for the configured settling interval, then require valid RPM samples within the
configured tolerance for the full stability window. Store their mean with that duty. Keep
tested running and spin-up minima, timing bounds and zero-speed eligibility separate from
that table. Require monotonically increasing pairs for RPM mode. Restore automatic when
calibration ends. On a bad read, stall, thermal trip, ownership change, cancellation or
timeout, abort and follow the authorized restore or yield rule. Commit a new table only on
success and keep the prior valid table otherwise. Revalidate identity, firmware/provider and
capabilities before reuse. Safety floors come from validated device evidence and cannot be
lowered by a profile, override or calibration run. Report modes or controls without verified
equivalent behavior as unavailable.

[End of excerpt; whitespace normalized.]

### Backend A (§3, synthesis)

The initial backend is the user's installed Fan Control, not the new native driver stack. PowerTamer generates owned configurations using a qualified format and documented `FanControl.exe -c <file>`. Preserve user configs, back up, write fresh unique file atomically, journal switch, verify actual loaded config and ownership. A successful launch is not evidence of application. Unknown versions/formats are read-only. Detect external edits, offer Overwrite or Keep; Keep imports a new inactive revision when possible. Never silently remap sensors. Preserve unrelated owned behavior or decline the whole-file switch. No Fan Control service mode, undocumented internal gRPC or binary manipulation. Synthetic fixtures only. Backend A exception: Fan Control can hold last speed when it crashes; distinguish this residual risk from PowerTamer stopping/crashing and qualify a safety-curve strategy rather than pretending to guarantee recovery of proprietary process failures.

### Backend B (§4, synthesis)

- #123 NVIDIA: NVML first; share acquisition, ordinary reads unelevated when supported, writes/reset via qualified privileged helper. Hotspot and memory junction via undocumented NVAPI deferred; if ever introduced, optional/unofficial/off by default, independently qualified.
- #124 Corsair HXi/RMi: user-mode USB HID, liquidctl GPL-3.0 protocol reference; yield to iCUE/Corsair Service. Restore device's automatic mode on authorized release, exit, recovery and suspend. Do not reuse unlicensed FanControl plugin code.
- #125 motherboard: prototype upstream LHM compiled with NativeAOT to native DLL with small C ABI. No .NET runtime for users (SDK build-time only). WMI/System.Management, reflection, HID may fail. If spike fails, retain backend A; no owner-approved C# runtime alternative yet. Isolation via a supervised Rust helper hosting NativeAOT DLL is an additional research option, not an accepted design.
- #126 PawnIO: official installer, pinned hash, explicit consent and administrator prompt, document uninstall, signed modules, assess compatibility and anti-cheat reports. Do not assume every board or mode is safe or supported.

### Ownership, safety, verification (§5 onward, synthesis)

One writer per physical fan; no simultaneous native and delegated control. Detection, yield and explicit handback, not repeated forced writes against another actor. Device-specific validated automatic handback or safe cooling; recover when writer stops or stalls, including inability to execute its cleanup. Journal and authorized recovery per ADR 0016; check fresh identity, plan, ownership, and evidence before write/restore. Native motherboard control is qualified per mode and deadline, including supervised restore. A panic hook, clean shutdown handler or successful API call is not proof of recovery; test process death, hung calls, sleep, hibernation, resume, device unplug, vendor takeover and interrupted startup. Unqualified path remains unavailable/read-only. Collection is shared and demand-driven. Establish measured footprint and bounded cadence rather than assume 1 Hz is universally correct.

## 5. UX brief and two prototypes

Source: `docs/design/fan-pages.md` on pinned dev. Durable design: accessible curve editing, draft vs confirmed state, capability/ownership/safety/recovery visibility. Sketched pipe shapes/keys and visual decomposition are provisional. The core owns capabilities, ownership, profile resolution and writes. Show desired target, verified target, observed RPM separately. Save new inactive revision, then explicitly activate it; cancel/discard drafts. Editor validity is authoritative in core. Custom sensors show source, unit, age, availability and reasons; full-window priming or gap status. Delete only after dependency validation. English/French, keyboard, Narrator, light/dark/contrast themes. The historical brief suggests child pages; PR #285 explores unified workspace instead. Do not treat either layout as settled by this research.

### Codex/ChatGPT #276

Model file: `apps/ui/src/views/exploration/hardware/fan-model.ts` at `c5341979e0c67178a49a6fbb6df94c22f426fba2`.
Link: https://github.com/Aristotelesqc/PowerTamer/blob/c5341979e0c67178a49a6fbb6df94c22f426fba2/apps/ui/src/views/exploration/hardware/fan-model.ts
Tests: `apps/ui/scripts/exploration.test.mjs` and `apps/ui/scripts/hardware-spaces.contract.playwright.js`.

Observed features: linked Fans/Curves/Temperature Sensors tabs, four sample fans, up to eight derived sensors, two editable graph curves (2–32 points), one mix, linear or monotone cubic interpolation; sample presets for temporal and spatial aggregations and ordered arithmetic; simulation step/run, save/discard, manual RPM UI and calibration preview. Six v1 components have typed contracts, manifest selection, styles, guides, interactive RenderRail lab entries. Entire model is illustrative, not hardware-qualified. The prototype's constraints (four fan IDs, two curves, fixed 16 cores, 30-sample history) are not production requirements.

Relevant actual code excerpt (TypeScript, from #276; not normative):

```ts
function aggregate(values: number[], op: Operation) {
  if (op === 'sum') return values.reduce((sum, v) => sum + v, 0);
  if (op === 'difference') return values[0]! - values[1]!;
  if (op === 'average') return values.reduce((sum, v) => sum + v, 0) / values.length;
  return op === 'maximum' ? Math.max(...values) : Math.min(...values);
}

export function calculate(frames: Frame[], rule: Rule, upstream: number[][] = []) {
  const start = Math.max(0, frames.length - rule.seconds);
  const rows = frames.slice(start).map((frame, index) => rule.group === 'mix'
    ? rule.inputs.map(source => typeof source === 'number' ? upstream[source]![start + index]! : frame[source])
    : inputs(frame, rule.group));
  const reduce = (values: number[]) => aggregate(rule.group === 'cores'
    ? values.toSorted((a, b) => b - a).slice(0, rule.count) : values, rule.across);
  const time = (values: number[]) => aggregate(values, rule.over);
  const value = rule.timeFirst
    ? reduce(rows[0]!.map((_, i) => time(rows.map(row => row[i]!))))
    : time(rows.map(reduce));
  return Math.round(value * 10) / 10;
}

export function sensors(s: Workspace) {
  // Earlier slots are the only legal inputs. Recompute the bounded history in
  // dependency order so edits never mix old and new formulas in a time window.
  const frames = [...s.history, s];
  const series: number[][] = [];
  for (const rule of s.rules) {
    series.push(frames.map((_, i) => calculate(frames.slice(0, i + 1), rule, series)));
  }
  return series.map(row => row.at(-1)!);
}
```

Preserve the idea of temporal vs spatial order and top-N hottest selection. Example: three synchronized frames from two cores, `(80,20)`, `(20,80)`, `(20,20)` °C. Mean of per-core temporal maxima = 80 °C; temporal maximum of simultaneous spatial means = 50 °C. Prototype tests explicitly distinguish 80 vs 50. For production use explicit per-sensor timestamps, identity, freshness, units, completeness, and deterministic order; research dynamic membership, irregular sampling, top-N selection order, ties, history reset, partial coverage and bounded complexity. No assumption that per-core synthetic data generator reflects hardware. Prefer composition via versioned typed operations/DAG, not necessarily an unrestricted expression language. This is an extension proposal requiring semantics and tests, not a current ADR requirement.

Other functions: `evaluate` interpolates curves, `target` computes target using mode/offset/start-stop/clamps, `advance` limits simulated speed changes and pushes bounded history, `restore` validates fixture JSON, `removeRule` refuses removal if referenced. Existing tests check interpolation, independent controls, 39→49 speed evolution, ordered difference, sensor dependency and deletion, invalid fixture rejection. Prototype shortcuts to fix rather than port blindly: index-based references, partial history arithmetic means, no physical freshness model, premature rounding, manual offset, zero-speed assumptions, illustrative RPM conversion, per-second vs acknowledged per-tick step semantics. Cubic interpolation is not currently specified by ADR 0015.

### Neon #285

Model file: `apps/ui/src/views/exploration/hardware/cooling-model.ts` at `7bd8dada65ec0bd4326e249b6554a588aa800ea0`.
Link: https://github.com/Aristotelesqc/PowerTamer/blob/7bd8dada65ec0bd4326e249b6554a588aa800ea0/apps/ui/src/views/exploration/hardware/cooling-model.ts
Workspace: same directory `CoolingSpace.svelte`, `CoolingControlCard.svelte`, `CoolingCurveCard.svelte`, `CoolingSensorCard.svelte`, `CoolingCurveEditor.svelte`. Test `apps/ui/scripts/cooling-v2.contract.playwright.js`.

Full-width unified canvas, responsive card grids, contextual side inspector or native dialog, collapsible simulation controls, dynamic objects with stable IDs, sensor/curve graph with cycle checks. More flexible creation/duplication/deletion than #276, up to seven simulated fans, EN/FR. Still a separate illustrative TS model. It lacks Codex's composable temporal/spatial math, complete calibration preview and explicit RPM/manual/rollback interactions; these should be reconciled at UI level before the pause, not implemented twice in TS. Components should be integrated into RenderRail where appropriate.

Actual selected declarations from Neon's model:

```ts
export type MixSensorMode = 'max' | 'average' | 'top-n';
export type MixCurveMode = 'max' | 'min' | 'average';
export type CurveInterpolation = 'linear' | 'smooth';
export interface MixCustomSensor {
  id: string;
  kind: 'mix';
  nameKey?: string;
  customName?: string;
  mode: MixSensorMode;
  topN: number;
  sourceIds: string[];
}
export interface TimeAvgCustomSensor {
  id: string;
  kind: 'time-avg';
  nameKey?: string;
  customName?: string;
  sourceId: string;
  windowSec: number;
  history: number[];
}
export type CustomSensor = MixCustomSensor | TimeAvgCustomSensor;
```

Other observed functions: `wouldCreateSensorCycle`, `wouldCreateCurveCycle`, `evaluateSensors`, `evaluateCurves`, `computeControlTargetPercent`, `syncControlsToTargets`, `evaluateCooling`, `stepCoolingSimulation`. `syncControlsToTargets` assigns `control.currentPct` immediately from target; default UI mutations invoke this, bypassing the ordinary step simulation. The time-average history is a count-limited sample array, not ADR-compliant duration integration. `dutyToRpm` is illustrative. Neither prototype should become the specification for safety. Preserve useful ideas and tests and rebuild domain types against ADR 0015. Keep desired command, acknowledged applied command, actual measured RPM and simulation plant state distinct.

## 6. Research review questions (ChatGPT proposals, not accepted decisions)

1. **Parity inventory:** independently verify all documented curve and sensor kinds and version-specific behavior. Include Auto, File, Offset, Avoid Points, Identify, Automatic Pairing, calibration variants, maximum percent, Sync offsets, input gestures, source-management options, hidden cards, profiles, and plugins. Separate official public semantics, release-note evidence, reproducible black-box observations, unknowns and proposed algorithms. Do not call an inferred algorithm exact. Confirm version/date of reference release.
2. **Mathematics:** provide typed input/output, units, domain, reset conditions, missing/stale behavior, ordering, time semantics and worked virtual-clock fixtures. Compare ADR strict vs Fan Control null tolerance, ordered two-input subtraction vs n-ary, hysteresis-at-bounds vs bypassing response time, per-control percent demand vs RPM curve units, manual offset, start/stop, step ordering, safety overrides, Sync from verified acknowledged output, and graph interpolation. Explore Auto without assuming undocumented internals. Include top-N and temporal/spatial operations from #276 even if not Fan Control features. Distinguish desired semantics from imitation.
3. **RPM:** explicitly separate duty command, RPM target estimated through inverse calibration (Fan Control-style LUT), native RPM command, and a possible closed-loop controller. Quantify error, limits, monotonic/nonmonotonic calibration, lookup and resolution; validate whether and when an ADR amendment could admit estimated RPM mode. Never present estimate as actual readback. Public starting point: https://github.com/Rem0o/FanControl.Releases/discussions/2333 .
4. **Acoustic constraints:** explore Avoid Points vs ranges, direction-dependent selection and hysteresis, step/clamp interactions, no feasible allowed command, priority of safe cooling. Mark exact Fan Control behavior only if verified.
5. **Adapters:** research native LHM feasibility and comparison with NativeAOT DLL in isolated supervised Rust process, C# worker with managed runtime as possible deviation, and in-process CLR. Distinguish no separately installed .NET runtime vs no bundled managed runtime. Quantify size, startup, idle RAM/CPU/wakeups, crash/hang/timeout isolation, support matrix, licensing and recovery; no new worker or service assumed approved. Research vendor APIs and bus mutex interoperability, precise ACLs and failure modes; never recommend NULL DACL (grants broad access) or overly broad access without analyzing security. Verify exact vendor API support per GPU/driver and session, no universal 30%/0-RPM thresholds. NVML first by ADR. NVAPI/ADLX/IGCL, HWiNFO, plugins are research/future scope, not required to ship the pure engine. Verify licensing upstream, including versions/distribution obligations.
6. **Safety:** separate fault/yield/recovery from clean shutdown. No Force Apply write war. Crash recovery requires external supervision or qualified device-native fallback and deadline; a process cannot guarantee its own cleanup after termination or hang. Calibration/identify/pairing must be authorized and cancel safely on disconnect, suspend, fault or ownership change. Never blindly restore a snapshot to unowned hardware. Compare backend A representability and residual risks; no unsupported translations or silent approximations.
7. **Collection and performance:** shared demand registry #239, monotonic virtual clock, bounded history/graph, event-driven scheduling where possible, no periodic collection at zero demand, cadence requirements per source, no blocking file/plugin reads on control execution. Quantify CPU/wakeups and memory, benchmark before asserting improvements. UI streaming through existing IPC architecture, not a second pipe/service. UI draft/selection/focus/drag state can remain frontend-owned; authoritative domain validity/commit/write/wizard state belongs in core. Do not force every presentational detail into Rust.
8. **Roadmap:** pure engine and tests independent of hardware; contracts and shared collection/profile integration in coordination with P1; promote mock conformance only after contracts; real read-only/dry-run observation before qualified writes; backend A first, native adapters separately qualified. Do not reprioritize P2 now. Preserve current UI exploration; no new features to implement before pause. Map discoveries to existing issues or explicitly suggested new issues. Avoid new architectural decisions in a research report.

## 7. Source hierarchy and references

Project sources: all repository ADRs above are pinned to `80596022f6eb37c92134e54917a47b55711a6199`; PR source refs pinned separately. Source links are provenance only if inaccessible. Owner direction on pause and research is supplied by Charles's conversation, not a merged ADR.

External primary-source starting points (verify rather than assume access or content):
- Fan Control documentation: https://getfancontrol.com/docs/
- Fan Control release repository: https://github.com/Rem0o/FanControl.Releases/releases
- RPM discussion: https://github.com/Rem0o/FanControl.Releases/discussions/2333
- LHM upstream: https://github.com/LibreHardwareMonitor/LibreHardwareMonitor
- ADR 0015 itself references LHM restore PR https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/pull/2529 and Fan Control issues #3056, #2390, #3071, #1751, #1465, #3633 in FanControl.Releases; verify exact scope and current status.
- PawnIO: https://pawnio.eu/
- Consult official Microsoft, NVIDIA, AMD, Intel, HWiNFO and Tauri docs and version-pinned upstream public code where relevant; distinguish licensing and facts from design proposals.

End of curated context. Full source files, issue threads, current CI artifacts and full PR diffs are not included; do not infer unstated content. No source changes were made in the repository to prepare this handoff.
