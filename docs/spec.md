# PowerTamer: first design notes

Status: draft, 2026-11-27. Based on [the market research](research/2026-11-27-market-research.md)
and on the [PA278QV guard prototype](../prototypes/pa278qv-guard/).

## Principles

1. **Start from Windows settings.** Read timeouts and plan values from the active power plan at the
   moment they matter; never hardcode a duration. PowerTamer adds tiers on top through its own
   scheme, a copy of the user's active plan in which it writes only the settings its enabled
   modules own; every other setting stays the user's
   ([ADR 0016](adr/0016-persistent-mutations.md), section 7).
2. **One owner per setting.** Before touching a setting, check whether another tool owns it
   (Process Lasso first). If it does, leave it alone and say so in the UI.
3. **Reachable at every tier.** PowerTamer never puts the PC into S3, S0ix, hibernation or Away
   Mode itself, and no tier relies on them: network, remote sessions and running processes keep
   working. Staying awake against Windows' own idle sleep is the job of keep-awake (#12), which is
   optional; explicit sleep and hibernation by the user are never blocked
   ([ADR 0004](adr/0004-tier-state-machine.md), section 9).
4. **No admin for the core.** Keep-awake, tiers, DDC/CI and plan switching run as the user.
   Anything that needs elevation lives in an optional module.
5. **Lightweight native exe.** Rust. No service unless a module needs one.
6. **Event-driven by default; bounded adaptive sampling only where no event exists**
   ([ADR 0004](adr/0004-tier-state-machine.md)). React to Windows notifications for every signal
   that emits one, and use one-shot deadlines for idle time. Where Windows emits no notification
   (chiefly compute load), a sampler is permitted only with a documented purpose, an interval bound
   derived from its response requirement, a measured overhead within budget, and an automatic stop
   as soon as nothing needs it (for example, load sampling stops whenever the user is `Active` or
   the tier engine is off).
7. **Detect, never assume the machine.** Topology, devices, vendors and capabilities are read at
   runtime. Hardware named in this document comes from the reference PC and is an example or a
   measurement, never a default. [ADR 0011](adr/0011-monitor-capabilities.md) (accepted, not yet
   implemented) specifies replacing the v0.1 model table with locally learned monitor behaviour.
8. **Patch what Windows already does, more granular and better.** Where Windows already has a
   control for something PowerTamer does, PowerTamer builds on it and makes it finer-grained,
   persistent across restarts, or safer. Such controls include power requests, display timeouts,
   power plans, Task Manager's per-process priority, affinity and efficiency mode, and the
   startup app list. A proposal names the Windows control it builds on, the improvement it adds,
   and how its change is restored.
   - PowerTamer does not replace a Windows subsystem with its own engine: no custom scheduler,
     no working-set trimming, no dynamic per-process priority engine, and no synthetic input to
     fake activity.
   - Where Windows has no control, as with per-monitor DDC/CI and vendor GPU or
     CPU tuning, the module says so in its own ADR. That ADR also names the interface it uses and
     how its changes are restored.
   - Documented APIs come first. Using an undocumented API, or undocumented behaviour of a
     documented one (such as VCP `0xD6` through `SetVCPFeature`), needs an ADR. The ADR states
     why no documented path suffices, the risk, and the fallback when Windows or the hardware
     refuses.
   - Every change is owned and journaled (#36). PowerTamer shows it, restores it where that is
     still possible, and reports what it could not restore. It is also visible in Windows' own
     tools wherever Windows exposes that setting.
9. **Everything is optional.** PowerTamer is a power-user tool. Within its scope (principle 8
   and the non-goals), the user decides what runs.
   - Every module, automatic behaviour, notification and indicator can be turned on or off on
     its own. This includes the tray icon and any widget. The only parts that cannot be removed
     are the core process, the on-demand main window, and one way to open the interface and to
     quit: with the tray icon hidden, starting PowerTamer again opens the main window, and the
     main window can quit the core. An option the machine or its prerequisites cannot support
     is shown as unavailable, not as a switch that does nothing.
   - Defaults are conservative. Anything that needs admin rights, writes to hardware (including
     DDC/CI monitor power), takes over from another tool or adds a permanent UI surface stays off
     until the user turns it on. PowerTamer suggests a feature when it detects a use for it, such
     as monitor power control when it discovers a DDC/CI monitor.
   - Turning a feature off stops its work and its sampling (principle 6), and restores what it
     changed (#36). A proposal states its default, the switch that controls it, and what turning
     it off stops and restores.
   - PowerTamer's own guardrails can be overridden after an explicit warning. This covers hazardous
     priorities, hardware limits, and rules on Windows system processes that are not
     OS-protected. Such an override lasts for the session by default, and a safe start skips all
     rules, so a mistake cannot lock the user out. Limits that Windows enforces, such as protected
     processes, and single-owner coexistence (principle 2) cannot be overridden.
   - Safety, recovery and security mechanisms are not features, so they always stay on:
     - the ownership journal, restore-on-exit and crash recovery (#36);
     - the elevated helper's caller and input checks (#47);
     - the local channel's security (#15) and the settings window's CSP (ADR 0001);
     - single-owner checks (principle 2);
     - fail-safe fallbacks, such as stale or missing tier evidence resolving toward normal
       performance.

## Architecture

Two executables; only the first one runs all the time. It also has optional elevated roles.

| Executable | Runs | Role |
|---|---|---|
| `powertamer` (core) | Always, as the user | State, rules, tiers, keep-awake, DDC/CI, plan switching. Owns the `Shell_NotifyIcon` tray icon and draws its context menu with Windows.UI.Composition in a short-lived Win32 window; falls back to the GDI renderer and then to the classic Windows menu ([ADR 0024](adr/0024-tray-menu-composition.md), composition not implemented yet, #206) |
| `powertamer-ui` | Only while the main window is open | Tauri 2 + WebView2, Svelte 5, plain CSS ([ADR 0001](adr/0001-ui-stack.md)). Holds no logic: its Rust side is the only client of the core's named pipe and exposes Tauri commands and a telemetry channel to the page. Closing the window ends the process; it has no tray icon of its own. A development-only mock may run beside the real core in a conformance profile (integrated features, verified against the shared fixtures) or an exploratory profile (unpromoted experiments in a local-only adapter), never in `stable` ([ADR 0018](adr/0018-isolated-mock-instance.md), [ADR 0022](adr/0022-mock-profiles.md)) |
| `powertamer` (elevated roles) | On demand, optional | Admin-only actions for any module that needs them (writing plan values for the CPU module, GPU limits, fan handback). The same executable, installed as a protected copy under Program Files and started in a fixed writer or fan-recovery role by on-demand scheduled tasks with highest privileges: UAC at enrollment and for protected updates, none for ordinary starts. Security model in [ADR 0007](adr/0007-elevated-helper.md) (#47) |

In v0.1.0, the tray menu shows a status line and offers keep-awake, the log folder, start with
Windows, and quit; [ADR 0019](adr/0019-monitor-loss-at-return.md) drops “Turn monitors back on”.
The core reads the Windows app theme, accent, high-contrast settings and per-monitor menu metrics
on opening. The menu supports mouse, keyboard and UI Automation. The core continues to process
events while the menu is open.

Rules for the UI process:
- Local content only, no remote pages, strict CSP: a web view that can reach a process able to
  change power settings must load nothing but its own files.
- Its cost (WebView2 processes, roughly 100–200 MB) only exists while the window is open.
- Keeping the UI behind the pipe means its technology can change without touching the core.
- Look and feel of Windows 11 Settings: Mica, native title bar, system accent, Segoe UI
  Variable, high-contrast support. The theme follows Windows by default; General offers a
  `theme` setting (Auto, Light, Dark) that forces the whole window, including title bar and Mica. Details and rejected options in ADR 0001.

## Tiers

| Tier | Meaning | Entered when | Intent (selects profiles/overlays from #59) |
|---|---|---|---|
| Active | Local presence (or baseline held under a control state) | Probable local input or console unlock (without a live remote-stream lease); normal-performance baseline is also held when policy is paused, disabled, or yielded to another active unlocked local session (`Passive / Yielded`, without implying positive local presence) | Normal operation; user's Active profile/baseline, no transient restrictions |
| Away | Unattended, normal compute | Console lock, console disconnect/RDP connect, live remote-stream lease (or passive virtual-only display mode, post-#13), or local idle time reaching Windows' timeout (with no OS display-required / presentation inhibitor and no other active unlocked local session); or from Drowsy on sustained load, RDP connect, apply failure, PDH failure/unready, or stale/missing evidence; or manual debug override | Normal compute; unattended display policy (for example DDC monitors off on their timeouts when OS evidence permits; held during manual override, yielded during any live remote-stream lease), keep-awake held if enabled |
| Drowsy | Unattended, low load | Continuous low compute load while Away for the dwell period, with no active RDP session, no live remote-stream lease, no other active unlocked local session, healthy PDH and fresh evidence; or manual debug override | Transient, reversible low-load restrictions (CPU drowsy profile; optional GPU limits #23 only when enabled, supported and relevant load is known) on top of Away; display policy held during manual override and yielded during any live lease; persistent per-process rules and validated hardware baselines untouched; keep-awake still held |

Physical presence, display state, compute activity, remote sessions and policy are independent
inputs; observed context, effective tier/control mode (`Pause`, `Disabled`, `Passive / Yielded`,
`Remote-stream lease`, `Manual override`), resolved desired settings (#59) and verified applied
settings (#45) remain separately observable. Pausing the tiers restores transient tier overlays and
stops tier sampling while leaving independent modules (such as optional keep-awake #12) under their
own switches: only keep-awake's own switch, quitting the core, or the end of a keep-awake schedule window (#76,
once implemented) releases keep-awake, and PowerTamer
never prevents explicit user sleep or hibernation (keep-awake blocks idle sleep only). Input origin is
classified (`probable_local`, `identified_remote_or_injected`, `unknown_origin`): identified
remote/injected input never wakes to Active; under a live stream lease, `unknown_origin` (`dwTime`
only) advances are suppressed; outside a lease, the `GetLastInputInfo` fallback cannot guarantee
distinction from `SendInput` and resolves fail-safe to baseline Active without asserting positive
presence. Timeout-based Away entry respects OS display-required and presentation inhibitors, and
remote connect alone does not imply an empty local console. Interactive RDP holds Away until
disconnect (v1); generic in-memory remote-stream leases — bound by host process handle with no timer,
or unbound with a bounded renewable lifetime — (and optional post-#13 passive virtual-only display
detection) hold Away with full compute, inhibit Drowsy, and yield display policy (#45) for any live
lease; `probable_local` input or a manual action moves to Active and stays Active until the last
live lease ends, when PowerTamer reconciles cleanly. Sustained load (including SSH or background
agents) moves Drowsy back to Away without powering physical monitors. Entry is slow, exit is fast,
leaving Drowsy removes only transient restrictions, and stale, missing or failed evidence resolves
toward normal performance. A manual debug override holds across local input (30-minute TTL) and
holds display policy, while never bypassing reachability, ownership yields (#45), live-lease display
yield, apply-failure fallback, or Pause/Disabled/Release/Quit. The full transition contract,
adaptive observation rules, budgets, sleep coexistence and manual debug override are defined in
[ADR 0004](adr/0004-tier-state-machine.md).

## Modules

### Keep-awake
`PowerCreateRequest` + `PowerSetRequest(PowerRequestSystemRequired)` with a reason string, rather
than `SetThreadExecutionState`, so `powercfg /requests` shows why the PC stays up.

### Monitors
- Use the Windows monitor device-interface identity for per-monitor settings. Two identical monitors
  are configured separately. Until the mode slice (#464) ships, protective Off on `dev` requires an
  unambiguous instance match, opt-in and an eligible model quirk under [ADR 0005](adr/0005-mutation-journal.md#1-ownership-confidence-pre-write-checks-and-yield).
  [ADR 0039](adr/0039-per-instance-monitor-management.md) removes the model table before the first
  release: each monitor, bound to its identity and connection, has one choice (Leave to Windows by
  default, Standby, Hard off); unattended Hard off needs a learned wake Yes or a forced mode; a
  forced mode persists and never lifts the guards listed in ADR 0039 §3. A clean install leaves
  every monitor to Windows, and no build migrates a previous protection.
  When the exact instance is missing, owned recovery follows
  [ADR 0012](adr/0012-connector-scoped-monitor-recovery.md) (restore only, scoped to the original
  connector). Once the replacement of [ADR 0011](adr/0011-monitor-capabilities.md) ships, EDID,
  connection and transport help attribute local evidence. Under those rules, a model match cannot
  authorize a new management write.
- Power over DDC/CI with VCP `0xD6` (1 = on, 4 = standby, 5 = off); retry, and don't filter on
  `DISPLAY_DEVICE_ACTIVE` (a monitor turned off over DDC must still be found to turn it back on).
- Under [ADR 0019](adr/0019-monitor-loss-at-return.md), an owned monitor confirmed still missing
  after bounded restore attempts at return gets a tray error badge, a status line naming it, and
  one balloon per incident per core session asking the user to press its power button. Exact
  reappearance on an available, active display path after a recorded disappearance can durably
  retire that Off lineage as `resolved_by_active_path` without a DDC write or fabricated numeric
  VCP read-back, clearing its alert. Early return suppresses the alert. `restore_unverified`
  stays visible in status and diagnostics without raising a standalone warning badge.
- Never read a monitor's DDC/CI capability string (`GetCapabilitiesStringLength`,
  `CapabilitiesRequestAndCapabilitiesReply`, or high-level calls such as `GetMonitorCapabilities`),
  even on explicit user request ([ADR 0031 §1](adr/0031-monitor-facts-and-vcp-probes.md#1-the-ban-on-the-capabilities-request-stays-and-also-covers-a-users-request)).
  On some monitors, reading a malformed string can trigger a Windows kernel bug that crashes the
  system, and nothing in user mode (worker thread, timeout, panic handler) can contain a kernel
  crash. See
  [Microsoft's PowerToys Power Display documentation](https://learn.microsoft.com/en-us/windows/powertoys/power-display).
  Until #464 ships, the model quirks table guides power control; afterwards only per-instance
  evidence, the user's choice and a forced mode do (ADR 0039). Read VCP `0xD6` to check the monitor's
  reported power state, and under [ADR 0031](adr/0031-monitor-facts-and-vcp-probes.md) publish
  non-DDC Windows monitor facts and allow read-only per-code VCP probes for listed codes under
  separate `probe_consent` and qualification/crash-marker guards (writes of new VCP codes remain
  out of scope until `#296` is separately decided).
- Events, no polling: `WTSRegisterSessionNotification` (lock/unlock) and
  `RegisterPowerSettingNotification(GUID_CONSOLE_DISPLAY_STATE)` (displays off/on). One exception,
  once #536 ships: the 60-second check of the setting below, only while it holds back an Off.
- Once #464 ships, the pre-timeout Off at lock, where the user enabled it for a monitor, is sent even
  when an application asks to keep the displays on or a presentation runs. A per-monitor setting
  (#536), off by default and offered only once a test on Windows passes, holds back that Off while a
  display request is seen or the state is unknown; it does not cover presentations. The Off sent when
  Windows reports its displays off does not check either again; every other new Off still yields to
  both ([ADR 0045](adr/0045-display-requests-at-lock.md#decision)).
- Waking at the lock screen is a per-monitor option, not a global behaviour: for example when a
  Windows Hello webcam is plugged into the monitor's USB hub, which has no power while the monitor
  is off over DDC. If nobody unlocks, turn it off again before the lock-screen timeout.
- ADR 0011 and ADR 0039 (accepted, not yet implemented, #459) call for discovering advertised
  DDC/CI capabilities and transport at runtime and keeping observations and consent separate. The
  design detects loops when outputs go dark, including after display reconfiguration. To protect
  users during the gap before Windows turns all displays off, the pre-timeout Off needs a verified
  per-monitor wake path, or the user's explicit choice to enable it without one (ADR 0039 §4).
- Every power change is an owned, journaled mutation ([ADR 0005](adr/0005-mutation-journal.md),
  #36). DDC writes never block the message loop. ADR 0011 specifies that learned evidence must
  never gate authorized recovery.

### CPU drowsy profile
Candidate settings: `PERFBOOSTMODE`, `PERFEPP`, `CPMINCORES`, `PROCTHROTTLEMAX`, and on hybrid
CPUs only `HETEROPOLICY`, `SCHEDPOLICY` / `SHORTSCHEDPOLICY`. Which ones apply is detected from the
CPU; symmetric Intel and AMD CPUs are supported. Preferred over a hard frequency cap, because cores
still wake on demand. Each setting is a hypothesis to measure (energy to completion, resume
latency), not an assumed gain.

Open points:
- Drowsy values go into the PowerTamer scheme, a copy of the user's plan
  ([ADR 0016](adr/0016-persistent-mutations.md), section 7): only the CPU values PowerTamer owns
  change (#21). Switching between existing plans works without admin; which writes need admin is
  measured, not assumed.
- `PowerSetActiveOverlayScheme` only applies when the base plan is Balanced. On a High Performance
  base, the overlay route does not exist.

### GPU module (optional, admin)
- NVIDIA first: read power and P-state through NVML (no admin needed). Other GPUs show an explicit
  "unsupported" state until a backend exists.
- Lowering the refresh rate in Away/Drowsy can let the GPU leave P0 with several monitors on. It is
  vendor-independent (`SetDisplayConfig`, no elevation).
- Writing limits goes through the elevated helper, and only if measurements (#37) show a real gain.
- Measured on the reference PC: with all displays off, an RTX 3080 Ti already idles at P8, about
  9.4 W. The module matters mostly for "idle with the screens on", less at night.

### Lighting (OpenRGB, optional)
Loads whole user-chosen OpenRGB profiles through the local SDK server, for example a night
profile while Windows has the displays off, and the user's base profile when they wake. Off by
default; only the console session drives it, and a night restart, update or crash never turns
the lights on. Rules, defaults and settings: [ADR 0032](adr/0032-openrgb-lighting-rules.md).

## Coexistence with Process Lasso

Process Lasso can switch the active power plan through IdleSaver, Performance Mode, per-app and
load-dependent power profiles, and has per-process anti-sleep rules. Two tools switching the plan
will fight.

- Detect Lasso's active policies from its actual, current configuration (the documented INI and
  its location, governor and service mode, registry policies where relevant), not only from
  `ProcessGovernor.exe` (#22). Its selective JSON rule export is for deliberate migration (#40),
  not for detection: a saved export may be stale or incomplete.
- If Lasso manages plans, or the state is uncertain, PowerTamer does not activate its scheme and
  says so; the user can change Lasso's settings. A switch away from the PowerTamer scheme, by
  Lasso or another tool, disables power management until the PowerTamer scheme is selected
  again ([ADR 0016](adr/0016-persistent-mutations.md), section 7).
- Any external change of the active plan, from Lasso or another tool, is reconciled through the
  ownership journal (#36).
- Coexistence remains the default. PowerTamer yields shared settings when Lasso owns them or
  ownership is uncertain.
  [ADR 0008](adr/0008-process-rules.md#7-process-lasso-coexistence-and-migration) (accepted, not yet
  implemented) defines opt-in migration for supported process rules and reversible handback (#40).

## Non-goals

- Real sleep, hibernation, Away Mode.
- A kernel driver for power telemetry. CPU package power may not be readable without one; if EMI
  counters are absent, show estimates or nothing.
- Recreating Process Lasso's dynamic engines (ProBalance, SmartTrim, IdleSaver), its watchdog or a
  custom scheduler.

## Research claims still to check

- That VCP `0xD6 = 5` can leave some ASUS ProArt monitors unable to wake (weak source; our own
  PA278QV test woke fine).
- That the EIZO CS2740 also hot-plug loops (never seen on the reference PC).
- Version numbers and release dates quoted in the research.
