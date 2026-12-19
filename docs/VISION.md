# PowerTamer: Product Vision

**Role and authority:** This document describes the unified product vision, guiding philosophy, and target scope of PowerTamer as a complete system. It explains *why* the project exists, how its domains fit together, and where its boundaries lie. It brings together both **established directions** grounded in accepted ADRs and **exploratory directions** that remain under research or evaluation (marked explicitly below). It is **not** a normative specification, a release schedule, or an authorization to write hardware settings. Accepted decisions live in `docs/adr/`, current design lives in [spec.md](spec.md), and delivery sequencing lives in [roadmap.md](roadmap.md).

## Product thesis: bottom-up modularity, top-down integration

Windows power users routinely assemble a fragmented stack of unrelated utilities to manage displays, persistent process rules, power plans, fan curves, lighting, system telemetry, and hardware tuning. Those tools rarely know about one another: they duplicate background polling, fight silently over shared Windows settings, split configuration across incompatible interfaces, and lose coherence as operating context changes.

PowerTamer addresses this through **three explicit architectural layers**:

1. **Module-local capabilities (bottom-up):** Every domain module is built to be worth using entirely on its own, disabled by default, with direct local configuration and no obligation to adopt the rest of the application. Someone should be able to use PowerTamer solely for persistent per-application process rules, solely for DDC/CI display control, solely for native cooling curves, or solely for exploratory CPU/GPU characterization—without ever enabling contextual tiers, keep-awake, or meta-profiles.
2. **Mandatory cross-cutting foundation (top-down):** Every module shares one ultra-lightweight native Rust core, one ownership-awareness and domain-scoped recovery discipline, one event- and demand-driven collection layer, one explainability and observation model, and one contract-driven surface layer.
3. **Optional cross-domain orchestration (opt-in top-down):** Contextual tiers (`Active`, `Away`, `Drowsy`), composable meta-profiles, keep-awake schedules, and remote-stream leases are engaged only when the user wants multiple domains to coordinate—never forcing standalone modules through global orchestration they do not need.

When several modules are combined under this orchestration layer, PowerTamer unlocks experiences that isolated utilities cannot deliver cleanly—most notably letting a powerful, always-available Windows desktop behave as close as practical to a sleeping machine in power, heat, noise, displays, and lighting **without entering sleep or losing ordinary execution and remote reachability**, while still handing back cleanly to real Windows sleep whenever the user chooses.

```mermaid
flowchart LR
    subgraph Surfaces["Thin Surfaces (Contract-Driven Parity)"]
        Tray["Native System Tray<br/>(core-owned)"]
        UI["On-Demand Desktop App<br/>(native Win11 look; exits on close)"]
        CLI["Thin CLI (pwrtmr)<br/>& exploratory local MCP"]
    end

    subgraph Foundation["Mandatory Cross-Cutting Foundation (Rust Core)"]
        Ownership["Ownership Awareness &<br/>Domain-Scoped Recovery"]
        Collection["Event-Driven &<br/>Demand-Driven Collection"]
        Trust["Explainability (Why?)<br/>& Proposed Observation Mode"]
    end

    subgraph Orchestration["Optional Cross-Domain Orchestration"]
        Auto["Contextual Tiers,<br/>Schedules & Stream Leases"]
        Profiles["Composable Profiles &<br/>Meta-Profile Resolver"]
    end

    subgraph Modules["Bottom-Up Opt-In Domains (Standalone or Combined)"]
        Mon["Monitors & Display<br/>(DDC/CI, Lock-Screen, Recovery)"]
        CPU["Processor & Processes<br/>(Drowsy Policy, Per-App Rules)"]
        GPU["Graphics<br/>(Telemetry, Limits)"]
        Cool["Cooling & Sensors<br/>(Native Engine / Fan Control)"]
        Light["Lighting<br/>(OpenRGB, Dynamic Lighting)"]
        Tune["Hardware Qualification<br/>(Exploratory: Benchmarks, Stability, Pareto)"]
    end

    Surfaces <--> Foundation
    Foundation <--> Modules
    Foundation <--> Orchestration
    Orchestration -.->|"coordinates when enabled"| Modules
```

## Runtime and interface philosophy

A power and hardware manager contradicts its own purpose if it keeps a heavy runtime, web engine, or background service alive just to sit idle. PowerTamer's runtime architecture is therefore part of its product identity, not merely an implementation detail:

- **One ultra-lightweight native Rust core (`powertamer.exe`):** The only component resident in the user session. There is no .NET runtime, no resident Electron/Chromium process, and no permanent Windows service. The core owns all business logic, state, journals, OS/hardware adapters, and the native system tray icon. When an enabled module genuinely requires administrator rights, privileged operations run through a dedicated, opt-in elevated helper enrolled explicitly—with no recurring UAC prompts after setup and clean teardown once pending recovery completes.
- **An on-demand desktop interface that blends into Windows 11 (`powertamer-ui`):** Designed to feel like a native part of Windows 11 rather than a retro or gaming control panel—adopting the OS's visual language (Fluent 2 / WinUI styling, Mica backdrop, native window chrome, system accent colors, and light/dark/high-contrast themes) alongside first-class English/French localization, keyboard navigation, and screen-reader support. Crucially, the window launches only when opened and **exits completely when closed**, carrying zero resident footprint while unused. It is a thin local client with no business logic of its own and no remote content, organized into **Home** (supervision, alerts, quick actions), **functional spaces** (Automation, Hardware, Insight—using task-appropriate dashboards, lists, and editors rather than forcing every screen into a flat settings list), and **App Settings**. Shipped real mode exposes only verified capabilities; exploratory designs live strictly in isolated mock profiles.
- **A native system tray for daily quietness:** Always at hand from the resident core for glanceable state, quick toggles, optional sensor indicators or mini widgets, and deep links from notices directly into the relevant view.
- **A thin CLI (`pwrtmr`) that executes nothing on its own:** The command-line client duplicates no engine logic; it speaks the exact same typed core contracts and local security boundary as the desktop UI. Parity between GUI and CLI is therefore contract-driven and CI-verified rather than manually maintained across two engines, giving scripts, streaming host hooks, and event watchers first-class control. An **exploratory** thin local stdio MCP mode is also under evaluation over the same command table so users can let their own external AI tools inspect or drive PowerTamer without embedding an LLM in the core.

## The shared foundation

Every domain module inherits the same system-wide guarantees:

- **Ownership awareness and coexistence:** Coexistence is the default: PowerTamer yields rather than fights and supports gradual or reversible domain-by-domain migration. Because Windows does not make every external writer or hardware lock uniformly observable, PowerTamer explicitly distinguishes four ownership realities rather than claiming universal visibility:
  - *Known or declared ownership:* resources tracked in PowerTamer's own journal or held by explicitly detected utilities (such as Process Lasso, Fan Control, Afterburner, iCUE, or OpenRGB).
  - *Observed ownership:* ownership inferred from running processes, services, or configuration signals.
  - *Verifiable vs. opaque state:* some OS and hardware controls allow reliable read-back, while others are write-only or not reliably verifiable after application.
  - *Unknown external origin:* conflicts or out-of-band changes whose author cannot be identified—surfaced honestly as *unknown*, yielding rather than silently overwriting.
- **Domain-scoped recovery and fail-safe bias:** Recovery guarantees are shaped by the physical properties and governing ADR of each domain rather than promised as one universal mechanism:
  - *Reversible OS policies* (such as derived power plans and per-process rules): durably journaled, verified where observable, and cleanly restorable on disable, graceful shutdown, crash, restart, or clean uninstall while still owned.
  - *External profile integrations* (such as OpenRGB lighting under [ADR 0032](adr/0032-openrgb-lighting-rules.md)): tracked via an owed-restore record whose recovery depends on external tool reachability and observed display context—attempting an owed restore on an explicit user quit, while by default retaining the record across maintenance updates or crashes for a later start once display state is known, with separate offline uninstall cleanup.
  - *Transient hardware controls* (such as DDC/CI display power and fan speeds): journaled with hardware-appropriate semantic verification, thermal safety floors, and connector- or restart-based recovery paths where the hardware permits.
  - *Scoped interactive mutations* (such as user-confirmed display layout edits): explicitly bounded by their governing ADR without automatic rollback.
  - *Stability-sensitive silicon tuning* (exploratory undervolting or V/F curves): cannot rely on in-process recovery alone because a hang or unexpected reboot can interrupt the core before cleanup runs; requires dedicated pre-boot/post-reboot recovery research and ADR approval before any write is authorized.

  Across all automated domains, whenever signals are stale, missing, or contradictory, PowerTamer fails safely toward normal performance, display availability, and safe cooling.
- **Minimal idle cost and zero forced tax:** Disabled modules run no continuous sampling, trigger no new policy writes, require no permanent elevation, and impose no third-party dependencies. Only lightweight one-shot capability discovery (so the UI can report availability honestly), shared demand-driven sensors requested by another active view, and already-authorized journaled recovery or cleanup may run while a module is off. Active automation is event-driven rather than polling-based, and live telemetry runs only while an active consumer requests it.
- **Optional composable profile orchestration:** Standalone modules operate directly on their own local settings. When users opt into cross-domain coordination, one shared profile resolver composes named, typed, versioned partial module profiles and acyclic meta-profiles. Omitted fields inherit rather than reset or enable; precedence is deterministic per setting (never accidental list order); conflicts and skipped values are surfaced explicitly; dry-run previews precede writes; and unsupported or disabled capabilities are gated rather than silently ignored.
- **Deterministic authority, optional assistance:** PowerTamer aims to be as deterministic as practical in its plans, constraints, precedence, consent, reporting, and recovery. External scripts, statistical optimizers, or user-chosen AI agents may propose experiments, analyze tradeoffs, or invoke typed commands, while a deterministic core retains sole authority over admissibility, safety gates, user consent, and hardware writes. PowerTamer does not embed an LLM in its runtime.
- **Explainability, causal trust, and proposed observation mode:** A sophisticated automation engine must be legible without exposing raw internal contracts. For any managed policy, the user should be able to answer six questions:
  1. What context is observed (presence, lock state, workload, remote session, or schedule)?
  2. Which local rule, tier, profile, and control mode are active, and what setting is *desired*?
  3. What was actually *applied and verified*, versus refused, yielded, or unconfirmed?
  4. Why did an enabled control not act (hardware support, permissions, external or unknown owner, remote lease, failed observation, or safety gate)?
  5. What tests or measurements back any efficiency, performance, or stability claim?
  6. What can be adjusted, temporarily overridden, disabled, or restored?

  Two cross-cutting capabilities anchor this trust: a unified **Who controls what / Why?** explanation pattern across every space, and a **proposed observation mode** (global or per-module, tracked in `#135`). Ownership, safety, and eligibility are evaluated *first* so a policy that would yield or be blocked explains why rather than falsely claiming it would apply; the observation gate sits immediately before any new policy write, recording *"would-apply"* timelines with full provenance while preserving journal-authorized recovery, keeping explicit user keep-awake independent, and never replaying recorded decisions upon exit.

```mermaid
flowchart LR
    Inputs["Local Module Settings,<br/>Context, or Explicit Intents"]
    Resolver["Local Module Policy or<br/>Optional Composable Profile Resolver"]
    OwnGate{"Ownership, safety &<br/>eligibility check"}
    Yield["External/unknown owner or gate:<br/>Yield & explain why<br/>in 'Who controls what'"]
    ObsGate{"Proposed observation<br/>mode?"}
    ObsLog["Record 'would-apply'<br/>with cause & provenance<br/>(block new policy writes;<br/>keep recovery available)"]
    Apply["Apply via domain-scoped<br/>journal & verification"]
    Recover["Fault, exit, or uncertain signal:<br/>Domain-appropriate recovery & fail safe"]

    Inputs --> Resolver --> OwnGate
    OwnGate -- "Yield / blocked / ineligible" --> Yield
    OwnGate -- "Eligible & owned" --> ObsGate
    ObsGate -- "Yes" --> ObsLog
    ObsGate -- "No" --> Apply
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

High utilization alone does not reveal user intent—a background encode and an urgent interactive build can both saturate every core. Policies and profiles should therefore stay user-configurable rather than hard-coded. **Exploratory preference models**—such as letting users specify a maximum *acceptable measured performance loss* instead of only a wattage ceiling, or distinguishing workload classes where evidence supports it—remain open research directions grounded in measured tradeoffs rather than assumed formulas.

## Modular domains

Each domain delivers standalone utility while participating cleanly in the shared foundation and—when enabled—the optional orchestration layer. Established architectural directions are backed by accepted ADRs; candidate or exploratory directions remain subject to research and dedicated ADR approval.

### Automation, availability, and contextual orchestration
- **Three contextual tiers:** `Active` (local interactive presence), `Away` (unattended with full compute preserved for compilations, services, remote sessions, or AI workloads), and `Drowsy` (unattended and genuinely low-load, enabling reversible restrictions with prompt restoration when work appears or observations turn uncertain). A tier expresses policy intent, never proof of applied hardware state.
- **Keep-awake and schedules:** Readable Windows power requests with honest reporting of OS and Modern Standby (AC vs. DC) limits, plus an optional timetable direction that holds keep-awake during active windows and releases PowerTamer's request outside them—letting Windows enter real system sleep if other OS and hardware conditions allow.
- **Remote-stream leases:** Because desktop-duplication hosts require an active Windows output to capture frames, PowerTamer separates compute availability from physical display wake. Injected remote input is never treated as local presence; host hooks can hold a renewable lease that keeps full compute, inhibits `Drowsy`, yields display mutations, and ensures PowerTamer itself refrains from waking physical monitors (while recognizing that Windows or other software may still wake them). Passive virtual-only display topology detection remains a **hypothesis pending qualification** ([ADR 0004](adr/0004-tier-state-machine.md)).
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
- **Lightweight profile orchestration:** Synchronize lighting profiles with PowerTamer tiers, profiles, or display state via local loopback integration with tools the user already runs (such as OpenRGB), while coexisting cleanly with Windows Dynamic Lighting. PowerTamer loads named user profiles and manages owed restoration of the chosen base profile per [ADR 0032](adr/0032-openrgb-lighting-rules.md); it never polls continuously or attempts to become a full LED effects editor.

### Hardware qualification and empirical tuning *(exploratory direction)*
This research direction extends PowerTamer's optional hardware-tuning scope while keeping **qualification conceptually separated from runtime orchestration**. Ordinary tiers and profiles switch already-qualified OS and peripheral policies; qualification explores and validates candidate CPU/GPU power, frequency, and voltage operating points in explicit, user-bounded sessions without assuming automatic V/F curve swapping on every tier transition.

The candidate optional characterization model keeps four user-selectable testing workflows supported by two cross-cutting tools:

- **Testing workflows:**
  1. **Manual measurement:** record repeatable performance, power/thermal, and stability measurements for a user-chosen configuration without automated search.
  2. **Benchmark only:** characterize an existing configuration without searching for new settings.
  3. **Stability only:** test a chosen configuration against user-selected error-detecting and real-world workloads, reporting exactly what was and was not exercised.
  4. **Combined characterization:** explore eligible voltage, frequency, and power configurations under bounded time/trial budgets, gathering paired performance, efficiency, thermal/acoustic, and stability evidence.
- **Cross-cutting tools across workflows:**
  - *Assisted experiment guidance (optional):* statistical or AI methods may propose promising candidates, prioritize tests, flag anomalies, or explain results while a deterministic controller retains strict authority over admissibility, limits, consent, and execution.
  - *Pareto comparison:* compare measured configurations across the user's chosen objectives (a Pareto frontier) so the user selects an acceptable compromise rather than being handed a mythical single optimum.

**Evidence and stability discipline:** Every trial captures rich provenance—exact settings, hardware and platform context (BIOS/microcode, drivers, cooling), test identity and repetitions, throughput/latency, directly measured power/energy or explicitly labeled estimates, temperatures and acoustic proxies, throttling, errors, interruptions, and measurement uncertainty.

A passed test suite is **bounded evidence for the tested conditions**, never proof of universal stability. Light-load, bursty, mixed, and actual user applications often expose instability that sustained synthetic stress tests miss. Reporting honestly distinguishes failures, passed suites, untested scopes, interruptions, and insufficient evidence, and tracks invalidation whenever BIOS, microcode, drivers, cooling, or hardware change. Because an unstable undervolt can freeze or reboot a machine before in-process recovery can run, crash/reboot recovery and persistent-apply rules require dedicated feasibility research and ADR approval before any tuning write is authorized.

```mermaid
flowchart LR
    subgraph Qual["Hardware Qualification (Exploratory & Bounded)"]
        Assist["Cross-Cutting Tool:<br/>Optional Statistical / AI Guidance"]
        DetGate["Deterministic Gate<br/>(eligibility, consent, safety)"]
        Trials["Manual Measurement, Benchmark,<br/>Stability, or Combined Characterization"]
        Pareto["Cross-Cutting Tool:<br/>Pareto Comparison & Provenance<br/>(perf, watts, heat, noise, tested scope)"]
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
- **Transparent tuning workbench *(exploratory)*:** Run manual measurements, benchmarks, or stability suites with repeatable methodology, inspect measured tradeoffs on a Pareto frontier, and retain an honest record of tested coverage.

### Holistic (cross-domain) journeys

- **Always-on near-sleep desktop:** Keep a high-performance workstation reachable 24/7 in S0—preserving full compute in `Away` during builds, remote access, or local AI requests, stepping down into `Drowsy` (CPU/GPU idle limits, dark monitors, quiet fans, lights off) once unattended and idle, and waking compute promptly when work arrives. *(S0 operation is never represented as matching S3 or S0ix sleep power floors.)*
- **Headless remote streaming:** Connect remotely with physical monitors off; a stream lease holds full compute, prevents `Drowsy`, yields display mutations, and ensures PowerTamer itself refrains from waking physical panels even on remote unlock (without claiming to override independent wakes by Windows or other software).
- **Scheduled availability with real sleep:** Hold keep-awake during defined daytime hours, then release PowerTamer's request outside the schedule so Windows can enter ordinary sleep overnight if other system conditions allow, while Wake-on-LAN remains possible.
- **Temporary maximum performance:** Request peak validated performance explicitly for an urgent render, game, or benchmark—temporarily accepting heat, noise, and high wattage—then return cleanly to the everyday baseline.
- **Safe onboarding via observation *(proposed)*:** Enable new automation or modules in observation mode for a day, inspect the plain-language timeline of proposed actions and yielded owners, and grant write control only once confident.

### End-to-end walkthrough: an overnight build

To see how user choices, precedence, and explainability work together, follow a single workstation through an overnight compilation:

- **What the user chose:** Keep-awake enabled so the machine stays available; DDC/CI display-off on lock or absence; OpenRGB dark profile when displays turn off; a derived `Drowsy` CPU profile plus a quiet fan profile bound to `Drowsy`; and Process Lasso left in charge of per-process rules.
- **Departure & sustained work:** The user starts a long build and locks the session. Presence drops, so the core moves from `Active` to `Away`. Because sustained compute is active, **compute availability wins over idle frugality**: PowerTamer keeps full CPU performance and normal cooling while turning opted-in monitors off and loading the dark lighting profile. Because Process Lasso owns process rules, PowerTamer yields that domain without fighting.
- **Completion & idle:** Two hours later the build finishes and load settles below the idle threshold. The core steps down from `Away` to `Drowsy`, switching to the derived low-load CPU plan and quiet cooling profile while the machine stays reachable for remote connections or new tasks.
- **Return:** In the morning the user unlocks the desktop. Local input immediately restores `Active`, lifting `Drowsy` restrictions, waking owned monitors, and restoring the base lighting profile.
- **Where the user can see why:** **Home** shows the current tier and recent state summary; **Activity** shows the chronological cause and verified outcome of every transition (or what would have applied or yielded under proposed observation mode); and **Who controls what / Why?** shows that PowerTamer managed power plan, displays, cooling, and lighting while yielding process rules to Process Lasso.

**Experience aspiration:** Once configured, PowerTamer fades into the background—quiet and frugal when the machine is waiting, immediately responsive when work starts, and completely transparent whenever the user asks what it did and why.

## Non-goals and hard boundaries

- **Not a Windows scheduler replacement:** No dynamic priority demotion (ProBalance), forced working-set trimming (SmartTrim), watchdog/instance kill engines, or custom OS scheduling.
- **Not a silent takeover tool:** Never uninstall, silently disable, or fight competing utilities; detect ownership where observable, yield by default, and require informed consent for any handoff.
- **Not a lighting effects suite:** Orchestrate existing lighting profiles; do not build per-LED zone, color, or animation editors.
- **No undocumented shortcuts or security bypasses:** Prefer documented OS and vendor interfaces; no custom unsigned kernel drivers, arbitrary MSR writes, or firmware/security bypasses. Where an optional hardware path depends on an established, signed third-party interface, it stays off by default behind explicit user consent, clear warnings, and its own accepted ADR.
- **No heavy resident runtime, permanent Windows service, or embedded LLM:** Keep the resident core native, local, lean, and deterministic, with an on-demand UI that exits on close.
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
- **Domains and surfaces:** [ADR 0001 — UI stack](adr/0001-ui-stack.md), [ADR 0008 — Process rules](adr/0008-process-rules.md), [ADR 0011 — Monitor capabilities](adr/0011-monitor-capabilities.md), [ADR 0012 — Connector-scoped monitor recovery](adr/0012-connector-scoped-monitor-recovery.md), [ADR 0015 — Fans and sensors](adr/0015-fans.md), [ADR 0019 — Monitor loss at return](adr/0019-monitor-loss-at-return.md), [ADR 0023 — Main application interface](adr/0023-main-application-interface.md), [ADR 0024 — Tray menu composition](adr/0024-tray-menu-composition.md), [ADR 0030 — Monitor layout write](adr/0030-monitor-layout-write.md), [ADR 0031 — Monitor facts and VCP probes](adr/0031-monitor-facts-and-vcp-probes.md), [ADR 0032 — OpenRGB lighting rules](adr/0032-openrgb-lighting-rules.md).
