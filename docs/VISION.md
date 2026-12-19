# PowerTamer: Product Vision

**Role and authority:** This document describes the unified product vision, guiding philosophy, and target scope of PowerTamer as a complete system. It explains *why* the project exists, how its domains fit together, and where its boundaries lie. It brings together both **established directions** grounded in accepted ADRs and **exploratory directions** that remain under research or evaluation (marked explicitly below). It is **not** a normative specification, a release schedule, or an authorization to write hardware settings. Accepted decisions live in `docs/adr/`, current design lives in [spec.md](spec.md), and delivery sequencing lives in [roadmap.md](roadmap.md).

## Product thesis: bottom-up modularity, top-down integration

Windows power users routinely assemble a fragmented stack of unrelated utilities to manage displays, persistent process rules, power plans, fan curves, lighting, system telemetry, and hardware tuning. Those tools rarely know about one another: they duplicate background polling, fight silently over shared Windows settings, split configuration across incompatible interfaces, and lose coherence as operating context changes.

PowerTamer addresses this through a two-level design:

- **Modular value from the ground up (bottom-up):** Every domain module is built to be worth using entirely on its own, disabled by default, with no obligation to adopt the rest of the application. Someone should be able to adopt PowerTamer solely for persistent per-application process rules, solely for DDC/CI display control, solely for native cooling curves, or solely for evidence-based CPU/GPU characterization—without ever enabling contextual tiers or keep-awake.
- **Holistic integration from the top down (top-down):** The only top-down imposition is that every module shares one architectural foundation—one event-driven core, one ownership and crash-recovery contract, one composable profile resolver, one demand-driven collection layer, one coherent interface, and one scriptable command-line surface.

When several modules are enabled together, holistic integration unlocks experiences that isolated utilities cannot deliver cleanly—most notably letting a powerful, always-available Windows desktop behave as close as practical to a sleeping machine in power, heat, noise, displays, and lighting **without entering sleep or losing ordinary execution and remote reachability**, while still handing back cleanly to real Windows sleep whenever the user chooses.

```mermaid
flowchart LR
    subgraph Surfaces["Surfaces (parity over one core)"]
        Tray["Native System Tray"]
        UI["Desktop App<br/>(Home, Spaces, Settings)"]
        CLI["Scriptable CLI (pwrtmr)<br/>& exploratory local MCP"]
    end

    subgraph Foundation["Top-Down Shared Foundation"]
        Profiles["Composable Profile Resolver"]
        Ownership["Single Ownership,<br/>Mutation Journal & Recovery"]
        Collection["Event-Driven &<br/>Demand-Driven Collection"]
        Trust["Explainability (Why?)<br/>& Observation Mode"]
    end

    subgraph Modules["Bottom-Up Opt-In Domains"]
        Auto["Automation & Availability<br/>(Tiers, Schedules, Leases)"]
        Mon["Monitors & Display<br/>(DDC/CI, Lock-Screen, Recovery)"]
        CPU["Processor & Processes<br/>(Drowsy Policy, Per-App Rules)"]
        GPU["Graphics<br/>(Telemetry, Limits)"]
        Cool["Cooling & Sensors<br/>(Native Engine / Fan Control)"]
        Light["Lighting<br/>(OpenRGB, Dynamic Lighting)"]
        Tune["Hardware Qualification<br/>(Exploratory: Benchmarks, Stability, Pareto)"]
    end

    Surfaces <--> Foundation
    Foundation <--> Modules
```

## The shared foundation

Every domain module inherits the same system-wide guarantees:

- **Single ownership and coexistence:** PowerTamer tracks who controls each managed resource—Windows, PowerTamer, Process Lasso, Fan Control, Afterburner, iCUE, OpenRGB, or vendor tools. Coexistence is the default: PowerTamer yields rather than fights, surfaces external ownership honestly (including *unknown* owners), and supports gradual or reversible domain-by-domain migration.
- **Journaled, reversible mutations and fail-safe bias:** Automated and persistent policy mutations managed by PowerTamer are durably journaled, verified after application, and restored only while still owned—covering crashes, external edits, graceful shutdown, restart, and clean uninstall. Scoped interactive exceptions (such as user-confirmed display layout edits) are explicitly bounded by their governing ADRs. Whenever signals are stale, missing, or contradictory, PowerTamer fails safely toward normal performance, display availability, and safe cooling.
- **Minimal idle cost and zero forced tax:** Disabled modules run no continuous sampling, trigger no new policy writes, require no permanent elevation, and impose no third-party dependencies. Only lightweight one-shot capability discovery (so the UI can report availability honestly), shared demand-driven sensors requested by another active view, and already-authorized journaled recovery or cleanup may run while a module is off. Active automation is event-driven rather than polling-based, and live telemetry runs only while an active consumer requests it.
- **Minimal privilege boundary:** The core runs unelevated in the user session with no permanent Windows service. Operations that genuinely require administrator rights execute through a dedicated, opt-in elevated helper enrolled explicitly, with no recurring UAC prompts after setup and clean teardown once pending recovery completes.
- **One composable profile engine:** A single shared resolver composes named, typed, versioned partial module profiles and acyclic meta-profiles. Omitted fields inherit rather than reset or enable. Precedence is deterministic per setting (never accidental list order), conflicts and skipped values are surfaced explicitly, dry-run previews precede writes, and unsupported or disabled capabilities are gated rather than silently ignored.
- **Deterministic authority, optional assistance:** PowerTamer aims to be as deterministic as practical in its plans, constraints, precedence, consent, reporting, and recovery. External scripts, statistical optimizers, or user-chosen AI agents may propose experiments, analyze tradeoffs, or invoke typed commands, while a deterministic core retains sole authority over admissibility, safety gates, user consent, and hardware writes. PowerTamer does not embed an LLM in its runtime.
- **Explainability, causal trust, and observation mode:** A sophisticated automation engine must be legible without exposing raw internal contracts. For any managed policy, the user should be able to answer six questions:
  1. What context is observed (presence, lock state, workload, remote session, or schedule)?
  2. Which tier, profile, and control mode are active, and what setting is *desired*?
  3. What was actually *applied and verified*, versus refused, yielded, or unconfirmed?
  4. Why did an enabled control not act (hardware support, permissions, external owner, remote lease, failed observation, or safety gate)?
  5. What tests or measurements back any efficiency, performance, or stability claim?
  6. What can be adjusted, temporarily overridden, disabled, or restored?

  Two cross-cutting capabilities enforce this trust: a unified **Who controls what / Why?** explanation pattern across every space, and an explicit **observation mode** (global or per-module) that runs the normal decision path and records *"would-apply"* timelines with full provenance while blocking new policy mutations—preserving journal-authorized recovery, keeping explicit user keep-awake independent, and never replaying recorded decisions upon exit.
- **Consistent surfaces over one core:**
  - *System tray:* Native, lightweight, always at hand for glanceable state, quick toggles, optional sensor indicators or mini widgets, and deep links from notices directly into the relevant view.
  - *Desktop application:* Fluent 2 / WinUI-aligned Windows 11 interface organized into **Home** (supervision, alerts, quick actions), **functional spaces** (Automation, Hardware, Insight—using task-appropriate dashboards, lists, and editors rather than forcing every screen into a flat settings list), and **App Settings**. The window launches on demand, holds no business logic of its own, exits cleanly on close, and treats English/French localization, keyboard navigation, screen-reader support, and light/dark/high-contrast themes as first-class. Shipped real mode shows only verified capabilities; exploratory designs live strictly in isolated mock profiles.
  - *Scriptable CLI (`pwrtmr`) and automation:* A documented, CI-verified command-line surface kept at parity with the interface (supporting human- and machine-readable output, event watching, and host hooks), giving scripts and streaming integrations first-class access to the running core. An **exploratory** thin local stdio MCP mode is also under evaluation so users can let their own external AI tools inspect or drive PowerTamer through the exact same typed operations and local security boundary.

```mermaid
flowchart LR
    Inputs["Context & Explicit Intents<br/>Presence, lock, load, stream lease,<br/>schedule, temporary max perf"]
    Resolver["Composable Profile Resolver<br/>(deterministic precedence)"]
    ObsGate{"Observation<br/>mode?"}
    ObsLog["Record 'would-apply'<br/>with cause & provenance<br/>(block new policy writes;<br/>keep recovery available)"]
    OwnGate{"PowerTamer<br/>owns resource?"}
    Yield["Yield to external owner<br/>& surface in 'Who controls what'"]
    Apply["Journal & apply owned policy<br/>-> verify outcome"]
    Recover["Crash, exit, or uncertain signal:<br/>Restore owned state & fail safe"]

    Inputs --> Resolver --> ObsGate
    ObsGate -- "Yes" --> ObsLog
    ObsGate -- "No" --> OwnGate
    OwnGate -- "No (Windows / Lasso /<br/>Fan Control / iCUE...)" --> Yield
    OwnGate -- "Yes" --> Apply
    Apply -.->|"Fault or shutdown"| Recover
```

## User-configurable objectives, not a single optimum

PowerTamer rejects the assumption that there is one universal definition of "optimal." Modern processors and GPUs frequently show steep diminishing returns near the top of their power envelope: raising allowable power substantially can yield only modest throughput gains on many workloads, while multiplying heat and fan noise. Equally, running a job more slowly is not guaranteed to use fewer total joules—yet a slower, quieter run may still be strongly preferred for thermal or acoustic comfort.

PowerTamer treats at least five objectives as distinct, selectable concerns that can conflict:

1. **Instantaneous and idle power:** minimizing draw while the machine waits.
2. **Energy-to-completion (work per joule):** minimizing total energy spent to finish a workload.
3. **Thermal and acoustic comfort:** keeping temperatures and fan noise low, where observable.
4. **Latency and responsiveness:** minimizing delay for interactive or time-sensitive work.
5. **Maximum validated performance:** unlocking peak throughput temporarily on explicit demand, accepting disproportionate watts, heat, and noise within validated safety bounds.

High utilization alone does not reveal user intent—a background encode and an urgent interactive build can both saturate every core. Policies and profiles therefore stay user-configurable rather than hard-coded. **Exploratory preference models**—such as letting users specify a maximum *acceptable measured performance loss* instead of only a wattage ceiling, or distinguishing workload classes where evidence supports it—remain open research directions grounded in measured tradeoffs rather than assumed formulas.

## Modular domains

Each domain delivers standalone utility while participating cleanly in the shared profile, ownership, and explainability model. Established architectural directions are backed by accepted ADRs; candidate or exploratory directions remain subject to research and dedicated ADR approval.

### Automation, availability, and contextual orchestration
- **Three contextual tiers:** `Active` (local interactive presence), `Away` (unattended with full compute preserved for compilations, services, remote sessions, or AI workloads), and `Drowsy` (unattended and genuinely low-load, enabling reversible restrictions with prompt restoration when work appears or observations turn uncertain). A tier expresses policy intent, never proof of applied hardware state.
- **Keep-awake and schedules:** Readable Windows power requests with honest reporting of OS and Modern Standby (AC vs. DC) limits, plus an optional timetable direction that holds keep-awake during active windows and releases it outside them so Windows enters real system sleep normally.
- **Remote-stream leases:** Because desktop-duplication hosts require an active Windows output to capture frames, PowerTamer separates compute availability from physical display wake. Injected remote input is never treated as local presence; host hooks or virtual-only display topologies can hold a renewable lease that keeps full compute, inhibits `Drowsy`, yields display mutations, and never powers on physical monitors.
- **Explicit overrides:** Transparent, restart-cleared manual tier overrides for debugging, alongside a candidate temporary maximum-performance intent—always subordinate to safety gates and documented precedence.

### Monitors and display control
- **Observed hardware behavior over assumptions:** Per-monitor DDC/CI power, brightness, and capability control backed by targeted probing, write qualification, and learned per-model quirks—never guessing firmware behavior from connector type or brand, and leaving non-DDC/CI monitors untouched.
- **Resilient multi-monitor lifecycle:** Independent per-monitor timeouts, connector-scoped recovery when DisplayPort deep sleep drops hot-plug detection, optional refresh-rate lowering in unattended states, and explicit handling of monitor-integrated USB hubs (such as Windows Hello webcams or peripherals) so power actions do not break expected hardware.
- **Lock-screen display accountability:** Readable observation of active display/system power requests and quiet unlock-time reporting when an application kept monitors awake while locked (instead of useless lock-time popups), with **candidate** non-persistent display-off enforcement and request overrides subject to research and ADR approval.

### Processor and persistent process policy
- **Transient low-load CPU policy:** A derived `Drowsy` power plan built from the user's active plan—modifying only owned CPU efficiency parameters while preserving unrelated system, display, USB, PCIe, and storage policies, and yielding immediately if another actor changes plans.
- **Persistent per-application rules:** Make Windows' own per-process controls (priority classes, EcoQoS efficiency mode, and topology-aware placement) persistent across restarts without replacing the Windows scheduler. On hybrid CPUs, PowerTamer favors soft **CPU Sets** over hard affinity where appropriate and remaps or flags saved rules if CPU topology changes. Rules apply from process-start events rather than polling, and report elevated or protected processes honestly instead of failing silently.
- **Coexistence, catalog, and startup hygiene:** Detect and coexist with Process Lasso by default, with optional dry-run import and reversible takeover/handback; provide plain-language process categorization and a reversible startup-item cost audit.

### Graphics
- **Multi-vendor live observation:** Vendor-neutral and vendor-specific live observation (load, memory, engines, and supported temperatures), designed to scale beyond a single GPU vendor over time while reporting unsupported hardware explicitly rather than silently hiding it.
- **Optional limits and coordination:** Opt-in power and clock limits through the elevated helper where supported, coordinated with display power state, refresh-rate policy, and remote streaming.

### Cooling and sensors
- **One cooling model, two backends:** Rich custom sensors, curves, filtering, calibration, and manual overrides authored once in PowerTamer's own profile format—never driving the same fan from two backends simultaneously:
  - *Fan Control interoperability:* generate and load PowerTamer-owned configurations alongside the user's own files, detect out-of-band edits without silently overwriting them, and stay read-only on unrecognized formats.
  - *Native Rust engine:* pure-Rust, virtual-clock-testable curve evaluation backed by native GPU telemetry/control, user-mode USB HID power-supply sensors/fans, and opt-in motherboard sensor paths behind explicit consent and dedicated ADRs.
- **Shared sensors and thermal safety:** Sensor readings flow through the shared demand-driven collection layer so Home tiles, Processor/Graphics views, alerts, and tray icons can use them even with fan control disabled. Sensor loss, stale samples, crashes, exit, or suspend always fail safe toward automatic or minimum-safe cooling.

### Lighting
- **Lightweight profile orchestration:** Synchronize lighting profiles with PowerTamer tiers, profiles, or display state via local loopback integration with tools the user already runs (such as OpenRGB), while coexisting cleanly with Windows Dynamic Lighting. PowerTamer loads named user profiles and restores the chosen base profile through the ownership journal; it never polls continuously or attempts to become a full LED effects editor.

### Hardware qualification and empirical tuning *(exploratory direction)*
This research direction extends PowerTamer's optional hardware-tuning scope while keeping **qualification conceptually separated from runtime orchestration**. Ordinary tiers and profiles switch already-qualified OS and peripheral policies; qualification explores and validates candidate CPU/GPU power, frequency, and voltage operating points in explicit, user-bounded sessions without assuming automatic V/F curve swapping on every tier transition.

The candidate optional characterization workflow supports five user-selectable modes:

1. **Benchmark only:** characterize an existing configuration without searching for new settings.
2. **Stability only:** test a chosen configuration against user-selected error-detecting and real-world workloads, reporting what was and was not exercised.
3. **Combined characterization:** explore eligible voltage, frequency, and power configurations under bounded time/trial budgets, gathering paired performance, efficiency, thermal/acoustic, and stability evidence.
4. **Assisted experiment selection:** optionally let statistical or AI methods propose promising candidates, prioritize tests, flag anomalies, or explain results while a deterministic controller retains strict authority over admissibility, limits, consent, and execution.
5. **Pareto comparison:** display non-dominated configurations across the user's chosen objectives (a Pareto frontier) so the user selects an acceptable compromise rather than being handed a mythical single optimum.

**Evidence and stability discipline:** Every trial captures rich provenance—exact settings, hardware and platform context (BIOS/microcode, drivers, cooling), test identity and repetitions, throughput/latency, directly measured power/energy or explicitly labeled estimates, temperatures and acoustic proxies, throttling, errors, interruptions, and measurement uncertainty.

A passed test suite is **bounded evidence for the tested conditions**, never proof of universal stability. Light-load, bursty, mixed, and actual user applications often expose instability that sustained synthetic stress tests miss. Reporting honestly distinguishes failures, passed suites, untested scopes, interruptions, and insufficient evidence, and tracks invalidation whenever BIOS, microcode, drivers, cooling, or hardware change. Because an unstable undervolt can freeze or reboot a machine before in-process recovery can run, crash/reboot recovery and persistent-apply rules require dedicated feasibility research and ADR approval before any tuning write is authorized.

```mermaid
flowchart LR
    subgraph Qual["Hardware Qualification (Exploratory & Bounded)"]
        Assist["Optional Statistical / AI<br/>Candidate Suggestions"]
        DetGate["Deterministic Gate<br/>(eligibility, consent, safety)"]
        Trials["Benchmark, Stability, or<br/>Combined Characterization"]
        Pareto["Pareto Tradeoffs & Provenance<br/>(perf, watts, heat, noise, tested scope)"]
        UserPick["User Chooses & Qualifies Baseline"]

        Assist -.->|"proposes"| DetGate
        DetGate --> Trials --> Pareto --> UserPick
    end

    subgraph Runtime["Day-to-Day Runtime Orchestration"]
        Baseline["Qualified Hardware Baseline<br/>(rarely changed; invalidated on<br/>BIOS / driver / cooling change)"]
        Tiers["Tiers & Profiles<br/>(Active / Away / Drowsy)"]
        RuntimeApply["Switch OS & Peripheral Policies<br/>(no automatic V/F curve swaps)"]

        Baseline --> Tiers --> RuntimeApply
    end

    UserPick --> Baseline
```

## Representative user journeys

PowerTamer succeeds when focused single-module adopters and full-stack orchestrators are served with equal clarity. These journeys span both established domains and exploratory directions.

### Standalone (single-module) journeys

- **Persistent process manager:** Keep preferred applications bound to efficiency cores, performance cores, EcoQoS, or priority classes across restarts without running dynamic scheduler overrides or background polling.
- **Display guardian:** Put multi-monitor setups to sleep cleanly over DDC/CI on per-screen timers, survive DisplayPort deep-sleep hot-plug issues, and see—or optionally override—which application kept screens awake while the session was locked.
- **Native cooling studio:** Run granular fan curves, derived sensors, and quiet/performance cooling profiles in a native, low-footprint Windows application without a .NET runtime or conflicting background services.
- **Transparent tuning workbench *(exploratory)*:** Benchmark and stability-test CPU or GPU configurations with repeatable methodology, inspect measured tradeoffs on a Pareto frontier, and retain an honest record of tested coverage.

### Holistic (cross-domain) journeys

- **Always-on near-sleep desktop:** Keep a high-performance workstation reachable 24/7 in S0—preserving full compute in `Away` during builds, remote access, or local AI requests, stepping down into `Drowsy` (CPU/GPU idle limits, dark monitors, quiet fans, lights off) once unattended and idle, and waking compute promptly when work arrives. *(S0 operation is never represented as matching S3 or S0ix sleep power floors.)*
- **Headless remote streaming:** Connect remotely with physical monitors off; a stream lease holds full compute, prevents `Drowsy`, yields display mutations, and keeps physical panels dark even on remote unlock.
- **Scheduled availability with real sleep:** Hold keep-awake during defined daytime hours, then release it outside the schedule so Windows puts the machine into ordinary sleep overnight while Wake-on-LAN remains possible.
- **Temporary maximum performance:** Request peak validated performance explicitly for an urgent render, game, or benchmark—temporarily accepting heat, noise, and high wattage—then return cleanly to the everyday baseline.
- **Safe onboarding via observation:** Enable new automation or modules in observation mode for a day, inspect the plain-language timeline of proposed actions and current owners, and grant write control only once confident.

**Experience aspiration:** Once configured, PowerTamer fades into the background—quiet and frugal when the machine is waiting, immediately responsive when work starts, and completely transparent whenever the user asks what it did and why.

## Non-goals and hard boundaries

- **Not a Windows scheduler replacement:** No dynamic priority demotion (ProBalance), forced working-set trimming (SmartTrim), watchdog/instance kill engines, or custom OS scheduling.
- **Not a silent takeover tool:** Never uninstall, silently disable, or fight competing utilities; detect ownership, yield by default, and require informed consent for any handoff.
- **Not a lighting effects suite:** Orchestrate existing lighting profiles; do not build per-LED zone, color, or animation editors.
- **No undocumented shortcuts or security bypasses:** Prefer documented OS and vendor interfaces; no custom unsigned kernel drivers, arbitrary MSR writes, or firmware/security bypasses. Where an optional hardware path depends on an established, signed third-party interface, it stays off by default behind explicit user consent, clear warnings, and its own accepted ADR.
- **No permanent Windows service and no embedded LLM:** Keep the runtime local, lean, and deterministic.
- **No dishonest claims:** Never equate summed component power sensors with wall watts, never advertise energy savings without matched counterfactual baselines, and never label bounded testing as "100% stable."
- **No vaporware in the live interface:** Shipped real mode exposes only verified, integrated functionality; exploratory designs live strictly in isolated mock profiles until promoted.

## Documentation architecture

Documentation is separated by audience so high-level intent, user guidance, and engineering contracts stay aligned without bleeding into one another:

1. **Root `README` (discover and start):** Why PowerTamer exists, what it genuinely does today, prerequisites, compatibility, known limitations, real installation and first-use steps, and pointers to deeper help. Prospective or unshipped ideas are never presented as shipped features.
2. **User knowledge base / wiki (learn and troubleshoot — intentionally deferred):** Built once workflows stabilize to avoid churn. Rather than shallow "descriptions of buttons," entries explain the user objective, exact behavior, prerequisites, limitations, why an enabled control may legitimately refuse to act, and how to recover, supported by task walkthroughs and annotated screenshots.
3. **Engineering documentation (decide and implement):** This vision, `spec.md`, `roadmap.md`, accepted ADRs, UI/protocol contracts, reproducible validation guides, and `AGENTS.md`. Vision sets direction; engineering contracts, independent review, and real-hardware validation govern execution.

## Open vision questions

These remain open design questions for ongoing exploration rather than settled commitments:

### Product and policy
- How should users express workload urgency, acceptable latency, thermal/acoustic tolerance, or acceptable measured performance loss without assuming high utilization implies urgency?
- How can multi-objective tradeoffs (idle power, work per joule, acoustics, responsiveness, peak performance) remain approachable in everyday UX without hiding meaningful control?
- How should temporary maximum-performance requests interact with tiers, remote-stream leases, schedules, external setting owners, and safety gates?

### Hardware and qualification
- Which vendor-supported CPU/GPU tuning interfaces permit safe, reversible runtime control across hardware generations, versus requiring firmware or reboot changes?
- Which benchmark and stability suites are representative, reproducible, safely integrable, and license-compatible—and how should test budgets, repeat counts, variance, and workload diversity shape qualification?
- What defensible bootstrap or post-reboot recovery protocol can handle a hardware tuning crash that occurs before the core journals or restores prior state, and how should environmental changes (BIOS, microcode, driver, cooling) trigger invalidation?

### Messaging and validation
- What concise public framing communicates both standalone modular utility and holistic S0 near-sleep orchestration without conflating S0 operation with Windows sleep?
- Which matched, reproducible end-to-end user journey best demonstrates that holistic cross-domain orchestration outperforms independently configured utilities?

## Source-of-truth map

- **Product and governance:** [Product specification](spec.md), [Provisional roadmap](roadmap.md), [Backlog index](backlog-index.md), [Contributor and agent instructions](../AGENTS.md).
- **Decision navigation:** [ADR digest](adr/DECISIONS.md) (navigation aid; individual ADRs are authoritative) and [ADR index](adr/README.md).
- **Core architecture and contracts:** [ADR 0004 — Tier state machine](adr/0004-tier-state-machine.md), [ADR 0005 — Mutation journal](adr/0005-mutation-journal.md), [ADR 0006 — Contracts, protocol and mock](adr/0006-contracts-protocol-mock.md), [ADR 0007 — Elevated helper](adr/0007-elevated-helper.md), [ADR 0013 — Collection layer](adr/0013-collection-layer.md), [ADR 0014 — Profiles](adr/0014-profiles.md), [ADR 0016 — Persistent mutations](adr/0016-persistent-mutations.md).
- **Domains and surfaces:** [ADR 0008 — Process rules](adr/0008-process-rules.md), [ADR 0011 — Monitor capabilities](adr/0011-monitor-capabilities.md), [ADR 0012 — Connector-scoped monitor recovery](adr/0012-connector-scoped-monitor-recovery.md), [ADR 0015 — Fans and sensors](adr/0015-fans.md), [ADR 0019 — Monitor loss at return](adr/0019-monitor-loss-at-return.md), [ADR 0023 — Main application interface](adr/0023-main-application-interface.md), [ADR 0024 — Tray menu composition](adr/0024-tray-menu-composition.md), [ADR 0031 — Monitor facts and VCP probes](adr/0031-monitor-facts-and-vcp-probes.md), [ADR 0032 — OpenRGB lighting rules](adr/0032-openrgb-lighting-rules.md).
