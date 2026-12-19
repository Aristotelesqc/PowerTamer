# PowerTamer — Product Vision

> **Document role:** This is the long-term product vision for PowerTamer — the *why*, the *what*, and the boundaries that guide every design decision. It is **not** a second backlog, a low-level spec, a release schedule or an authorization to write hardware settings.
>
> * For accepted architectural decisions, see [`docs/adr/DECISIONS.md`](adr/DECISIONS.md) and [`docs/adr/README.md`](adr/README.md). Individual ADRs are authoritative.
> * For current module design and rules, see [`docs/spec.md`](spec.md).
> * For sequencing and open work, see [`docs/roadmap.md`](roadmap.md) and [`BACKLOG.md`](https://github.com/Aristotelesqc/PowerTamer/blob/backlog/BACKLOG.md).
>
> RenderRail, the graphical development harness, has its own separate vision in [`apps/ui/harness/VISION.md`](../apps/ui/harness/VISION.md).

---

<a id="tldr"></a>
## TL;DR (30-Second Overview)

**PowerTamer** is a lightweight, local-first Windows 11 control layer built in Rust for powerful, always-on PCs. Its motto is simple: **patch what Windows already does — more granularly, more reliably, and without getting in your way.**

* **Who it is for:** Desktop, workstation, and power users who want a fast PC that stays silent and low-power when they step away, wakes instantly when they return, stays reachable remotely (Moonlight/Sunshine, SSH, remote coding agents) even across unattended reboots, and never fights with tools they already trust.
* **How it behaves:** Every domain (displays, CPU & process rules, GPU, cooling, lighting, automation) is **opt-in and useful on its own**. Nothing turns on silently. Safety, recovery, and security stay on permanently.
* **How it runs:** One tiny, unprivileged Rust core (`powertamer.exe`) with a native tray icon; a clean Windows 11 desktop UI (Tauri + Svelte, zero Electron) that **exits completely when closed**; an on-demand elevated helper only for privileged hardware writes; and a thin CLI (`pwrtmr.exe`) for scripting and automation.
* **What it guarantees:** **Local-first: no account, no cloud service, no telemetry, works offline.** Network use is limited to update checks (configurable down to manual) and features the user opts into. Multilingual-ready from day one, shipping natively in **English and French**. Coexists by default with Process Lasso, Fan Control, OpenRGB, and PowerToys Awake — yielding rather than fighting.

### Maturity legend used in this document

| Badge | Meaning |
| :--- | :--- |
| **`In place`** | Already implemented in `dev` (or covered by early releases). |
| **`Decided / Planned`** | Grounded in accepted ADRs and/or active backlog issues. |
| **`Exploratory`** | High-value direction we want to investigate carefully before committing to an ADR. |
| **`Non-goal`** | Deliberately out of scope so PowerTamer stays focused, safe, and reliable. |

---

<a id="toc"></a>
## Table of Contents

1. [The Real Problem & A Day with PowerTamer](#the-real-problem)
2. [Product Philosophy & Core Architecture](#philosophy-and-architecture)
3. [Trust, Safety, Coexistence & Explainability](#trust-safety-coexistence)
4. [Runtime, Surfaces, Privileges & Extensibility](#runtime-surfaces-extensibility)
5. [Configurable Objectives (No Mythical "Single Optimum")](#objectives)
6. [Product Domains](#domains)
   * [6.1 Automation, Contexts & Always-On Reboot Continuity](#domain-automation)
   * [6.2 Displays & Multi-Monitor Management](#domain-displays)
   * [6.3 Processor & Persistent Process Rules](#domain-processor)
   * [6.4 Graphics](#domain-graphics)
   * [6.5 Cooling & Sensors](#domain-cooling)
   * [6.6 Lighting](#domain-lighting)
   * [6.7 Exploratory Track: Efficiency Lab & Hardware Qualification](#domain-qualification)
7. [User Journeys](#journeys)
8. [At-a-Glance Vision Map](#vision-map)
9. [Explicit Non-Goals (and the Extension Escape Hatch)](#non-goals)
10. [Open Vision Questions](#open-questions)

---

<a id="the-real-problem"></a>
## 1. The Real Problem & A Day with PowerTamer

> **In short:** Modern Windows 11 desktops are terrible at being both *always reachable* and *quietly efficient*. PowerTamer fills the gap between full-power S0 and sleep without forcing you to abandon the specialist tools you already like.
>
> **Why this exists:** PowerTamer started from a real hardware annoyance on the owner's reference PC (an example, not a target): an ASUS PA278QV DisplayPort monitor that repeatedly hot-plugged about every 8.7 seconds whenever Windows tried to turn displays off, scrambling windows and burning power. Solving that cleanly exposed a much bigger problem — Windows treats desktop power management as a blunt on/off switch, while third-party suites fight each other, run bloated background daemons, and break when you least expect it.

### Four everyday moments PowerTamer is designed around

1. **Stepping away for coffee (or overnight):** You leave your desk. Instead of leaving your PC idling at full power with bright screens and noisy fans — or putting it into S3/S0ix sleep and breaking SSH, downloads, and remote access — PowerTamer steps smoothly through `Active` → `Away` → `Drowsy`. Monitors turn off safely over DDC/CI without DisplayPort hot-plug loops, refresh rates step down, CPU and GPU ceilings tighten, and RGB turns off. Move the mouse, and your desktop comes right back.
2. **Gaming or heavy builds without babysitting:** You launch a game protected by kernel anti-cheat, or kick off a 30-minute compile and walk away. PowerTamer never pokes protected game binaries (preferring to corral background clutter onto E-cores / `EcoQoS`), and when sustained compute runs while you are away from the keyboard, it keeps CPU/GPU headroom available in `Away` **without waking your physical monitors**.
3. **Working or gaming remotely — even after a 3 AM Windows Update:** From the couch or on the road, you stream a game with Moonlight/Sunshine (physical monitors stay off under a streaming lease) or connect to remote coding agents (Claude Code, Codex, Antigravity, SSH). If Windows reboots overnight, PowerTamer aims to resume cleanly and — only when explicitly configured — relaunch your allowlisted IDEs and remote agent bridges once, so you aren't locked out until you walk back to your desk.
4. **A sudden power flicker on UPS:** Power goes out at home and your desktop's USB UPS switches to battery. PowerTamer detects the battery state, tightens CPU/GPU power ceilings, blanks displays, and stretches your UPS runtime so you have time to save work or shut down cleanly.

**Anchors:** [README](../README.md) · [`spec.md`](spec.md)

---

<a id="philosophy-and-architecture"></a>
## 2. Product Philosophy & Core Architecture

> **In short:** Three clean layers — standalone opt-in modules, a mandatory safety/observability core, and optional cross-domain orchestration — guided by one rule: everything is optional except safety, recovery, and security.
>
> **Why this exists:** All-in-one PC suites fail because they force you to adopt everything at once and silently hijack settings you didn't ask them to touch. Single-purpose utilities fail because they can't coordinate when you actually *do* want displays, power limits, fans, and lighting to react to the same context.

### Founding rules

* **Patch Windows, better and finer:** Prefer documented Windows capabilities and granular control over crude overrides or kernel hacks.
* **Everything is optional — except safety:** Every domain ships **disabled by default**, and every behavior is a setting with a sensible default; very advanced settings may live only in the configuration file or the CLI, still validated by the core. Even hiding the tray icon is optional. Safety, recovery, and security mechanisms are **not** optional toggles — they stay active permanently.
* **Local-first, no telemetry, offline-capable:** PowerTamer never requires an account, sends no telemetry, and works completely offline. Its network use is limited to signed update checks — by default it checks, downloads and verifies, then asks before installing ([ADR 0025](adr/0025-update-modes-pinning-downgrade.md)), and the user can switch to manual, with zero background requests ([ADR 0009](adr/0009-releases-channels-updater.md)) — and to features the user explicitly enables, such as mobile push notifications.
* **Multilingual-ready from day one:** Built on Fluent localization so additional languages can be added cleanly, shipping natively with **English (`en`) and French (`fr`)** across the UI and tray.

### The three-layer design

1. **Bottom-up standalone modules (`Decided / Planned`):** Each domain (Keep-awake, Displays, Processor & Process Rules, Graphics, Cooling & Sensors, Lighting) delivers clear value by itself. If you only want reliable DisplayPort monitor control or persistent process rules, you never have to touch tiers or cooling.
2. **Mandatory cross-cutting foundation (`In place` / `Decided`):** Shared across every module: lightweight Rust runtime, ownership detection, crash-safe per-domain recovery, demand-driven event-first telemetry, strict privilege boundaries, and plain-language explainability (*"Who controls what / Why?"*).
3. **Optional top-down orchestration (`Decided / Planned`):** When you *do* enable multiple domains, PowerTamer coordinates them deterministically through presence tiers (`Active` / `Away` / `Drowsy`), composable profiles, schedules, power-source states, and remote-streaming leases. One shared profile resolver composes named, typed partial profiles: omitted fields inherit rather than reset, precedence is deterministic per setting, conflicts and skipped values are shown, and a dry-run preview comes before any write ([ADR 0014](adr/0014-profiles.md), [#59](https://github.com/Aristotelesqc/PowerTamer/issues/59)).

```mermaid
flowchart TB
    subgraph Surfaces["Surfaces — thin clients of the same typed contracts"]
        direction LR
        Tray["Tray icon & menu<br/>(owned by the core)"]
        UI["Desktop window<br/>(opens on demand, exits on close)"]
        CLI["CLI pwrtmr<br/>(+ exploratory MCP & extension hooks)"]
    end

    subgraph Foundation["Mandatory foundation — the unprivileged Rust core"]
        direction LR
        Own["Ownership &<br/>per-domain recovery"]
        Coll["Event-first,<br/>demand-driven collection"]
        Why["Explainability &<br/>observation mode"]
    end

    subgraph Orchestration["Optional orchestration — only when enabled"]
        direction LR
        Tiers["Tiers, schedules,<br/>power source & stream leases"]
        Prof["Composable profiles<br/>& meta-profiles"]
    end

    subgraph Modules["Opt-in modules — each useful on its own"]
        direction LR
        Mon["Displays"]
        Cpu["Processor &<br/>process rules"]
        Gpu["Graphics"]
        Cool["Cooling &<br/>sensors"]
        Light["Lighting"]
        Lab["Efficiency lab<br/>(exploratory)"]
    end

    Helper["On-demand elevated helper<br/>(privileged writes only)"]

    Surfaces <--> Foundation
    Foundation <--> Modules
    Orchestration -.->|"coordinates when enabled"| Modules
    Foundation <--> Orchestration
    Modules -.->|"privileged writes"| Helper
```

**Anchors:** [`spec.md`](spec.md) (Principles 1–9) · [`adr/DECISIONS.md`](adr/DECISIONS.md) · [ADR 0014](adr/0014-profiles.md) · Epic [#59](https://github.com/Aristotelesqc/PowerTamer/issues/59)

---

<a id="trust-safety-coexistence"></a>
## 3. Trust, Safety, Coexistence & Explainability

> **In short:** PowerTamer earns trust by proving what it *would* do before touching hardware, yielding whenever another tool owns a resource, detecting silent background interference, and recovering cleanly from crashes.
>
> **Why this exists:** PC enthusiasts already run specialized tools they trust (Fan Control, Process Lasso, OpenRGB, OEM utilities) and have been burned by apps that leave monitors black, power plans stuck, or fans frozen after a crash. Trust has to be architectural, not promised in marketing copy.

### Core trust pillars

* **Coexist by default, never fight (`In place` / `Decided`):** PowerTamer detects existing tools (PowerToys Awake, Caffeine, Process Lasso, Fan Control, OpenRGB) and yields ownership instead of silently competing. For Process Lasso, PowerTamer inspects live configuration rather than guessing from a running executable name, and supports reversible opt-in migration/handback. Because Windows does not make every writer observable, PowerTamer distinguishes four ownership cases instead of claiming universal visibility:
  * *Known or declared:* resources in PowerTamer's own journal, or held by an explicitly detected tool.
  * *Observed:* ownership inferred from running processes, services, or configuration.
  * *Verifiable vs. opaque:* some controls allow reliable read-back; others are write-only or cannot be verified after writing.
  * *Unknown origin:* changes whose author cannot be identified — shown honestly as *unknown*, and PowerTamer yields rather than overwrite.
* **Active contention & drift detection (`Decided` for CPU power plan → `Planned` cross-domain):** Knowing what is installed isn't enough when OEM background services (Armoury Crate, MSI Center, Gigabyte Control Center, GPU drivers) quietly overwrite settings behind your back. Already established for PowerTamer's own Windows Power Scheme (if another actor switches the active plan, PowerTamer stops managing power until its scheme is selected again, and says so — [ADR 0016 §7](adr/0016-persistent-mutations.md)), this principle generalizes across domains: **if an external actor repeatedly overwrites a PowerTamer-owned setting, stop fighting immediately and surface the conflict cleanly** ([#420](https://github.com/Aristotelesqc/PowerTamer/issues/420)).
* **Observation mode (`would-apply`) (`Planned`):** Before granting write control, you can run PowerTamer — globally or per module — in observation mode to inspect the exact actions it *would* take in real conditions. Ownership, safety, and eligibility are checked **first**, so a policy that would yield or be blocked says why instead of claiming it would apply. The observation gate sits immediately before any new policy write: it blocks new writes, keeps journal-authorized recovery available, leaves an explicit user keep-awake independent, and **never replays recorded decisions on exit** — the next decision is computed fresh ([#135](https://github.com/Aristotelesqc/PowerTamer/issues/135)).
* **First-Run Discovery Scan (`Planned`):** Because every module starts disabled, onboarding must never feel like an empty cockpit. On first launch, a read-only discovery scan maps your hardware (CPU topology, GPUs, DDC/CI monitors, UPS, existing tools) into an immediate **"Who controls what"** view and offers safe, one-click `would-apply` previews tailored to your machine ([#418](https://github.com/Aristotelesqc/PowerTamer/issues/418)).
* **"Who controls what / Why?" + Event Timeline (`Planned`):** At any moment, you can inspect which tool owns each resource and *which exact rule won* (deterministic precedence trace, [#136](https://github.com/Aristotelesqc/PowerTamer/issues/136)). Alongside the live snapshot, a lightweight, event-only **decision & wake timeline ("flight recorder")** — recording only transitions, inhibitors, drift detections, and wakes, with no polling — answers retrospective questions like *"What woke my PC at 3:14 AM?"* or *"Why didn't it enter Drowsy last night?"* ([#419](https://github.com/Aristotelesqc/PowerTamer/issues/419)).
* **Crash-safe, per-domain recovery (`In place` / `Decided`):** PowerTamer rejects naive blanket restores that overwrite deliberate manual changes. Every mutation is categorized by persistence class and backed by atomic write-ahead journaling ([ADR 0005](adr/0005-mutation-journal.md), [ADR 0016](adr/0016-persistent-mutations.md)). On restart after a crash, PowerTamer restores **only** what it still owns and what remains unchanged since its last verified write. Recovery follows each domain's physics:
  * *Reversible OS policies* (power scheme, process rules): journaled, verified where observable, restored on disable, quit, crash or uninstall.
  * *Transient hardware* (DDC/CI power, fan speeds, GPU limits): hardware-appropriate verification, thermal floors, connector-scoped recovery ([ADR 0012](adr/0012-connector-scoped-monitor-recovery.md)).
  * *External profiles* (OpenRGB): an owed-restore record; by default, a night-time restart, update or crash never turns the lights back on ([ADR 0032](adr/0032-openrgb-lighting-rules.md)).
  * *Scoped interactive edits* (a monitor layout the user confirms): applied as the user asked, with **no automatic rollback** ([ADR 0030](adr/0030-monitor-layout-write.md)).
  * *Silicon tuning* (exploratory): a hang or reboot can stop the core before cleanup, so it needs its own pre-boot/post-reboot recovery research and ADR before any write ([#408](https://github.com/Aristotelesqc/PowerTamer/issues/408)).

  Whenever signals are stale, missing, or contradictory, PowerTamer fails safe toward normal performance, display availability, and safe cooling.
* **Portable Config-as-Code (`Planned`):** Configuration cleanly separates **shareable logical recipes** (tiers, rules, profiles) from **local machine hardware bindings** (monitor identities, fan headers, device paths), making backups, diffs, and machine-to-machine portability painless ([#421](https://github.com/Aristotelesqc/PowerTamer/issues/421)).

```mermaid
flowchart TB
    In["Module settings, context<br/>or an explicit request"]
    Res["Module policy, or the optional<br/>profile resolver (inherit, preview)"]
    Gate{"Ownership, safety<br/>& eligibility?"}
    Yield["Yield and explain why<br/>in 'Who controls what'"]
    Obs{"Observation mode on?"}
    Log["Record 'would apply'<br/>with cause — no new write;<br/>recovery stays available"]
    Apply["Apply through the journal,<br/>then verify where possible"]
    Rec["Crash, quit or doubtful signal:<br/>per-domain recovery, fail safe"]
    TL[("Decision & wake<br/>timeline")]

    In --> Res --> Gate
    Gate -- "external or unknown owner,<br/>blocked or ineligible" --> Yield
    Gate -- "owned & eligible" --> Obs
    Obs -- "yes" --> Log
    Obs -- "no" --> Apply
    Apply -.->|"fault or shutdown"| Rec
    Yield -.-> TL
    Log -.-> TL
    Apply -.-> TL
```

**Anchors:** [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0005, 0012, 0016, 0019, 0030, 0031, 0032) · [`adr/0008-process-rules.md`](adr/0008-process-rules.md) · Issues [#135](https://github.com/Aristotelesqc/PowerTamer/issues/135), [#136](https://github.com/Aristotelesqc/PowerTamer/issues/136), [#418](https://github.com/Aristotelesqc/PowerTamer/issues/418), [#419](https://github.com/Aristotelesqc/PowerTamer/issues/419), [#420](https://github.com/Aristotelesqc/PowerTamer/issues/420), [#421](https://github.com/Aristotelesqc/PowerTamer/issues/421)

---

<a id="runtime-surfaces-extensibility"></a>
## 4. Runtime, Surfaces, Privileges & Extensibility

> **In short:** One ultra-light unprivileged Rust core, a Tauri + Svelte UI that exits completely when closed, an on-demand elevated helper for privileged hardware writes, a thin contract-driven CLI, and clean extension hooks instead of core bloat.
>
> **Why this exists:** A power manager that wastes CPU cycles, holds hundreds of MB of Electron RAM, runs permanently as `SYSTEM`, or polls sensors every 200 ms defeats its own purpose.

### Process & privilege model

* **Unprivileged resident core (`In place`):** `powertamer.exe` runs in the user session at standard user privilege — **never elevated** ([ADR 0007](adr/0007-elevated-helper.md)) — and hosts the native Win32 tray icon, state engine, and demand-driven collection layer.
* **Footprint budgets (`Decided`):** In quiet `Active`, the target is **zero** periodic wake-ups; live observation starts at up to **1 Hz** and slows when nobody is looking. These are provisional budgets to measure and calibrate ([ADR 0004 §6](adr/0004-tier-state-machine.md), [ADR 0013 §4](adr/0013-collection-layer.md), [#13](https://github.com/Aristotelesqc/PowerTamer/issues/13), [#37](https://github.com/Aristotelesqc/PowerTamer/issues/37)).
* **A desktop UI that belongs to Windows 11 (`In place`):** `powertamer-ui.exe` is built with **Tauri + Svelte (WebView2)** — zero Electron, strict local CSP and Trusted Types, no remote content — and **exits completely when you close the window** ([ADR 0001](adr/0001-ui-stack.md)). It adopts the Windows 11 visual language (WinUI 3 / Fluent styling, system accent colors, light, dark and high-contrast themes) rather than a gaming control-panel look, with keyboard navigation and screen-reader support ([`DESIGN.md`](../DESIGN.md)). It is organized into **Home** (supervision, alerts, quick actions), **functional spaces** (task-appropriate dashboards, lists and editors rather than one flat settings list) and **App Settings** ([ADR 0023](adr/0023-main-application-interface.md)).
* **No exploratory features in real mode (`Decided`):** The real interface only exposes verified, integrated capabilities. Exploratory designs live only in the isolated mock profiles until they are promoted ([ADR 0018](adr/0018-isolated-mock-instance.md), [ADR 0022](adr/0022-mock-profiles.md)).
* **Tray (`In place` / `Planned`):** Tray interactions stay fast and lightweight, with planned single-click flyout, customizable tray composition, optional sensor tray icons, and mini-widgets ([#280](https://github.com/Aristotelesqc/PowerTamer/issues/280), [#172](https://github.com/Aristotelesqc/PowerTamer/issues/172), [#173](https://github.com/Aristotelesqc/PowerTamer/issues/173)).
* **On-demand elevated helper (`Decided / Planned`):** Privileged actions (GPU limits, opt-in sensor/fan I/O) never elevate the core or UI. Instead, an explicitly enrolled **protected Program Files copy of the same `powertamer.exe`** is launched on demand via fixed Task Scheduler tasks. It exposes a closed, typed command surface, re-validates every request itself without trusting the core, and includes a dedicated minimal recovery-only role that can only return fans to firmware automatic control ([ADR 0007](adr/0007-elevated-helper.md)).
* **Hardened local IPC (`In place` / `Decided`):** Core, UI, and CLI communicate over a versioned per-session named pipe protected by a user-SID DACL, local-only access, peer executable validation, and bounded framing ([ADR 0006](adr/0006-contracts-protocol-mock.md)).
* **Signed self-updater (`Decided / Planned`):** Explicit update modes, channel selection, version pinning, safe downgrade, and code signing so updates never break trust or surprise you ([ADR 0009](adr/0009-releases-channels-updater.md), [ADR 0025](adr/0025-update-modes-pinning-downgrade.md), [ADR 0034](adr/0034-update-in-installer-folder.md), [ADR 0036](adr/0036-updater-staged-build-and-capability-names.md)).
* **Alerts & opt-in mobile companion (`Planned`):** Optional local alert rules (temperature thresholds, monitor recovery issues, drift alerts, UPS on-battery) with an optional **Android companion app** for push notifications — strictly opt-in, so nothing leaves the PC for users who don't enable push delivery ([#175](https://github.com/Aristotelesqc/PowerTamer/issues/175), [#176](https://github.com/Aristotelesqc/PowerTamer/issues/176)).

### Thin automation & extensibility escape hatch

* **Contract-aligned CLI (`Decided / Planned`):** `pwrtmr.exe` is a zero-logic interpreter over the exact same typed contracts as the UI (`key=value` and `--json`, stable exit codes, online over the local pipe or offline via `powertamer.exe --request`) ([ADR 0035](adr/0035-command-line-client.md), [#340](https://github.com/Aristotelesqc/PowerTamer/issues/340)).
* **Out-of-process extensions (`Exploratory`):** Rather than bloating the core with niche hardware controllers or smart-home integrations, PowerTamer aims to support an **opt-in, out-of-process hook/extension model** built on the same typed contract and capability boundary as the CLI. Extensions run outside the core and can never bypass safety, ownership, or recovery guardrails ([#423](https://github.com/Aristotelesqc/PowerTamer/issues/423)).
* **Local MCP server (`Exploratory`):** An optional local `stdio` MCP surface exposing PowerTamer's typed state to local developer agents — strictly capability-scoped, defaulting to **read-only + `would-apply` proposals**, with explicit user approval required for any state-changing lease ([#395](https://github.com/Aristotelesqc/PowerTamer/issues/395)). **No LLM is ever embedded in PowerTamer's runtime**; daily control remains deterministic.

**Anchors:** [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0001, 0002, 0006, 0007, 0009, 0013, 0021, 0023, 0025, 0034, 0035, 0036) · Issues [#24](https://github.com/Aristotelesqc/PowerTamer/issues/24), [#57](https://github.com/Aristotelesqc/PowerTamer/issues/57), [#172](https://github.com/Aristotelesqc/PowerTamer/issues/172), [#173](https://github.com/Aristotelesqc/PowerTamer/issues/173), [#175](https://github.com/Aristotelesqc/PowerTamer/issues/175), [#176](https://github.com/Aristotelesqc/PowerTamer/issues/176), [#280](https://github.com/Aristotelesqc/PowerTamer/issues/280), [#340](https://github.com/Aristotelesqc/PowerTamer/issues/340), [#395](https://github.com/Aristotelesqc/PowerTamer/issues/395), [#423](https://github.com/Aristotelesqc/PowerTamer/issues/423)

---

<a id="objectives"></a>
## 5. Configurable Objectives (No Mythical "Single Optimum")

> **In short:** PowerTamer refuses to pretend there is one "best" setting for every user or every hour of the day. You choose which trade-offs matter for each context.
>
> **Why this exists:** Capping your CPU to 25 W during a 40-minute video export might look "green" in Watts while actually burning *more* total energy (Joules) because the rest of the PC (motherboard, RAM, AIO, PSU losses) stays awake twice as long. Efficiency depends on the goal — and high utilization alone does not reveal intent: a background encode and an urgent build both saturate every core.

PowerTamer explicitly recognizes five distinct optimization axes that profiles can balance:

1. **Idle Power (Minimum Watts at Rest):** Lowering S0 draw when the machine is unattended — tackling C-state blockers, multi-monitor GPU VRAM clock locks, refresh rates, display power, and idle limits.
2. **Energy per Task (Joule Efficiency):** Finishing heavy work (compiles, renders, batch jobs) using the least total Watt-hours — often meaning *race-to-idle* or a mid-range Pareto sweet spot rather than aggressive throttling.
3. **Thermal & Acoustic Comfort:** Keeping fan ramps smooth, coils quiet, and room heat down during work, calls, or late-night gaming.
4. **Latency & Responsiveness:** Instant wake from `Away`/`Drowsy`, clean frame pacing, and keeping background noise away from foreground games or real-time audio.
5. **Validated Peak Performance:** Full, repeatable throughput when you explicitly ask for it — including a temporary maximum-performance request ([#427](https://github.com/Aristotelesqc/PowerTamer/issues/427)).

### Honest power measurement & the Idle Power Audit

* **Idle Power / "Power Vampire" Audit (`Planned`):** A read-only diagnostic checklist that helps uncover *why* a desktop refuses to idle low — inspecting package C-state residency, GPU P-states (such as high-refresh multi-monitor VRAM lock), timer-resolution offenders, PCIe ASPM, active `powercfg /requests`, and recent wake sources. It starts as a reproducible procedure in the validation guide, then becomes an in-app projection ([#152](https://github.com/Aristotelesqc/PowerTamer/issues/152)).
* **Local wall-power telemetry (`Exploratory`):** Software CPU + GPU sensors often report a fraction of what a desktop pulls from the wall (VRM, chipset, RAM, SSDs, pumps, PSU low-load losses). Without pulling in smart-home platforms, PowerTamer can optionally accept **direct local hardware power inputs** (USB HID UPS watts, smart PSUs read through Cooling's sensors, or manual/CSV wall-meter imports) to ground Pareto benchmarks and energy audits in true wall watts ([#422](https://github.com/Aristotelesqc/PowerTamer/issues/422)). Summed component sensors are never presented as wall watts, and no energy saving is claimed without a matched baseline.

**Anchors:** Issues [#37](https://github.com/Aristotelesqc/PowerTamer/issues/37), [#41](https://github.com/Aristotelesqc/PowerTamer/issues/41), [#43](https://github.com/Aristotelesqc/PowerTamer/issues/43), [#59](https://github.com/Aristotelesqc/PowerTamer/issues/59), [#152](https://github.com/Aristotelesqc/PowerTamer/issues/152), [#422](https://github.com/Aristotelesqc/PowerTamer/issues/422), [#427](https://github.com/Aristotelesqc/PowerTamer/issues/427)

---

<a id="domains"></a>
## 6. Product Domains

<a id="domain-automation"></a>
### 6.1 Automation, Contexts & Always-On Reboot Continuity

> **In short:** Deterministic tiers (`Active` / `Away` / `Drowsy`), composable policy layers, streaming leases, UPS/battery survival, and reliable continuity across unattended reboots — including bringing back remote coding IDEs and agent hosts.
>
> **Why this exists:** An "always-on" PC fails the moment a background build gets throttled to a crawl, a remote mouse movement lights up bedroom monitors, a power outage drains the UPS in 6 minutes, or a 3 AM Windows Update leaves PowerTamer and your remote dev tools offline.

* **Event-driven tier state machine (`Decided / Planned`):** Transitions across `Active`, `Away`, and `Drowsy` from local idle time, session lock, input origin classification (`probable_local` vs. remote/injected so remote sessions never wake physical monitors), OS presentation/display inhibitors, and **sustained compute load** ("Busy-Idle": SSH, local agents, compiles, or renders pull `Drowsy` back to `Away` to restore compute headroom **without turning physical monitors on**). A tier expresses policy intent, never proof of applied hardware state.
* **Deterministic precedence & composable policy layers (`Decided / Planned`):** Clear control precedence (`Shutdown > Disabled > Pause > Manual override > Remote-stream lease > Automatic`, with ownership yields honored at every level) combined with three inspectable policy layers (`hardware_baseline`, `per_process_policy`, transient `tier_policy`), named modes, and remote-streaming leases (monitors off while streaming; PowerTamer itself never wakes physical panels, without claiming to stop wakes by Windows or other software).
* **Keep-awake schedules (`In place` / `Planned`):** Readable Windows power requests, plus an optional timetable that holds keep-awake during chosen hours and releases PowerTamer's request outside them, so Windows can enter real sleep if nothing else prevents it ([#76](https://github.com/Aristotelesqc/PowerTamer/issues/76)).
* **Power-source & UPS Survival context (`Planned`):** Native awareness of AC / Battery / **USB UPS On-Battery** (via standard Windows HID battery APIs, zero kernel driver). When mains power drops, PowerTamer can enforce a low-power Survival state (displays off, tight CPU/GPU ceilings, optional alert) to multiply UPS runtime — while also serving laptops and handhelds naturally ([#414](https://github.com/Aristotelesqc/PowerTamer/issues/414)).
* **Always-on continuity across reboots (Pre-Login & Post-Reboot Readiness, [#413](https://github.com/Aristotelesqc/PowerTamer/issues/413)):** Because PowerTamer avoids a permanent `SYSTEM` service by default, surviving unattended reboots (Windows Updates, power flickers, Wake-on-LAN) requires deliberate layered engineering:
  1. **ARSO & locked-session startup (`Planned`):** Detect and report Windows *Automatic Restart Sign-On* (ARSO) status in the startup audit ([#65](https://github.com/Aristotelesqc/PowerTamer/issues/65)), and make sure that starting inside an already-locked session enters locked `Away` immediately ([ADR 0004](adr/0004-tier-state-machine.md), [#49](https://github.com/Aristotelesqc/PowerTamer/issues/49)).
  2. **Opt-in one-shot `At Startup` boot guard (`Exploratory`):** A short-lived task using the protected Program Files binary (runs in about a second, no resident process) to reconcile crash-dirty persistent state and apply a quiet pre-login power/GPU ceiling. Today ADR 0007 runs helper tasks only under the enrolled user's interactive token, with no sign-in trigger, so this needs an ADR 0007 amendment first ([#415](https://github.com/Aristotelesqc/PowerTamer/issues/415)).
  3. **Opt-in bounded pre-login guard (`Exploratory`):** For machines that must stay actively managed during long unattended windows before any user logs on (cold power recovery, Wake-on-LAN / SSH-only access, UPS monitoring), an explicitly opt-in, ultra-narrow session-0 guard using the same signed Program Files binary — reading **only** admin-ACL `%ProgramData%` config, exposing **zero** untrusted user IPC, sleeping event-driven until `WTS_SESSION_LOGON`, and handing off cleanly once the user session starts. It goes against ADR 0007's rejection of a resident service and spec principle 5 as they stand, so it needs a dedicated security ADR; crossing into `WinSta0\Winlogon` (for pre-login DDC/CI) remains a hard security boundary ([#416](https://github.com/Aristotelesqc/PowerTamer/issues/416)).
  4. **Post-reboot app relaunch (`Exploratory`):** Once the user session resumes (via ARSO or logon), PowerTamer can optionally relaunch an **explicit user allowlist** of unprivileged user-session apps — such as chosen IDEs and remote coding-agent bridges (e.g., Antigravity, Codex, Claude Code) — **once after the reboot, with an optional delay, and with no continuous watchdog** afterwards ([#417](https://github.com/Aristotelesqc/PowerTamer/issues/417)).
* **Multi-user console ownership (`Decided / Planned`):** On shared PCs using Fast User Switching, only the active console session owns physical hardware; disconnected or background sessions yield hardware control ([#49](https://github.com/Aristotelesqc/PowerTamer/issues/49), [#387](https://github.com/Aristotelesqc/PowerTamer/issues/387)).

**Anchors:** [`adr/0004-tier-state-machine.md`](adr/0004-tier-state-machine.md) · [`adr/0014-profiles.md`](adr/0014-profiles.md) · [`adr/0007-elevated-helper.md`](adr/0007-elevated-helper.md) · Issues [#13](https://github.com/Aristotelesqc/PowerTamer/issues/13), [#49](https://github.com/Aristotelesqc/PowerTamer/issues/49), [#59](https://github.com/Aristotelesqc/PowerTamer/issues/59), [#65](https://github.com/Aristotelesqc/PowerTamer/issues/65), [#75](https://github.com/Aristotelesqc/PowerTamer/issues/75), [#76](https://github.com/Aristotelesqc/PowerTamer/issues/76), [#413](https://github.com/Aristotelesqc/PowerTamer/issues/413), [#414](https://github.com/Aristotelesqc/PowerTamer/issues/414)

---

<a id="domain-displays"></a>
### 6.2 Displays & Multi-Monitor Management

> **In short:** Reliable, crash-safe per-monitor DDC/CI power control, DisplayPort hot-plug protection, refresh-rate scaling, USB hub safety, and clean multi-monitor layout management.
>
> **Why this exists:** DisplayPort and DDC/CI firmware on Windows monitors is notoriously buggy — ranging from endless hot-plug loops to monitor USB hubs disconnecting keyboards/DACs, to Windows bugchecks triggered by unsafe capability queries.

* **Safe per-monitor DDC/CI control & recovery (`In place` / `Decided`):** Learns each monitor's real Off behavior, never calls `GetCapabilitiesStringLength` (avoiding Windows bugcheck `0x139`), persists per-VCP crash markers before read probes, maintains preventive exclusion lists, and recovers exact physical connectors cleanly after crashes or wake failures. Monitors without DDC/CI are left untouched.
* **Practical multi-monitor controls (`Planned`):** Automatic refresh-rate step-down in `Away`/`Drowsy` (which also eliminates the classic multi-monitor high-refresh GPU idle power penalty), awareness and warnings for active USB devices attached to a monitor's built-in USB hub before cutting monitor power, general VCP controls (brightness, input, contrast), and an interactive Windows pixel-coordinate **Monitor Layout Editor** (draft + apply).
* **Lock-screen display accountability (`Planned`):** See which application kept screens awake while the session was locked, reported quietly at unlock rather than with lock-time pop-ups, with optional enforcement for screens that stay lit ([#294](https://github.com/Aristotelesqc/PowerTamer/issues/294)).
* **Gentle transitions, Soft-Blank & window preservation (`Exploratory`):** An optional multi-stage screen-off sequence — brief pre-dim warning → **Soft-Blank** (pure-black borderless overlay + hidden cursor for instant wake with no DisplayPort hot-plug disruption, useful on LCD today and OLED-safe long-term) → full hardware DPMS/DDC Off after a longer `Drowsy` delay, paired with optional window-position snapshot and restore on wake ([#424](https://github.com/Aristotelesqc/PowerTamer/issues/424)). *(OLED-specific validation is a later-horizon item pending test hardware or community contributors.)*

**Anchors:** [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0005, 0011, 0012, 0019, 0030, 0031) · Issues [#26](https://github.com/Aristotelesqc/PowerTamer/issues/26), [#80](https://github.com/Aristotelesqc/PowerTamer/issues/80), [#178](https://github.com/Aristotelesqc/PowerTamer/issues/178), [#294](https://github.com/Aristotelesqc/PowerTamer/issues/294), [#295](https://github.com/Aristotelesqc/PowerTamer/issues/295), [#296](https://github.com/Aristotelesqc/PowerTamer/issues/296), [#424](https://github.com/Aristotelesqc/PowerTamer/issues/424)

---

<a id="domain-processor"></a>
### 6.3 Processor & Persistent Process Rules

> **In short:** Granular CPU power control through a dedicated PowerTamer power scheme, topology-aware observation, persistent per-app rules built on CPU Sets, and anti-cheat-safe background containment.
>
> **Why this exists:** Windows hides most useful CPU power knobs, forgets process priorities on restart, and lets noisy background apps steal cache and frame-time consistency from foreground work — while aggressive third-party schedulers risk fighting Windows or triggering game anti-cheats.

* **Dedicated Windows Power Scheme (`Decided / Planned`):** PowerTamer clones your active power plan into its own scheme and modifies only the CPU settings it owns (caps, boost modes, EPP), preserving unrelated display, USB, PCIe and storage settings. If another tool or user switches the active scheme away, PowerTamer detects it, stops managing power until its scheme is selected again, and tells you instead of fighting ([ADR 0016 §7](adr/0016-persistent-mutations.md)).
* **Persistent per-app rules with CPU Sets (`Decided / Planned`):** Uses Windows **CPU Sets** by default (soft scheduler hints that preserve OS thermal/boost intelligence; hard affinity only by explicit opt-in), applied from process-start events rather than polling, remapped or flagged when CPU topology changes, with a readable Process Catalog and live Process Lasso coexistence with reversible migration/handback.
* **Anti-cheat safety & Reverse Containment (`Decided` + `Planned`):** Windows protected processes are never touched and are reported as unsupported ([ADR 0008](adr/0008-process-rules.md)). For games guarded by kernel anti-cheats (Vanguard, EAC, BattlEye, FACEIT), PowerTamer favors **reverse containment**: leave the game untouched and corral background clutter (browsers, Discord, launchers, indexers, RGB helpers) onto E-cores / `EcoQoS` while the foreground workload runs ([#425](https://github.com/Aristotelesqc/PowerTamer/issues/425)).
* **Modern topology visibility (`Planned` → `Exploratory`):** Per-core live observation with parked-core and hybrid P-core / E-core markers (`Planned`, [#401](https://github.com/Aristotelesqc/PowerTamer/issues/401), [#405](https://github.com/Aristotelesqc/PowerTamer/issues/405)), extending over time to explicit **AMD dual-CCD 3D V-Cache** topology awareness *(later horizon, community-validated)* ([#426](https://github.com/Aristotelesqc/PowerTamer/issues/426)).

**Anchors:** [`adr/0008-process-rules.md`](adr/0008-process-rules.md) · [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0016, 0037) · Issues [#20](https://github.com/Aristotelesqc/PowerTamer/issues/20), [#22](https://github.com/Aristotelesqc/PowerTamer/issues/22), [#40](https://github.com/Aristotelesqc/PowerTamer/issues/40), [#68](https://github.com/Aristotelesqc/PowerTamer/issues/68), [#401](https://github.com/Aristotelesqc/PowerTamer/issues/401), [#405](https://github.com/Aristotelesqc/PowerTamer/issues/405), [#425](https://github.com/Aristotelesqc/PowerTamer/issues/425), [#426](https://github.com/Aristotelesqc/PowerTamer/issues/426)

---

<a id="domain-graphics"></a>
### 6.4 Graphics

> **In short:** Vendor-neutral GPU visibility out of the box, bounded power-limit control per context, and multi-vendor expansion without bloating the core.
>
> **Why this exists:** Modern GPUs are often a major contributor to idle power waste (especially with multi-monitor high-refresh setups) and gaming acoustics — yet a moderately lower GPU power limit can cut heat and noise a lot for a small performance cost, to be measured per machine.

* **Vendor-neutral baseline (`Planned`):** Read-only GPU load and memory visibility across any Windows GPU via standard DXGI / PDH APIs, with zero vendor lock-in ([ADR 0037](adr/0037-processor-graphics-observation.md), [#400](https://github.com/Aristotelesqc/PowerTamer/issues/400)).
* **Bounded vendor control (`Planned`):** NVIDIA telemetry and safe power-limit ceilings via NVML (executed through the on-demand elevated helper where required), paired with automatic refresh-rate reduction in `Away`/`Drowsy` to let idle VRAM clocks drop cleanly, and coordinated with streaming leases.
* **Multi-vendor expansion (`Planned` / community-validated):** Extending rich telemetry and power ceilings to AMD (ADLX) and Intel (Level Zero) as hardware access and community validation mature. Unsupported GPUs are shown as unsupported, never hidden.

**Anchors:** [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0007, 0013, 0037) · Issues [#23](https://github.com/Aristotelesqc/PowerTamer/issues/23), [#25](https://github.com/Aristotelesqc/PowerTamer/issues/25), [#174](https://github.com/Aristotelesqc/PowerTamer/issues/174), [#400](https://github.com/Aristotelesqc/PowerTamer/issues/400)

---

<a id="domain-cooling"></a>
### 6.5 Cooling & Sensors

> **In short:** Cooling owns shared hardware sensor sources, works smoothly alongside Fan Control, and provides an opt-in native Rust fan engine built strictly on driverless USB HID and signed PawnIO — never WinRing0 — with mandatory firmware fail-safe recovery.
>
> **Why this exists:** Fan control touches physical hardware safety and runs head-first into Windows HVCI (Memory Integrity) and modern anti-cheats blocking legacy WinRing0 drivers. Users need either seamless coexistence with Fan Control or a modern, auditable native path that fails safe to firmware control every single time.

* **Single owner for hardware sensors (`Decided / Planned`):** Cooling owns hardware temperature/fan sensor backends (including CPU temperatures, [ADR 0037 §2](adr/0037-processor-graphics-observation.md)), feeding the UI, tray and alerts through the demand-driven collection layer without scattering redundant sensor pollers across modules — even when fan control itself is off.
* **Path 1 — Fan Control coexistence (`Decided / Planned`):** Read-only sensor consumption and profile switching so existing Fan Control users keep their curves while tying them into PowerTamer's tiers and modes. PowerTamer never drives the same fan from two backends.
* **Path 2 — Native Rust fan engine (`Decided / Planned`):**
  * **Zero-driver tier:** Native USB HID fan/pump controllers (Aquacomputer, Corsair, NZXT) — anti-cheat and HVCI friendly.
  * **Opt-in motherboard SuperIO tier:** Built strictly on **PawnIO** (signed, open-source, HVCI-compatible) — **never WinRing0**, **never silently bundled or installed**, and clearly labeled with anti-cheat compatibility notices.
  * **Mandatory fail-safe:** Any helper exit, crash, or shutdown hands fans back to BIOS/firmware automatic control, backed by a dedicated minimal recovery-only elevated task.

**Anchors:** [`adr/0015-fans.md`](adr/0015-fans.md) · [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0007, 0013, 0037) · Issues [#119](https://github.com/Aristotelesqc/PowerTamer/issues/119), [#125](https://github.com/Aristotelesqc/PowerTamer/issues/125)

---

<a id="domain-lighting"></a>
### 6.6 Lighting

> **In short:** Clean, dark-room-safe orchestration of user-authored OpenRGB profiles tied to PowerTamer tiers — without ever trying to become an RGB effects studio.
>
> **Why this exists:** An always-on PC in a bedroom or home office shouldn't light up the room like a Christmas tree when it enters `Drowsy` — and it definitely shouldn't flash back on at 3 AM after a crash or update.

* **OpenRGB loopback orchestration (`Decided / Planned`):** PowerTamer loads whole, user-authored OpenRGB profiles strictly over local loopback in the active console session — never writing onboard hardware memory or duplicating OpenRGB's device drivers ([#70](https://github.com/Aristotelesqc/PowerTamer/issues/70), [#308](https://github.com/Aristotelesqc/PowerTamer/issues/308)).
* **Night safety first (`Decided`):** A persistent owed-restore record (`lighting-state.json`) means that, by default, PowerTamer never turns LEDs back on during a nighttime reboot, Windows Update, or crash recovery; the opposite behavior is only an advanced setting ([ADR 0032 §5, §6, §11](adr/0032-openrgb-lighting-rules.md)).
* **Windows Dynamic Lighting (open decision):** Today PowerTamer drives **only OpenRGB**. Whether it should also drive Windows Dynamic Lighting (HID LampArray) devices through a second backend, or only show the Windows setting and ask the user to choose one controller, is still open ([ADR 0032 §9](adr/0032-openrgb-lighting-rules.md), [#309](https://github.com/Aristotelesqc/PowerTamer/issues/309)).

**Anchors:** [`adr/DECISIONS.md`](adr/DECISIONS.md) (ADR 0032) · Issues [#70](https://github.com/Aristotelesqc/PowerTamer/issues/70), [#308](https://github.com/Aristotelesqc/PowerTamer/issues/308), [#309](https://github.com/Aristotelesqc/PowerTamer/issues/309)

---

<a id="domain-qualification"></a>
### 6.7 Exploratory Track: Efficiency Lab & Hardware Qualification

> **In short:** An isolated, opt-in empirical lab — strictly separated from daily background automation — split clearly between **safe power-envelope Pareto sweeps** and **advanced silicon stability qualification**.
>
> **Why this exists:** Many users leave significant power and heat savings on the table simply because manually testing many combinations of GPU power limits, CPU caps, and fan ceilings takes hours. Meanwhile, enthusiasts who undervolt in BIOS struggle with fragmented stability tools and forgotten provenance after BIOS or driver updates.

**Hard architectural firewall:** Nothing in this track ever silently alters voltage/frequency curves during daily tier transitions. The daily runtime only ever activates **explicitly qualified, user-approved profiles**.

* **Tier A — Safe Policy & Power Pareto Lab (`Exploratory`, high everyday value):**
  * Runs bounded, zero-corruption-risk sweeps across safe OS/API controls (GPU power limits, CPU power limits/EPP/boost settings, fan ceilings) using real workloads or pluggable benchmarks — optionally paired with local wall-power readings.
  * Plots clear **Watts vs. Performance vs. Thermals/Acoustics** Pareto frontiers so you can pick your preferred sweet spot and export it straight into a normal PowerTamer profile.
* **Tier B — Silicon Stability Qualification Harness (`Exploratory`, advanced opt-in companion):**
  * Dedicated to enthusiasts validating BIOS undervolts, Curve Optimizer, or manual GPU V/F tuning — orchestrating multi-load soak harnesses, tracking Windows **WHEA error logs** and effective-vs-reported clock stretching, surviving crashes/reboots cleanly, recording full provenance, and automatically marking evidence **stale** when BIOS, firmware, GPU driver, cooling, or hardware changes.
  * A passed suite is evidence for the tested conditions only, never proof of universal stability.
  * Optional statistical or AI-assisted experiment selection may help choose the *next* candidate test point inside this bounded lab, always behind deterministic safety and explicit user consent gates.

```mermaid
flowchart LR
    subgraph Lab["Efficiency lab — exploratory, opt-in, bounded"]
        direction TB
        Assist["Optional statistical / AI<br/>proposal of the next test"]
        Gate{"Deterministic gate:<br/>eligibility, limits, consent"}
        TierA["Tier A — safe policy sweeps<br/>(power limits, EPP, fan ceilings)"]
        TierB["Tier B — stability qualification<br/>(undervolt, V/F, WHEA, soak)"]
        Pareto["Pareto comparison & provenance<br/>(watts, performance, heat, noise,<br/>tested scope)"]
        Pick["User picks & approves<br/>a configuration"]

        Assist -.->|"proposes"| Gate
        Gate --> TierA
        Gate --> TierB
        TierA --> Pareto
        TierB --> Pareto
        Pareto --> Pick
    end

    subgraph Daily["Daily runtime"]
        direction TB
        Base["Qualified profile / baseline<br/>(stale on BIOS, driver,<br/>cooling or hardware change)"]
        Tiers["Tiers & profiles<br/>(Active / Away / Drowsy)"]
        Switch["Switch OS & peripheral policies<br/>(no automatic V/F curve swaps)"]

        Base --> Tiers --> Switch
    end

    Pick --> Base
```

**Anchors:** Issues [#43](https://github.com/Aristotelesqc/PowerTamer/issues/43), [#37](https://github.com/Aristotelesqc/PowerTamer/issues/37), [#41](https://github.com/Aristotelesqc/PowerTamer/issues/41), [#42](https://github.com/Aristotelesqc/PowerTamer/issues/42), [#152](https://github.com/Aristotelesqc/PowerTamer/issues/152), [#408](https://github.com/Aristotelesqc/PowerTamer/issues/408), [#422](https://github.com/Aristotelesqc/PowerTamer/issues/422) · Origin: [PR #390](https://github.com/Aristotelesqc/PowerTamer/pull/390)

---

<a id="journeys"></a>
## 7. User Journeys

> **In short:** PowerTamer succeeds when someone who uses a single module and someone who orchestrates the whole stack are served equally well.

### Single-module journeys

* **Persistent process manager:** Keep chosen applications on efficiency cores, performance cores, `EcoQoS`, or a priority class across restarts, without dynamic scheduler overrides or background polling.
* **Display guardian:** Put a multi-monitor setup to sleep cleanly over DDC/CI on per-screen timers, survive DisplayPort deep-sleep hot-plug issues, and see which application kept screens awake while the session was locked.
* **Native cooling studio:** Run fan curves, derived sensors, and quiet/performance cooling profiles in a native, low-footprint application without a .NET runtime or conflicting background services.
* **Transparent tuning workbench *(exploratory)*:** Run measurements, benchmarks, or stability suites with a repeatable method, compare trade-offs on a Pareto frontier, and keep an honest record of what was tested.

### Cross-domain journeys

* **Scheduled availability with real sleep:** Hold keep-awake during chosen daytime hours, then release PowerTamer's request outside the schedule so Windows can enter ordinary sleep overnight if nothing else prevents it, while Wake-on-LAN remains possible ([#76](https://github.com/Aristotelesqc/PowerTamer/issues/76)).
* **Temporary maximum performance *(candidate)*:** Ask explicitly for peak validated performance for an urgent render, game, or benchmark — temporarily accepting heat, noise, and high wattage — then return cleanly to the everyday baseline. It stays subordinate to safety gates and documented precedence ([#427](https://github.com/Aristotelesqc/PowerTamer/issues/427)).

### End-to-end walkthrough: an overnight build

* **What the user chose:** Keep-awake on so the machine stays available; DDC/CI display-off on lock or absence; an OpenRGB dark profile when displays turn off; a `Drowsy` CPU profile plus a quiet fan profile bound to `Drowsy`; and Process Lasso left in charge of per-process rules.
* **Departure & sustained work:** The user starts a long build and locks the session. The core moves from `Active` to `Away`. Because sustained compute is running, **compute availability wins over idle frugality**: full CPU performance and normal cooling stay, while opted-in monitors turn off and the dark lighting profile loads. Process Lasso owns process rules, so PowerTamer yields that domain.
* **Completion & idle:** When the build finishes and load settles, the core steps down to `Drowsy`: low-load CPU settings and the quiet cooling profile apply, and the machine stays reachable for remote connections or new work.
* **Return:** In the morning, local input restores `Active`, lifts `Drowsy` restrictions, wakes owned monitors, and restores the base lighting profile.
* **Where the user sees why:** **Home** shows the current tier; the **decision & wake timeline** shows each transition with its cause and verified outcome (or what would have applied, in observation mode); **Who controls what / Why?** shows that PowerTamer managed the power scheme, displays, cooling, and lighting while yielding process rules to Process Lasso.

**Experience aspiration:** Once configured, PowerTamer fades into the background — quiet and frugal when the machine is waiting, immediately responsive when work starts, and completely transparent whenever you ask what it did and why.

---

<a id="vision-map"></a>
## 8. At-a-Glance Vision Map

| Area | Real Problem Solved | Coexistence / Safety Rule | Maturity | Key Anchors |
| :--- | :--- | :--- | :--- | :--- |
| **Core, UI, Tray & IPC** | Zero-bloat resident control with clean exit-on-close UI | Never runs elevated; SID-DACL pipe; zero periodic wake-ups budget in quiet `Active` | `In place` / `Decided` | ADR 0001, 0002, 0006, 0013, 0023 |
| **Privileged Helper** | Safe hardware writes without an elevated core | Protected Program Files binary, closed typed commands, self-verifying | `Decided / Planned` | ADR 0007 · [#24](https://github.com/Aristotelesqc/PowerTamer/issues/24) |
| **Keep-Awake & Schedules** | Stay reachable in S0 on a timetable without forgetting | Detects PowerToys Awake, Process Lasso, Caffeine; readable power-request reason | `In place` / `Planned` | [#76](https://github.com/Aristotelesqc/PowerTamer/issues/76) |
| **Tiers, Profiles & UPS** | Automatic quiet `Drowsy`, Busy-Idle, streaming, UPS survival | Deterministic precedence; remote input never wakes physical screens | `Decided / Planned` | ADR 0004, 0014 · [#13](https://github.com/Aristotelesqc/PowerTamer/issues/13), [#59](https://github.com/Aristotelesqc/PowerTamer/issues/59), [#75](https://github.com/Aristotelesqc/PowerTamer/issues/75), [#414](https://github.com/Aristotelesqc/PowerTamer/issues/414), [#427](https://github.com/Aristotelesqc/PowerTamer/issues/427) |
| **Reboot Continuity & App Relaunch** | Stay reachable & bring remote coding tools back after 3 AM reboots | ARSO reporting; boot and pre-login guards need ADRs; one allowlisted relaunch, no watchdog | `Planned` / `Exploratory` | ADR 0004, 0007 · [#413](https://github.com/Aristotelesqc/PowerTamer/issues/413), [#65](https://github.com/Aristotelesqc/PowerTamer/issues/65) |
| **Displays & Multi-Monitor** | Stop DisplayPort loops, lower refresh rate, protect USB hubs | Never calls `GetCapabilitiesStringLength` (`0x139`); durable crash markers; exact recovery | `In place` / `Planned` / `Exploratory` | ADR 0005, 0011, 0012, 0019, 0030, 0031 · [#26](https://github.com/Aristotelesqc/PowerTamer/issues/26), [#80](https://github.com/Aristotelesqc/PowerTamer/issues/80), [#294](https://github.com/Aristotelesqc/PowerTamer/issues/294), [#424](https://github.com/Aristotelesqc/PowerTamer/issues/424) |
| **Processor & Process Rules** | Granular CPU caps, persistent rules, anti-cheat-safe containment | Dedicated power scheme (stops on external switch); CPU Sets default; live Process Lasso interop | `Decided / Planned` | ADR 0008, 0016 · [#20](https://github.com/Aristotelesqc/PowerTamer/issues/20), [#40](https://github.com/Aristotelesqc/PowerTamer/issues/40), [#68](https://github.com/Aristotelesqc/PowerTamer/issues/68), [#425](https://github.com/Aristotelesqc/PowerTamer/issues/425) |
| **Graphics** | Vendor-neutral visibility + quiet bounded GPU power limits | Standard DXGI/PDH baseline; vendor limits through helper | `Planned` | ADR 0037 · [#23](https://github.com/Aristotelesqc/PowerTamer/issues/23), [#25](https://github.com/Aristotelesqc/PowerTamer/issues/25), [#174](https://github.com/Aristotelesqc/PowerTamer/issues/174), [#400](https://github.com/Aristotelesqc/PowerTamer/issues/400) |
| **Cooling & Sensors** | Quiet thermal curves + shared sensors without WinRing0 | Fan Control interop OR USB HID / opt-in PawnIO; firmware auto fail-safe | `Decided / Planned` | ADR 0015 · [#119](https://github.com/Aristotelesqc/PowerTamer/issues/119), [#125](https://github.com/Aristotelesqc/PowerTamer/issues/125) |
| **Lighting** | Dark rooms in `Drowsy` without 3 AM LED flashes | OpenRGB loopback only today; night-safety record on by default; Dynamic Lighting still open | `Decided / Planned` | ADR 0032 · [#70](https://github.com/Aristotelesqc/PowerTamer/issues/70), [#308](https://github.com/Aristotelesqc/PowerTamer/issues/308), [#309](https://github.com/Aristotelesqc/PowerTamer/issues/309) |
| **Observability, Alerts & Mobile** | Trust, diagnostics, timelines, and opt-in mobile alerts | Local by default; `would-apply` preview; opt-in Android push | `Planned` | [#135](https://github.com/Aristotelesqc/PowerTamer/issues/135), [#136](https://github.com/Aristotelesqc/PowerTamer/issues/136), [#175](https://github.com/Aristotelesqc/PowerTamer/issues/175), [#176](https://github.com/Aristotelesqc/PowerTamer/issues/176), [#418](https://github.com/Aristotelesqc/PowerTamer/issues/418), [#419](https://github.com/Aristotelesqc/PowerTamer/issues/419), [#420](https://github.com/Aristotelesqc/PowerTamer/issues/420) |
| **CLI, Extensions & Local MCP** | Scriptability and clean extensibility without core bloat | Thin contract client; out-of-process hooks; scoped read/propose default | `Decided` / `Exploratory` | ADR 0035 · [#340](https://github.com/Aristotelesqc/PowerTamer/issues/340), [#395](https://github.com/Aristotelesqc/PowerTamer/issues/395), [#423](https://github.com/Aristotelesqc/PowerTamer/issues/423) |
| **Efficiency Lab & Qualification** | Empirical Pareto sweet spots + disciplined stability evidence | Strictly isolated from daily runtime; consent gates & provenance | `Exploratory` | [#43](https://github.com/Aristotelesqc/PowerTamer/issues/43), [#41](https://github.com/Aristotelesqc/PowerTamer/issues/41), [#42](https://github.com/Aristotelesqc/PowerTamer/issues/42), [#152](https://github.com/Aristotelesqc/PowerTamer/issues/152), [#408](https://github.com/Aristotelesqc/PowerTamer/issues/408), [#422](https://github.com/Aristotelesqc/PowerTamer/issues/422) |

---

<a id="non-goals"></a>
## 9. Explicit Non-Goals (and the Extension Escape Hatch)

> **In short:** Saying "no" cleanly is how PowerTamer stays fast, deterministic, and trustworthy. For integrations we intentionally leave out of core, our answer is a solid CLI (`pwrtmr`) and a future out-of-process extension boundary — not core bloat.
>
> **Why this exists:** Many Windows utilities decline when they turn into kitchen-sink suites full of flaky integrations. Clear non-goals protect both engineering focus and user trust.

PowerTamer deliberately refuses to become any of the following:

* **No Smart Home / Home Automation integrations:** No built-in Home Assistant, MQTT, Zigbee, or room-sensor bridges. Users who want those links can bridge them externally via `pwrtmr.exe` or future out-of-process extensions.
* **Not an RGB effects studio:** PowerTamer orchestrates existing lighting profiles; it never builds per-LED zone, color, or animation editors.
* **No Windows scheduler replacement:** PowerTamer guides Windows with CPU Sets, priorities, and power settings — no dynamic priority demotion (ProBalance), forced working-set trimming (SmartTrim), process watchdog or kill engines, or custom scheduling.
* **No mandatory always-on bloat service, WinRing0, or unsigned kernel drivers:** Hardware access stays strictly within documented user-mode APIs, USB HID, Fan Control interop, or explicitly opt-in signed PawnIO; no arbitrary MSR writes or firmware/security bypasses.
* **No silent takeovers:** PowerTamer never overrides another tool without telling you or asking first.
* **No exploratory features in the real interface:** Real mode ships only verified, integrated functionality; experiments stay in isolated mock profiles until promoted.
* **No cloud accounts, telemetry, or embedded LLM runtime:** Daily automation is local, offline-capable, and deterministic.
* **No dishonest engineering claims:** S0 `Drowsy` is *not* true S3/S0ix sleep, summed component sensors are not wall watts, and empirical stability testing provides documented evidence under tested loads — never a false promise of "100% stability."

---

<a id="open-questions"></a>
## 10. Open Vision Questions

> **In short:** These are the strategic questions still genuinely open — deliberately separated from the decisions already settled in [`DECISIONS.md`](adr/DECISIONS.md).
>
> **Why this exists:** Naming unresolved design boundaries explicitly keeps future ADRs honest and prevents scope creep before trade-offs are properly weighed.

1. **Pre-login guard boundary (`#415`, `#416`):** How far should the opt-in pre-login continuity layer go beyond ARSO and a one-shot `At Startup` task? What minimal scope would justify an event-driven session-0 guard, and what security criteria (code signing `#57`, auditability, antivirus impact) would ever justify touching `WinSta0\Winlogon` for pre-login DDC/CI?
2. **Post-reboot app relaunch (`#417`):** What is the cleanest user contract for the one allowlisted relaunch after an unattended reboot — how to tell it from an ordinary sign-in, which delay to offer, how to handle a locked session, with zero credential storage and no watchdog?
3. **Out-of-process extension boundary (`#423`):** Should extensibility stay purely CLI + event-hook scripts (`pwrtmr`), or evolve into a formally versioned out-of-process extension manifest with declared read/write capabilities?
4. **Local MCP authority (`#395`):** If a local `stdio` MCP server ships, should it remain strictly `read + would-apply proposal`, or also support time-bounded, user-approved operational leases (e.g., temporary keep-awake or profile switch)?
5. **Android companion push transport (`#176`):** What delivery architecture best preserves PowerTamer's *local-first, no-account* promise (e.g., direct LAN, user-hosted relay such as ntfy/UnifiedPush, or an explicitly opt-in minimal relay)?
6. **Hardware qualification automation (`#408`):** Where is the exact boundary between Tier A (*Safe Power Pareto Lab*, potentially close to core tooling) and Tier B (*Silicon Stability Harness*, likely a separate opt-in companion workflow), and how should evidence invalidation and optional AI/statistical search be governed?
7. **Windows Dynamic Lighting (`#309`):** Should PowerTamer add a second lighting backend for LampArray devices, or only show the Windows setting and ask the user to pick one controller?
8. **Temporary maximum performance (`#427`):** Where does an explicit maximum-performance request sit in the control precedence, and how does it interact with schedules, streaming leases, external owners, and safety gates?
