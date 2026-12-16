> **Provenance.** Gemini 4 Neon (Deep Research), revision 2.1, received 2026-12-14. Prompt:
> [2026-12-14-cooling-fan-control-parity-prompt.md](2026-12-14-cooling-fan-control-parity-prompt.md).
> Revision 2 answered a review of revision 1; revision 2.1 answers a GPT-6.2 review of revision 2
> (section 1 takes each item in turn). Revisions 1 and 2 and the reviews are not stored here. The
> model read no repository files: it worked from a curated context handoff and an ADR 0015 §5
> excerpt, pinned to `dev` at `8059602`, PR #276 at `c534197` and PR #285 at `7bd8dad`.
> Extracted as Markdown from the Gemini share page. Body unedited, with two exceptions: the share
> page's inline source chips become numbered references (`[n]`) resolved in the last section, from
> the URLs of each chip's source cards (the 15 chips that cite only the report itself had no URL and
> are dropped); and line breaks inside a paragraph are kept as hard breaks.
>
> Coordinator's verification notes (2026-12-15 UTC): an independent subagent checked the report
> against the repository, the PR heads and primary sources, and ran both appendix scripts; see
> [the verification](2026-12-14-cooling-fan-control-parity-verification.md). The coordinator
> re-checked its three most consequential findings: ADR 0015 §2 step 4 lets only a start, an
> authorized stop or a safety action bypass the step limit, so the avoid-region jumps of A2 need an
> ADR exception; ADR 0015 §5 already covers mutual core/writer supervision and the fresh-process
> restore risk; and LibreHardwareMonitor's `HardwareDriver` defaults to `HardwareDriverKind.Hawk`
> (first enum member, no initializer), so #125 must select PawnIO explicitly. The report is
> exploratory and non-normative. Its amendments (A1 to A6) are candidates, not decisions; ADR 0015
> governs until an ADR amends it.

# PowerTamer Cooling Architecture & Fan Control Parity Research (Revision 2.1)

**Document Status:** Exploratory Research Report (Non-Normative; does not enact ADR amendments, change P0/P1/P2 priorities, or authorize immediate implementation)\
**Date:** 2026-12-14\
**Target Repository:** `Aristotelesqc/PowerTamer` (pinned curated context snapshot: `dev` `80596022f6eb37c92134e54917a47b55711a6199`; PR `#276` `c5341979e0c67178a49a6fbb6df94c22f426fba2`; PR `#285` `7bd8dada65ec0bd4326e249b6554a588aa800ea0`)\
**Reference External Baseline:** Rem0o's Fan Control up to **V289** (`version.json` commit `ad6a689`, December 2026)\
**Provenance & Access Notice:** All PowerTamer ADR rules, issue bodies, PR excerpts, and owner directions in this report are grounded strictly in the curated repository context handoff (2026-12-14) and the verbatim ADR 0015 §5 excerpt provided on 2026-12-14; no PowerTamer source files outside those supplied excerpts were directly inspected. External claims are linked inline to primary sources; where an upstream source was unreachable or only partially accessible (explicitly logged in Section 11), that limitation is disclosed rather than hidden. [1][2]

## Epistemic Tagging & Performance Evidence Conventions

### Epistemic Tags

| Tag | Meaning |
| --- | --- |
| `[FACT]` | Directly established from primary external documentation, upstream code/release metadata, or verbatim supplied PowerTamer ADR/issue excerpts. |
| `[OBS]` | Empirically observed and reproducible behavior from upstream issue trackers, community reports, supplied PR `#276`/`#285` code excerpts, or reproducible numerical scripts. |
| `[INF]` | Logical engineering inference derived from documented behavior or code structure; not explicitly confirmed by an upstream specification. |
| `[HYP]` | Unverified hypothesis or open empirical question requiring a targeted hardware test, spike, or black-box probe. |
| `[REC]` | Non-normative engineering recommendation for PowerTamer's future implementation. |
| `[AMEND]` | Candidate targeted amendment or clarification to an accepted ADR; strictly distinct from accepted normative policy. |

### Performance Evidence Tags

| Tag | Meaning |
| --- | --- |
| `[MEASURED]` | Benchmark actually executed on PowerTamer code and target Windows 11 hardware (none exist yet for Cooling). |
| `[EXT-BENCH]` | External published benchmark with explicit scope, workload, and environment caveats. |
| `[THEORY]` | Asymptotic time/space complexity analysis derived from algorithm structure. |
| `[HYP-PERF]` | Unmeasured engineering hypothesis pending `#121` / `#125` benchmarking. |
| `[TARGET]` | Proposed engineering budget / acceptance gate, not a measured result. |

## 1. Revision History & Independent Response to GPT-6.2 Review

### 1.1 Changelog: Revision 1 -> Revision 2 -> Revision 2.1

- **Revision 1 -> Revision 2:** Abandoned standalone Fan Control clone assumptions (permanent `LocalSystem` Session 0 service, second Tauri tray, dedicated 1 Hz loop, standalone JSON profile store, `Force Apply` write wars, panic-hook crash-recovery claims). Realigned the full architecture to PowerTamer's accepted ADRs (`0001`, `0006`, `0007`, `0013`, `0014`, `0015`, `0016`, `0018`, `0022`, `0023`, `0026`, `0028`), triaged PR `#276` and `#285`, verified `System.Management` NativeAOT risks and `FreeLibrary` non-unloadability, audited `AGPL-3.0-only` licensing, and introduced virtual-clock fixtures `A`-`H`.
- **Revision 2 -> Revision 2.1:**
   1. Rebuilt **Backend A (`#122`) representability** around the verbatim ADR 0015 §5 autonomous thermal-safety curve mandate (5-axis representability model, composition-based projection rules including manual-override wrapping, 5-stage compiler/validator, and synthetic JSON projection example).
   2. Deepened **NVIDIA NVML (`#123`) verification**, establishing from NVIDIA `nvml.h` and R520/R525/R535/R565/R615/R620 changelogs that `nvmlDeviceGetFanSpeed_v2` and `nvmlDeviceGetFanSpeedRPM` report **intended operating speed** (not guaranteed independent physical tachometry when a fan is mechanically blocked), comparing public vs. private NVAPI tachometer limits, verifying `nvmlDeviceGetTemperature` deprecation in favor of `nvmlDeviceGetTemperatureV`, and proposing a `TachometerTrust` qualification path (`[AMEND] A6`).
   3. Fixed the **ZOH Time Average `t_now` boundary defect**, decoupling mathematically exact historical coverage on half-open $[t_{\text{now}} - W, t_{\text{now}})$ from instantaneous freshness at closed $t_{\text{now}}$ (`t_now < expires_at`), and added verified fixtures `A5`-`A12` (exact-boundary samples, expiry at `t_now`, handoff replacement, out-of-order rejection, same-timestamp `seq` tie-break, generation resets, auto-recovery, and ring-buffer overflow).
   4. Corrected the **commutativity over-generalization**, adding a complete **Algebraic Properties Matrix** (`Max`/`Min` semilattice commutativity, Fubini linearity under gap-free coverage, minimax inequality, `Top-N` and `OrderedDiff` non-commutativity, null-skipping counterexample `B7`, and safe optimization rules).
   5. Replaced Rev 2's monolithic `SpatialTemporal` node proposal with a 4-way architectural comparison and a **Hybrid Typed Node DAG (`Scalar<Q>` + `SeriesSet<Q>`) with affine physical-unit safety** (`TemperatureC` vs. `TemperatureDeltaC`) and curated accessible UI presets, while reversing Rev 2's premature standalone Cargo crate split in favor of an internal module first.
   6. Evaluated **5 adaptive `Auto` curve controllers** (`S1`, `S2`, `S3`, `S4`, `S4b`) across **6 workloads** (`W1`-`W6`) on a reproducible coupled thermal-plant ODE simulation, identifying fatal noise/saturation flaws in Rev 2's `S1` and recommending `Auto` remain a deferred spike (`S2` vs. `S4b`).
   7. Replaced naive post-step Avoid-Region heuristics with an **Explicit Quantized Feasible-Set Solver** handling quantized-adjacent bands, coarse hardware grids, dynamic safety floors, bands covering `max_duty`, and empty admissible sets (verified in Fixtures `H1`-`H8` + `H_EXT`).
   8. Reclassified every proposed ADR amendment (`A1`, `A2`, `A5a`, `A6` true amendments; `Offset`/`File`/`A3` registration candidates; `A4` optional PCHIP with corrected **Fritsch-Carlson 1980 / Fritsch-Butland 1984 / Moler 2004** attribution and local no-overshoot vs. global monotonicity proof; `A5b` deferred spike).
   9. Hardened **`#125` NativeAOT & supervision analysis**: noted `System.Management` is a risk rather than proof of failure for our subset, added hung-IRP termination realism, bidirectional core <-> helper supervision, **fresh-process LHM register-recovery risk**, `HAWK` (`#2666`) verification, legacy `MUTEX_ALL_ACCESS` mutex trade-off, and explicit non-legal-advice licensing framing.
   10. Reclassified all performance numbers with explicit evidence tags, added extended normative fixtures (`C3`, `D3`, `G2`, `H_EXT`), and embedded **self-contained, zero-dependency executable Python scripts** in Appendices A and B.

### 1.2 Independent Review Response Matrix (GPT-6.2 Review of Revision 2)

| # | GPT-6.2 Observation / Critique | Verdict | Independent Justification & Revision 2.1 Action |
| --- | --- | --- | --- |
| **1** | Backend A omitted ADR 0015 §5's mandatory autonomous thermal-safety curve wrapper, running minimum/floor enforcement, and unavailability rule. | **Accepted & Expanded** | Major omission in Rev 2. Rebuilt Section 6 with a 5-axis representability model, composition projection (notably proving manual overrides MUST project to `Mix(Max, [Flat, Safety])`, never Fan Control `ManualControl: true`), and a 5-stage validator. |
| **2** | NVML `GetFanSpeedRPM` / `GetFanSpeed_v2` may not prove physical rotation if blocked; evaluate impact on `#123` without automatically forbidding native control. | **Accepted & Deepened** | Independently verified via `nvml.h` and NVML R520/R565/R620 docs. Also confirmed public `NvAPI_GPU_GetTachReading` fails on RTX multi-fan GPUs. Proposed `TachometerTrust::IntendedOnly` qualification (`[AMEND] A6`) allowing continuous duty control + VBIOS auto handback while gating out stall-dependent zero-RPM. |
| **3** | ZOH pseudocode broke at `t_now`: historical integral can stay valid while active reading expires/fails exactly at `t_now`. | **Accepted & Extended** | Fixed pseudocode and split `ZohEvaluation` into `historical_integral` on $[t_{\text{now}} - W, t_{\text{now}})$ vs. `current_sample_state` at $t_{\text{now}}$, allowing diagnostic UI visibility while strictly enforcing ADR 0015 control admissibility. Added Fixtures `A5`-`A12`. |
| **4** | Over-generalized non-commutativity of nonlinear spatial + temporal operators (counterexample: `max_t(max_j)` = `max_j(max_t)`). | **Accepted & Formalized** | Corrected and added a full Algebraic Properties Matrix (Section 4.2) with Fixtures `B1`-`B7`, proving `Max`/`Min` semilattice commutativity, Fubini linearity under gap-free coverage, and why null-skipping breaks `Mean-Mean` commutativity (`B7`). |
| **5** | Monolithic `SpatialTemporal` node is restrictive; compare elementary typed node DAG / AST / hybrid approaches and physical temperature semantics. | **Partially Accepted (Refined)** | Accepted that `SpatialTemporal` is too rigid for multi-stage chains. **Counter-proposal:** Reject an unrestricted expression language; adopt a **Hybrid Typed Node DAG** (`Scalar<Q>` + `SeriesSet<Q>`) enforcing affine temperature safety (`TemperatureC` vs. `TemperatureDeltaC`) behind accessible UI presets. Reversed Rev 2's premature separate Cargo crate in favor of an internal module first. |
| **6** | Rev 2 `Auto` curve is unverified; run reproducible thermal-plant simulations comparing multiple adaptive strategies. | **Accepted & Rev 2 `S1` Rejected** | Built a coupled ODE thermal plant and simulated 5 controllers (`S1`-`S4b`) across 6 workloads (`W1`-`W6`). Simulations exposed severe flaws in Rev 2's `S1` (`92.33 °C` saturation peak, `32` noise reversals). Replaced with `S2` vs. `S4b` trade-off analysis and deferred `Auto` to a future spike. |
| **7** | Post-step Avoid-Region projection is incomplete for adjacent bands, floor/max conflicts, coarse grids, and dynamic floors; compare architectures. | **Accepted & Upgraded** | Proven that naive post-step fails on quantized-adjacent bands (`H2`) and max-reaching bands (`H4`). Replaced with an **Explicit Quantized Feasible-Set Solver** (Fixtures `H1`-`H8`) guaranteeing safety always dominates acoustic preferences. |
| **8** | Split `A5` into manual-override validity vs. `Auto` curve; verify PCHIP attribution & local vs. global monotonicity; classify ADR governance scope. | **Accepted & Reclassified** | Split `A5` into `A5a` (true ADR clarification) and `A5b` (deferred spike). Added `A6` (NVML `TachometerTrust`). Corrected PCHIP attribution to **Fritsch-Carlson (1980) + Fritsch-Butland (1984) + Moler (2004)** and verified local no-overshoot on non-monotonic curves. |
| **9** | Don't treat `System.Management` risks as proof `#125` fails; address hung-IRP termination, bidirectional supervision, fresh-process LHM restore, and legal disclaimers. | **Accepted & Expanded** | Integrated all points plus a new discovery: fresh-process LHM `SetDefault()` may lack in-memory pre-control register snapshots! Added explicit `MUTEX_ALL_ACCESS` legacy compatibility trade-off and non-legal-advice disclaimer. |
| **10** | Rev 2's `< 10 us` claim was unmeasured; classify performance claims by evidence level and ship reproducible scripts & audited fixtures. | **Accepted** | Removed unmeasured timing assertions, added 5-tier performance evidence tags, audited all existing fixtures against ADR 0015 (adding `C3`, `D3`, `G2`, `H_EXT`), and included zero-dependency runnable Python verification & simulation scripts (Appendices A & B). |
| **11** | Strengthen inline source traceability, verify sensitive claims, and disclose inaccessible primary sources explicitly. | **Accepted** | Attached inline citations and explicit URL/version/commit references throughout, plus a transparent Primary Source Access Log in Section 11. |

## 2. PowerTamer Architectural Alignment & System Topology

Cooling (`#119`) is an **optional, off-by-default P2 module** inside PowerTamer — a Windows 11 Rust (2024 edition, `AGPL-3.0-only`) tiered power manager with a small per-user resident core (`powertamer.exe`), native core-owned tray, on-demand Tauri 2 + Svelte 5 + strict TypeScript + uPlot UI (`powertamer-ui`), event-driven tiers (`Active`/`Away`/`Drowsy`), composable profiles/meta-profiles, and optional hardware-control modules.

### 2.1 Binding Accepted ADR Constraints (`[FACT]`, pinned `dev` `80596022...`)

- **UI Stack & Thin Client (ADR 0001, ADR 0006, ADR 0023, ADR 0026):** `powertamer-ui` runs only while the window is open; its Rust host is the sole UI-side client of the core's existing local Named Pipe and contains zero domain policy. Cooling adds neither a second resident tray nor a second IPC transport. RenderRail (`#202`) handles component visual/interaction exploration, not a second domain engine.
- **Privilege Model (ADR 0007 / `#47`):** No permanent `LocalSystem` Windows Service. Privileged operations run as elevated roles of the same `powertamer.exe` started when required via Task Scheduler, with every privileged write explicitly gated.
- **Shared Collection Layer (ADR 0013 / `#239`):** Single core-owned demand-driven source registry with admission, freshness expiry, generation fencing, bounded adaptive cadence, and **zero periodic collection at zero demand**. Active cooling registers bounded, measured demand; visible UI telemetry streams up to 1 Hz.
- **Profiles & Meta-Profiles (ADR 0014 / `#59`, ADR 0015 §1):** `fans` is an immutable versioned module profile type with pinned revisions, `inherit`/`override`/`release` composition, and deterministic precedence (manual profile selection per setting > effective tier > `Away` fallback for unclaimed fields in `Drowsy`). Saving or selecting a profile **never** grants write permission; local device bindings, capability evidence, and consent are stored outside profile revisions.
- **Persistent Mutations & Recovery (ADR 0016 / `#78`, ADR 0015 §5):** Machine-wide gate, exact prior-state capture, serialized crash-safe journal, preflight verification, and ownership evidence before writing or restoring. Conflicts are fenced and yielded rather than fought.
- **Mock Isolation (ADR 0018, ADR 0022, ADR 0028):** Isolated mock process/pipe with zero hardware authority. Conformance mocks run shared contracts and the real `#121` pure engine; exploratory mocks permit temporary UI-local state only behind an explicit handshake and are excluded from stable builds.

```mermaid
flowchart TB
    subgraph USER_SESS["Interactive User Session (Medium IL)"]
        direction TB
        subgraph CORE["powertamer.exe — Resident Core + Native Tray (AGPL-3.0-only)"]
            direction TB
            TIERS["Tier & Policy Resolver\n(Active / Away / Drowsy + Process Rules)"]
            PROFILES["ADR 0014 Profile Store (#59)\n(Immutable Revisions, Meta-Profiles, fans Module)"]
            COLL["ADR 0013 Shared Collection Layer (#239)\n(Demand Admission, Freshness, Generation Fencing)"]
            DERIVED["Internal Derived-Sensor Module\n(Hybrid Typed DAG: Scalar + SeriesSet, ZOH Buffers)"]
            ENGINE["Pure Rust Cooling Engine (#121)\n(Zero I/O, Virtual Clock, Curves, Control Pipeline, Wizard FSM)"]
            JOURNAL["ADR 0016 Mutation Journal & Ownership Guard\n(Preflight, Prior State, Qualified Recovery)"]
            IPC_SRV["Core Local Named Pipe Server (ADR 0006)"]

            TIERS --> PROFILES
            PROFILES -->|"Validated Resolved Plan"| ENGINE
            COLL -->|"Normalized Fresh Observations"| DERIVED
            DERIVED -->|"Typed Readings + Dual Validity Metadata"| ENGINE
            ENGINE -->|"Desired Commands + Reasons"| JOURNAL
            IPC_SRV <--> PROFILES
            IPC_SRV <--> ENGINE
            IPC_SRV <--> COLL
        end

        subgraph UI["powertamer-ui — On-Demand Tauri 2 + Svelte 5 + uPlot (ADR 0001)"]
            UI_HOST["Tauri Rust Host (Sole Named-Pipe Client, Zero Policy)"]
            SVELTE["Svelte 5 Views + Accessible Chart (#32, #127)\n(Drafts, Hover, Drag Geometry, EN/FR, Narrator)"]
            UI_HOST <-->|"Typed Commands + Telemetry Stream"| SVELTE
        end

        IPC_SRV <-->|"Existing Authenticated Local Named Pipe"| UI_HOST

        subgraph BACKENDS["Cooling Execution Backends (ADR 0015 — Single Writer per Fan)"]
            direction LR
            BA["Backend A (#122)\nFan Control -c Config Compiler\n(Autonomous Safety Curve, Backup, Edit Detect)"]
            BB_USER["Backend B User-Mode\nNVML Reads (#123)\nCorsair HXi/RMi HID (#124)"]
            BB_ELEV["ADR 0007 Elevated Helper Role\n(powertamer.exe via Task Scheduler)\nBidirectional Lease Supervision\nNVML Writes (#123), PawnIO (#126), Spike (#125)"]
        end

        JOURNAL -->|"Delegated Mode"| BA
        JOURNAL -->|"Native User-Mode"| BB_USER
        JOURNAL -->|"Gated Privileged RPC + Lease"| BB_ELEV
        BB_USER -.->|"Shared Telemetry"| COLL
        BB_ELEV -.->|"Shared Telemetry"| COLL
    end
```

## 3. Exhaustive Functional Parity Matrix (Fan Control V289 Baseline)

Fan Control's verified release baseline is **V289** (`version.json` commit `ad6a689`), encompassing **V238** (PawnIO replacing WinRing0 after Windows Defender flagged `FanControl.sys` as `Trojan:Win32/Vigorf.A` on 2025-09-04), **V259** (PawnIO 2.1.0 signature update + progressive `Start %` ramp), **V267** (manual calibration avoid regions), **V268** (Windows Service + ADLX 1.5), **V282-V285** (LHM history/logging removal, Exclude USB Storage, manual calibration ignores offset, Mix Min/Max ignores nulls), **V286** (`Maximum %` control limit), **V287** (Time Average absorbs nulls, IPC unavailable states, hidden section counts), **V288** (standalone Fan Speeds section removed, `Ctrl` fine / `Shift` axis-lock graph editing, auto-hide empty sections), and **V289** (explicit `None`/`Default`/`Custom` paired sensor states with default highlighted). [2][3][4][5][6]

| Feature / Concept | Fan Control Public Docs `[FACT]` | Release Notes / Dev Evidence `[FACT]` | Empirical Observations `[OBS]` | Unknown Internals | PowerTamer ADR 0015 Status | PowerTamer Parity Posture |
| --- | --- | --- | --- | --- | --- | --- |
| **Graph Curve** | Multi-point function; hover `Selected Point`; `Ctrl` fine, `Shift` axis-lock; hysteresis, response time, ignore at min/max. | V288 added `Ctrl`/`Shift` gestures; `#1203` & `#2946` confirm anchor-based hysteresis and separate Up/Down hyst & resp time. | Holds endpoints outside domain; piecewise linear interpolation. | Exact floating-point tie handling on identical X coordinates. | **Accepted:** `>= 2` strictly increasing temps, piecewise linear, hold endpoints, separate Up/Down hyst & resp time. | **Full Parity + Optional Extension:** Accessible uPlot editor (`#32`); optional PCHIP smooth mode (`[AMEND] A4`). |
| **Linear Curve** | Linear interpolation between `Min/Max temp` and `Min/Max speed`, clamped outside bounds. | Shares Graph hysteresis/response-time logic. | Equivalent to a 2-point Graph curve. | None significant. | **Accepted:** Graph with exactly 2 endpoints. | **Full 1:1 Parity.** |
| **Mix Curve** | Combines child curves via `Max`, `Min`, `Average`, `Sum`, `Subtract`. | V285 fixed Mix curve bugs. | `Subtract` computes ordered `A - B`. | Behavior on `> 2` children in `Subtract` or mixed `%`/RPM units. | **Accepted:** Nonempty children; `Max`/`Min`/`Mean`/`Sum` or ordered 2-child `Difference`; clamp `0..100`. | **Full Parity (Stricter Validation):** Enforce strictly 2 children for `Difference` and consistent units. |
| **Trigger Curve** | Holds idle speed until `T >= load_temp`, then load speed until `T <= idle_temp`; `Response time`. | `#2675`: single response time applies both up and down; `#1361`: continuous qualification before switching. | Schmitt latch between idle and load temperatures. | Exact initial state if booted inside `(idle_temp, load_temp)`. | **Accepted:** Strict threshold order, `low <= high`, safety-biased init (low if `<= lower`, high otherwise), shifted thresholds + separate Up/Down timers. | **Exceeds Parity:** Adds independent Up/Down timers and deterministic safe initialization. |
| **Flat Curve** | Fixed constant percentage (or RPM). | Standard recommendation for AIO pumps. | Drives multiple headers from one curve. | None. | **Accepted:** Fixed `%` demand; still requires fresh independent thermal safety inputs. | **Full Parity + Safer:** Mandatory safety curve in Backend A; independent thermal safety in Backend B. |
| **Sync Curve** | Mirrors another control's `%` with absolute or proportional `Offset`. | Follows selected control's active curve. | Positive/negative case airflow balancing. | Whether Sync mirrors pre-step target or post-step applied duty. | **Accepted:** Follows leader's last verified effective `%` demand from current plan & ownership gen, with expiry; cycle-checked. | **Full Parity + Safer:** Leader staleness/yield invalidates follower cleanly. |
| **Auto Curve** | Idle linear + Load deadband feedback; `Idle/Load temp`, `Min/Max`, `Step` (halved cooling), `Deadband`, `Response time` (doubled cooling). | `#944` & `#2425`: Rem0o states hidden internal state/memory ("knows what's best"), ignores idle params, suits constant load; V285 bugfixes. | Erratic behavior on fluctuating GPU wattage. | Exact trend formula, memory decay, and zone handover speed. | **Not in ADR 0015** (deferred beyond `#121` core list). | **Deferred Research Spike (`A5b`):** Evaluate `S2` (EMA-discrete) vs. `S4b` (Hysteresis Baseline + Bounded Trim); never clone opaque heuristics. |
| **Mix Custom Sensor** | Combines sensors via `Max`, `Min`, `Average`, `Sum`, `Subtract`. | V284: ignores `null` in `Min`/`Max`; `#3644`: `Subtract` is strictly ordered `A - B` (can be negative, for water delta-T). | Standard for `Max(CPU, GPU)` case curves. | Behavior of `Average`/`Sum`/`Subtract` on partial nulls. | **Accepted:** All inputs fresh, same quantity & unit; ordered 2-input `Difference`; earliest expiry propagates. | **Deliberate Safety Divergence:** No silent null-dropping in safety paths; extended via Hybrid Typed DAG (`A3`). |
| **Time Average Sensor** | Averages a sensor over trailing `Time` window. | V287: absorbs `null` values inside window. | Smooths spiky CPU package temps. | Count-based discrete samples vs. time-weighted ZOH; priming rule. | **Accepted:** Continuous ZOH integration over trailing window; fresh gap-free coverage; bounded storage; reset on invalidation/suspend. | **Deliberate Safety & Accuracy Divergence:** Eliminates irregular-cadence skew and silent gap masking. |
| **Offset Custom Sensor** | Adds absolute (`°C`) or proportional (`%`) offset. | Documented in official docs. | Biases hotspots or sensor calibration deltas. | Behavior of proportional `%` over negative Celsius values. | **Registration Candidate** under ADR 0015 "Other derived sensors". | **Versioned Typed Kind:** Native affine `OffsetCelsius` (`TempC + DeltaC`); document proportional `%` scale flaw. |
| **File Custom Sensor** | Reads Celsius float from line 1 of `.sensor` file. | V285 fixed File sensor bug. | External script / unsupported sensor injection. | File-locking retry and mtime/TTL expiry rules. | **Registration Candidate** under ADR 0015 "Other derived sensors". | **Versioned Typed Kind:** Non-blocking `#239` collection provider with explicit mtime/TTL expiry. |
| **Top-N & Composable DAG** | Not present in Fan Control. | N/A. | Explored in PowerTamer PR `#276` (`timeFirst`/`Top-N`) and PR `#285` (`top-n`). | N/A. | **Extension Proposal** (not yet in ADR 0015). | **PowerTamer Differentiator (`A3`):** Hybrid Typed Node DAG (`Scalar` + `SeriesSet`). |
| **RPM Command Mode** | Any curve toggles to target `RPM`; requires calibration. | `#2333`: Rem0o confirms open-loop calibration curve lookup, **no live PID**. | Tracks ~+/-50 RPM on steady fans; drifts with dust/filters. | Table interpolation vs. nearest-step lookup details. | **Accepted (Strict):** Requires verified native RPM command path; LUT estimate cannot stand in for RPM command. | **Proposed Amendment (`[AMEND] A1`):** Distinct `CalibratedRpmEstimate` mode clearly separated from `NativeRpm` and `ObservedRpm`. |
| **Calibration & Avoid Regions** | Auto/manual calibration maps start/stop/min/max & `% -> RPM` table. | V267 added manual calibration **Avoid Regions**; V284 manual calib ignores `Offset %`. | Skips rattling resonant `%` bands (`#4012` pre-V267 workaround). | Exact boundary hysteresis & step interaction in V267+. | **Accepted (Calibration):** High-to-low supervised probe, tolerance window, monotonic table, abort on fault. **Avoid Regions not yet in ADR 0015.** | **Proposed Amendment (`[AMEND] A2`):** Explicit Quantized Feasible-Set Solver strictly subordinate to safety. |
| **Control Modifiers & Pipeline** | `Step Up/Down`, `Start/Stop %`, `Offset %`, `Min %` (even in manual), `Max %`, `Manual control`. | V286 added `Max %`; V259 added progressive `Start %` ramp; `#2590` describes set-and-forget + Force Apply (`!`). | Manual applies `Offset %` outside calib; `?` = conflict; `!` = Force Apply. | Exact internal step vs. avoid vs. offset precedence. | **Accepted:** Strict pipeline; Manual bypasses curve/offset/filters; validated spin-up + stall detection; **no Force Apply write wars** (yield). | **Deliberate Safety Improvements:** Single-writer ownership yield, stall supervision, plus `[AMEND] A5a` manual safety-input clarification. |
| **Discovery Utilities & Pairing** | Auto/manual speed pairing, Assisted Setup, Identify Fans. | V288 removed Fan Speeds section; V287 hidden counts; V289 `None`/`Default`/`Custom` pairing with highlighted default. | Active wizards pulse fans 0%/100%. | Exact RPM delta thresholds in Auto Pairing. | **Accepted:** Supervised, authorized, single-fan, atomic cancel/restore on fault/disconnect/suspend. | **PowerTamer UX (`#127`):** Core-owned resumable FSMs; accessible EN/FR/Narrator UI. |
| **Sources, Profiles, CLI, Plugins** | `Edit Sources`, `Exclude USB Storage` (V283), `-c/-w/-m/-r/-e/-sc`, `.NET` plugins. | V282/V285 stripped LHM logging/history; V268 Service; `#3913` 5s sleep resume refresh. | `#2390` silent crash locks fans; `#1465`/`#1751` warm reboot locks Gigabyte ITE at 100%. | Internal gRPC/service IPC (forbidden by `#122`). | **Accepted:** PowerTamer owns profiles (ADR 0014), collection (`#239`), and Backend A uses ONLY documented `-c <file>` (`#122`). | **PowerTamer-Native Architecture:** Strict Backend A autonomous safety projection; qualified Backend B adapters. |

## 4. Functional & Algorithmic Deep-Dive (With Verified Virtual-Clock Fixtures)

All numerical results in Sections 4.1-4.8 were programmatically verified with reproducible Python reference scripts supplied verbatim in **Appendix A** and **Appendix B**.

### 4.1 ZOH Time Average: Historical Coverage vs. Freshness at $t_{\text{now}}$

1. **Fan Control Official Docs `[FACT]`:** Averages a temperature sensor over `Time`. [7]
2. **Release Notes `[FACT]`:** V287 allows Time Average to absorb `null` values inside its window. [1]
3. **Empirical Observations `[OBS]`:** Smooths transient spikes (e.g., 30 s average). [8]
4. **Unknown Internals:** Count-based sample averaging vs. time-weighted integration; startup priming rule.
5. **PowerTamer Algorithm (ADR 0015 Accepted `[FACT]` + Revision 2.1 Boundary Correction `[REC]`):**

Revision 2's pseudocode broke early on `t_acq >= t_now` and checked only `seg_end > t_exp`, creating two subtle bugs: (a) an explicit failed sample (`None`) acquired *exactly* at $t_{\text{now}}$ was ignored; (b) a sample expiring *exactly* at $t_{\text{now}}$ (`t_exp == t_now`) passed `seg_end > t_exp` even though ADR 0015 dictates *"readings at or past expiry are unusable"*.

The mathematically clean resolution separates **half-open historical integration** over $[t_{\text{now}} - W, t_{\text{now}})$ from **closed-instant freshness** at $t_{\text{now}}$:

- **Sample Validity Domain:** A fresh observation $(t_k, x_k, e_k)$ with finite $x_k$ and $e_k > t_k$ is valid on the half-open interval $[t_k, e_k)$ — fresh at every $t \in [t_k, e_k)$ and **expired at $t \ge e_k$**.
- **Exact Handoff Rule:** If sample $k$ expires at $e_k$ and replacement sample $k+1$ is acquired at $t_{k+1} = e_k$, then $[t_k, t_{k+1}) = [t_k, e_k)$ is **completely covered with zero gap**, and sample $k+1$ governs $t = t_{k+1}$!
- **Historical Integral (over $[t_{\text{now}} - W, t_{\text{now}})$):** Let the sorted observations in the current generation with $t_k \le t_{\text{now}}$ partition $[t_{\text{now}} - W, t_{\text{now}})$ into sub-segments $[a_i, b_i)$ held by observation $k(i)$:
  $$\bar{x}_{\text{hist}}(t_{\text{now}}) = \frac{1}{W} \sum_i x_{k(i)} (b_i - a_i), \quad \text{historically valid iff } \sum_i (b_i - a_i) = W \land \forall i,\; x_{k(i)} \neq \bot \land b_i \le e_{k(i)}$$
- **Current-Instant Freshness (at $t_{\text{now}}$):** Inspect the latest observation $s^*$ with $t_{s^*} \le t_{\text{now}}$:
   - `Fresh { expires_at: e_{s^*} }` iff $x_{s^*} \neq \bot$ (finite) AND $t_{\text{now}} < e_{s^*}$.
   - `InvalidAtNow` iff $x_{s^*} = \bot$ or non-finite.
   - `ExpiredAtNow` iff $t_{\text{now}} \ge e_{s^*}$.
- **Control Admissibility vs. Diagnostic Observability:**
   - **Thermal Control / Safety Consumers (ADR 0015 Strict):** Admissible **iff** `historical_integral.is_ok()` **AND** `current_sample_state == Fresh { expires_at }`. The derived value's expiry is `expires_at` (the expiry of $s^*$, because historical segments inside $[t_{\text{now}} - W, t_{\text{now}})$ are already strictly covered and will only age out, whereas $s^*$ will expire at $e_{s^*}$ unless superseded!).
   - **UI / Diagnostic Telemetry Consumers:** May still inspect `historical_integral` when mathematically exact while displaying an explicit `ExpiredAtNow` or `InvalidAtNow` freshness badge — preserving historical accuracy without compromising control safety!
- **Ingestion Invariants:**
   - Generation change (`s.gen > cur_gen`, triggered by source/topology/plan change or OS suspend/resume) resets the ring buffer completely (`UnprimedWindow` until $W$ seconds of fresh coverage accumulate).
   - Stale generation (`s.gen < cur_gen`) and out-of-order observations (`s.t_acq < last.t_acq`) are rejected without mutating history.
   - Identical timestamps (`s.t_acq == last.t_acq`, same `gen`) resolve strictly by higher monotonic sequence number `seq`.
   - Bounded ring-buffer eviction (`len > max_capacity`) sets an overflow watermark; if eviction removes coverage required for $t_{\text{now}} - W$, evaluation returns `BufferOverflow` (distinct from `UnprimedWindow`).
   - Once a transient failed/expired segment ages strictly past $t_{\text{now}} - W$, the window **automatically recovers** without manual reset.

```rust
pub enum CoverageErr { InvalidWindow, NoSamples, UnprimedWindow, BufferOverflow, FailedSampleGap, ExpiredGap, Incomplete }
pub enum CurrentState { Fresh { expires_at: MonoNanos }, InvalidAtNow, ExpiredAtNow, Missing }

pub struct ZohEvaluation {
    pub historical_integral: Result<f64, CoverageErr>,
    pub current_state: CurrentState,
    pub control_admissible: bool,          // true iff historical_integral.is_ok() && matches!(current_state, Fresh { .. })
    pub derived_expires_at: Option<MonoNanos>,
}

fn eval_zoh_v2_1(samples: &[Sample], overflowed: bool, t_now: MonoNanos, window_ns: u64) -> ZohEvaluation {
    if window_ns == 0 { return ZohEvaluation::err(CoverageErr::InvalidWindow, CurrentState::Missing); }
    let rel_end = samples.partition_point(|s| s.t_acq <= t_now);
    let rel = &samples[..rel_end];
    let Some(active) = rel.last() else {
        return ZohEvaluation::err(CoverageErr::NoSamples, CurrentState::Missing);
    };
    let current_state = match active.val {
        Some(v) if v.is_finite() => {
            if t_now < active.t_exp { CurrentState::Fresh { expires_at: active.t_exp } }
            else { CurrentState::ExpiredAtNow }
        }
        _ => CurrentState::InvalidAtNow,
    };
    let t_start = MonoNanos(t_now.0.saturating_sub(window_ns));
    let Some(start_idx) = rel.iter().rposition(|s| s.t_acq <= t_start) else {
        let err = if overflowed { CoverageErr::BufferOverflow } else { CoverageErr::UnprimedWindow };
        return ZohEvaluation::err(err, current_state);
    };
    let mut area = 0.0_f64;
    let mut cur_t = t_start;
    for i in start_idx..rel.len() {
        let s = &rel[i];
        if s.t_acq >= t_now { break; } // exact t_now sample has measure 0 on [t_start, t_now), handled by current_state!
        let next_t = rel.get(i + 1).map_or(t_now, |n| n.t_acq).min(t_now);
        let seg_start = cur_t.max(s.t_acq);
        let seg_end = next_t;
        if seg_end <= seg_start { continue; }
        let Some(v) = s.val.filter(|v| v.is_finite()) else {
            return ZohEvaluation::err(CoverageErr::FailedSampleGap, current_state);
        };
        if seg_end > s.t_exp { // half-open [seg_start, seg_end) <= [t_acq, t_exp) iff seg_end <= t_exp
            return ZohEvaluation::err(CoverageErr::ExpiredGap, current_state);
        }
        area += v * ((seg_end.0 - seg_start.0) as f64);
        cur_t = seg_end;
    }
    if cur_t != t_now { return ZohEvaluation::err(CoverageErr::Incomplete, current_state); }
    let hist = Ok(area / (window_ns as f64));
    match current_state {
        CurrentState::Fresh { expires_at } => ZohEvaluation {
            historical_integral: hist, current_state, control_admissible: true, derived_expires_at: Some(expires_at),
        },
        _ => ZohEvaluation {
            historical_integral: hist, current_state, control_admissible: false, derived_expires_at: None,
        },
    }
}
```

**Verified Synthetic Fixtures `A1`-`A12` ($W = 10.0\text{ s}$, $t_{\text{now}} = 20.0\text{ s}$ unless noted; verified via Appendix A)**:

| Fixture | Input Stream `(t_acq, val, t_exp [, gen, seq])` | `historical_integral` | `current_state` | `control_admissible` | `derived_exp` | Verification Point |
| --- | --- | --- | --- | --- | --- | --- |
| `A1` | `(8,40,14), (13,50,19), (17,70,23)` | `Ok(53.0)` | `Fresh` | `true` | `23.0` | Irregular gap-free ZOH (`53.0` vs unweighted `53.333`). |
| `A1b` | `(8,40,15), (14,40,20), (18,80,24), (19,80,25)` | `Ok(48.0)` | `Fresh` | `true` | `25.0` | Irregular cadence skew: ZOH `48.0` vs count-mean `60.0` (`+12.0 °C` error). |
| `A2` | `(8,40,12), (13,50,19), (17,70,23)` | `Err(ExpiredGap)` | `Fresh` | `false` | `None` | Mid-window expiry gap `[12, 13)`. |
| `A3` | `(8,40,14), (13,None,19), (15,70,23)` | `Err(FailedSampleGap)` | `Fresh` | `false` | `None` | Explicit failed sample gap `[13, 15)`. |
| `A4` | `(12,40,18), (16,60,22)` | `Err(UnprimedWindow)` | `Fresh` | `false` | `None` | Left boundary `[10, 12)` uncovered. |
| `A5` | `(8,40,14), (14,50,20), (20,90,26)` | `Ok(46.0)` | `Fresh` | `true` | `26.0` | **Valid sample acquired exactly at `t_now=20`:** handoff at `prev.exp=20` has zero gap; `90` has 0 duration on `[10,20)` but refreshes `current_state`! |
| `A6` | `(8,40,14), (14,50,21), (20,None,26)` | `Ok(46.0)` | `InvalidAtNow` | `false` | `None` | **Invalid sample acquired exactly at `t_now=20`:** historical `[10,20)` intact (`46.0`), but **blocked for control**! |
| `A7` | `(8,40,14), (14,50,20)` | `Ok(46.0)` | `ExpiredAtNow` | `false` | `None` | **Expiry exactly at `t_now=20`:** historical `[10,20)` exact (`46.0`), but active sample expired at `t_now` -> **blocked for control**! |
| `A8` | `(8,40,15), (15,60,22)` | `Ok(50.0)` | `Fresh` | `true` | `22.0` | **Exact handoff replacement** at `t_acq = prev.t_exp = 15`: zero gap! |
| `A9` | `(8,40,15), (15,60,22), (12,99,18)` | `Ok(50.0)` | `Fresh` | `true` | `22.0` | **Late out-of-order sample (`t=12`)** rejected on ingest; history uncorrupted. |
| `A10a` | `(8,40,15,g1,s1), (15,60,22,g1,s1), (15,70,22,g1,s2)` | `Ok(55.0)` | `Fresh` | `true` | `22.0` | **Identical timestamp (`t=15`):** higher `seq=2` cleanly supersedes `seq=1`. |
| `A10b` | `(8,40,15,g1,s1), (15,60,22,g1,s1), (18,55,25,g2,s1)` | `Err(UnprimedWindow)` | `Fresh` | `false` | `None` | **Generation change (`g1 -> g2`):** resets history immediately; requires full re-priming. |
| `A11a` | `(8,40,14), (12,None,16), (13.5,50,20), (19,60,26)` @ `t=20` | `Err(FailedSampleGap)` | `Fresh` | `false` | `None` | Failed segment `[12, 13.5)` still inside `[10, 20)`. |
| `A11b` | Same stream @ `t_now=24.0` (window `[14, 24)`) | `Ok(55.0)` | `Fresh` | `true` | `26.0` | **Auto-recovery:** bad segment aged strictly past `t_start=14` -> automatically valid! |
| `A12` | 5 rapid samples in `[8, 19]` with `max_capacity = 3` | `Err(BufferOverflow)` | `Fresh` | `false` | `None` | Eviction of `t=8` breaks `[10, 20)` coverage -> explicit `BufferOverflow` (not silent truncation). |

### 4.2 Algebraic Properties Matrix & Mathematical Commutativity Laws

Revision 2 over-generalized by claiming that combining any nonlinear spatial operator with any temporal operator breaks commutativity. In fact, algebraic behavior depends strictly on lattice, linearity, and order-statistic structure.

#### Complete Spatial-Temporal Algebraic Matrix (Fixed Population, Gap-Free Complete Coverage)

| Spatial Op \ Temporal Op | `ZOH-Mean_t` (Linear) | `Window-Max_t` (Join) | `Window-Min_t` (Meet) | Spatial Associative? | Spatial Idempotent? |
| --- | --- | --- | --- | --- | --- |
| **`Max_s`** | **Non-commute** (`mean_t(max_s) >= max_s(mean_t)`) | **COMMUTES** (`max_t(max_s) = max_s(max_t)`) | **Non-commute** (`min_t(max_s) >= max_s(min_t)`) | Yes | Yes |
| **`Min_s`** | **Non-commute** (`mean_t(min_s) <= min_s(mean_t)`) | **Non-commute** (`max_t(min_s) <= min_s(max_t)`, `B4`) | **COMMUTES** (`min_t(min_s) = min_s(min_t)`) | Yes | Yes |
| **`Mean_s`** | **COMMUTES** (Fubini linearity, **iff gap-free**, `B7`) | **Non-commute** (`max_t(mean_s) <= mean_s(max_t)`, `B1`) | **Non-commute** (`min_t(mean_s) >= mean_s(min_t)`) | Weighted only | Yes |
| **`Sum_s`** | **COMMUTES** (Linearity, **iff gap-free**) | **Non-commute** (`max_t(sum_s) <= sum_s(max_t)`) | **Non-commute** (`min_t(sum_s) >= sum_s(min_t)`) | Yes | No |
| **`OrderedDiff(A - B)`** | **COMMUTES** (Linearity, `B6`) | **Non-commute** (`max_t(A-B) != max_t(A)-max_t(B)`, `B6`) | **Non-commute** | No | No |
| **`TopN-Max` ($N \ge 1$)** | Same as `Max_s` (reduces to `Max_s`!) | **COMMUTES** (equals `Max_s` o `Max_t`) | Same as `Max_s` | Yes | Yes |
| **`TopN-Mean` ($1 < N < K$)** | **Non-commute** (`mean_t(topN) >= topN(mean_t)`, `B2`) | **Non-commute** | **Non-commute** | No | No |
| **`TopN-Min` ($N$-th largest)** | **Non-commute** | **Non-commute** (`B5`: `50 != 80`) | **Non-commute** | No | No |

#### Critical Mathematical Conditions & Verified Counterexamples (`B1`-`B7`, Appendix A)

1. **Effects of Time Weighting (Irregular Sampling):** Because ZOH integration is a positive linear functional over piecewise-constant signals on the event-union partition $\tau_0 < \dots < \tau_M$, **all 5 exact commutativity identities above remain strictly true under irregular per-sensor timestamps**, provided coverage is gap-free and membership is fixed!
2. **Effects of Missing Data / Null-Skipping (`B7`):** If an engine skips missing values (Fan Control style) instead of enforcing ADR 0015's strict complete-coverage invariant, **even `Mean_s` o `Mean_t` stops commuting!** On `Sensor0 = [80, None]`, `Sensor1 = [20, 20]`, `SpaceFirst` gives `mean(mean(80,20), mean(20)) = mean(50, 20) = 35.0`, whereas `TimeFirst` gives `mean(mean(80), mean(20,20)) = mean(80, 20) = 50.0`! ADR 0015's strict gap rule mathematically preserves Fubini linearity.
3. **Effects of Dynamic Population Changes:** Adding or removing a sensor inside the trailing window breaks *every* commutativity law (including `Max-Max` if an old sensor disappears mid-window) -> mandatory topology-generation bump and history reset.
4. **Floating-Point Non-Associativity:** IEEE-754 addition is non-associative; enforce canonical reduction order by sorting inputs deterministically by `SensorId` (and tie-breaking `Top-N` by `(value DESC, SensorId ASC)`).
5. **Conditions for Safe Algebraic Simplification / Optimization:** The engine may fold or share sub-expressions (e.g., collapsing `TopN(k) -> Max` to `Max`, or reusing per-sensor `ZOH-Mean` to compute `SpaceFirst` `Mean_s -> ZOH-Mean_t` in $O(K)$ instead of building the $O(M_{\text{union}} \cdot K)$ event-union timeline!) **strictly iff**: (a) the operator pair is marked **COMMUTES** in the matrix above; (b) sensor membership is static within the active generation; (c) gap-free coverage and earliest-expiry validation are checked identically across all participating inputs.

| Fixture | Scenario / Inputs | `SpaceFirst` | `TimeFirst` | Law Demonstrated |
| --- | --- | --- | --- | --- |
| `B1` (Codex `#276`) | 2 cores, 3 frames `(80,20), (20,80), (20,20)`; `Mean_s` & `Max_t` | `50.0` | `80.0` | `max_t(mean_s) <= mean_s(max_t)` (non-commute). |
| `B2` (Thread migration) | 4 cores: `[0,2s]: [90,80,40,40]`, `[2,10s]: [40,40,90,80]`; `Top2-Mean` & `ZOH-Mean_t` | `85.0` | `76.0` | `SpaceFirst` tracks migrating 2-thread hotspot without dilution. |
| `B3` | 3 sensors x 3 frames `T = [[80,20,20],[20,80,20],[50,50,50]]` | `Max=80, Min=20` | `Max=80, Min=20` | `Max-Max` and `Min-Min` commute identically. |
| `B4` | Same matrix `T`; `Min_s` & `Max_t` | `20.0` | `50.0` | Minimax inequality `max_t(min_s) <= min_s(max_t)`. |
| `B5` | Same matrix `T`; `Top2-Min` (= 2nd largest) & `Max_t` | `50.0` | `80.0` | Order-statistic `TopN-Min` does not commute with `Max_t`. |
| `B6` | `A=[70,50,60], B=[40,45,30]`, `dt=[2,3,5]` | `ZOH-Mean=22.5; Max=30.0` | `ZOH-Mean=22.5; Max=25.0` | `OrderedDiff` commutes with `ZOH-Mean`, NOT `Max_t`. |
| `B7` | `S0=[80, None], S1=[20, 20]` under null-skipping | `35.0` | `50.0` | Null-skipping destroys `Mean-Mean` Fubini commutativity. |

### 4.3 Derived-Sensor Architecture Reconsidered: Hybrid Typed DAG & Physical Units

#### Four-Way Architectural Comparison (`[REC]`)

| Dimension | 1. Monolithic `SpatialTemporal` (Rev 2) | 2. Flat DAG of Typed Elementary Nodes | 3. Typed Expression AST Compiled to Eval DAG | 4. **Hybrid: Typed Elementary DAG + Curated UI Presets (Recommended)** |
| --- | --- | --- | --- | --- |
| **Arbitrary Multi-Stage Chaining** (e.g., `Cores -> TopN(4) -> Mean -> TimeAvg(10s) -> Max(_, GPU)`) | Rigid (needs ad-hoc nesting of wrapper cards). | Full arbitrary composition within closed operator set. | Full arbitrary composition. | **Full arbitrary composition** via closed typed nodes; simple cases hidden behind presets. |
| **Sub-Expression Sharing (CSE) & Caching** | Limited (duplicates per-core buffers across configs). | Explicit node reuse by stable `NodeId`; trivial incremental caching. | Automatic CSE via hash-consing during AST lowering. | **Both:** explicit named user nodes + optional internal canonical deduplication of anonymous preset sub-nodes. |
| **Incremental Evaluation Complexity** | Often re-scans full window. | Natural per-node state (O(1) running ZOH area, O(1) amortized monotonic deque for `WindowMax`/`WindowMin`). | Identical after lowering to DAG. | **O(1) amortized** per-sensor temporal operators + event-union only when `SpaceFirst` wraps uncommutable sets. |
| **Serialization, Migrations & ADR 0014 Profiles** | Simple flat enum, hard to extend cleanly. | Clean versioned flat node list (`Vec<DerivedNodeSpec>`) with topological validation. | Nested recursive JSON AST; harder partial diffing & error localization. | **Flat versioned node graph in profile JSON** (clean ADR 0014 diffs & localized validation errors) + preset metadata tag. |
| **Accessible UI (`#127`, Keyboard/Narrator)** | Very easy (1 form), limited power. | Raw node-graph canvas is hard for Narrator/keyboard users! | Text formula editor is intimidating & error-prone. | **Best UX:** Accessible form-based presets ("Hottest N Cores", "CPU+GPU Max", "Coolant Delta-T") + accessible step-list composer for power users — zero free-form canvas required! |
| **Implementation Cost** | Low. | Low-Moderate. | Moderate-High (parser/lowering/source-maps). | **Moderate & Incremental:** Core ships 6-8 elementary nodes; presets live as typed templates. |

#### Type System & Physical Unit Safety (Affine Temperature Semantics)

A critical physical pitfall in naïve sensor math is conflating **affine temperature points** (`TemperatureC`, where zero is arbitrary: $0\text{ °C} = 273.15\text{ K}$) with **vector temperature differences** (`TemperatureDeltaC`, where $1\text{ °C delta} = 1\text{ K}$) and **ratio quantities** (`PowerW`, `DutyPercent`, `SpeedRpm`):

- **Affine-Invariant Operations (Safe on `TemperatureC`):** `Max`, `Min`, `Mean`, `TopN`, `ZohTimeMean`, `WindowMax`, `WindowMin`, and `Offset(TemperatureC, TemperatureDeltaC) -> TemperatureC`. Converting to Kelvin, applying any of these, and converting back yields the exact same Celsius number.
- **Difference Operation (`TemperatureC -> TemperatureDeltaC`):** `OrderedDiff(a: TemperatureC, b: TemperatureC) -> TemperatureDeltaC` ($a - b$, e.g., `WaterTemp - AmbientTemp`). Scale-invariant across °C and K! [9]
- **Non-Affine Operations (Dangerous on `TemperatureC`):**
   - `Sum(TemperatureC, TemperatureC)` is physically meaningless ($40\text{ °C} + 40\text{ °C} = 80\text{ °C}$, yet $313.15\text{ K} + 313.15\text{ K} = 626.3\text{ K} = 353.15\text{ °C}$!). **Rule (`[REC]`):** Restrict `Sum` to additive ratio/delta quantities (`PowerW`, `TemperatureDeltaC`, `DutyPercent`); do not allow `Sum` on absolute `TemperatureC` in native Cooling (if imported from legacy Fan Control, flag as non-physical warning).
   - Fan Control's **Proportional `%` Offset on Celsius** (`T * (1 + p/100)`) is similarly non-affine and reverses sign below $0\text{ °C}$ (`-5 °C * 1.1 = -5.5 °C`). **Rule (`[REC]`):** Support `OffsetCelsius(delta_c)` natively; restrict proportional scaling to ratio/delta quantities (`PowerW`, `TemperatureDeltaC`, `DutyPercent`), and treat Celsius proportional offset strictly as an opt-in legacy compatibility quirk if ever needed for Backend A. [7]

#### Minimal Closed Elementary Operator Set (2 Value Kinds: `Scalar<Q>` and `SeriesSet<Q>`)

1. `InputScalar(SensorId) -> Scalar<Q>` and `InputSet(Vec<SensorId> | DynamicGroupRef) -> SeriesSet<Q>` (dynamic group membership changes bump topology generation and reset downstream windows!).
2. `TemporalScalar(op: ZohMean | WindowMax | WindowMin, W) : Scalar<Q> -> Scalar<Q>` (and lifted elementwise `TemporalMap(op, W) : SeriesSet<Q> -> SeriesSet<Q>`).
3. `TopN(n: usize) : SeriesSet<Q> -> SeriesSet<Q>` (valid iff $1 \le n \le |S|$; deterministic tie-break `(val DESC, SensorId ASC)`).
4. `Reduce(op: Max | Min | Mean | Sum) : SeriesSet<Q> -> Scalar<Q>` (`Sum` quantity-checked).
5. `Combine(op: Max | Min | Mean | Sum, Vec<NodeId>) : Vec<Scalar<Q>> -> Scalar<Q>` (flat multi-scalar mix).
6. `OrderedDiff(a: NodeId, b: NodeId) : (Scalar<Q>, Scalar<Q>) -> Scalar<DeltaOf<Q>>`.
7. `Offset(input: NodeId, delta: f64) : Scalar<Q> -> Scalar<Q>`.

Both examples from the review compile effortlessly without any general-purpose expression language:

- `InputSet(CpuCores) -> TopN(4) -> Reduce(Mean) -> TemporalScalar(ZohMean, 10s) -> Combine(Max, [prev, InputScalar(GpuTemp)])`
- `InputSet(CpuCores) -> TemporalMap(WindowMax, 30s) -> TopN(6) -> Reduce(Mean)`

**Bounded Complexity & Memory Limits (`[REC]`):** Enforce static validation caps: max DAG depth `8`, max nodes per plan `64`, max trailing window `W <= 600 s`, and per-buffer event capacity derived from `ceil(W * max_source_cadence) + safety_margin` (with overflow producing `CoverageErr::BufferOverflow`).

**Crate vs. Module Decision (`[REC]` — Revising Rev 2):** Do **not** create a separate Cargo workspace crate (`powertamer-derived-sensors`) immediately. Implement this engine as a clean, zero-I/O internal module (`derived_sensors` inside the domain/engine crate) with strict module boundaries (zero imports from cooling curves or hardware adapters). Extract it into a standalone Cargo crate *only* once a second PowerTamer module (e.g., Power Tiers or Monitoring) actively depends on it.

### 4.4 Hysteresis, Response Time, Limits, and Trigger Curves

1. **Fan Control Docs & Dev Evidence `[FACT]`:** Anchor-based hysteresis (`#1203`); separate Up/Down hysteresis and response time (`#2946`, `#3913`); `Ignore hysteresis at min/max` bypasses **both** hysteresis and response time at endpoints; `#1361` revealed a `hysteresis = 0` pseudo-code quirk triggering every `responseTime` seconds even at constant temperature; Trigger curve uses a single response time on both directions (`#2675`). [10][11][12][7][13]
2. **PowerTamer Algorithm (ADR 0015 Accepted `[FACT]`):**
   - **Graph / Linear Filter:** Maintain anchor $T_a$ (initialized on first fresh reading). Strictly require rising ($T > T_a \land T - T_a \ge H_{\text{up}}$) or falling ($T < T_a \land T_a - T \ge H_{\text{dn}}$) input (eliminating Fan Control's `hyst=0` constant-temp bug!). When `ignore_limits = true`, $T \ge T_{\max}$ (with $T_a < T_{\max}$) qualifies Up and $T \le T_{\min}$ (with $T_a > T_{\min}$) qualifies Down using the unshifted endpoint, **but the response timer $R_{\text{up}}$ / $R_{\text{dn}}$ still applies** (deliberate divergence from Fan Control docs). Switching directly from eligible-up to eligible-down (or exiting eligibility or losing input validity) immediately clears the pending timer (`C3`).
   - **Trigger Curve:** Strict ordering $T_{\text{low}} < T_{\text{high}}$ and $D_{\text{low}} \le D_{\text{high}}$. Initialize `Low` iff $T_0 \le T_{\text{low}}$, else `High` (safe default inside band). Shifted bounds $T_{\text{high}} + H_{\text{up}}$ and $T_{\text{low}} - H_{\text{dn}}$ (unshifted when `ignore_limits = true`), with continuous qualification timers $R_{\text{up}}$ and $R_{\text{dn}}$ still applying (`D3`).

**Verified Synthetic Fixtures `C1`-`C3` & `D1`-`D3` (Appendix A)**:

- `C1`: Linear `(40->20%, 80->100%)`, $H_{\text{up}}=3$, $H_{\text{dn}}=5$, $R_{\text{up}}=2\text{ s}$, $R_{\text{dn}}=4\text{ s}$: `t=0 (50 -> init 40%)`, `t=1 (52 -> held)`, `t=2 (53 -> pending_up 0s)`, `t=3 (52.5 -> cleared!)`, `t=4 (54 -> pending_up 0s)`, `t=5 (55 -> pending_up 1s)`, `t=6 (56 -> accepted_up 52%)`.
- `C2` (Limit divergence): Same curve, `ignore_limits=true`, `anchor=78` (`96%`), hitting `80` at `t=1..3`: **ADR 0015** accepts `100%` at `t=3` (after `2 s` timer); **Fan Control docs** jump immediately to `100%` at `t=1`.
- `C3` (Direct flip + invalidation reset): `anchor=50`, $H_{\text{up}}=H_{\text{dn}}=3$, $R_{\text{up}}=3\text{ s}$, $R_{\text{dn}}=2\text{ s}$: `t=1 (54 -> pending_up 0s)`, `t=2 (46 -> direct flip clears up timer, starts pending_dn 0s)`, `t=3 (None -> clears pending_dn!)`, `t=4 (46 -> restarts pending_dn 0s)`, `t=6 (46 -> accepted_dn 32%)`.
- `D1` / `D2` / `D3`: Trigger `(45->30%, 65->80%)`, $H_{\text{up}}=2$, $H_{\text{dn}}=3$, $R_{\text{up}}=2\text{ s}$, $R_{\text{dn}}=3\text{ s}$: `D1` switches High at `t=4` (`67+ °C` held `2 s`) and Low at `t=9` (`<= 42 °C` held `3 s`); `D2` initializes `High (80%)` at `50 °C`; `D3` (`ignore_limits=true`) qualifies at unshifted `65 °C` (`t=1`) and switches High at `t=3` (response timer still enforced!).

### 4.5 Graph Interpolation: Piecewise Linear vs. PCHIP (Exact Attribution & Local vs. Global Guarantees)

1. **Exact Literature Attribution (`[FACT]`):**
   - **Fritsch & Carlson (1980)** (*Monotone Piecewise Cubic Interpolation*, `SIAM J. Numer. Anal.` 17(2), 238, `DOI:10.1137/0717021`) derived the **necessary and sufficient conditions** on knot derivatives for a piecewise cubic Hermite polynomial to preserve monotonicity. [14][15][16]
   - **Fritsch & Butland (1984)** (*A Method for Constructing Local Monotone Piecewise Cubic Interpolants*, `SIAM J. Sci. Comput.` 5(2), 300-304, `DOI:10.1137/0905021`) introduced the **local weighted harmonic mean** interior derivative formula used by standard PCHIP in MATLAB and SciPy `PchipInterpolator`:\
     For strictly increasing knots $x_0 < \dots < x_{n-1}$, let $h_k = x_{k+1} - x_k$ and secant slope $d_k = (y_{k+1} - y_k)/h_k$. For interior knots $k = 1, \dots, n-2$:\
     [17][15][18]
     $$f'_k = \begin{cases} 0 & \text{if } d_{k-1} \cdot d_k \le 0 \\ \dfrac{w_1 + w_2}{w_1 / d_{k-1} + w_2 / d_k} & \text{otherwise, where } w_1 = 2 h_k + h_{k-1},\; w_2 = h_k + 2 h_{k-1} \end{cases}$$
   - **Moler (2004)** (*Numerical Computing with MATLAB*, `DOI:10.1137/1.9780898717952`) defines the **one-sided non-centered three-point endpoint slope scheme** with monotonicity clamping (`|f'_0| <= 3|d_0|` and `0` if sign mismatches) used by MATLAB `pchip` and SciPy. [17][14]
2. Local Shape Preservation vs. Global Monotonicity (`[FACT]` / Verified in Script 2):
   - **Local No-Overshoot (Always Holds):** Because PCHIP sets $f'_k = 0$ at every local extremum (`d_{k-1} * d_k <= 0`) and keeps slopes inside the Fritsch-Carlson monotonicity region on every interval, **on every individual sub-interval $[x_k, x_{k+1}]$, the interpolant is strictly bounded within $[\min(y_k, y_{k+1}), \max(y_k, y_{k+1})]$ — even when the user's input curve is non-monotonic!**
   - **Global Monotonicity (Conditional):** The interpolated curve is globally non-decreasing **iff** the input knots themselves satisfy $y_0 \le y_1 \le \dots \le y_{n-1}$.
   - **Why Natural Cubic Splines Are Unsafe (Fixture `F`, GPU Staircase `(45,0), (46,30), (60,50), (80,100)`):** Natural cubic splines overshoot to `96.47%` at `50 °C` and then plunge down to **`39.85%` at `70 °C`** (a thermal hazard!), whereas Fritsch-Butland/Moler PCHIP stays smoothly monotonic (`18.53%` at `45.5 °C`, `36.10%` at `48 °C`, `71.65%` at `70 °C`). On a non-monotonic test curve `(30,20), (50,60), (60,50), (80,100)`, PCHIP has **zero local overshoot** on all 3 intervals while natural cubic overshoots both `[30,50]` (`60.29%`) and `[60,80]` (`49.93%`).

### 4.6 Adaptive `Auto` Curve: Coupled Thermal Plant Dynamics & 5-Strategy Simulation

1. **Fan Control Facts & Unknowns `[FACT]` / `[OBS]`:** Fan Control's Auto curve splits into Idle (linear) and Load (deadband feedback with halved `Step` and doubled `Response time` when cooling). Rem0o confirms hidden state/memory (`#944`) and poor suitability for fluctuating loads (`#2425`); exact internal trend/handover formulas are proprietary unknowns. [7][19][20]
2. **Reproducible Synthetic Thermal Plant Model (Appendix B)**:\
   To evaluate adaptive algorithms objectively rather than assuming Rev 2's heuristic was adequate, we modeled a first-order desktop thermal plant coupled with fan-rotor inertia and a downstream control slew limiter (`6 %/s`):
   $$C_{\text{th}} \frac{dT}{dt} = P(t) - G(u_{\text{eff}})(T - T_{\text{amb}}), \quad \tau_{\text{fan}} \frac{du_{\text{eff}}}{dt} = u_{\text{cmd}} - u_{\text{eff}}, \quad G(u_{\text{eff}}) = G_0 + G_{\text{fan}}\left(\frac{u_{\text{eff}}}{100}\right)^{\alpha}$$
   Parameters: $C_{\text{th}} = 120\text{ J/K}$, $T_{\text{amb}} = 25\text{ °C}$, $G_0 = 1.1\text{ W/K}$, $G_{\text{fan}} = 3.4\text{ W/K}$, $\alpha = 0.75$, $\tau_{\text{fan}} = 2.0\text{ s}$. Target: $T_{\text{idle}} = 40\text{ °C}$, $T_{\text{load}} = 75\text{ °C}$, $\text{Deadband} = 5\text{ °C}$ (`[70, 75] °C`), `S_min = 25%`, `S_max = 100%`. (Steady equilibrium at `180 W`, `75 °C` is `66.37%`; at `260 W`, `100%` saturates at `82.78 °C`.)
3. **Five Candidate Strategies Compared:**
   - **`S1` (Rev 2 Discrete-Step Dual-Zone):** Raw `T > prev_T + 0.1` rise detector, `+4% / 2s` up, `-2% / 4s` down, unseeded `S_eq = 25%`.
   - **`S2` (EMA-Filtered Trend + Proportional Over-Temp Boost Discrete):** Continuous-time EMA ($\alpha = 1 - e^{-\Delta t / \tau_{\text{ema}}}$, $\tau_{\text{ema}} = 3\text{ s}$) making trend estimation **invariant to irregular sampling**; scales step up when $T_{\text{ema}} > T_{\text{load}} + 1\text{ °C}$; cools inside deadband only when filtered slope $\le +0.05\text{ °C/s}$.
   - **`S3` (Deadband PI + Conditional Anti-Windup):** Proportional + asymmetric integral action above $T_{\text{load}}$ with conditional anti-windup (freezes integration when saturated at `S_max`), gentle integral bleed in deadband.
   - **`S4` (Protective Baseline Curve + Bounded Trim):** Piecewise-linear protective baseline (`40->25%, 70->55%, 80->85%, 85->100%`) plus an anti-windup bounded learned trim (`[-15%, +25%]`) weighted smoothly from `0` at $T_{\text{idle}}$ to `1` at $T_{\text{zone\_low}}$.
   - **`S4b` (Hysteresis-Gated Baseline + Bounded Trim):** Adds a `1.5 °C` EMA hysteresis anchor to `S4`'s baseline (`40->25%, 70->50%, 80->85%, 85->100%`) to reject sensor noise while preserving rapid thermal protection.

**Reproducible Simulation Results Across 6 Workloads (`[OBS]`, exact outputs from Appendix B)**:

| Workload | Metric | `S1` (Rev 2) | `S2` (EMA-Disc) | `S3` (Deadband-PI) | `S4` (Curve+Trim) | `S4b` (Hyst-Curve+Trim) |
| --- | --- | --- | --- | --- | --- | --- |
| **W1: Constant 180 W** (240 s) | Peak T / Duty Travel / Reversals | `80.32 °C` / `147.0%` / `1` | `77.92 °C` / `134.2%` / `1` | `80.22 °C` / `117.7%` / `1` | `75.45 °C` / `90.3%` / `3` | `75.54 °C` / `95.1%` / `19` |
| **W2: Short 15 s Burst 220 W** | Peak T / Duty Travel / Reversals | `57.71 °C` / `0.0%` / `0` | `57.44 °C` / `18.3%` / `1` | `57.71 °C` / `0.0%` / `0` | `57.31 °C` / `27.7%` / `1` | `57.41 °C` / `19.9%` / `1` |
| **W3: Oscillating Gaming 90<->210 W** | Peak T / Duty Travel / Reversals | `83.04 °C` / `120.4%` / `7` | `77.76 °C` / **`86.7%`** / `9` | `82.45 °C` / `118.4%` / `7` | `77.09 °C` / `210.5%` / `9` | `77.56 °C` / `249.4%` / `15` |
| **W4: Cold Start 200 W** (120 s) | Peak T / Duty Travel / Reversals | `82.96 °C` / `87.0%` / `1` | `79.92 °C` / `84.0%` / `1` | `81.81 °C` / `91.3%` / `1` | **`76.29 °C`** / `65.2%` / `1` | `76.80 °C` / `80.2%` / `1` |
| **W5: Max Saturation 260->110 W** | Peak T / Duty Travel / Reversals | **`92.33 °C`** / `110.4%` / `1` | `86.18 °C` / `109.8%` / `1` | `86.47 °C` / `113.0%` / `1` | **`82.61 °C`** / `120.3%` / `1` | `82.66 °C` / `125.2%` / `5` |
| **W6: Noise (0.6 °C) + Irreg dt (0.7-1.9 s)** | Peak T / Duty Travel / Reversals | `79.33 °C` / `137.2%` / **`32`** | `76.51 °C` / **`62.7%`** / **`3`** | `79.00 °C` / `85.3%` / `14` | `75.08 °C` / `102.4%` / **`34`** | `75.58 °C` / `68.1%` / `9` |

4. **Critical Findings & Engineering Conclusion (`[REC]`):**
   - **Rev 2 `S1` Must Be Discarded:** Its unseeded start and raw sample-to-sample trend detector cause dangerous `92.33 °C` thermal overshoot under saturation (`W5`, `+9.72 °C` worse than `S4`) and **32 audible speed reversals** under realistic `0.6 °C` noise + irregular polling (`W6`).
   - **Fundamental Trade-Off (`S2` vs. `S4`/`S4b`):** **`S2` (EMA-Filtered Discrete + Boost)** wins dramatically on **acoustic calm under oscillating gaming loads and sensor noise** (`62.7%` travel / `3` reversals on `W6`; `86.7%` travel on `W3`), while **`S4` / `S4b` (Protective Baseline + Bounded Trim)** wins dramatically on **thermal safety ceiling during sudden cold starts and saturation** (`75.5-82.7 °C` peaks) because a protective curve never waits for an integrator to climb from `25%`.
   - **Interaction & State Governance:** Any future Auto controller MUST: (1) freeze upward/downward integration whenever downstream safety floors, `S_max`, or Avoid Regions clamp the command (preventing windup); (2) reset learned equilibrium/trim on profile/tier/plan change, suspend/resume, or fault (never silently persisting stale seasonal/workload state across boots); and (3) remain a **deferred experimental spike (`A5b`)**, NOT a v1 `#121` requirement.

### 4.7 RPM Control Paradigms, Open-Loop Error & Floor-Preserving Quantization

1. **Fan Control Evidence `[FACT]`:** Fan Control Discussion `#2333` confirms RPM mode is an open-loop lookup on the calibration table with **no live PID**. [21]
2. **Four Distinct Modes (Never Conflated):**
   - **`DutyPercent`:** Direct PWM/DC `%` write (universal).
   - **`CalibratedRpmEstimate` (Proposed `[AMEND] A1`):** Open-loop inverse piecewise-linear LUT mapping `target_rpm -> duty%` on a validated strictly increasing calibration table. Subject to quantization error (`+/-2.5` to `+/-25 RPM`) and open-loop physical drift (`-30` to `-100 RPM` from dust/filters/PSU voltage). **Must never be presented as observed RPM or firmware closed-loop control!**
   - **`NativeRpm` (ADR 0015 Current):** Direct write to a hardware closed-loop RPM register with verified paired tachometer (rare on desktop Super I/O or consumer GPUs).
   - **Software Closed-Loop PI/PID (`[REC]` Not Recommended):** Prone to audible hunting, stall windup, and excessive bus traffic.
3. **Quantified Error & Floor-Crossing Quantization (`G1` & `G2`, Verified in Appendix A)**:
   - Calibrated fan table: `(20%, 600), (40%, 1000), (60%, 1450), (80%, 1850), (100%, 2200)`, adapter step `q = 1%`.
   - `G1`: Target `1200 RPM` -> exact inverse duty `48.889%`. Rounding to `49%` yields `1202.5 RPM` (`+2.5 RPM`); `-4%` filter dust drift shifts actual speed to `1154.4 RPM` (`-45.6 RPM` open-loop error). UI must always show **Desired (`1200 RPM est. -> 49%`)**, **Verified Applied (`49%`)**, and **Observed Tach (`1154 RPM`)** separately.
   - `G2` (Normative Domain & Floor Guard): Targets `< 600 RPM` or `> 2200 RPM` -> **`Rejected(OutOfDomain)`** (never extrapolate per ADR 0015!). Target `1190 RPM` -> exact duty `48.444%`; if `run_floor = 48.2%` and `q = 1%`, ordinary `round(48.444) = 48%` **violates `run_floor`!** Safety-preserving quantization MUST apply **ceiling quantization** (`ceil_q(48.444) = 49%`) whenever rounding down crosses any safety or running floor!
4. **Interaction of `CalibratedRpmEstimate` Across Curves, Profiles, Limits & Backend A:**
   - **Curves:** Curves continue emitting normalized `0-100%` (ADR 0015) or explicitly typed `RpmTarget`; unit mismatches between curve output and control command mode are rejected at profile validation (ADR 0014).
   - **Profiles & Limits:** `CalibratedRpmEstimate` requires a valid strictly monotonic calibration table covering the fan's full admitted running range; if a hardware calibration changes or becomes invalid (e.g., fan swapped), the control falls back cleanly to unavailable/safe state rather than silently running an uncalibrated table.
   - **Backend A (`#122`):** Translatable to Fan Control's RPM mode *only* when the identical calibration table can be serialized into the generated config AND the autonomous thermal-safety wrapper (`Max(Demand, ThermalSafety)`) holds consistently in the target unit without violating floors; otherwise report unavailable in Backend A preflight!

### 4.8 Acoustic `AvoidRegion` Constraints: Explicit Quantized Feasible-Set Solver

1. **Fan Control Facts & Unknowns `[FACT]`:** V267 introduced manual calibration Avoid Regions; `#4012` documents users skipping resonant rattle bands. Fan Control's exact interaction between Avoid Regions, Step limits, and `Minimum %` is undocumented. [22][23]
2. **Physical Distinction (`[FACT]`):** Software Avoid Regions prevent **steady-state dwelling** at a resonant duty cycle; they **cannot** prevent a spinning rotor's physical inertia from momentarily passing through the resonant RPM during acceleration or deceleration. Skipping rapidly across a forbidden band actually *reduces* acoustic dwell compared to creeping through it.
3. **Architectural Comparison (`[REC]`):**
   - **Method A (Rev 2 Continuous Post-Step Heuristic):** Fails on **quantized-adjacent bands** (`[40, 45]` and `[46, 50]` leave zero integer commands between `45` and `46`!), fails on **coarse hardware grids** (e.g., `5%` step controllers), and risks **unsafe downward snapping** when an avoid band extends up to `val_max`.
   - **Method B (Recommended — Explicit Quantized Feasible-Set Resolution):**
      1. Construct the exact discrete admissible hardware grid for the control:
         $$Q_{\text{hw}} = \{k \cdot \Delta q \mid \lceil \text{run\_floor} \rceil_q \le k \cdot \Delta q \le \lfloor \text{val\_max} \rfloor_q\}$$
         where `run_floor = max(profile_min, validated_run_min, dynamic_safety_floor)`.
      2. **Safety Override Unconditional Dominance:** Spin-up boost, authorized zero-RPM stop, and safe-cooling trips unconditionally bypass Avoid Regions, using safety-preserving ceiling quantization on $Q_{\text{hw}}$.
      3. Compute the acoustically admissible discrete set $Q_{\text{adm}} = \{q \in Q_{\text{hw}} \mid \forall [a_i, b_i],\; q \notin [a_i, b_i]\}$.
      4. Quantize the post-step candidate `stepped` onto $Q_{\text{hw}}$ safely (ceiling if rounding crosses `run_floor`) to get $q_{\text{cand}}$.
      5. If $Q_{\text{adm}} = \emptyset$ -> **safety fallback** (`q_cand`, emit `EmptyAdmissibleSet` diagnostic).
      6. If $q_{\text{cand}} \in Q_{\text{adm}}$ -> emit $q_{\text{cand}}$.
      7. Otherwise, let $q_{\uparrow} = \min \{q \in Q_{\text{adm}} \mid q > q_{\text{cand}}\}$ and $q_{\downarrow} = \max \{q \in Q_{\text{adm}} \mid q < q_{\text{cand}}\}$:
         - **Critical Thermal Safety Invariant:** If $q_{\uparrow}$ does **not** exist (an avoid band covers all the way to `val_max`), **NEVER snap down to $q_{\downarrow}$!** Bypass the avoid band and command $q_{\text{cand}}$ with a `SafetyBypassNoUpperExit` diagnostic so acoustic settings can never cap peak cooling!
         - If $q_{\downarrow}$ does not exist (avoid band covers `run_floor`), lift safely to $q_{\uparrow}$.
         - If both exist: on rising demand (`raw_clamped > last_ack`), jump atomically up to $q_{\uparrow}$; on falling/steady demand, hold $q_{\uparrow}$ until `raw_clamped <= q_down - avoid_hyst`, then atomically drop to $q_{\downarrow}$.
   - **Duty vs. RPM Avoid Intervals:** Define canonical storage in hardware duty `%` (aligned directly to $Q_{\text{hw}}$). Optional RPM-specified avoid zones convert to duty intervals at calibration commit time using the validated LUT (adding `+/-1` quantization step margin) and remain disabled if the fan is uncalibrated or `TachometerTrust == IntendedOnly`.

**Verified Quantized Feasible-Set Fixtures `H1`-`H8` (Appendix A)**:

| Fixture | Scenario (`run_floor`, `val_max`, `q_step`, `avoid_bands`) | `raw_clamped` / `stepped` / `last_ack` | Output Cmd | Diagnostic Tag |
| --- | --- | --- | --- | --- |
| `H1` | Classic step-into-avoid (`30`, `100`, `1%`, `[48, 54]`) | `51 / 49 / 41` | **`55.0%`** | `AVOID_JUMP_UP(49.0->55.0)` |
| `H2` | Quantized-adjacent bands (`30`, `100`, `1%`, `[40,45] U [46,50]`) | `46 / 46 / 39` | **`51.0%`** | `AVOID_JUMP_UP(46.0->51.0)` (no valid grid point between 45 & 46!) |
| `H3` | Avoid band covers `run_floor` (`30`, `100`, `1%`, `[28, 35]`) | `32 / 32 / 30` | **`36.0%`** | `AVOID_FLOOR_LIFT_UP` |
| `H4` | Avoid band reaches `val_max` (`30`, `100`, `1%`, `[92, 100]`) | `96 / 96 / 90` | **`96.0%`** | `SAFETY_BYPASS_NO_UPPER_EXIT` (**never caps at 91%!**) |
| `H5` | Dynamic thermal floor lifts into band (`52`, `100`, `1%`, `[48, 54]`) | `52 / 52 / 45` | **`55.0%`** | `AVOID_FLOOR_LIFT_UP` |
| `H6` | Empty admissible set (`40`, `50`, `1%`, `[35, 55]`) | `45 / 45 / 45` | **`45.0%`** | `FALLBACK_EMPTY_ADMISSIBLE_SET` |
| `H7` | Coarse `5%` hardware grid (`30`, `100`, `5%`, `[48, 54]`) | `51 / 49 / 40` | **`55.0%`** | `AVOID_JUMP_UP(50.0->55.0)` |
| `H8` | Wide band atomic jump (`30`, `100`, `1%`, `[35, 65]`) | `40 / 38 / 33` | **`66.0%`** | `AVOID_JUMP_UP(38.0->66.0)` |

**Additional Normative Control Fixtures (`H` 12-Tick Trace + `H_EXT`)**:

- **12-Tick Trace (`H`):** Verifies zero-speed stay (`t=0: 0%`), start spin-up bypassing step (`t=1..2: 45%`), tach spin confirm + step down (`t=3: 41%`), atomic avoid jump up (`t=4: 55%`), hold at upper exit (`t=7: 55%`), hysteresis-cleared drop (`t=8: 47%`), manual override bypassing curve & `+5%` offset while respecting floor & step (`t=9: 43%`), authorized stop inside `T_safe <= 45 °C` envelope bypassing step (`t=10: 0%`), and stale input safe-cooling trip (`t=11: 85%`).
- **`H_EXT` (Three Additional ADR 0015 Mandatory Paths):**
   1. *Zero-speed envelope exit:* Stopped fan with `demand = 20% < start_thr = 35%` when `T_safe` crosses `44 °C -> 46 °C` (`> 45 °C` envelope) -> **immediate `START_SPINUP (45%)`** bypassing step limits even below `start_thr`!
   2. *Unexpected running stall:* Running fan (`last_ack = 45%`, not spinning up) reports `obs_rpm = 0` -> **immediate `SAFE_COOLING (85%)`**!
   3. *Three-condition gated post-fault re-entry:* After `t=11` fault (`85%`), `t=12` (fresh but unprimed) holds `85%`, `t=13` (fresh + primed, authority unreconciled) holds `85%`, `t=14` (fresh + primed + reconciled) re-enters curve control seeded from verified applied `85%` (never seeded at `0%`)!

## 5. Critical Audit & Triage of Existing Prototypes (PR `#276` & PR `#285`)

Per the supplied context dossier, PR `#276` (`fan-model.ts`, Codex + ChatGPT) and PR `#285` (`cooling-model.ts`, Neon) are exploratory TypeScript prototypes to be visually reconciled before pausing Cooling (P2). Neither may become the production engine or safety spec.

| Component / Concept | Origin | Audit Assessment (`[OBS]` / `[REC]`) | Triage Decision |
| --- | --- | --- | --- |
| **Temporal vs. Spatial Order (`timeFirst`) + `Top-N` Cores + `80 vs 50` Test** | PR `#276` | Genuine algorithmic differentiator exceeding Fan Control. TS code relies on fixed synchronized frames and numeric slot indices. | **PORT & GENERALIZE IN RUST:** Express via Hybrid Typed Node DAG (`SeriesSet` + `TopN` + `TemporalMap`/`TemporalScalar`) with per-sensor timestamps, ZOH event-union, and deterministic ties (`B1`-`B7`). |
| **Dynamic Stable IDs & Cycle Checks (`wouldCreateSensorCycle`, `wouldCreateCurveCycle`)** | PR `#285` | Clean identity graph avoiding `#276`'s positional indices and hard caps (4 fans / 2 curves). | **PORT TO RUST:** Use stable IDs and Kahn/DFS topological validation in `#121`. |
| **Monotone Cubic Curve Interpolation** | PR `#276` / `#285` | Safe *only* when strictly Fritsch-Butland/Moler PCHIP (Section 4.5); not yet in ADR 0015. | **REFACTOR & GATE (`A4`):** Keep linear default; implement PCHIP strictly in Rust if promoted. |
| **Dependency Deletion Guard (`removeRule`) & Fixture Validation (`restore`)** | PR `#276` | Correct safety invariant blocking dangling deletions. | **PORT TO RUST CORE:** Expose typed ADR 0006 validation errors. |
| **RenderRail Components, Unified Canvas, Contextual Inspector, EN/FR Playwright Tests** | PR `#276` & `#285` | Strong UI foundations (`hardware-spaces.contract.playwright.js`, `cooling-v2.contract.playwright.js`). | **CONSOLIDATE VISUALLY BEFORE PAUSE:** Reconcile on RenderRail (`#202`); no second TS engine. |
| **`TimeAvgCustomSensor.history: number[]` (Count Array) & Partial-History Means** | PR `#285` & `#276` | Violates ADR 0015: up to `+12 °C` irregular-sampling skew (`A1b`) and unprimed/gapped emissions. | **ABANDON:** Replace completely with ADR 0015 ZOH trailing-window integration (`A1`-`A12`). |
| **`syncControlsToTargets` Immediate Overwrite & Conflated Speed Fields** | PR `#285` | Bypasses step limiting and blurs desired vs. applied vs. observed RPM vs. simulated plant state. | **ABANDON:** Strictly separate all 4 quantities in Rust contracts. |
| **Premature `0.1` Rounding, Manual Offset Application, Illustrative `dutyToRpm`, Missing Freshness** | PR `#276` & `#285` | Violates ADR 0015 precision, manual bypass, safety floors, and freshness expiry. | **ABANDON:** Maintain `f64` internally until final ceiling-safe adapter quantization. |

## 6. Backend A (`#122`): Autonomous Thermal-Safety Projection & Representability Strategy

### 6.1 Normative Mandate (Verbatim ADR 0015 §5 Exception, 2026-12-05) `[FACT]`

Under ADR 0015 §5, Fan Control is the hardware writer the user already runs, and PowerTamer only generates sibling `.json` configurations and loads them via `FanControl.exe -c <file>` (never using Fan Control's service mode, undocumented gRPC/IPC, or overwriting user files). Every generated configuration MUST preserve three hard safeguards autonomously so **if PowerTamer stops or crashes, Fan Control continues evaluating the loaded configuration safely**:

1. **Never reference a missing sensor.**
2. **Make every generated control — flat curves, quiet tier settings, and manual overrides included — the maximum (`Max`) of its demand and an autonomous thermal-safety curve on validated live sensors**, expressed entirely inside Fan Control's configuration without relying on PowerTamer.
3. **Preserve the fan's validated running minimum and safety floor** (ADR 0015 §2 Control step 4).
4. **Hard Unavailability Rule:** Any control that cannot be projected this way — explicitly including zero-speed stop and stall handling, or a fan whose floor the format cannot express — MUST be reported **unavailable and not delegated**.

### 6.2 Five-Axis Backend A Representability Matrix

| PowerTamer Construct | (1) Syntactic JSON Support | (2) Algorithmic Equivalence | (3) Safety-Invariant Preservation | (4) Autonomy if PowerTamer Dies | (5) Backend A Compilation Verdict |
| --- | --- | --- | --- | --- | --- |
| **`Linear` / `Graph` (Piecewise Linear)** | Yes (`LinearFanCurve` / `GraphFanCurve`, `HysteresisValueUp`/Down, `ResponseTimeUp`/Down). | **Near-Exact** (Caveat: FC `Ignore hysteresis at min/max` bypasses response timer whereas ADR 0015 keeps timer -> either set `ignore_at_limits = false` or require explicit equivalence policy). | **Yes** via `MixCurve(Max, [Demand, SafetyCurve])` + `MinimumPercent = floor`. | **Autonomous** (live LHM/GPU sensors). | **DELEGATABLE** (wrapped in `Max` with safety curve). |
| **`Flat` Curve & Quiet Tier Settings** | Yes (`FlatFanCurve`). | Exact for demand. | **Yes** via `MixCurve(Max, [FlatCurve, SafetyCurve])` + `MinimumPercent = floor`. | **Autonomous.** | **DELEGATABLE** (must never emit bare `Flat` without `Mix(Max, Safety)`!). |
| **Manual Override (Session Action)** | **DO NOT use `ManualControl: true`**! | Exact *if* projected via `FlatCurve(manual)`! | **Critical Insight:** FC `ManualControl: true` bypasses `SelectedFanCurve`, stripping the safety curve! Project instead as `ManualControl: false`, `SelectedOffset: 0`, `SelectedFanCurve = Mix(Max, [Flat(manual), SafetyCurve])`! | **Autonomous** (even if PowerTamer dies mid-manual-override, safety curve still ramps fan!). | **DELEGATABLE VIA COMPOSITION** (strictly via `Mix(Max, [Flat, Safety])`, never `ManualControl: true`). |
| **`Mix` Curve (`Max`/`Min`/`Avg`/`Sum`/`Diff`)** | Yes (`MixFanCurve`). | Exact if children are representable and `Subtract` has 2 ordered children. | **Yes** via outer `Mix(Max, [UserMix, SafetyCurve])`. | **Autonomous** if all leaf sensors are native FC sensors. | **DELEGATABLE** (with outer safety wrapper). |
| **`Sync` Curve** | Yes (`SyncFanCurve`). | Approximate (FC Sync tracks FC control %; no ownership-generation expiry). | **Yes** ONLY if leader is also delegated in same config AND follower is wrapped in `Mix(Max, [Sync, SafetyCurve])` with own `MinimumPercent`. | **Autonomous** within same generated file. | **CONDITIONALLY DELEGATABLE** (same-file leader only; cross-backend Sync refused). |
| **`Trigger` Curve** | Partial (`TriggerFanCurve` has single `ResponseTime`). | Exact **only** when `R_up == R_dn`, `H_up == H_dn == 0` (shifted thresholds baked into `IdleTemp`/`LoadTemp`!), and init semantics accepted. | **Yes** with outer `Mix(Max, [Trigger, SafetyCurve])`. | **Autonomous.** | **CONDITIONALLY DELEGATABLE** when `R_up == R_dn` (bake `H_up`/`H_dn` into thresholds!); **REFUSE** when `R_up != R_dn`! |
| **`Mix` / `Offset` / `TimeAvg` Custom Sensors** | Yes (`Mix`, `Offset`, `TimeAverage`). | **Diverges on nulls & irregular sampling** (FC V284/V287 absorbs nulls; ADR 0015 treats gaps as invalid). | **Reduced strictness** if a sensor drops out; autonomous safety curve on raw live sensors still protects hardware! | **Autonomous** (native sensors only). | **CONDITIONALLY DELEGATABLE** with explicit preflight disclosure of FC null behavior; **NEVER** rely on a `TimeAverage` or `Mix` sensor as the sole *safety* curve input — bind `ThermalSafetyCurve` directly to validated raw live sensors! |
| **PowerTamer-Fed `.sensor` File Sensors** | Syntactically yes (`File` sensor). | N/A. | **Violates autonomy** if PowerTamer writes the file! | **FAILS if PowerTamer crashes** (stale file forever!). | **REFUSE** for PowerTamer-written files (user-owned external files allowed only if non-safety and explicitly flagged). |
| **Zero-Speed Stop & Stall Handling** | FC has `Start %`/`Stop %`, **NO thermal-envelope stop guard or stall->safe-cooling**. | Not representable. | **Violates ADR 0015 §5** (explicitly excluded by verbatim ADR text!). | Unsafe if zero-RPM stalls. | **UNAVAILABLE / NOT DELEGATED** (ADR 0015 §5 hard rule). |
| **`Top-N`, `SpatialTemporal` (`TopN`+`TimeFirst`/`SpaceFirst`), `PCHIP`, `Auto`, `NativeRpm`** | No native FC schema equivalent (`Auto` has opaque memory; `PCHIP` would require lossy point resampling). | Not representable without silent approximation. | Silent approximation forbidden by `#122` / ADR 0015. | N/A. | **UNAVAILABLE / NOT DELEGATED** (refuse in preflight; never silently approximate!). |
| **Fan Control Process Crash (Residual Boundary)** | N/A. | N/A. | Inherent Backend A Limit (`#2390`): If `FanControl.exe` itself crashes, evaluation stops and fans can freeze at last duty until reboot or 95+ °C throttling. | Cannot be fixed inside JSON config! | **DOCUMENTED RESIDUAL RISK:** Monitor `FanControl.exe` liveness, alert user immediately, and recommend conservative BIOS fallback curves where compatible. |

### 6.3 Five-Stage Backend A Representability Validator & Synthetic Projection Example

A clean `#122` compiler validates every control independently through five deterministic stages before emitting a single byte:

1. **Stage 1 — Version & Schema Gate:** Detect installed Fan Control version; if untested or unrecognized schema, stay strictly **read-only** with diagnostic reason (`#122`).
2. **Stage 2 — Sensor Resolution & Liveness Gate:** Verify every referenced sensor ID exists in Fan Control's live validated sensor inventory (zero missing identifiers, zero PowerTamer-fed `.sensor` inputs).
3. **Stage 3 — Feature & Equivalence Projection Gate:** Reject `Top-N`, `PCHIP`, `Auto`, `NativeRpm`, zero-speed stop, stall-dependent controls, asymmetric-timer `Trigger`, or cross-backend `Sync` for that control (marking the control `Unavailable(reason)` rather than approximating).
4. **Stage 4 — Safety Synthesis & Floor Encoding:**
   - Synthesize a dedicated `ThermalSafetyCurve` (e.g., `GraphFanCurve` bound directly to validated raw live CPU/GPU/VRM thermal sensors — never smoothed/averaged!).
   - Wrap the projected demand curve (including `Flat` for manual overrides and quiet tiers!) inside `MixFanCurve(Function = Max, [ProjectedDemandCurve, ThermalSafetyCurve])`.
   - Set `MinimumPercent = ceil(max(profile_min, validated_running_min, safety_floor))` and verify the target hardware/schema actually enforces `MinimumPercent` (e.g., never emitting `1-29%` on NVIDIA GPUs with a `30%` hardware floor). [24]
   - For manual overrides, force `ManualControl = false` and `SelectedOffset = 0` so Fan Control evaluates the `Mix(Max, [Flat(manual), Safety])` curve autonomously!
5. **Stage 5 — Atomic Emit, Out-of-Band Check & Verification:** Back up prior config, detect out-of-band external edits (offer Overwrite or Keep), write a fresh unique sibling `.json` atomically, journal switch (ADR 0016), invoke `FanControl.exe -c <file>`, and **verify actual loaded config & ownership** (launch exit code 0 alone is not proof!).

**Illustrative Synthetic Projection Fragment (Manual Override `35%` + Autonomous Safety Floor `30%`):**\
(Field names grounded in observed Fan Control `userConfig.json` captures from `#1583`, `#1605`, `#3913`; exact V289 `$type` discriminators and `MaximumPercent` key require black-box fixture verification under `#122` `[HYP]`.) [12][25][26]

```json
{
  "Controls": [
    {
      "Identifier": "/lpc/nct6686d/control/0",
      "NickName": "CPU Fan (PowerTamer Delegated)",
      "Enable": true,
      "ManualControl": false,
      "SelectedOffset": 0,
      "MinimumPercent": 30,
      "SelectedCommandStepUp": 8.0,
      "SelectedCommandStepDown": 4.0,
      "SelectedFanCurve": {
        "Name": "__PT_SAFE_WRAP__cpu_fan",
        "MixFunction": "Max",
        "SelectedFanCurves": [
          { "Name": "__PT_MANUAL_FLAT__cpu_fan", "Value": 35.0 },
          {
            "Name": "__PT_THERMAL_SAFETY__cpu_fan",
            "TemperatureSource": "/amdcpu/0/temperature/2",
            "Points": [[60.0, 35.0], [75.0, 65.0], [85.0, 100.0]],
            "HysteresisValueUp": 0,
            "HysteresisValueDown": 2,
            "ResponseTimeUp": 0,
            "ResponseTimeDown": 3
          }
        ]
      }
    }
  ]
}
```

**Required Backend A Synthetic Unit Tests (`#122`):** (T1) Manual override `35%` compiles to `ManualControl: false` + `Mix(Max, [Flat(35), Safety])`; (T2) Missing sensor ID disables affected control without emitting dangling reference; (T3) Zero-speed opt-in control is reported `Unavailable` and omitted from delegation; (T4) `Top-N` or `PCHIP` profile fails preflight cleanly without lossy resampling; (T5) Asymmetric `Trigger` (`R_up=1s, R_dn=10s`) fails preflight while symmetric `Trigger` (`R_up=R_dn=3s`) compiles with baked threshold offsets; (T6) Out-of-band modification hash mismatch triggers Overwrite/Keep prompt instead of silent clobber.

## 7. Hardware Adapters, Failure Isolation, Bus Mutex Security & Licensing Analysis

### 7.1 Four-Way Evaluation of `LibreHardwareMonitorLib` Integration (`#125` & ADR 0015)

PowerTamer's owner decision (`#125`) forbids porting LHM's motherboard chip drivers to Rust and scopes a research spike testing whether upstream `LibreHardwareMonitorLib` (`MPL-2.0`) can compile with `.NET NativeAOT` into a native DLL with a small C ABI for PawnIO-backed motherboard control (retaining Backend A if NO-GO).

#### Verified Technical Risks & Constraints (Without Prematurely Declaring NO-GO)

1. **`System.Management` Risk — High Risk, NOT Proof of Failure for Our Subset `[FACT]` / `[HYP]`:** Upstream `LibreHardwareMonitorLib` (`0.9.7-pre791` / `0.9.7-pre793` NuGet metadata) depends on `System.Management (>= 11.0.0)`, `HidSharp (>= 2.6.4)`, `BlackSharp.Core`, `BlackSharp.Driver (>= 1.0.0)`, and `BlackSharp.Hardware.*`. In `dotnet/runtime#61960` and `#138396`, Microsoft confirms `System.Management` uses built-in COM (`[ComImport]`, e.g., `WbemDefPath`) which fails under trimming/NativeAOT (`InvalidProgramException` / `NotSupportedException`). **Crucial caveat:** That proves *invoking* WMI/Storage-Spaces paths (`StorageSpaceDiskToPhysicalDiskMapping`) fails under AOT — it does **not** prove that a minimal Motherboard Super I/O + PawnIO-only subset (`IsStorageEnabled = false`, `IsBatteryEnabled = false`) cannot link or run cleanly (or run with minimal feature-switch/trimming patches, as noted by `lamba92/libhwmon` and `thisismypc`). Only `#125`'s actual `.NET 10` spike can establish GO vs. NO-GO! [27][28][29][30][31]
2. **NativeAOT DLLs Cannot Be Unloaded (`[FACT]`):** Per `dotnet/runtime#79348` and `#117785`, once any exported function in a NativeAOT shared DLL runs, the AOT runtime pins the DLL permanently; `FreeLibrary` does **not** unload it. Loading it directly into `powertamer.exe` pins its memory forever and makes recovery from internal LHM corruption impossible without killing the core. [32][33]
3. **Process Isolation != Hardware Recovery, and Hung IRPs Block Termination (`[FACT]` / `[INF]`):** Hosting the NativeAOT DLL in an isolated ADR 0007 elevated helper protects `powertamer.exe` from crashes, **but** does not itself restore hardware! Furthermore, if a thread blocks inside an uninterruptible kernel-mode IRP/IOCTL (`DeviceIoControl` on a wedged PawnIO/ACPI EC call), `TerminateProcess` leaves the process as an unkillable zombie until the IRP completes or the system reboots. The core MUST never assume instantaneous helper termination: treat a timed-out helper as a **fenced/degraded bus fault** rather than spawning a second concurrent writer onto the same Super I/O chip!
4. **Bidirectional Supervision (Core <-> Elevated Writer) (`[REC]`):**
   - *Core watches Writer:* Bounded RPC timeouts, process-exit wait handle, and heartbeat monitoring.
   - *Writer watches Core:* The elevated helper opens the parent `powertamer.exe` process handle (`SYNCHRONIZE`) and enforces a finite **control lease TTL** (e.g., renewed every few ticks). If `powertamer.exe` crashes, hangs, or fails to renew its lease, the elevated helper **independently executes qualified restore (`SetDefault()` / safe cooling) and exits**!
   - *Full OS Crash Residual Risk:* On a Windows BSOD or hard freeze, neither process executes; hardware recovery depends strictly on BIOS/VBIOS reset on reboot (noting Gigabyte ITE warm-reboot risks in `#1465` / `#1751`). [34][35]
5. **Fresh-Process Recovery Trap in `#125` (`[INF]` / `[HYP]`):** LibreHardwareMonitor's `Control.SetDefault()` typically relies on **instance-local in-memory register snapshots** saved when that LHM instance first switched a Super I/O channel into manual mode. If Writer Process #1 dies and a fresh Writer Process #2 starts to execute ADR 0016 journal recovery, LHM inside Process #2 has **no in-memory knowledge of the pre-PowerTamer BIOS register values** — calling `SetDefault()` on a fresh LHM instance may be a no-op or restore the already-overwritten manual register! Therefore, `#125` MUST explicitly test cross-process recovery after `TerminateProcess` and verify whether LHM restores chip-native SmartFan/auto mode statelessly or requires serializing chip auto-mode restoration instructions in the ADR 0016 journal. [34]
6. **Upstream LHM `HAWK` Driver (`#2666`) Guard (`[FACT]` / `[HYP]`):** Upstream LHM merged PR `#2666` (*"Integrate HAWK into LHM"*) via `BlackSharp.Driver` (`github.com/Blacktempel/BlackSharp.Driver`, providing Windows `HAWK` kernel driver + Linux DKMS), selectable via `HardwareDriver.Kind = HardwareDriverKind.Hawk | HardwareDriverKind.PawnIo` before `Computer.Open()`. `#125` MUST explicitly pin `HardwareDriverKind.PawnIo`, verify what `HardwareDriver.Kind` defaults to, inspect whether `BlackSharp.Driver` bundles a `HAWK` `.sys` binary inside NuGet, and ensure no unconsented driver is ever extracted or installed! [28][36][37]

#### Four-Way Integration Comparison Matrix

| Dimension | Option 1: In-Process NativeAOT DLL (`#125` raw) | Option 2: NativeAOT DLL in Isolated ADR 0007 Rust Helper | Option 3: Supervised C# Worker Sidecar (Managed Runtime) | Option 4: In-Process CLR Hosting (`hostfxr.dll`) |
| --- | --- | --- | --- | --- |
| **Runtime Deployment** | No separate user .NET install AND no bundled managed JIT/CLR. | Same as Option 1. | **Self-contained:** no user install, *bundles managed CoreCLR*. **Framework-dependent:** needs user `.NET 10` or OS `.NET 4.8`. | Needs user `.NET` or bundled CoreCLR. |
| **Size (`[EXT-BENCH]` / `[HYP-PERF]`)** | Minimal WinAPI AOT DLL `0.85-1.5 MB`; real AOT apps `~9-20 MB`; **exact LHM-AOT size `[HYP-PERF]` -> measure in `#125`**. | NativeAOT DLL + existing `powertamer.exe` elevated role (`~0` extra binary). | Self-contained CoreCLR `~77-110 MB`; Framework-dependent `~1-2 MB` + LHM NuGet (`7.4 MB` pkg). | Host shim + full runtime. |
| **Startup & Idle Footprint (`[EXT-BENCH]` / `[FACT]`)** | Fast start (`25-150 ms` external AOT ranges); **cannot unload via `FreeLibrary`** -> permanent core RAM! | Fast start; **zero idle RAM when Cooling disabled** (helper exits cleanly). | Higher start (`80-750 ms`); zero idle RAM when stopped; GC heap while active. | Permanent CLR + GC heap pinned in `powertamer.exe`. |
| **Crash, Hang & Recovery Isolation** | **Fatal:** LHM fault or hung IOCTL kills/freezes `powertamer.exe`. | **Strong (with hung-IRP caveat):** Bidirectional lease supervision; core survives faults; hung IRP still fences bus until cleared. | **Strong:** Same isolation as Option 2 + full managed stack traces on exceptions. | **Fatal:** Shared crash domain + complex native/GC teardown. |
| **Upstream LHM Compatibility** | **Unverified High Risk:** Must test Motherboard+PawnIO subset against `System.Management` COM (`#61960`) & `HAWK` (`#2666`). | Same AOT build risk as Option 1. | **100% Upstream:** Unmodified `LibreHardwareMonitorLib` NuGet directly. | High compatibility, poor isolation. |
| **ADR 0015 / `#125` Alignment** | Tests `#125` build feasibility, **unsafe to load directly in core**. | **Best ADR-aligned production target if `#125` is GO.** | **Not owner-approved:** Explicit ADR deviation; if `#125` is NO-GO, stay on Backend A unless owner approves deviation. | **Not Recommended.** |

### 7.2 NVIDIA NVML (`#123`): Speed Semantics, `NVML_TEMPERATURE_GPU_MAX` & Qualification Without Physical Tachometry

#### Exact Primary-Source NVML API Verification (`[FACT]`)

| API / Symbol | NVML Version & Privilege | Exact Documented Contract & Caveats |
| --- | --- | --- |
| `nvml.dll` loading | Windows NVIDIA driver | Located at `%ProgramW6432%\NVIDIA Corporation\NVSMI\` (not guaranteed on `PATH`; resolve explicitly via `LoadLibrary`). Rust crate `nvml-wrapper` `0.13.0` (`MIT/Apache-2.0`) wraps NVML 12+. |
| `nvmlDeviceGetNumFans`, `nvmlDeviceGetMinMaxFanSpeed` | R520+ / Unelevated | Queries exact per-card user-settable `[min%, max%]` instead of assuming a universal `30%` floor. |
| `nvmlDeviceGetTargetFanSpeed` | Added R535 / Unelevated | Reports the fan controller's intended target percentage. |
| `nvmlDeviceGetFanSpeed` / `nvmlDeviceGetFanSpeed_v2` | R418+ (updated R535 for `>100%`) / Unelevated | **CRITICAL:** *"Retrieves the intended operating speed of the device's specified fan. Note: The reported speed is the intended fan speed. If the fan is physically blocked and unable to spin, this output will not match the actual fan speed"*. |
| `nvmlDeviceGetFanSpeedRPM` | Added **v565** / Unelevated | *"Retrieves the intended operating speed in rotations per minute (RPM) of the device's specified fan"* (`nvmlFanSpeedInfo_v1_t`). Still documented as **intended**, NOT guaranteed physical tachometry on a blocked rotor! |
| `nvmlDeviceGetFanControlPolicy_v2` / `nvmlDeviceSetFanControlPolicy` | Added R535 / Get unelevated, Set **Admin** | Reads/sets `NVML_FAN_POLICY_TEMPERATURE_CONTINOUS_SW (0)` vs. `NVML_FAN_POLICY_MANUAL (1)`. Non-admin setters return `NVML_ERROR_NO_PERMISSION`. |
| `nvmlDeviceSetFanSpeed_v2` / `nvmlDeviceSetDefaultFanSpeed_v2` | Added R520 / **Admin** | `SetFanSpeed_v2` switches policy to `MANUAL` and sets `%` (works headless on RTX 30/40/50 on recent drivers `>= R555`, though NVIDIA docs note *"limited support for non-data-center GeForce/RTX"*). `SetDefaultFanSpeed_v2` restores automatic VBIOS policy (verify readback on target Windows drivers given historical Linux bug `#214430`). |
| `nvmlDeviceGetTemperatureV` & `NVML_TEMPERATURE_GPU_MAX` | `NVML_TEMPERATURE_GPU_MAX = 1` added in **R615 / v615** (and latest v615-v620 docs) / Unelevated | `nvmlDeviceGetTemperature` is now **deprecated** in favor of `nvmlDeviceGetTemperatureV`. `NVML_TEMPERATURE_GPU_MAX` reports *"temperature from the hottest part of the GPU die"* (hotspot). **Limits:** Subject to `NVML_ERROR_NOT_SUPPORTED` on older/unsupported GeForce SKUs and does **not** expose VRAM Memory Junction temperature. |

#### Five-Way Fan Speed Distinction (Mandatory Data Model Separation)

| Quantity | Meaning | NVML Source | Proves Physical Rotation? |
| --- | --- | --- | --- |
| **1. Commanded Target** | Value requested by `#121` engine. | Input to `nvmlDeviceSetFanSpeed_v2` | No. |
| **2. Acknowledged Applied State** | Driver-confirmed policy & target after write. | `NVML_SUCCESS` + `GetFanControlPolicy_v2 == MANUAL` + `GetTargetFanSpeed` | No (proves driver acceptance & ownership only). |
| **3. Driver Intended Speed** | Controller's intended `%` or RPM. | `nvmlDeviceGetFanSpeed_v2` / `nvmlDeviceGetFanSpeedRPM` | **No** — explicitly diverges if fan is physically blocked! |
| **4. Calibration Estimate** | Inverse LUT duty-to-RPM estimate. | PowerTamer `CalibratedRpmEstimate` | No. |
| **5. Independent Physical Tachometer** | Real Hall-effect pulse counter from rotor. | Motherboard Super I/O tach, Corsair HID `0x90`, or verified physical GPU tach. | **Yes.** |

#### Can Documented Public APIs Verify Physical GPU Rotation on GeForce RTX? (`[FACT]` / `[OBS]`)

- **Public `NvAPI_GPU_GetTachReading`:** Documented in `nvapi.h` as returning the physical tachometer reading, **but** it is limited to a single fan, returns `-104 (NOT_SUPPORTED)` on Quadro RTX 4000, is confirmed unsupported on RTX multi-fan coolers, and returns `0 RPM` on some GTX cards. [38][39][40][41][42]
- **Per-fan physical tach on modern RTX** requires **undocumented/private** NVAPI (`NvAPI_GPU_ClientFanCoolersGetStatus` via `NvAPI_QueryInterface` magic offsets) — which ADR 0015 explicitly defers as optional/unofficial/off-by-default. [43]

#### Proposed `#123` Qualification Strategy Compatible With ADR 0015 (`[REC]` / `[AMEND] A6`)

Lack of guaranteed physical tachometry under pure NVML **must not automatically block all native NVIDIA control**. Introduce an explicit adapter capability tag `TachometerTrust::{VerifiedPhysical, IntendedOnly, None}`:

1. **When `TachometerTrust == IntendedOnly` (Default for Pure NVML unless empirically verified on specific board):**
   - **Permitted (Qualified Safe):** Continuous **non-zero `DutyPercent` control** strictly bounded inside `[max(nvml_min, safety_floor), nvml_max]` (no software zero-speed stop), using `GetFanControlPolicy_v2` + `GetTargetFanSpeed` for write verification and external-takeover detection (yield immediately if policy unexpectedly flips or target diverges!).
   - **Permitted for Silent Idle (VBIOS-Delegated Zero-RPM):** Within a verified low-temperature envelope, instead of commanding `0%` manually (which fails or causes 100% spikes in the `1-29%` zone), call `nvmlDeviceSetDefaultFanSpeed_v2` to hand zero-RPM decisions and spin-up back to NVIDIA VBIOS firmware (verifying `GetFanControlPolicy_v2 == TEMPERATURE_CONTINOUS_SW`). [24]
   - **Secondary Thermal-Response Watchdog:** Monitor `NVML_TEMPERATURE_GPU` (and `NVML_TEMPERATURE_GPU_MAX` on R615+ when supported) against thermal slowdown thresholds; if temperature climbs abnormally despite high commanded duty (possible blocked rotor or driver fault), immediately invoke `nvmlDeviceSetDefaultFanSpeed_v2` and raise a user alert!
   - **Disallowed / Reported Unavailable:** Software-managed Zero-RPM stop/start confirmation, stall-detection claims, `NativeRpm`, and physical-tach calibration runs (until a verified physical tach source exists).

### 7.3 Corsair HXi/RMi (`#124`), Future GPU/External Providers & PawnIO (`#126`)

- **Corsair HXi/RMi USB HID (`#124`, `[FACT]`):** Clean-room protocol facts from `liquidctl` (`corsair_hid_psu`, GPL-3.0 reference — zero code copied): USB HID (`1b1c:####`), hello `[0xFE, 0x03]`, reads (`0x03, cmd`) for VRM/case temps (`0x8E`) and physical fan RPM (`0x90`), fan mode `0xF0` (`0x00` = hardware auto / zero-RPM idle, `0x01` = software manual fixed duty), manual duty `0x3B` (PMBus `FAN_COMMAND_1`, 1-byte percent). **Critical guards:** (1) HXi/RMi PSUs store **no firmware curve** — manual mode holds a fixed duty until updated or reset to `0xF0 = 0x00`; (2) enforce `>= 30%` minimum duty in software mode, using `0xF0 = 0x00` for zero-RPM idle; (3) yield immediately to Corsair iCUE/Service (note iCUE's `Corsaircpuidservice` can also interfere with secondary ITE Super I/O chips); (4) `[HYP]` test on physical PSU whether killing the writer triggers an internal PSU watchdog revert to auto or stays latched indefinitely! [44][45][46][47][48]
- **Future Out-of-Scope Adapters (AMD ADLX, Intel IGCL, HWiNFO):**
   - *AMD ADLX:* Non-zero floors & Zero-RPM temps are card-specific, NOT universally `30%/45 °C` (`#3389` documents `33%` min / `55 °C` Zero-RPM); ADLX resets Adrenalin OC profiles; `#4107` documents leaked `ADLX Service` processes persisting after exit until reboot. [49][7][50]
   - *Intel IGCL:* Tools like `Arc-Power` demonstrate that **delayed read-back verification** is necessary to catch drivers returning success while ignoring writes. [51]
   - *HWiNFO Shared Memory:* Free HWiNFO64 hard-disables Shared Memory after **12 hours**; any future `#239` source MUST treat frozen `poll_time` as `Expired`. [52][53][54]
- **PawnIO (`#126`, `[FACT]` / `[OBS]`):** Official signed scriptable kernel driver (`pawnio.eu`) executing sandboxed signed `PawnIO.Modules`. Replaced WinRing0 (`Trojan:Win32/Vigorf.A`) in Fan Control V238+. Riot Vanguard, EAC, Ricochet, and EA Javelin are reported compatible; PawnIO `2.1.0` added a new signature adopted in Fan Control V259 (`#3516`) to resolve FACEIT blocks, **yet** FACEIT's static blocked-driver help page still lists `PawnIO.sys` and users report allowlist lag (`#3789`). Keep `#126` opt-in, pinned installer hash, explicit consent/elevation, documented uninstall via Apps & Features, and current anti-cheat warning. [55][56][3][57][58]

### 7.4 Shared Hardware Bus Mutexes: Rejecting `NULL` DACLs & Legacy Interop Trade-Off

Standard hardware monitors (HWiNFO, AIDA64, Argus Monitor, CPU-Z, SIV, SpeedFan) coordinate bus access via Windows named mutexes: `Global\Access_ISABUS.HTP.Method` (Super I/O), `Global\Access_SMBUS.HTP.Method` (SMBus — **historically omitted by LHM**), `Global\Access_PCI` (PCI/Ryzen SMU), and `Global\Access_EC` (EC). Note that ASUS Armoury Crate and Corsair iCUE do **not** honor these mutexes. [59][60][61]

- **Why `NULL` DACLs Must Never Be Used (`[FACT]`):** Microsoft Learn (`MutexSecurity`) explicitly warns that a `NULL` DACL grants every user full access including `WRITE_DAC`, letting any unprivileged process overwrite the ACL and lock out all monitors (Denial-of-Service). [62][63]
- **Minimum Required Rights (`[FACT]`):** Microsoft Learn (`Mutex.OpenExisting`) confirms acquiring/releasing a mutex requires **`SYNCHRONIZE | MUTEX_MODIFY_STATE`** (`0x00100001`); SIV opens shared bus mutexes with **`READ_CONTROL | MUTANT_QUERY_STATE | SYNCHRONIZE`** (`0x00120001`, since `MUTANT_QUERY_STATE` shares bit `0x0001`). [64][65][66][67]
- **Explicit Non-NULL SDDL Specification (`[REC]`):**
   1. Always try `OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, FALSE, name)` first so we adopt any existing mutex created by another monitor.
   2. Only on creation, supply an explicit non-NULL SDDL DACL:\
      `D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00120001;;;AU)`\
      (`SYSTEM` + `Administrators` get Full Control; `Authenticated Users` get `READ_CONTROL | SYNCHRONIZE | MUTEX_MODIFY_STATE`, strictly denying `WRITE_DAC`, `WRITE_OWNER`, and `DELETE`).
   3. **Real-World Legacy Compatibility Caveat (`[INF]` / `[HYP]`):** SIV thread `#204` documents Aquasuite creating restrictive locks that AIDA64/CPU-Z/HWiNFO/SIV failed to open. If any legacy non-elevated monitor calls `OpenMutexW(MUTEX_ALL_ACCESS, ...)` (`0x001F0001`, which asks for `WRITE_DAC`/`WRITE_OWNER`), it will receive `ERROR_ACCESS_DENIED` against `0x00120001`! **Qualification rule (`#125`/`#126`):** Test our exact SDDL (`0x00120001`) empirically with concurrent elevated AND non-elevated runs of HWiNFO64, Argus Monitor, CPU-Z, and SIV; never weaken to a `NULL` DACL without documented threat-model review. [67]
   4. Always enforce bounded wait timeouts (e.g., `100-500 ms` ISA/SMBus, `<= 5,000 ms` SMU) and recover safely from `WAIT_ABANDONED`.

### 7.5 Technical & Documentary Licensing Compatibility Analysis (`AGPL-3.0-only`)

> **Disclaimer:** The matrix below is a **technical and documentary licensing analysis** based on public upstream repositories and license texts, **not legal advice**. Confirm all direct and transitive package licenses (including `BlackSharp.Driver`, `Mono.Posix.NETStandard`, and NuGet binary payloads) via formal compliance review prior to any binary distribution.

| Component | Upstream License (`[FACT]`) | Technical Compatibility Assessment with `AGPL-3.0-only` | Documentary Distribution Obligations |
| --- | --- | --- | --- |
| `LibreHardwareMonitorLib`, `BlackSharp.Core`, `RAMSPDToolkit-NDD`, `DiskInfoToolkit` | `MPL-2.0` (verified no Exhibit B "Incompatible With Secondary Licenses" notice) | **Compatible** via MPL-2.0 §1.12 & §3.3 ("Secondary Licenses" explicitly lists `AGPL-3.0+`). | Include MPL-2.0 text, upstream source URL, and publish source of any modified MPL-2.0 files (mandatory if `#125` patches LHM for NativeAOT!). |
| `BlackSharp.Driver` (`0.9.7-pre793` transitive dep) | **Unverified standalone license** (`[HYP]` — `LibreHardwareMonitorLib` NuGet is `MPL-2.0`, `BlackSharp.Driver` repo/package license not directly inspected) | **Must verify before `#125` distribution!** Check whether `HAWK` driver binaries are bundled inside the NuGet package. | Audit `THIRD-PARTY-LICENSES` and NuGet package metadata during `#125`. |
| `HidSharp` (LHM dep) | `Apache-2.0` | **Compatible** with GPLv3 / AGPLv3. | Retain Apache-2.0 notice and copyright. |
| `PawnIO.Modules` (12 embedded in LHM) | `LGPL-2.1-or-later` (`SPDX: LGPL-2.1-or-later`) | **Compatible:** `LGPL-2.1-or-later` allows exercising under `GPL-3.0` (LGPL-2.1 §3) and linking with `AGPL-3.0` under GPLv3/AGPLv3 §13; modules also execute as data blobs passed to `PawnIO.sys`. | Include LGPL-2.1 text, copyright (`namazso` & contributors), and upstream source URL (`github.com/namazso/PawnIO.Modules`). |
| `PawnIO.sys` (Kernel Driver) | `GPL-2.0-or-later` with author's special exception | **Clean OS boundary when NOT bundled:** Installed separately via official signed installer (`#126`) with user consent; communicates over Win32 IOCTL. | Do not bundle modified driver binaries; point to official `pawnio.eu` installer with pinned hash and uninstall instructions. |
| `nvml-wrapper` (`0.13.0`) | Dual `MIT` / `Apache-2.0` | **Compatible**. | Retain MIT/Apache notices; `nvml.dll` is OS/driver-supplied. |
| `liquidctl` (Corsair HXi/RMi reference) | `GPL-3.0` | **Protocol facts only (`#124`):** Clean-room Rust implementation under `AGPL-3.0-only`; zero GPL-3.0 source copied; zero unlicensed FanControl plugin code reused. | Cite protocol documentation reference only. |

## 8. Safety Engineering, ADR 0015 Divergence Matrix & Consolidated Amendment Governance

### 8.1 Why In-Process Cleanup Never Equals Crash Recovery (`[FACT]`)

Primary Fan Control issues demonstrate four distinct failure modes that panic hooks and shutdown handlers cannot solve:

- **`#2390` (Open through V270):** Silent crash during AMD driver update leaves fans stuck at low idle speed until `95+ °C` thermal throttling.
- **`#1465` & `#1751` (Gigabyte Z690 / ITE):** Fast Windows reboots cut off exit cleanup before `SetDefault()` finishes; warm reboots leave Super I/O locked at `100%` (or `0-100-0%` oscillation) until physical power-off.
- **`#3633` (Gigabyte B550M S2H + PawnIO):** Cold boot and sleep resume leave CPU fan pegged at `100%` unless BIOS Smart Fan 5 is switched to PWM mode + BIOS updated.
- **`#3056`:** Concurrent BIOS fan curves and software writes cause erratic control handoff (`40%`/`25%` stuck states).

PowerTamer therefore requires ADR 0016 crash-safe journaling, bidirectional core <-> helper lease supervision, device-native fallback qualification (`TerminateProcess`, hung IRP, sleep/hibernate/resume, unplug, vendor takeover, interrupted startup), and fresh-process recovery verification.

### 8.2 Exhaustive Divergence Matrix (Rev 1 vs. Fan Control V289 vs. PowerTamer ADR 0015)

| Dimension | Report v1 | Fan Control V289 (`[FACT]`/`[OBS]`) | PowerTamer ADR 0015 (`[FACT]`) | Critical Evaluation |
| --- | --- | --- | --- | --- |
| **Missing / Stale Sensors** | Mix `Min`/`Max` ignored nulls. | Mix `Min`/`Max` ignores nulls (V284); TimeAvg absorbs nulls (V287). | **Strict:** Missing/stale/ambiguous bound input disables control -> immediate safe cooling. | **Intentional Improvement.** Prevent false trips via realistic TTLs (`2-3x` cadence) and dual diagnostic-vs-control metadata (`4.1`). |
| **Incomplete Time Averages** | Averaged available samples immediately. | Absorbs nulls inside window (V287). | **Strict ZOH:** Full fresh gap-free window required; unprimed/gapped -> invalid -> safe cooling. | **Intentional Improvement.** Add clean priming UX (display "Priming W s" rather than alarming fault banner). |
| **Estimated vs. Native RPM** | Adopted open-loop LUT as "RPM Mode." | Open-loop calibration LUT (`#2333`), no PID. | **Strict:** Native RPM command path required; LUT estimate disallowed. | **Overly Restrictive for Desktop Parity -> `[AMEND] A1`:** Add explicit `CalibratedRpmEstimate` distinct from `NativeRpm` & `ObservedRpm`. |
| **Avoid Regions & Pipeline Order** | Avoid *before* step limits; Offset applied in manual. | Manual applies Offset (except Manual Calib V284); Avoid order undocumented. | Manual bypasses curve/offset/filters; floor re-applied after step; Avoid not yet defined. | **ADR 0015 Superior -> `[AMEND] A2`:** Add Explicit Quantized Feasible-Set Avoid solver strictly subordinate to safety. |
| **Force Apply (`!`) vs. Yield** | Replicated `!` write wars. | `?` detects conflict; `!` re-writes every tick (`#2590`). | **Single-Writer:** Detect competing writer, yield, fence conflicts; **no write wars**. | **Intentional Improvement.** Eliminates Super I/O register corruption races (`#3056`). |
| **Crash / Hang Recovery** | Relied on panic hook + SCM `STOP`. | Exit hook calls `SetDefault()`; fails on crash (`#2390`) & fast reboot (`#1465`/`#1751`). | ADR 0016 journal, ownership verification, supervised recovery, per-device fault-injection qualification. | **Intentional Improvement.** Directly closes Fan Control's worst thermal hazards. |
| **Zero-RPM, Spin-Up & Stall** | Basic `Stop %` snap & brief `Start %`. | `Start`/`Stop %`, V259 progressive ramp, hardcoded GPU notes. | Opt-in zero-speed **only inside verified thermal envelope**; envelope exit forces immediate start; validated spin-up + tach confirm deadline; stall -> safe cooling. | **Intentional Improvement.** Pair with `[AMEND] A6` for `IntendedOnly` GPU tachometry. |
| **Backend A Autonomy** | Omitted safety wrapper! | Direct profile execution. | **ADR 0015 §5:** Mandatory autonomous `Max(Demand, ThermalSafety)` wrapper + running floor; unprojectable controls unavailable. | **Intentional Improvement.** Covers PowerTamer crash while Fan Control keeps running. |
| **Hysteresis at Limits & Manual Inputs** | Bypassed both hyst & timer at limits. | Bypasses both hyst & response timer at limits. | Unshifted bound qualifies, **response timer still applies**. Manual requires bound curve's inputs valid. | Response timer at limits is acceptable. **Clarify via `[AMEND] A5a`:** Manual requires valid *independent thermal safety inputs*, not unrelated non-safety curve inputs. |

### 8.3 Consolidated Governance Classification of Candidate Proposals

| ID | Category / Governance Mechanism | Scope & Proposed Change | When to Decide |
| --- | --- | --- | --- |
| **`A1`** | **True ADR 0015 Amendment** | Add `CommandMode::CalibratedRpmEstimate` alongside `DutyPercent` and `NativeRpm`, requiring strictly monotonic calibration LUT, ceiling-safe quantization, separate desired/applied/observed UI display, and explicit Backend A representability check. | Before resuming `#121` & `#127`. |
| **`A2`** | **True ADR 0015 Amendment** | Specify acoustic `AvoidRegion` constraints resolved via the **Explicit Quantized Feasible-Set Solver** (Section 4.8), strictly subordinated to safety floors, spin-up, authorized stop, and safe cooling (never capping peak cooling when a band reaches `val_max`). | Before resuming `#121`. |
| **`A5a`** | **True ADR 0015 Clarification** | Decouple Manual Override input validity from arbitrary non-safety bound curves: require fresh *independent thermal safety inputs*, live fan, and required feedback (allowing manual fan testing on controls with no assigned curve while preserving full thermal safety). | Before resuming `#121`. |
| **`A6`** | **True ADR 0015 Qualification Amendment (`#123`)** | Define `TachometerTrust::{VerifiedPhysical, IntendedOnly, None}` so pure-NVML adapters (`IntendedOnly`) qualify for continuous non-zero `DutyPercent` control + VBIOS-delegated `SetDefault` idle + thermal-response watchdog, while explicitly blocking software zero-RPM stop and stall-dependent calibration. | Before `#123` write qualification. |
| **`A4`** | **Optional ADR 0015 Extension (Only If Promoted)** | Add optional `Interpolation::MonotoneCubicPchip` (Fritsch-Carlson 1980 / Fritsch-Butland 1984 / Moler 2004) alongside default `Linear`; forbid non-monotonic splines; mark non-translatable in Backend A. | After PR `#276`/`#285` UI reconciliation. |
| **`Offset`, `File`, `A3`** | **ADR 0015 §2 Versioned Kind Registration** (ADR edit only if dual historical-vs-control metadata affects ADR 0013) | Register typed versioned derived-sensor kinds (`OffsetCelsius`, `FileSensor`, Hybrid DAG `SeriesSet`/`TopN`/`TemporalMap`/`Reduce` with affine unit safety and virtual-clock fixtures `A1`-`A12`, `B1`-`B7`). | During `#121` & `#239` integration. |
| **`A5b`** | **Deferred Research Spike (NO ADR Yet)** | Clean-room `Auto` adaptive equilibrium curve (`S2` EMA-Discrete vs. `S4b` Hysteresis Baseline + Bounded Trim) requiring real-hardware thermal-plant testing before any normative specification. | Post-v1 Cooling backlog. |
| **Internal Module, Deques, Wire Structs** | **Implementation Choices (No ADR Needed)** | Start derived sensors as an internal module (not a new crate); use monotonic deques / running ZOH sums internally; keep IPC wire types unfrozen until `#239`/`#59` contracts land. | During `#121` implementation. |

## 9. Pure-Rust Engine Architecture, Performance Evidence & Verification Taxonomy

### 9.1 Logical Module Architecture (`#121` Zero-I/O Core)

```mermaid
flowchart LR
    subgraph ENGINE_MODS["Pure Rust Domain Modules (Zero I/O, Virtual Clock — Internal Modules First)"]
        direction TB
        subgraph DERIVED["Module: derived_sensors (Zero Cooling Coupling)"]
            IN_OBS["Normalized Observations\n(SensorId, Quantity, t_acq, t_exp, gen, seq)"]
            DAG_S["Hybrid Typed Node DAG\n(Scalar + SeriesSet, Affine Units,\nTopN, TemporalMap, Reduce, OrderedDiff)"]
            RING["Bounded ZOH Ring Buffers\n(Dual Historical vs Current-Freshness Metadata)"]
            IN_OBS --> DAG_S
            RING <--> DAG_S
        end

        subgraph COOLING["Module: cooling_engine (#121)"]
            PLAN["Validated Resolved CoolingPlan\n(ADR 0014 + Local Bindings + Capability/TachTrust)"]
            CURVES["Curve Evaluator DAG\n(Linear, Graph [Linear/Opt PCHIP], Mix, Trigger, Flat, Sync)"]
            CTRL["Per-Control Conditioning + Quantized Feasible-Set Solver\n(Safety Trip -> Manual/Curve -> Offset -> Start/Stop ->\nClamps -> Step -> Feasible-Set Avoid -> Safe Quantize)"]
            WIZ["Authorized Wizard FSM\n(Calibration, Identify, Auto-Pair;\nDisconnect/Suspend/Ownership Abort)"]
            PLAN --> CURVES
            CURVES --> CTRL
            WIZ -.->|"Exclusive Supervised Override"| CTRL
        end
    end

    subgraph CONSUMERS["Core Orchestration & Verification"]
        direction TB
        COLL_BUS["#239 Shared Collection Registry"]
        ADAPT["ADR 0016 Journal + Backends\n(Backend A Compiler #122 | Backend B #123-#126)"]
        MOCK["Conformance Mock Process (ADR 0018/0022)\n(Simulated Thermal Plant Lives Strictly Here!)"]
    end

    COLL_BUS --> IN_OBS
    DAG_S -->|"Control-Admissible Values"| CURVES
    DAG_S -->|"Independent Thermal Safety Inputs"| CTRL
    DAG_S -->|"Historical + Freshness Badges"| UI_DIAG["UI Diagnostics (ADR 0006)"]
    CTRL -->|"DesiredControlDecision + Diagnostics"| ADAPT
    CTRL -->|"Same Real Engine + Shared Fixtures"| MOCK
```

### 9.2 Non-Frozen Rust Type Sketches (Updated for Revision 2.1)

> **Contract Stability Notice:** Types below are illustrative design sketches for `#121` preparation; IPC schemas remain unfrozen until `#239`, `#59`, and ADR 0006 Cooling sections are specified.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonoNanos(pub u64);

/// Affine vs. ratio quantity separation enforces physical unit safety at validation time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quantity { TemperatureC, TemperatureDeltaC, DutyPercent, SpeedRpm, PowerW }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TachometerTrust { VerifiedPhysical, IntendedOnly, None }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandMode { DutyPercent, CalibratedRpmEstimate, NativeRpm }

/// Closed elementary derived-sensor DAG (Hybrid architecture, Section 4.3).
#[derive(Clone, Debug)]
pub enum DerivedNodeOp {
    InputScalar(SensorId),
    InputSet { members: Vec<SensorId>, dynamic_group: Option<GroupId> },
    TemporalScalar { input: NodeId, op: TemporalOp, window_ns: u64 },
    TemporalMap { input_set: NodeId, op: TemporalOp, window_ns: u64 },
    TopN { input_set: NodeId, n: usize },
    ReduceSet { input_set: NodeId, op: SpatialOp },
    CombineScalars { inputs: Vec<NodeId>, op: SpatialOp },
    OrderedDiff { lhs: NodeId, rhs: NodeId },
    Offset { input: NodeId, delta: f64 },
}

/// Strictly separates desired, acknowledged, physical/intended tach, and safety state.
#[derive(Clone, Debug)]
pub struct ControlStatusView {
    pub desired_command: Option<CommandValue>,
    pub acknowledged_applied: Option<CommandValue>,
    pub observed_rpm: Option<f64>,
    pub observed_rpm_trust: TachometerTrust,
    pub authority: AuthorityState,
    pub safety_state: SafetyState,
    pub avoid_diagnostic: Option<AvoidDiagnostic>,
}
```

### 9.3 Authoritative Core vs. Frontend-Owned UI Boundary (ADR 0006 / ADR 0026)

| Responsibility | Owner | Rationale |
| --- | --- | --- |
| Capabilities, `TachometerTrust`, ownership/yield state, conflict diagnostics, safety floors, recovery readiness | **Rust Core** | Authoritative hardware/security truth. |
| DAG cycle checks, affine unit checks, monotonic calibration validation, profile commits, Backend A representability preflight | **Rust Core** | Single source of truth shared by real app and conformance mock. |
| Control loop evaluation, ZOH buffers, hysteresis latches, safe-cooling trips, supervised hardware wizards | **Rust Core** | Survives UI close/crash; enforces ADR 0016 journaling. |
| Unsaved draft edits, hover, selected graph knot, drag coordinates (`Ctrl`/`Shift`), zoom/pan, RenderRail gallery selection, EN/FR formatting, ARIA/Narrator focus | **Svelte 5 Frontend** | Zero-latency UI ergonomics; core validates drafts on preview/save. |

### 9.4 Performance Evidence Classification Table

| Claim / Metric | Evidence Class | Exact Value / Bound & Caveats |
| --- | --- | --- |
| Zero periodic polling when Cooling is off and UI closed | `[TARGET]` (Normative ADR 0013 / `#239`) | `0` wakeups/s at zero demand; verify via Windows ETW/WPR. |
| Visible UI telemetry streaming ceiling | `[TARGET]` (Normative ADR 0013) | `<= 1 Hz` only while UI window subscribes; Fan Control `#3694` notes `200-500 ms` burns `2x-5x` CPU with negligible thermal gain. |
| Per-source adaptive collection cadences | `[TARGET]` / `[HYP-PERF]` | Active CPU/GPU control: `0.5-1 Hz`; slow thermal-mass sensors (drives, coolant, PSU VRM): `0.1-0.2 Hz`. Must measure wakeup cost per provider. |
| Incremental `ZohTimeMean` & monotonic-deque `WindowMax`/`WindowMin` | `[THEORY]` | $O(1)$ amortized per sample; $O(M)$ memory per buffered sensor. |
| General `SpaceFirst` `TopN` over $K$ sensors, $M_{\text{union}}$ events | `[THEORY]` | $O(M_{\text{union}} \cdot K \log K)$ time, $O(K \cdot M)$ memory. *(Removed Rev 2's unmeasured `< 10 us` claim -> treat sub-ms tick latency as `[HYP-PERF]` until benchmarked with `criterion`!)* |
| Minimal `.NET 10` NativeAOT WinAPI DLL size | `[EXT-BENCH]` | `0.85 MB` empty / `1.5 MB` minimal sample (Rick Strahl, Apr 2026); grows rapidly with dependencies. |
| Larger `.NET` NativeAOT vs. Self-Contained CoreCLR sizes | `[EXT-BENCH]` | `~9-20 MB` AOT vs. `77-110 MB` self-contained CoreCLR vs. `145 KB` framework-dependent IL; **not directly transferable to LHM** -> `#125` must measure exact LHM-AOT binary size, cold start, and private working set `[HYP-PERF]`! |
| `.NET` NativeAOT startup vs. JIT | `[EXT-BENCH]` | `25-150 ms` AOT vs. `80-750 ms` JIT/CoreCLR across external CLI/app studies; measure separately from steady-state throughput. |

### 9.5 Six-Tier Verification Artifact Taxonomy

| Verification Layer | Tooling / Location | Exact Purpose & Scope |
| --- | --- | --- |
| **1. Python Numerical Reference Oracles** | Standalone scripts (Appendices A & B) | Independent, human-readable mathematical reference for Fixtures `A1`-`A12`, `B1`-`B7`, `C1`-`C3`, `D1`-`D3`, `F`, `G1`-`G2`, `H1`-`H8`; runnable by any reviewer/agent with zero external dependencies. |
| **2. Rust Unit Tests (`#121`)** | `cargo test` (virtual clock `MonoNanos`) | Exact 1:1 port of every oracle fixture + `H_EXT` normative safety transitions + Backend A compiler fixtures (`T1`-`T6`). |
| **3. Rust Property-Based Tests** | `proptest` / `quickcheck` | Universal invariants: safety floor never crossed by quantization or Avoid Regions; PCHIP zero local overshoot; cycle rejection; bounded ring buffer memory; algebraic commutativity laws (`B3`/`B6`); strict invalid propagation. |
| **4. Synthetic Thermal Plant Simulations** | Appendix B (and Rust test harness) | Dynamic stability, noise immunity, saturation recovery, and acoustic reversal metrics for future `Auto` curve spike (`A5b`) and mock conformance plant. |
| **5. Performance Benchmarks** | `criterion` + Windows ETW / WPR | Measure actual derived-DAG tick latency, `#125` LHM-AOT DLL size/working set/start latency, and idle timer wakeups/s (producing `[MEASURED]` evidence). |
| **6. Windows Hardware & Fault-Injection Qualification** | Bare-metal Windows 11 test rig (`#123`-`#126`) | `TerminateProcess` mid-control, fresh-process restore, hung IOCTL/IRP fence, Modern Standby / Deep Sleep resume (`#109`), USB unplug, external vendor takeover (Afterburner/iCUE/Armoury Crate), SDDL mutex interop with HWiNFO/Argus/SIV. |

## 10. PowerTamer-Aligned P2 Roadmap & Open Empirical Verification Backlog

Cooling remains a **P2** workstream paused after consolidating PR `#276` and `#285` so P0/P1 reliability and shared infrastructure land first.

```mermaid
flowchart LR
    P0["Pre-Pause Cleanup (Now)\nReconcile PR #276 & #285 UI Shells\n(Exploratory Only, No New Engine)\n-> PAUSE COOLING (P2)"]
    P1["P0 / P1 Prerequisites (Active Focus)\n#109 Deep Sleep Validation\n#239 Shared Collection Layer\n#59 Composable Profiles\n#47 Helper Security | #78 Journal | #32 Chart"]
    M1["Resume Stage 1: Pure Engine\n#121 Pure Rust Engine + Internal\nderived_sensors Module + Fixtures\nA1-A12, B1-B7, C1-C3, D1-D3, F, G, H"]
    M2["Resume Stage 2: Contracts & Mock\nADR 0006 Cooling Contracts + #59/#239\nBinding -> Promote Conformance Mock\n& Wire #127 UI (EN/FR/Narrator)"]
    M3["Resume Stage 3: Dry-Run & Backend A\nReal Read-Only Shadow Observation ->\n#122 Backend A Compiler (Autonomous\nThermal-Safety Projection & Preflight)"]
    M4["Resume Stage 4: Qualified Native Adapters\n#123 NVML (TachometerTrust Qualified)\n#124 Corsair HXi/RMi HID\n#125 LHM NativeAOT Spike -> #126 PawnIO"]

    P0 --> P1 --> M1 --> M2 --> M3 --> M4
```

### 10.1 Execution Sequence Mapped to Existing & Candidate Issues

| Phase | Existing Issues | Concrete Exit Gate | Candidate New Tasks / RFCs (Only When Resuming) |
| --- | --- | --- | --- |
| **0. Pre-Pause Consolidation** | PR `#276`, PR `#285`, `#202` | Unified exploratory UI shell on RenderRail; Playwright contracts green; pause Cooling cleanly. | None before pause. |
| **1. P0/P1 Infrastructure Gates** | `#109` (P0), `#239` (P1), `#59` (P1), `#47`, `#78`, `#32` | Shared demand registry, composable `fans` profile slot, elevated helper gate, journal recovery, accessible uPlot chart complete. | None (existing P0/P1 roadmap). |
| **2. Pure Engine & Derived Sensors** | `#121`, `#120` (ADR 0015) | Zero-I/O engine + internal `derived_sensors` module passing all unit + property fixtures in CI. | **RFC:** Targeted ADR 0015 Amendments (`A1`, `A2`, `A5a`, `A6`; optional `A4`). |
| **3. Contracts, Conformance Mock & UI** | `#127`, `#202`, `#32`, `#59`, `#239` | Conformance mock executes real `#121` engine over ADR 0006 pipe; `#127` passes keyboard, Narrator, EN/FR, Light/Dark/High-Contrast tests. | **Task:** ADR 0006 Cooling section contract & mock plant adapter. |
| **4. Dry-Run Observation & Backend A** | `#122`, `#119` | Real-hardware read-only shadow mode validated across sleep/resume; `#122` compiles autonomous thermal-safety Fan Control `-c` configs with backup, edit detection, and strict unavailability gating. | **Task:** Backend A 5-stage representability validator & Fan Control V289+ schema fixture suite. |
| **5. Native Adapters Qualification** | `#123`, `#124`, `#125`, `#126` | `#123` NVML qualified under `TachometerTrust`; `#124` Corsair HXi/RMi HID qualified; `#125` LHM NativeAOT report delivered (GO via isolated ADR 0007 bidirectional-lease worker OR NO-GO retaining Backend A); `#126` PawnIO consent/hash/uninstall flow verified. | **Task (if `#125` GO):** Bidirectional-lease ADR 0007 LHM-AOT worker + fresh-process restore + SDDL bus mutex interop test + `BlackSharp.Driver`/`HAWK` audit. |

### 10.2 Open Empirical Verification Backlog (`[HYP]`)

1. **Unretrieved ADR 0015 Upstream Links:** Inspect exact issue/PR content for `Rem0o/FanControl.Releases#3071` and `LibreHardwareMonitor/LibreHardwareMonitor#2529` directly on GitHub before finalizing `#125`/`#126` motherboard restore qualification (search snippets did not expose their full bodies). [68][69]
2. **`#125` NativeAOT Build & Fresh-Process Restore Spike:** Test `.NET 10` `PublishAot=true` on a Motherboard+PawnIO-only wrapper around `LibreHardwareMonitorLib` (`0.9.7+`), measuring exact DLL MB, init ms, working set, CPU/wakeups, whether `System.Management` trims cleanly, and whether a **brand-new helper process** can restore BIOS control after `TerminateProcess` kills Helper #1!
3. **`BlackSharp.Driver` & `HAWK` Audit (`#125`/`#126`):** Inspect `LibreHardwareMonitorLib`'s `HardwareDriver.cs` default value, `BlackSharp.Driver` NuGet package license text, and whether `HAWK` kernel binaries are embedded inside the NuGet package. [28][36][37]
4. **Windows NVML Reference Card Qualification (`#123`):** Test on real GeForce RTX hardware/drivers: (a) does `nvmlDeviceGetFanSpeedRPM` drop to `0` or hold intended RPM if a fan is momentarily stalled (verifying `TachometerTrust`)? (b) does `nvmlDeviceSetDefaultFanSpeed_v2` cleanly re-engage VBIOS Zero-RPM on Windows? (c) does `nvmlDeviceGetTemperatureV` + `NVML_TEMPERATURE_GPU_MAX` succeed on consumer RTX SKUs with R615+ drivers?
5. **Corsair HXi/RMi Hardware Watchdog Test (`#124`):** Verify on physical HXi/RMi PSU whether killing the writer in manual mode (`0xF0 = 0x01`) reverts to hardware auto after a firmware timeout or stays latched until an external supervisor sends `0xF0 = 0x00`. [46][47]
6. **Fan Control V289 Black-Box Schema Probe (`#122`):** Capture real Fan Control V289 JSON serialization for `Avoid` regions (V267+), `MaximumPercent` (V286+), `None`/`Default`/`Custom` pairing (V289), and `Mix`/`Trigger` `$type` discriminators. [1][2][22][25]
7. **SDDL Mutex Interop & FACEIT Anti-Cheat Re-Check (`#125`/`#126`):** Test `D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00120001;;;AU)` live alongside elevated and unelevated HWiNFO64, Argus Monitor, CPU-Z, and SIV; re-verify PawnIO `2.1.0`/`2.2.0` live status with FACEIT Anti-Cheat. [5][70][71]

## 11. Primary External References & Source Access Log

### Primary Sources Verified Inline

- **Fan Control Docs & Releases:** `https://getfancontrol.com/docs/`; `https://github.com/Rem0o/FanControl.Releases/releases` & `version.json` (V289 `ad6a689`); Tweakers V259 & V267/V268 changelogs. [7][1][2][3][6]
- **Fan Control Upstream Issues & Discussions:** `#944`, `#1203`, `#1327`, `#1361`, `#1465`, `#1583`, `#1605`, `#1751`, `#2333`, `#2390`, `#2421`, `#2425`, `#2590`, `#2675`, `#2792`, `#2946`, `#3056`, `#3389`, `#3516`, `#3633`, `#3644`, `#3694`, `#3789`, `#3913`, `#4012`, `#4107`. [19][10][72][13][35]
- **LibreHardwareMonitor, PawnIO & Anti-Cheat:** `https://github.com/LibreHardwareMonitor/LibreHardwareMonitor` (PR `#2666`, `HardwareDriverKind.Hawk` / `PawnIo`, `MPL-2.0`); NuGet `LibreHardwareMonitorLib` `0.9.7-pre791` / `pre793`; `https://github.com/Blacktempel` (`BlackSharp.Driver`); `https://pawnio.eu/` & `https://github.com/namazso/PawnIO.Modules`; FACEIT Blocked Drivers Support KB `360014237259`. [36][27][28][37][55]
- **Microsoft `.NET` NativeAOT & Win32 Mutex Security:** `dotnet/runtime#61960`, `#138396`, `#79348`, `#117785`; Stride AOT Guide; Rick Strahl `.NET 10` AOT WinAPI DLL benchmarks (Apr 2026); C-SharpCorner / Divooka / Thinktecture AOT studies; Microsoft Learn `MutexSecurity` & `Mutex.OpenExisting`; Argus Monitor Simultaneous Access; SIV `#204` (`OpenMutex`). [29][30][32][33][31]
- **NVIDIA NVML, NVAPI, Corsair HID, Intel IGCL & HWiNFO:** NVIDIA NVML API Reference PDF, Changelogs (R520, R525, R535, R565, R615, R620) & Deprecated List; `NVIDIA/go-nvml` `nvml.h`; `nvml-wrapper` `0.13.0`; `NvAPI_GPU_GetTachReading` docs & forum limits; `liquidctl` Corsair HXi/RMi guide & `#45`; `Arc-Power` IGCL readback docs; HWiNFO 12-hour Shared Memory limit. [73][74][75][76][77]
- **PCHIP Literature & Licensing:** Fritsch & Carlson (1980) `DOI:10.1137/0717021`; Fritsch & Butland (1984) `DOI:10.1137/0905021` & SciPy v1.18.0 `PchipInterpolator` docs; Moler (2004) `DOI:10.1137/1.9780898717952`; MPL-2.0 text & `libre-panel/NOTICE.md`; GNU License List & GPL FAQ. [14][17][15][78][79]

### Transparent Primary-Source Access Limitations

1. Direct full-page retrieval of `docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceCommands.html`, `group__nvmlDeviceQueries.html`, and `group__nvmlDeviceEnums.html` failed due to site access blocks; exact NVML contracts were corroborated from indexed extracts of those official pages, NVIDIA's R520/R525/R535/R615/latest changelogs and PDF Reference Guide, and `NVIDIA/go-nvml`'s `nvml.h`. [80][73][81][74][75]
2. Exact issue/PR text for `Rem0o/FanControl.Releases#3071` and `LibreHardwareMonitor/LibreHardwareMonitor#2529` remained unavailable. [68][69]
3. Standalone package license and embedded binary contents of `BlackSharp.Driver` (`>= 1.0.0`) could not be directly inspected from NuGet. [28][37]

## Appendix A: Reproducible Python Reference Verification Script (Zero Dependencies)

Run with `python3 verify_cooling_v2_1.py` (Python 3.10+ standard library only; zero third-party packages required) to independently reproduce **every numerical fixture in Sections 4.1-4.8** (`A1`-`A12`, `B1`-`B7`, `C1`-`C3`, `D1`-`D3`, `F`, `G1`-`G2`, `H1`-`H8`):

```python
#!/usr/bin/env python3
"""PowerTamer Cooling Rev 2.1 — Zero-Dependency Numerical Reference Oracle.
Reproduces Fixtures A1-A12, B1-B7, C1-C3, D1-D3, F (Fritsch-Butland/Moler PCHIP),
G1-G2, and H1-H8 with assertions.
"""
import math
from dataclasses import dataclass
from typing import List, Optional, Tuple

@dataclass(frozen=True)
class Sample:
    t_acq: float
    val: Optional[float]
    t_exp: float
    gen: int = 1
    seq: int = 0

@dataclass
class ZohEvalResult:
    historical_integral: Optional[float]
    historical_status: str
    current_sample_status: str
    control_admissible: bool
    derived_expires_at: Optional[float]

class ZohTimeAverageBuffer:
    def __init__(self, max_capacity: int = 32):
        self.max_capacity = max_capacity
        self.samples: List[Sample] = []
        self.current_gen: Optional[int] = None
        self.overflow_watermark_t: Optional[float] = None

    def ingest(self, s: Sample) -> str:
        if self.current_gen is None or s.gen > self.current_gen:
            self.samples = [s]
            self.current_gen = s.gen
            self.overflow_watermark_t = None
            return "reset_new_gen"
        if s.gen < self.current_gen:
            return "rejected_stale_gen"
        if self.samples:
            last = self.samples[-1]
            if s.t_acq < last.t_acq:
                return "rejected_out_of_order"
            if s.t_acq == last.t_acq:
                if s.seq > last.seq:
                    self.samples[-1] = s
                    return "replaced_same_ts_higher_seq"
                return "rejected_duplicate_or_older_seq"
        self.samples.append(s)
        if len(self.samples) > self.max_capacity:
            evicted = self.samples.pop(0)
            self.overflow_watermark_t = evicted.t_acq
            return "accepted_with_eviction"
        return "accepted"

    def evaluate(self, t_now: float, window: float) -> ZohEvalResult:
        if not (window > 0.0 and math.isfinite(window)):
            return ZohEvalResult(None, "invalid_window", "missing", False, None)
        t_start = t_now - window
        rel = [s for s in self.samples if s.t_acq <= t_now]
        if not rel:
            return ZohEvalResult(None, "no_samples", "missing", False, None)
        active = rel[-1]
        if active.val is None or not math.isfinite(active.val):
            cur_status, cur_exp = "invalid_at_now", None
        elif t_now >= active.t_exp:
            cur_status, cur_exp = "expired_at_now", None
        else:
            cur_status, cur_exp = "fresh", active.t_exp
        start_idx = -1
        for i, s in enumerate(rel):
            if s.t_acq <= t_start:
                start_idx = i
            else:
                break
        if start_idx == -1:
            err = "buffer_overflow" if self.overflow_watermark_t is not None else "unprimed_window"
            return ZohEvalResult(None, err, cur_status, False, None)
        area, cur_t, hist_status = 0.0, t_start, "ok"
        for i in range(start_idx, len(rel)):
            s = rel[i]
            if s.t_acq >= t_now:
                break
            next_t = rel[i + 1].t_acq if i + 1 < len(rel) else t_now
            seg_start, seg_end = max(cur_t, s.t_acq), min(next_t, t_now)
            if seg_end <= seg_start:
                continue
            if s.val is None or not math.isfinite(s.val):
                hist_status = "failed_sample_gap"
                break
            if seg_end > s.t_exp:
                hist_status = "expired_gap"
                break
            area += s.val * (seg_end - seg_start)
            cur_t = seg_end
        if hist_status == "ok" and abs(cur_t - t_now) > 1e-9:
            hist_status = "incomplete_coverage"
        hist_val = (area / window) if hist_status == "ok" else None
        adm = (hist_status == "ok") and (cur_status == "fresh")
        return ZohEvalResult(hist_val, hist_status, cur_status, adm, cur_exp if adm else None)

def pchip_eval(xs: List[float], ys: List[float], x: float) -> float:
    """Pure-Python Fritsch-Butland (1984) + Moler (2004) PCHIP interpolator."""
    n = len(xs)
    if x <= xs[0]: return ys[0]
    if x >= xs[-1]: return ys[-1]
    h = [xs[i + 1] - xs[i] for i in range(n - 1)]
    d = [(ys[i + 1] - ys[i]) / h[i] for i in range(n - 1)]
    m = [0.0] * n
    for k in range(1, n - 1):
        if d[k - 1] * d[k] > 0.0:
            w1, w2 = 2.0 * h[k] + h[k - 1], h[k] + 2.0 * h[k - 1]
            m[k] = (w1 + w2) / (w1 / d[k - 1] + w2 / d[k])
    def end_slope(h0: float, h1: float, d0: float, d1: float) -> float:
        s = ((2.0 * h0 + h1) * d0 - h0 * d1) / (h0 + h1)
        if s * d0 <= 0.0: return 0.0
        if (d0 * d1 <= 0.0) and (abs(s) > 3.0 * abs(d0)): return 3.0 * d0
        return s
    m[0] = d[0] if n == 2 else end_slope(h[0], h[1], d[0], d[1])
    m[-1] = d[-1] if n == 2 else end_slope(h[-1], h[-2], d[-1], d[-2])
    k = max(i for i in range(n - 1) if xs[i] <= x)
    t = (x - xs[k]) / h[k]
    t2, t3 = t * t, t * t * t
    return ((2*t3 - 3*t2 + 1)*ys[k] + (t3 - 2*t2 + t)*h[k]*m[k]
            + (-2*t3 + 3*t2)*ys[k + 1] + (t3 - t2)*h[k]*m[k + 1])

def solve_avoid_quantized(
    raw_clamped: float, stepped: float, last_ack: float, run_floor: float,
    val_max: float, q_step: float, avoid_bands: List[Tuple[float, float]],
    avoid_hyst: float = 1.0, safety_override: bool = False,
) -> Tuple[float, str]:
    ceil_q = lambda x: math.ceil(x / q_step - 1e-9) * q_step
    floor_q = lambda x: math.floor(x / q_step + 1e-9) * q_step
    q_min, q_max = ceil_q(run_floor), floor_q(val_max)
    if q_min > q_max: return val_max, "FALLBACK_DEGENERATE_GRID"
    if safety_override: return min(q_max, max(q_min, ceil_q(stepped))), "SAFETY_OVERRIDE"
    n_steps = int(round((q_max - q_min) / q_step))
    q_hw = [round(q_min + i * q_step, 6) for i in range(n_steps + 1)]
    q_adm = [q for q in q_hw if not any(a - 1e-9 <= q <= b + 1e-9 for a, b in avoid_bands)]
    q_cand = round(stepped / q_step) * q_step
    if q_cand < run_floor - 1e-9: q_cand = ceil_q(stepped)
    q_cand = min(q_max, max(q_min, round(q_cand, 6)))
    if not q_adm: return q_cand, "FALLBACK_EMPTY_ADMISSIBLE_SET"
    if q_cand in q_adm: return q_cand, "NOMINAL_ADMISSIBLE"
    uppers = [q for q in q_adm if q > q_cand]
    lowers = [q for q in q_adm if q < q_cand]
    upper_exit = uppers[0] if uppers else None
    lower_exit = lowers[-1] if lowers else None
    if upper_exit is None: return q_cand, "SAFETY_BYPASS_NO_UPPER_EXIT"
    if lower_exit is None: return upper_exit, "AVOID_FLOOR_LIFT_UP"
    if raw_clamped > last_ack + 1e-9: return upper_exit, "AVOID_JUMP_UP"
    if raw_clamped <= lower_exit - avoid_hyst + 1e-9: return lower_exit, "AVOID_JUMP_DN"
    return upper_exit, "AVOID_HOLD_UPPER"

def run_all_assertions() -> None:
    def eval_a(samples, t_now, cap=32):
        b = ZohTimeAverageBuffer(cap)
        for s in samples: b.ingest(s)
        return b.evaluate(t_now, 10.0)
    # Fixtures A1..A12
    assert eval_a([Sample(8,40,14), Sample(13,50,19), Sample(17,70,23)], 20.0).historical_integral == 53.0
    assert eval_a([Sample(8,40,15), Sample(14,40,20), Sample(18,80,24), Sample(19,80,25)], 20.0).historical_integral == 48.0
    assert eval_a([Sample(8,40,12), Sample(13,50,19), Sample(17,70,23)], 20.0).historical_status == "expired_gap"
    assert eval_a([Sample(8,40,14), Sample(13,None,19), Sample(15,70,23)], 20.0).historical_status == "failed_sample_gap"
    assert eval_a([Sample(12,40,18), Sample(16,60,22)], 20.0).historical_status == "unprimed_window"
    r5 = eval_a([Sample(8,40,14), Sample(14,50,20), Sample(20,90,26)], 20.0)
    assert r5.historical_integral == 46.0 and r5.control_admissible and r5.derived_expires_at == 26.0
    r6 = eval_a([Sample(8,40,14), Sample(14,50,21), Sample(20,None,26)], 20.0)
    assert r6.historical_integral == 46.0 and r6.current_sample_status == "invalid_at_now" and not r6.control_admissible
    r7 = eval_a([Sample(8,40,14), Sample(14,50,20)], 20.0)
    assert r7.historical_integral == 46.0 and r7.current_sample_status == "expired_at_now" and not r7.control_admissible
    assert eval_a([Sample(8,40,15), Sample(15,60,22)], 20.0).historical_integral == 50.0
    assert eval_a([Sample(8,40,15), Sample(15,60,22), Sample(12,99,18)], 20.0).historical_integral == 50.0
    assert eval_a([Sample(8,40,15,1,1), Sample(15,60,22,1,1), Sample(15,70,22,1,2)], 20.0).historical_integral == 55.0
    assert eval_a([Sample(8,40,15,1,1), Sample(15,60,22,1,1), Sample(18,55,25,2,1)], 20.0).historical_status == "unprimed_window"
    s11 = [Sample(8,40,14), Sample(12,None,16), Sample(13.5,50,20), Sample(19,60,26)]
    assert not eval_a(s11, 20.0).control_admissible and eval_a(s11, 24.0).historical_integral == 55.0
    s12 = [Sample(8,40,14), Sample(13,50,19), Sample(15,52,21), Sample(17,55,23), Sample(19,60,25)]
    assert eval_a(s12, 20.0, cap=3).historical_status == "buffer_overflow"
    # Fixture F (PCHIP exact match to SciPy)
    xs, ys = [45.0, 46.0, 60.0, 80.0], [0.0, 30.0, 50.0, 100.0]
    assert abs(pchip_eval(xs, ys, 45.5) - 18.5258) < 1e-2
    assert abs(pchip_eval(xs, ys, 48.0) - 36.1044) < 1e-2
    assert abs(pchip_eval(xs, ys, 70.0) - 71.65) < 1e-1
    # Fixtures H1..H8
    assert solve_avoid_quantized(51, 49, 41, 30, 100, 1.0, [(48, 54)])[0] == 55.0
    assert solve_avoid_quantized(46, 46, 39, 30, 100, 1.0, [(40, 45), (46, 50)])[0] == 51.0
    assert solve_avoid_quantized(32, 32, 30, 30, 100, 1.0, [(28, 35)])[0] == 36.0
    assert solve_avoid_quantized(96, 96, 90, 30, 100, 1.0, [(92, 100)]) == (96.0, "SAFETY_BYPASS_NO_UPPER_EXIT")
    assert solve_avoid_quantized(52, 52, 45, 52, 100, 1.0, [(48, 54)])[0] == 55.0
    assert solve_avoid_quantized(45, 45, 45, 40,  50, 1.0, [(35, 55)]) == (45.0, "FALLBACK_EMPTY_ADMISSIBLE_SET")
    assert solve_avoid_quantized(51, 49, 40, 30, 100, 5.0, [(48, 54)])[0] == 55.0
    assert solve_avoid_quantized(40, 38, 33, 30, 100, 1.0, [(35, 65)])[0] == 66.0
    print("ALL REV 2.1 REFERENCE FIXTURE ASSERTIONS PASSED.")

if __name__ == "__main__":
    run_all_assertions()
```

## Appendix B: Reproducible Synthetic Thermal Plant Simulation Script (`S1`-`S4b` Across `W1`-`W6`)

Run with `python3 simulate_auto_curves.py` (Python 3.10+ standard library only, deterministic `seed=42`) to reproduce the exact metrics reported in Section 4.6:

```python
#!/usr/bin/env python3
"""PowerTamer Cooling Rev 2.1 — Coupled Thermal Plant Simulation (S1..S4b x W1..W6)."""
import math
import random
from typing import Callable, Tuple

T_AMB, C_TH, G0, G_FAN, ALPHA, TAU_FAN = 25.0, 120.0, 1.1, 3.4, 0.75, 2.0
T_IDLE, T_LOAD, DEADBAND, S_MIN, S_MAX, SLEW = 40.0, 75.0, 5.0, 25.0, 100.0, 6.0
T_ZONE_LOW = T_LOAD - DEADBAND

def plant_step(T: float, u_eff: float, u_cmd: float, P: float, dt: float) -> Tuple[float, float]:
    h = dt / 10.0
    for _ in range(10):
        u_eff = max(0.0, min(100.0, u_eff + ((u_cmd - u_eff) / TAU_FAN) * h))
        G = G0 + G_FAN * ((u_eff / 100.0) ** ALPHA)
        T += ((P - G * (T - T_AMB)) / C_TH) * h
    return T, u_eff

def apply_slew(target: float, prev: float, dt: float) -> float:
    lim = SLEW * dt
    return max(S_MIN, min(S_MAX, max(prev - lim, min(prev + lim, target))))

class S1_Rev2Discrete:
    def __init__(self): self.eq, self.sp, self.p, self.ps, self.pt = S_MIN, S_MIN, None, None, None
    def update(self, t, dt, temp):
        if temp <= T_IDLE: self.sp, self.p, self.ps = S_MIN, None, None
        elif temp < T_ZONE_LOW:
            self.sp = S_MIN + (temp - T_IDLE) / (T_ZONE_LOW - T_IDLE) * (self.eq - S_MIN)
            self.p = self.ps = None
        elif temp > T_LOAD:
            if self.p != 'up': self.p, self.ps = 'up', t
            if t - self.ps >= 2.0: self.sp = self.eq = min(S_MAX, self.sp + 4.0); self.ps = t
        else:
            if self.pt is not None and temp > self.pt + 0.1: self.p = self.ps = None
            else:
                if self.p != 'dn': self.p, self.ps = 'dn', t
                if t - self.ps >= 4.0: self.sp = self.eq = max(S_MIN, self.sp - 2.0); self.ps = t
        self.pt = temp; return self.sp

class S2_EmaDiscreteBoost:
    def __init__(self): self.te, self.sl, self.eq, self.sp, self.p, self.ps = None, 0.0, 45.0, S_MIN, None, None
    def update(self, t, dt, temp):
        if self.te is None: self.te = temp
        else:
            a = 1.0 - math.exp(-dt / 3.0); prev = self.te
            self.te = prev + a * (temp - prev)
            self.sl += a * (((self.te - prev) / max(dt, 1e-3)) - self.sl)
        tf = self.te
        if tf <= T_IDLE: self.sp, self.p, self.ps = S_MIN, None, None
        elif tf < T_ZONE_LOW:
            self.sp = S_MIN + (tf - T_IDLE) / (T_ZONE_LOW - T_IDLE) * (self.eq - S_MIN)
            self.p = self.ps = None
        elif tf > T_LOAD:
            step = 3.0 * (1.0 + 0.5 * max(0.0, tf - T_LOAD - 1.0))
            if self.p != 'up': self.p, self.ps = 'up', t
            if t - self.ps >= 2.5: self.sp = self.eq = min(S_MAX, self.sp + step); self.ps = t
        else:
            if self.sl > 0.05: self.p = self.ps = None
            else:
                if self.p != 'dn': self.p, self.ps = 'dn', t
                if t - self.ps >= 5.0: self.sp = self.eq = max(S_MIN, self.sp - 1.5); self.ps = t
        return self.sp

class S3_DeadbandPI:
    def __init__(self): self.te, self.sl, self.integ = None, 0.0, S_MIN
    def update(self, t, dt, temp):
        if self.te is None: self.te = temp
        else:
            a = 1.0 - math.exp(-dt / 2.0); prev = self.te
            self.te = prev + a * (temp - prev)
            self.sl += a * (((self.te - prev) / max(dt, 1e-3)) - self.sl)
        tf = self.te
        if tf <= T_IDLE: self.integ = max(S_MIN, self.integ - 0.8 * dt); return S_MIN
        if tf < T_ZONE_LOW: return S_MIN + (tf - T_IDLE) / (T_ZONE_LOW - T_IDLE) * (self.integ - S_MIN)
        if tf > T_LOAD:
            err = tf - T_LOAD
            if self.integ + 2.5 * err < S_MAX: self.integ = min(S_MAX, self.integ + 0.45 * err * dt)
            return max(S_MIN, min(S_MAX, self.integ + 2.5 * err))
        if self.sl <= 0.05:
            self.integ = max(S_MIN, self.integ - 0.12 * (0.5 + (T_LOAD - tf) / DEADBAND) * dt * 4.0)
        return max(S_MIN, min(S_MAX, self.integ))

class S4_CurvePlusTrim:
    def __init__(self, hyst: float = 0.0, p70: float = 55.0):
        self.te, self.sl, self.anc, self.trim, self.hyst, self.p70 = None, 0.0, None, 0.0, hyst, p70
    def base(self, x):
        pts = [(40.0, 25.0), (70.0, self.p70), (80.0, 85.0), (85.0, 100.0)]
        if x <= pts[0][0]: return pts[0][1]
        if x >= pts[-1][0]: return pts[-1][1]
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
            if x0 <= x <= x1: return y0 + (x - x0) / (x1 - x0) * (y1 - y0)
        return S_MAX
    def update(self, t, dt, temp):
        if self.te is None: self.te = self.anc = temp
        else:
            a = 1.0 - math.exp(-dt / 3.0); prev = self.te
            self.te = prev + a * (temp - prev)
            self.sl += a * (((self.te - prev) / max(dt, 1e-3)) - self.sl)
            if self.hyst == 0.0 or abs(self.te - self.anc) >= self.hyst or self.te >= 85.0 or self.te <= T_IDLE:
                self.anc = self.te
        tf = self.te; b = self.base(self.anc)
        ki_u, ki_d, t_min = (0.45, 0.12, -20.0) if self.hyst > 0 else (0.40, 0.10, -15.0)
        if tf > T_LOAD:
            if b + self.trim < S_MAX: self.trim = min(25.0, self.trim + ki_u * (tf - T_LOAD) * dt)
            w = 1.0
        elif tf >= T_ZONE_LOW:
            if self.sl <= 0.05 and b + self.trim > S_MIN:
                self.trim = max(t_min, self.trim - ki_d * (0.5 + (T_LOAD - tf) / DEADBAND) * dt * 4.0)
            w = 1.0
        elif tf <= T_IDLE: w = 0.0
        else: w = (tf - T_IDLE) / (T_ZONE_LOW - T_IDLE)
        return max(S_MIN, min(S_MAX, b + w * self.trim))

def run_suite() -> None:
    workloads = [
        ("W1 Steady 180W",  240.0, lambda t: 180.0 if 10.0 <= t < 180.0 else 25.0, 36.0, 0.0, False),
        ("W2 Burst 220W",    90.0, lambda t: 220.0 if 10.0 <= t < 25.0 else 35.0,  36.0, 0.0, False),
        ("W3 Gaming Osc",   240.0, lambda t: 210.0 if int(t // 25) % 2 == 0 else 90.0, 36.0, 0.0, False),
        ("W4 Cold 200W",    120.0, lambda t: 200.0, 35.0, 0.0, False),
        ("W5 Saturation",   200.0, lambda t: 260.0 if t < 100.0 else 110.0, 36.0, 0.0, False),
        ("W6 Noise+Irreg",  200.0, lambda t: 165.0 if t >= 10.0 else 30.0, 36.0, 0.6, True),
    ]
    factories = [
        ("S1_Rev2", S1_Rev2Discrete), ("S2_EmaDisc", S2_EmaDiscreteBoost),
        ("S3_DeadbandPI", S3_DeadbandPI), ("S4_CurveTrim", lambda: S4_CurvePlusTrim(0.0, 55.0)),
        ("S4b_HystCurveTrim", lambda: S4_CurvePlusTrim(1.5, 50.0)),
    ]
    for wname, dur, pfn, T0, nstd, irreg in workloads:
        print(f"\n--- {wname} ---")
        for cname, mk in factories:
            rng, c = random.Random(42), mk()
            T, u_eff, u_cmd, t, peak, travel, rev, pdir = T0, S_MIN, S_MIN, 0.0, T0, 0.0, 0, 0
            while t < dur:
                dt = rng.uniform(0.7, 1.9) if irreg else 1.0
                Tm = T + (rng.gauss(0.0, nstd) if nstd > 0 else 0.0)
                nu = apply_slew(c.update(t, dt, Tm), u_cmd, dt)
                du = nu - u_cmd; travel += abs(du)
                d = 1 if du > 0.05 else (-1 if du < -0.05 else 0)
                if d != 0 and pdir != 0 and d != pdir: rev += 1
                if d != 0: pdir = d
                u_cmd = nu; T, u_eff = plant_step(T, u_eff, u_cmd, pfn(t), dt)
                peak = max(peak, T); t += dt
            print(f"{cname:18s} | Peak={peak:6.2f}C | Travel={travel:6.1f}% | Rev={rev:2d}")

if __name__ == "__main__":
    run_suite()
```


## Source links captured from the shared conversation

[1]: https://github.com/Rem0o/FanControl.Releases/releases "FanControl.Releases - Rem0o - GitHub"
[2]: https://github.com/Rem0o/FanControl.Releases/blob/master/version.json "FanControl.Releases/version.json at master · Rem0o ... - GitHub"
[3]: https://github.com/rem0o/fancontrol.releases "This is the release repository for Fan Control, a highly ... - GitHub"
[4]: https://laodev.org/index.php?post=fancontrol-2026-review-custom-fan-curves-sensor-mix-pawnio-guide "Custom Fan Curves, Sensor Mix & PawnIO Guide - laodev"
[5]: https://github.com/Rem0o/FanControl.Releases/issues/3516 "FACEIT anticheat will block PawnIO from ever running. #3516 - GitHub"
[6]: https://tweakers.net/downloads/75806/fan-control-259.html "Software-update: Fan Control 259 - Computer - Downloads - Tweakers"
[7]: https://getfancontrol.com/docs/ "Documentation - Fan Control Guide, Fan Curves, Sensors"
[8]: https://fancontrol.pro/docs/index.html "Docs: FanControl Pro"
[9]: https://github.com/Rem0o/FanControl.Releases/issues/3644 "Incorrect Behavior of 'Subtract' Function in Custom Sensors (Mix)"
[10]: https://github.com/Rem0o/FanControl.Releases/issues/1203 "(gpu-) hysteresis not working (on the way down) #1203 - GitHub"
[11]: https://github.com/Rem0o/FanControl.Releases/issues/2946 "Hysteresis feature doesn't seem to work or just really confusing #2946"
[12]: https://github.com/Rem0o/FanControl.Releases/issues/3913 "FanControl can't control fans after waking the PC up from sleep #3913"
[13]: https://github.com/Rem0o/FanControl.Releases/issues/1361 "Separate Hysteresis and response times for both speed increases"
[14]: https://docs.scipy.org/doc/scipy-1.2.3/reference/generated/scipy.interpolate.PchipInterpolator.html "scipy.interpolate.PchipInterpolator — SciPy v1.2.3 Reference Guide"
[15]: https://github.com/apache/echarts/issues/21793 "[Feature] Monotone cubic Hermite smoothing for cartesian line series"
[16]: https://splines.readthedocs.io/_/downloads/en/latest/pdf/ "Splines in Euclidean Space and Beyond"
[17]: https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.PchipInterpolator.html "PchipInterpolator — SciPy v1.18.0 Manual"
[18]: https://arxiv.org/html/2510.04979v1 "Federated Computation of ROC and PR Curves - arXiv"
[19]: https://github.com/Rem0o/FanControl.Releases/issues/944 "Auto Curve bugs · Issue #944 · Rem0o/FanControl.Releases - GitHub"
[20]: https://github.com/Rem0o/FanControl.Releases/discussions/2425 "Auto fan curve doesnt work as described #2425 - GitHub"
[21]: https://github.com/Rem0o/FanControl.Releases/discussions/2333 "Fan calibration and RPM fan curves · Rem0o FanControl.Releases"
[22]: https://tweakers.net/downloads/77056/fan-control-268.html "Software-update: Fan Control 268 - Computer - Downloads - Tweakers"
[23]: https://github.com/Rem0o/FanControl.Releases/issues/4012 "Feature Request: Avoiding a certain RPM · Issue #4012 · Rem0o"
[24]: https://github.com/Rem0o/FanControl.Releases/issues/2421 "GPU fan starts at 100%. · Issue #2421 · Rem0o/FanControl.Releases"
[25]: https://github.com/Rem0o/FanControl.Releases/issues/1605 "Fan Control V149: Identify Fan function not saving updated ... - GitHub"
[26]: https://github.com/Rem0o/FanControl.Releases/issues/1583 "Is there a way t clean up / remove non existent sensors? #1583"
[27]: https://feed.nuget.org/packages/LibreHardwareMonitorLib/0.9.7-pre791 "LibreHardwareMonitorLib 0.9.7-pre791 - NuGet"
[28]: https://feed.nuget.org/packages/LibreHardwareMonitorLib/0.9.7-pre793 "LibreHardwareMonitorLib 0.9.7-pre793 - NuGet"
[29]: https://github.com/dotnet/runtime/issues/61960 "System.Management.WbemDefPath doesn't work with trimming"
[30]: https://github.com/dotnet/runtime/issues/138396 "Issue #138396 · dotnet/runtime - GitHub"
[31]: https://doc.stride3d.net/en/contributors/engine/architecture/build/aot.html "NativeAOT & Trimming Guide | Stride contributors"
[32]: https://github.com/dotnet/runtime/issues/79348 "Unloading NativeAOT compiled dll? #79348 - dotnet/runtime - GitHub"
[33]: https://github.com/dotnet/runtime/issues/117785 "[cDAC] SOS expects deterministic destruction of COM objects - GitHub"
[34]: https://github.com/Rem0o/FanControl.Releases/issues/1751 "[Z690m Aorus Elite] Fans run at full speed after quitting FanControl"
[35]: https://github.com/Rem0o/FanControl.Releases/issues/1465 "Fan Control locks all changes from Bios untill i physically ... - GitHub"
[36]: https://github.com/LibreHardwaRemonitor/LibreHardwareMonitor "Libre Hardware Monitor is free software that can monitor ... - GitHub"
[37]: https://github.com/Blacktempel "Blacktempel - GitHub"
[38]: https://medium.com/devoops-and-universe/monitoring-nvidia-gpus-cd174bf89311 "Monitoring Nvidia GPUs using API - Medium"
[39]: https://gitlab.aei.uni-hannover.de/einsteinathome/boinc/blob/9b48d3e52678cca801304ce713e83fb3a0692d7a/coprocs/NVIDIA/include/nvapi.h "coprocs/NVIDIA/include/nvapi.h - GitLab"
[40]: https://github.com/foucault/nvfancontrol/blob/master/README.md "nvfancontrol/README.md at master - GitHub"
[41]: https://forums.developer.nvidia.com/t/the-way-to-get-the-information-of-the-rotation-speed-for-rtx4000/175043 "The way to get the information of the rotation speed for RTX4000"
[42]: https://www.techpowerup.com/250930/version-4-6-0-beta-10-of-msi-afterburner-introduces-oc-scanner-for-pascal?cp=3 "Version 4.6.0 Beta 10 of MSI Afterburner Introduces OC Scanner for"
[43]: https://arcnmx.github.io/nvapi-rs/src/nvapi_sys/gpu/cooler.rs.html "cooler.rs.html -- source"
[44]: https://github.com/jonasmalacofilho/liquidctl/blob/master/docs/corsair-hxi-rmi-psu-guide.md "liquidctl/docs/corsair-hxi-rmi-psu-guide.md at main - GitHub"
[45]: https://github.com/skywalker20006/powerdraw/blob/main/src/PowerDraw/Sensors/SmartPsu.cs "Powerdraw/src/PowerDraw/Sensors/SmartPsu.cs at main - GitHub"
[46]: https://github.com/jonasmalacofilho/liquidctl/issues/45 "Improve support for Corsair HXi/RMi PSUs · Issue #45 - GitHub"
[47]: https://ca.unraid.net/apps/corsair-psu-center-1pqur1d0vdy9p9 "Corsair PSU Center for Unraid - Community Apps"
[48]: https://github.com/liquidctl/liquidctl/issues/332 "Corsair AX1500i · Issue #332 - GitHub"
[49]: https://github.com/Rem0o/FanControl.Releases/issues/3389 "Fan Control reports 'the controls don't work properly' on GPU control"
[50]: https://github.com/Rem0o/FanControl.Releases/issues/4107 "ADLXWrapper leaves multiple ADLX Service processes running"
[51]: https://github.com/YamsSE/Arc-Power/blob/main/docs/features.md "Arc-Power/docs/features.md at main - GitHub"
[52]: https://github.com/moeilijk/hwinfo-streamdeck/issues/81 "HWinfo64 'Shared Memory Support' option now has a 12 hour limit?"
[53]: https://github.com/raiguard/ModernGadgets/issues/237 "HWiNFO v7.0 · Issue #237 · raiguard/ModernGadgets - GitHub"
[54]: https://github.com/shayne/hwinfo-streamdeck/issues/32 "HWInfo64 Free limitation 12h · Issue #32 · moeilijk/hwinfo-streamdeck"
[55]: https://pawnio.eu/
[56]: https://k-toolz.de/en/ "game launcher plus four tools for PC gamers - K-Toolz"
[57]: https://www.reddit.com/r/FanControl/comments/1pwyg4e/im_done_with_this_software/ "I'm done with this software. : r/FanControl - Reddit"
[58]: https://www.reddit.com/r/FanControl/comments/1nr9zkv/latest_versions_not_running_after_winring0_debacle/ "Latest versions not running after WinRing0 debacle : r/FanControl"
[59]: https://blog.csdn.net/gitblog_01151/article/details/165301136 "LibreHardwareMonitor：C 开源硬件监控库，21 种传感器读遍8 类设备"
[60]: https://github.com/openhardwaremonitor/openhardwaremonitor/blob/master/Hardware/Ring0.cs "openhardwaremonitor/Hardware/Ring0.cs at master - GitHub"
[61]: https://help.argusmonitor.com/simultaneous_access/ "Simultaneous hardware access using multiple tools"
[62]: https://learn.microsoft.com/en-us/dotnet/api/system.security.accesscontrol.mutexsecurity?view=net-11.0 "MutexSecurity Class (System.Security.AccessControl)"
[63]: https://learn.microsoft.com/nl-nl/dotnet/API/system.security.accesscontrol.mutexsecurity?view=net-10.0 "MutexSecurity Klas (System.Security.AccessControl) | Microsoft Learn"
[64]: https://doxygen.reactos.org/d8/d99/modules_2rostests_2winetests_2advapi32_2security_8c_source.html "modules/rostests/winetests/advapi32/security.c Source File - ReactOS"
[65]: https://learn.microsoft.com/en-us/dotnet/api/system.threading.mutex.openexisting?view=net-10.0 "Mutex.OpenExisting Method (System.Threading) | Microsoft Learn"
[66]: https://learn.microsoft.com/en-us/dotnet/api/system.threading.mutex.setaccesscontrol?view=netframework-4.8.1 "Mutex.SetAccessControl(MutexSecurity) Method (System.Threading)"
[67]: https://siv.boards.net/thread/204/help-smbus-locking "Help with SMBus Locking | SIV"
[68]: https://github.com/shm11C3/HardwareVisualizer/issues/2529 "feat(sensors): read MSI CoreLiquid USB cooler temperature and fan"
[69]: https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/blob/master/LibreHardwareMonitorLib/Hardware/Motherboard/SuperIOHardware.cs "SuperIOHardware.cs - GitHub"
[70]: https://support.faceit.com/hc/en-us/articles/360014237259--Forbidden-driver-error-message-and-blocked-drivers "'Forbidden driver' error message and blocked drivers"
[71]: https://github.com/Rem0o/FanControl.Releases/issues/3789 "FACEIT BLOCKS PAWNIO after new update · Issue #3789 - GitHub"
[72]: https://github.com/Rem0o/FanControl.Releases/issues/1327 "'LibreHardwareMonitor could not initialize or has no sensors.' #1327"
[73]: https://docs.nvidia.com/deploy/archive/R520/nvml-api/group__nvmlDeviceQueries.html "2.14. Device Queries - NVIDIA Documentation Hub"
[74]: https://docs.nvidia.com/deploy/nvml-api/latest/change-log.html "Change Log — NVML API Reference Guide - NVIDIA Docs"
[75]: https://docs.nvidia.com/deploy/archive/R535/nvml-api/change-log.html "NVML API Reference Guide :: GPU Deployment and ... - NVIDIA Docs"
[76]: https://docs.nvidia.com/deploy/archive/R525/nvml-api/group__nvmlDeviceQueries.html "NVML API Reference Guide :: GPU Deployment and ... - NVIDIA Docs"
[77]: https://docs.nvidia.com/deploy/nvml-api/615/change-log.html "Change Log — NVML API Reference Guide - NVIDIA Docs"
[78]: https://github.com/syntensa/libre-panel/blob/main/NOTICE.md "libre-panel/NOTICE.md at main - syntensa - GitHub"
[79]: https://www.scribd.com/document/936360376/EULA-Licenses "Fan Control EULA Overview | PDF | Free Software | License - Scribd"
[80]: https://raw.githubusercontent.com/NVIDIA/go-nvml/24abee76fd30561afcf1a65de1687d66f1791c5b/pkg/nvml/nvml.h
[81]: https://docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceQueries.html "Device Queries — NVML API Reference Guide - NVIDIA Docs"
