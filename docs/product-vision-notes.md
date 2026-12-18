# PowerTamer: product vision and exploration notes

**Status:** Owner-led product exploration; not an accepted ADR, an approved product requirement, or a claim of implemented functionality. This is a living record of the discussion, intended to preserve context as the conversation develops.

**Authority:** Accepted ADRs govern decisions, [the specification](spec.md) describes current design, and [the provisional roadmap](roadmap.md) describes tentative first-release direction. These notes neither amend those sources nor authorize hardware writes. Separate what the owner explicitly wants, what was suggested in discussion, and what is unresolved. The owner decides scope, priority and adoption.

## 1. Problem and product identity

The owner set out to build an integrated tool that did not seem adequately represented among existing commercial or open-source Windows utilities. Many tools handle individual slices of process priority, power plans, fan control, lighting, display DDC/CI, performance monitoring, or device tuning. The intended gap is not necessarily a novel individual control; it is **coherent orchestration across subsystems, based on real operating context**.

A high-performance desktop may sit unattended for hours while still needing remote access, resident applications, background computation or execution of new tasks. The traditional choice between an active PC and OS sleep misses useful intermediate operating behavior.

**Owner's central ambition:** make an always-available Windows desktop behave *as much like a sleeping machine as is practicable* in consumption, heat, noise, displays and peripheral activity, **without entering actual sleep or losing ordinary execution and remote reachability**. This does not claim that an active S0 machine can reach S3 or S0ix idle power floors. PowerTamer should not rely on those states to implement its tiers.

The eventual user experience should be that the machine is powerful **when performance is wanted**, quiet and frugal **when it is not**, and transparently available through both states. PowerTamer seeks to coordinate Windows and existing hardware interfaces, not replace the Windows scheduler or compete for control with other utilities.

### Concrete scenarios discussed

- A locally active user expects normal or explicitly chosen high responsiveness.
- The user leaves, but a compilation, background agent, or other heavy computation continues: the machine should not infer that absence means lack of computing demand.
- A local AI model remains loaded and remotely available, even though requests are infrequent; an arriving request may run without waking the machine from S3.
- A remote desktop or streaming connection is active: computation and user-approved remote operation should remain available; display changes must follow the existing remote-lease rules.
- The machine is unattended and essentially idle for a long period: displays, lighting and other opted-in devices can become inactive while CPU/GPU policies reduce unnecessary power and heat.
- A demanding benchmark, game or urgent work merits temporary access to the maximum **validated and permitted** performance, without making the highest-power policy permanent.

These are illustrations, not promised supported configurations or release acceptance criteria.

## 2. Tier concepts and the distinction between availability and performance

The discussion reinforces the existing three-tier model rather than replacing [ADR 0004](adr/0004-tier-state-machine.md):

- **Active:** A local interactive context, favoring normal or selected responsive behavior.
- **Away:** Local absence with ordinary computation retained, even under substantial or remote load. Authorized unattended display policy may be useful independently of CPU restrictions.
- **Drowsy:** Unattended and *sufficiently low-load* conditions permit reversible restrictions while normal applications and remote access remain possible. Restore toward normal performance promptly when computation resumes, or evidence is stale or uncertain.

A tier denotes a contextual policy intent, not proof of applied settings. Observed context, control mode, desired configuration and verified actual configuration remain separate. Existing precedence, ownership yields, remote streams, journal recovery, safety conditions, explicit sleep allowances and fail-safe behavior are not altered here.

The owner is particularly interested in the difference between **available compute capacity** and **power consumed while waiting**. The PC should stay capable of performing work without continuously paying the thermal, noise and power costs of a maximum-performance configuration.

## 3. What should be optimized?

**Owner direction: everything relevant should be configurable**, within actual hardware capability and safety boundaries. PowerTamer should not impose one universal definition of optimal.

The owner's experience tuning a Core i9-14900K motivated this insight: raising the power budget can produce markedly diminishing performance returns. Nearly doubling an allowable power envelope is not equivalent to doubling useful throughput. This is a motivating observation about a reference setup, **not a quantitative claim or default expectation for every processor and workload**.

Crucially, a slower job may still be preferable if it produces less heat or fan noise, even when it does **not** minimize total joules. Equally, a user may sometimes prefer finishing immediately and accept disproportionately high watts. A good policy should make these preferences selectable rather than confuse them.

At least five properties deserve distinct treatment:

1. **Instantaneous and idle power**: how much the machine draws in a given state.
2. **Energy-to-completion**: how much total energy a task requires; slower is not always better.
3. **Heat and acoustics**: temperatures, cooling demands and perceived fan noise, where observable.
4. **Latency and responsiveness**: time to respond or finish, especially for interactive or urgent work.
5. **Maximum validated performance**: a permitted high-performance option available temporarily on demand.

One useful conceptual distinction is **minimum power** versus **maximum work per joule** versus **maximum speed**; these can be different operating points. Thermal/acoustic comfort cuts across all three. No numerical objective weights or automatic profile switch rules were decided in the discussion.

### Ideas suggested during the discussion, not yet owner-approved features

- Let users express a maximum *acceptable measured performance loss*, instead of setting only a wattage ceiling, while being honest that workload-specific results may not generalize.
- Characterize several preferred operating points rather than finding one allegedly optimal setting.
- Consider how to infer whether high utilization represents urgent work or non-urgent throughput. Utilization alone cannot express user intent.
- Distinguish workload classes such as memory-bandwidth-bound versus compute-bound where supported evidence justifies the distinction, without assuming process identification or automatic workload classification is already feasible.

## 4. Long-term hardware tuning and empirical characterization

**Owner's explicitly expressed ambition:** someday replace at least some dedicated CPU/GPU voltage-frequency-curve and undervolting utilities and offer an **optional automated tuning workflow**. Users could choose benchmarks, stability tests, both, or manual selection and measurement. They would determine which measured tradeoffs and validation evidence are acceptable.

The appeal is to make tuning more transparent, better calibrated, documented and robust than a trial-and-error or opaque automatic setting recommendation. Commercial and open-source tools already provide partial automated optimization, so *automation by itself is not the proposed novelty*. PowerTamer's potential distinction is quality of evidence and integration with everyday runtime orchestration.

### Candidate workflows (proposed structure; not committed design)

1. **Benchmark only:** run selected performance and measurement workloads on an existing configuration without searching for new settings.
2. **Stability only:** test a chosen configuration with selected error-detecting and real-world workloads; report what was and was not exercised.
3. **Characterization:** evaluate a user-bounded set of eligible voltage/frequency/power configurations, running benchmark and/or stability suites according to the chosen protocol.
4. **Optimization-assisted exploration:** choose promising candidates efficiently while a deterministic controller controls admissibility and execution.
5. **Compare and select:** show the measured tradeoffs and test evidence, allowing the user to choose or provisionally qualify settings according to their preferences.

A potential measurement record would carry: hardware and relevant topology, firmware/BIOS, driver and cooling context; tested settings; benchmark/test name and version; workload characteristics; test duration and repetitions; throughput and/or latency; power and energy where directly measurable; temperatures; fan/acoustic evidence if available; errors, throttling, interruptions and unexpected restarts; and the method and uncertainty of each reported quantity. Never present inferred values as direct measurements.

### Comparison, not a magical optimum

The conversation suggested presenting a **Pareto frontier**: configurations not outperformed on all selected objectives by another measured configuration. For example, a setting that is simultaneously slower, hotter and higher-power than another setting under the same tested conditions would generally be unattractive. Different nondominated tradeoffs remain available for user selection. Such a comparison depends on equivalent test conditions and measurement quality; it is not a guarantee for unseen workloads.

The example of a user tolerating a small performance loss to save substantial power is a *sample preference*, not the product's universal default or a commitment that a fixed percentage can reliably be achieved.

### Stability claims and limitations

A passed test is **bounded evidence**, not proof of general stability. A failure is meaningful, but no observed failure merely says that the chosen tests did not detect a problem. Light-load, bursty, sustained, mixed, GPU, CPU, memory and application-specific behavior can differ. Results should indicate tested scenarios, durations, errors and missing coverage rather than claim '100% stable'.

The system should distinguish at least: **failed**, **passed the specified suite**, **not tested**, **interrupted**, **unavailable**, and **not sufficiently characterized for the proposed usage**. These are exploratory reporting concepts, not an accepted protocol or validation taxonomy.

Configuration qualification should be revisited if relevant BIOS, microcode, firmware, drivers, cooling, or hardware change. How to detect and scope invalidation remains open.

### Deterministic control versus AI assistance

The owner's aim is 'as deterministic as practical', not an assertion that silicon behavior is perfectly predictable. The test plan, constraints, decisions, reporting, consent and recovery can be deterministic even though readings, thermal conditions and rare faults vary.

An AI or statistical optimizer might **propose candidates, prioritize tests, recognize anomalies, or explain results**. A deterministic engine should still enforce eligible values, ownership, user consent, safety gates, test boundaries and application decisions. An LLM should not be an unrestricted controller making arbitrary live voltage changes.

Separate two things:

- **Tuning and qualification:** discover and characterize the machine's supported operating points, potentially in explicit sessions.
- **Runtime orchestration:** select among suitably qualified policies using tier/context/user preferences. It should not need to experimentally undervolt during each incoming workload.

This division reflects a suggestion discussed as a promising design direction, **not** an adopted ADR or a finalized system architecture.

### Failure and recovery boundary

Unlike many reversible user-mode settings, an unstable undervolt may crash, freeze or restart the system before a resident process can journal a verified restoration. Some settings may require firmware or reboot-level operations, and some platforms may expose no supported tuning interface at all. Before implementation, hardware-scoped feasibility and recovery research is mandatory; in-process rollback alone must never be represented as sufficient.

Experimental settings should not silently be made permanent. Existing per-setting ownership, consent, protected helper, journals, fallback constraints and other accepted ADRs continue to apply. This document authorizes **no** new CPU/GPU writes.

## 5. Coherent modules rather than a toolbox of unrelated controls

CPU and GPU power policies, per-monitor DDC/CI, cooling, sensors, lighting, keep-awake, processes and profiles each contribute to the overall experience. Their value is not only in what each module can do individually. It is in coordinating them so a system can lower unnecessary activity in an unattended state while remaining ready to compute.

The owner wants an integrated application that may eventually cover specialized tuning as well. That does not imply every control is practical for every hardware generation, or that a first release must implement every ambition. The [roadmap](roadmap.md) retains provisional scope and favors meaningful, supported workflows over nonfunctional controls.

**Coexistence matters:** PowerTamer should know when Windows or another utility owns a setting, yield rather than fight, and explain the reason. Journaled, authorized changes and recovery are fundamental. Safety and correctness cannot be replaced by mere GUI promises.

## 6. Product UX: explain decisions, evidence and options

The owner wants user-adjustable behavior; proposed guidance should neither overconstrain users nor pretend unavailable hardware operations are possible. An approachable UI must make a sophisticated engine understandable without exposing only raw contract fields.

For each policy, the experience should answer:

- What is observed? Which presence, workload or remote condition matters?
- Which tier and control mode are effective, and what setting is **desired**?
- Which setting was actually **applied and verified**, versus refused, yielded or unconfirmed?
- Is a limit due to hardware support, permission/consent, another tool, a remote lease, a failed observation or a safety gate?
- Which tests and measurements support any claim of efficiency, stability or performance?
- What can the user adjust, temporarily override, disable, or restore?

This favors **causal explanations** (for instance, why an enabled setting has no effect) over a dashboard that merely says a mode is active. User-facing semantics should be defined in appropriate UI design reviews before new workflow implementation. The interface can be visually coherent with Windows without sacrificing explanation.

A proposed measure of success is that once users configure it, they rarely need to think about it: their PC stays available, quiet when appropriate and fast when wanted. That is a product aspiration, not observed user evidence.

## 7. Documentation architecture and onboarding

The discussion surfaced a gap between dense engineering documentation and the high-level *why* of the product, not necessarily a shortage of technical detail.

**Owner direction:** the root README should eventually serve as concise product introduction and **basic quick-start manual**, including ordinary installation and initial configuration when those flows really work. Later, a repository wiki or knowledge base may describe individual features, menus and controls, with screenshots and practical examples. **Building that wiki should wait** because the app and workflows are still evolving.

Possible durable separation of audiences:

1. **README — discover and start:** why PowerTamer exists, what it really does today, compatibility, known limitations, installation and first actions, a few accurate visuals, and links to detail.
2. **User KB/wiki — learn and troubleshoot:** menu/page walkthroughs, annotated screenshots, scenarios, tips, common blockers, recovery and explanations of why automation makes a decision.
3. **Engineering materials — decide and implement:** accepted ADRs, specs, contracts, UI design sources, test and agent instructions. A vision note may explain intent but may not supersede those authorities.

'Comments about a button' are not enough: explain the user objective, behavior, prerequisites, limitations, why a feature sometimes cannot act, and how to recover. Future documentation can be maintained as Markdown and perhaps published to a wiki/site, but no publishing mechanism was selected. Do not preemptively write prospective tuning features into README's 'what works today' section.

## 8. Owner and AI-agent development model

**Owner correction during discussion:** the owner is the **architect**, while AI coding agents handle implementation and most cross-module integration. Extensive ADRs act as detailed design/coordination contracts for that model. The owner does not personally carry the same day-to-day manual integration burden as in a conventional solo-development workflow.

A remaining *product* risk, distinct from the owner's personal workload, is that complicated interactions still require testing, independent review, and real-hardware validation. Architecture can be carefully specified without yet being experimentally established. The accepted project workflow and agent instructions govern that evidence and the separation between exploration, decision, implementation and release.

The owner suggested retaining this discussion in a **draft documentation PR** so future conversations can re-read and extend it instead of relying on chat alone. This document serves that purpose; the draft is not approval to merge or deploy the ideas.

## 9. Open questions and proposed research lines

These are deliberately **questions**, not decisions, issues or automatically scheduled scope.

### Product and policy

- How should users specify urgency, latency tolerance, thermal/acoustic comfort and power preferences? Which should be defaults versus explicit profiles or per-task overrides?
- How should manual maximum-performance requests interact with tier modes, remote sessions, other setting owners and safety gates?
- How can one characterize a workload without treating high utilization as proof that maximum performance is needed?
- How close can particular supported desktops get to a low-power 'sleep-like' experience while still executing arbitrary background work, and what is the honest measurement methodology?
- What minimum real end-to-end user journey demonstrates that orchestration is better than independently configured utilities?

### Hardware and tuning

- Which supported interfaces actually permit reversible CPU/GPU V/F adjustment and undervolting per manufacturer, model and driver/firmware combination?
- Which controls can be applied at runtime versus only in BIOS/firmware or after reboot?
- How should a test matrix cover light and heavy loads, different core paths, GPU compute versus memory limitations, and actual user applications?
- What test budgets, measurement confidence, run-to-run variance and benchmarks should be exposed as choices?
- How should stability and test coverage be labeled without a false binary 'stable' guarantee?
- How should a bootstrap or reboot-recovery protocol recognize experiments that failed before the core could restore them?
- Which environmental changes require disabling or revalidating previously qualified configurations?

### Documentation and process

- What short public-facing product proposition communicates 'near-sleep while working' without conflating it with Modern Standby or S3?
- What should a first-time user be able to accomplish without scripts, shell commands or familiarity with the ADRs?
- How can screenshots and documentation track changing UI while distinguishing mocks from shipped, verified screens?
- At what point should a discussed idea become a scoped issue, ADR, UI exploration or roadmap candidate?

## 10. Existing sources of truth

- [Product specification](spec.md)
- [Provisional first-release roadmap](roadmap.md)
- [Consolidated ADR digest](adr/DECISIONS.md) (non-normative navigation aid; consult the original decisions)
- [Tier state machine](adr/0004-tier-state-machine.md)
- [Mutation journal](adr/0005-mutation-journal.md)
- [Contracts, protocol and mocks](adr/0006-contracts-protocol-mock.md)
- [Process rules](adr/0008-process-rules.md)
- [Collection layer](adr/0013-collection-layer.md)
- [Profiles](adr/0014-profiles.md)
- [Fans and sensors](adr/0015-fans.md)
- [Persistent mutations](adr/0016-persistent-mutations.md)
- [Contributor and agent instructions](../AGENTS.md)

## Updating these notes

Continue the conversation and edit this file in its own documentation PR. Preserve the distinction among **owner-stated direction**, **assistant suggestions**, **questions**, **accepted ADRs**, **implemented behavior** and **verified evidence**. Never elevate a hypothetical performance result, suggested protocol or feature to a promise by rewriting it in authoritative language. New decisions should go through the appropriate ADR and issue workflow rather than emerging silently from this living note.
