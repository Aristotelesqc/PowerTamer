# PowerTamer: product vision and exploration notes

**Status:** Owner-led exploratory direction, not an accepted ADR, approved implementation mandate, or claim of shipped capability. This document preserves product intent and links to the established backlog instead of duplicating normative decisions. The owner retains scope and approval authority.

## Product proposition

PowerTamer aims to make a powerful, always-available Windows desktop behave as close as practical to a sleeping computer in power, heat, noise, displays and lighting, **without entering sleep or losing ordinary execution and remote access**. S0 operation is not claimed to reach S3 or S0ix power floors. The distinction is between *being available to compute* and *continuously running at maximum power*. A machine may stay idle for hours yet still need to accept a remote connection or launch an AI task immediately.

The opportunity is **cross-domain orchestration**, not the invention of each individual control. Existing utilities address process policies, power plans, display control, fans, lighting and tuning separately. PowerTamer should coordinate only the settings it is authorized to own, yielding to Windows and other controllers where appropriate. See [tier engine #13](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/13), [remote streaming #75](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/75), [ownership/recovery #36](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/36) and [ADR 0004](adr/0004-tier-state-machine.md).

### Representative user journeys

- **Active:** A person uses the machine interactively; preserve the expected responsive experience.
- **Away with work:** The person leaves while a compilation, remote stream, background service or AI workload continues; absence must not mean automatic throttling of useful computation.
- **Drowsy:** The machine is unattended and sufficiently lightly loaded; reversible restrictions and opted-in peripheral policies reduce unnecessary activity while the PC remains reachable. Restore toward normal performance promptly when work appears or evidence becomes uncertain.
- **Temporary maximum performance:** A user explicitly prefers fastest completion or peak benchmark performance, accepting heat, noise and disproportionately high watts within validated hardware and safety limits.

The existing tier contract is authoritative. A selected tier, a desired policy and a verified applied setting are different facts. Remote-stream leases, display yields, manual overrides and recovery must follow their accepted ADRs. See [#13](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/13), [#20](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/20), [#21](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/21) and [#75](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/75).

## User-configurable objectives

The owner wants relevant behavior to be configurable rather than dictated by a universal preset. Experience tuning a Core i9-14900K motivates the observation that large increases in allowable power can produce modest performance gains for some workloads; that reference-PC observation is **not** a universal quantitative claim. Running a task more slowly may be desirable to reduce temperature or fan noise even if total energy-to-completion is not lower.

Distinct objectives include **lowest instantaneous/idle power**, **best work per joule**, **thermal and acoustic comfort**, **responsiveness/latency**, and **maximum validated performance**. These goals can conflict. Utilization alone does not reveal task urgency. A suggested future preference might express an acceptable measured performance loss rather than only a fixed wattage limit; this remains exploratory.

The existing [composable profiles workstream #59](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/59) already specifies typed, revisioned hardware baselines, per-process and tier policies, explicit precedence, dry-run previews and composable meta-profiles. It already illustrates a Quiet Idle profile containing validated CPU/GPU undervolts. **Do not invent a parallel profile resolver or imply automatic voltage-curve switching with tier changes.** Existing [ADR 0014](adr/0014-profiles.md), [ADR 0008](adr/0008-process-rules.md) and [ADR 0016](adr/0016-persistent-mutations.md) govern their respective decisions.

## Hardware tuning: established scope versus new exploration

### Already tracked

- [#43 Optional hardware tuning](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/43): a validated, rarely changed CPU/GPU hardware baseline, separate from transient tier policy and process rules; opt-in test/apply/restore; research before implementation.
- [#41 CPU tuning backend research](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/41): documented vendor interfaces, BIOS/microcode constraints, supported power/thermal/frequency/voltage controls, compatibility and recovery.
- [#42 GPU V/F tuning research](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/42): documented NVAPI/NVML capabilities, Afterburner coexistence, driver support, curve-editing feasibility and crash recovery.
- [#37 Energy and responsiveness validation](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/37) and [#152 reproducible validation guide](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/152): matched workloads, measured energy and responsiveness, repeatability, uncertainty and honest evidence.

These issues establish that tuning and measurement were already contemplated. This discussion **extends** them rather than originating them.

### Additional research captured in [#408](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/408)

The owner explicitly proposed an **optional automated tuning workflow** that can run benchmarks, stability tests or both, according to the user's choice, and compare configurations against user-selected acceptability criteria. The following candidate workflow is exploratory, not a finalized implementation contract:

1. **Benchmark only:** characterize an existing configuration without seeking new settings.
2. **Stability only:** test a chosen configuration with a user-selected suite.
3. **Combined characterization:** explore eligible CPU/GPU voltage-frequency/power configurations under bounded test budgets, collecting both performance and stability evidence.
4. **Assisted experiment selection:** optional statistical/AI methods suggest useful candidate tests, while a deterministic controller retains all authority over eligibility, consent and application.
5. **Compare and select:** present the non-dominated tradeoffs (a possible Pareto frontier) rather than declare one universal optimum; user decides acceptable compromises.

Potential evidence per trial: exact settings and hardware context; BIOS, firmware, driver and cooling conditions; test identity/version, workload and repetitions; throughput/latency; directly measured power/energy or clearly marked estimates; temperature, fan/acoustic evidence or proxies; throttling, detected errors, interruptions and restarts. A test pass is **bounded evidence for the tested conditions**, not proof of universal stability. The UI should distinguish failures, tests passed, missing tests and insufficient evidence. Light-load, bursty and actual user workloads may reveal different instability from sustained stress tests.

**Tuning/qualification** should be conceptually separate from **runtime orchestration**: characterization explores candidate operating points; ordinary tiers select appropriate already-qualified policies. This is a promising suggestion, not an accepted ADR. New hardware or BIOS/driver/cooling conditions may invalidate prior evidence. Some undervolts can crash or hang the machine before an in-process restore runs, so safe recovery after restart and persistent-apply constraints require dedicated research. Existing [#36](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/36), [#43](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/43) and privilege rules remain in force. **No new hardware write is authorized here.**

## Explainability and confidence

The existing backlog already includes [#136 Who controls what / Why?](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/136), which aims to show current resource ownership and the cause of each state, and [#135 Observation mode](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/135), which records proposed policy actions without performing new policy mutations while preserving authorized recovery. Those are the appropriate homes for generic explainability and observation behavior, not new duplicate features.

A user should be able to distinguish: observed context, desired policy, actual verified application, yielded/unavailable controls, and the evidence supporting a performance or efficiency claim. The future tuning workflow adds **test-specific provenance and uncertainty**, not a replacement for the existing explanation architecture.

## Documentation audiences

**Owner direction:** the root README should eventually serve as a basic product overview and quick start with actual installation, compatibility and first-use instructions. Once the app and workflows mature, a user knowledge base or repository wiki may explain functions, menus, screenshots, examples, limitations, and troubleshooting. The wiki is deliberately deferred. Existing ADRs, specs, design briefs and agent instructions remain engineering sources of truth; a product vision should explain *why*, not silently rewrite *how*.

Suggested layers:

1. **README:** what the app actually does today, why it exists, prerequisites, install and first steps, and pointers to deeper help.
2. **User KB:** task-oriented walkthroughs and annotated screenshots, including 'why did PowerTamer do this?' explanations.
3. **Engineering documents:** ADRs, specs, contracts, design sources, test and recovery rules.

## Owner and agent development model

The owner is the product architect; AI coding agents handle substantial implementation and module integration under the project's detailed ADR and contributor contracts. This reduces direct personal integration workload, but does not remove the need for testing, independent review and real-hardware validation. Distinguish proposed ideas, accepted decisions, implementation and measured behavior.

## Open questions, not decisions

- How should users express workload urgency, acceptable latency, heat/noise preferences and temporary maximum-performance intent without assuming high utilization means urgency?
- How should policy selection relate to the existing profile resolver, ownership and remote-session constraints?
- Which vendor-supported CPU/GPU tuning operations are feasible on which hardware, and which require firmware or reboot changes?
- Which benchmark and stability suites are representative, reproducible, licensed and safe for optional integration?
- How should test duration, repeat count, uncertainty, workload coverage and environmental changes affect qualification?
- What is a defensible recovery mechanism when a tuning experiment crashes before the core can restore state?
- What end-to-end user journey best demonstrates cross-module orchestration beyond a set of individually useful tools?
- How should product messaging describe low-power working S0 without implying real Windows sleep?

## Source-of-truth map

- [Current product specification](spec.md), [provisional roadmap](roadmap.md), [ADR digest](adr/DECISIONS.md) (navigation only).
- [Tier engine #13](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/13), [CPU Drowsy #20](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/20), [GPU module #23](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/23), [remote streaming #75](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/75).
- [Profiles #59](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/59), [ownership/recovery #36](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/36), [observation #135](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/135), [explanations #136](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/136).
- [Tuning #43](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/43), [CPU research #41](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/41), [GPU research #42](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/42), [new characterization research #408](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/408), [validation #37](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/37), [guide #152](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/issues/152).
- [Contributor and agent instructions](../AGENTS.md).

Continue evolving this draft document in [PR #390](https://<scrubbed-url-domain>/Aristotelesqc/PowerTamer/pull/390). A merged vision document still does not authorize code or change an accepted ADR. Move normative decisions into focused ADRs and actionable work into the existing issue hierarchy without duplicating already-defined scope.
