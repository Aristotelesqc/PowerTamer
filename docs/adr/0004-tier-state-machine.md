# ADR 0004: Tier state machine and adaptive observation

- Status: proposed
- Date: 2026-11-30
- Supersedes: Principle 6 of [docs/spec.md](../spec.md)
- Issues: #44 (this ADR), #13 (implementation), #11 (parent); coordinates with #12, #14, #45, #46,
  #59, #63

## Context

PowerTamer keeps a Windows 11 PC reachable at all times (no S3, S0ix or Away Mode) while cutting
idle power when nobody is at the desk. A single "idle" flag cannot distinguish two different
unattended situations:

- a remote user, SSH session, or background agent is running real compute work (the PC needs full
  compute performance, and physical monitors should stay off);
- the PC is genuinely quiet (transient low-load CPU and optional GPU restrictions can apply without
  hurting responsiveness).

Original Principle 6 ("no fixed-interval polling") also leaves a gap: Windows emits notifications
for session lock, display power, user presence and AC/DC changes, but emits no notification for CPU
load. Detecting sustained load on even a single logical core while unattended therefore requires
bounded, measured, adaptive observation that stops completely whenever nothing needs it.

## Decision

### 1. Tier contract and separation of concerns

Context detection, profile resolution and hardware application remain separate layers:

1. **Context detection (this ADR):** observes independent system inputs and computes the current
   `Tier` plus a language-neutral cause code ([ADR 0003](0003-interface-language.md)).
2. **Profile resolution (#59):** maps the active tier (and any active profile selection) to a
   resolved diff of typed module settings.
3. **Journaled application (#45 / #36):** each module applies only the settings it owns and is
   authorized to write.

| Tier | Meaning | May change (intent) | May not change (intent) |
|---|---|---|---|
| `Active` | Local presence at the console | Apply the user's Active profile/baseline (by default, the active Windows plan as-is); hold keep-awake if enabled | Impose transient CPU/GPU throttling or force displays off |
| `Away` | Unattended, normal compute | Apply the Away profile/overlay: unattended display policy (for example per-monitor DDC/CI timeouts and quirks, or optional refresh-rate reduction while displays are on); hold keep-awake if enabled | Throttle CPU or GPU compute below normal performance; enter S3, S0ix or Away Mode; power physical monitors on in response to remote work or compute load |
| `Drowsy` | Unattended, low load | Apply the Drowsy profile/overlay on top of Away: transient, reversible low-load restrictions (for example CPU drowsy profile settings, optional GPU limits if enabled and supported); keep Away display policy and keep-awake | Enter S3, S0ix or Away Mode; break network or remote reachability; alter persistent per-process rules or validated hardware baselines (such as voltage curves, #59); disable safety mechanisms |

Modules own the concrete mechanisms; tiers only select profiles or overlays from #59. Leaving
`Drowsy` removes only transient tier-layer restrictions.

### 2. Independent inputs

Five independent input domains feed the state machine, plus supporting system power context. Every
input has its own Windows source, event model and fail-safe staleness rule.

| Input | Sub-signal | Windows source | Event-driven? | Staleness / failure rule |
|---|---|---|---|---|
| **Physical presence** | Session lock / unlock | `WM_WTSSESSION_CHANGE` (`WTS_SESSION_LOCK`, `WTS_SESSION_UNLOCK`) via `WTSRegisterSessionNotification`; startup query via `WTSQuerySessionInformationW(..., WTSSessionInfoEx, ...)` | Yes | Invalidated on suspend/resume or API error; unknown resolves to **unlocked / present** (`Active`) |
| **Physical presence** | OS user presence | `WM_POWERBROADCAST` (`PBT_POWERSETTINGCHANGE`, `GUID_SESSION_USER_PRESENCE`) via `RegisterPowerSettingNotification` (`Present`, `Absent`, `Inactive`) | Yes (delivers initial value) | Invalidated on suspend/resume or registration error; unknown resolves to **present** |
| **Physical presence** | Local idle duration | `GetLastInputInfo` + `GetTickCount` (wrapping 32-bit unsigned delta) | No — **one-shot deadline** scheduled from remaining time | On API error or across suspend/resume, treat idle duration as `0` (`Active`) |
| **Physical presence** | Fast local-input wake while unattended | `RegisterRawInputDevices` (`RIDEV_INPUTSINK`, keyboard `0x01/0x06` + mouse `0x01/0x02`) delivering `WM_INPUT`, armed **only** in `Away`/`Drowsy` on an unlocked local console and unregistered immediately on exit to `Active` | Yes (when armed) | If registration fails, log a warning and fall back to `GUID_SESSION_USER_PRESENCE`, `GUID_CONSOLE_DISPLAY_STATE` and `GetLastInputInfo` checks during unattended sampling |
| **Display state** | Console display power | `WM_POWERBROADCAST` (`GUID_CONSOLE_DISPLAY_STATE`: `Off`, `On`, `Dimmed`) | Yes (delivers initial value) | Invalidated on suspend/resume or error; unknown resolves to **On** (conservative for display/GPU actions). Display state never forces `Active` or `Away` on its own; `On` on an unlocked console triggers a fresh `GetLastInputInfo` check |
| **Compute activity** | Per-logical-processor and aggregate CPU load | Adaptive sampler (Section 5) producing `max_core_util` and `total_util` over the sample window; runs **only** while unattended | No — **adaptive sampling** (stopped in `Active`) | Sample stale after `2 × current_sample_interval + 2 s` (**proposed, owner to confirm**), or invalid on suspend/resume, clock jump or error. Stale/missing resolves to **busy** (`Away`, normal compute) |
| **Remote sessions** | Interactive remote (RDP) | `WM_WTSSESSION_CHANGE` (`WTS_REMOTE_CONNECT`, `WTS_REMOTE_DISCONNECT`, `WTS_CONSOLE_CONNECT`, `WTS_CONSOLE_DISCONNECT`, `WTS_SESSION_LOGON`, `WTS_SESSION_LOGOFF`); startup/reconciliation query via `WTSEnumerateSessionsW` + `WTSQuerySessionInformationW` (`WTSClientProtocolType`, `WTSConnectState`) | Yes (enumeration only at startup, session change and resume) | Unknown/failed query resolves to **remote session possibly active**: inhibits `Drowsy`, holds `Away` when unattended, never wakes physical monitors |
| **Remote sessions** | SSH and non-interactive remote work (OpenSSH, WinRM, WSL, background agents) | Covered by **Compute activity** (no socket/process polling) | No (via load sampler) | Inherits compute activity staleness rule (stale/missing resolves to `Away`) |
| **Policy** | Enabled/disabled, pause, manual debug override | Core config and runtime commands from tray (#14) or settings window (#46) | Yes (timed pause/override expiry uses one-shot deadline) | Pause and manual override are in-memory only and never persisted; invalid config falls back to conservative defaults |
| **Power context** *(supporting)* | Active power scheme, AC/DC source, suspend/resume | `GUID_ACDC_POWER_SOURCE`, `PBT_APMPOWERSTATUSCHANGE`, `GUID_POWERSCHEME_PERSONALITY`, `PBT_APMSUSPEND`, `PBT_APMRESUMESUSPEND`, `PBT_APMRESUMEAUTOMATIC`; on-demand reads via `PowerGetActiveScheme` + `PowerReadACValueIndex` / `PowerReadDCValueIndex` (`GUID_VIDEO_SUBGROUP`, `GUID_VIDEO_POWERDOWN_TIMEOUT`) | Yes (events) + on-demand read at deadline | Unreadable timeout treated as `"never"` (`0`): no automatic idle-time entry into `Away` |

#### Remote session rules (RDP and SSH)

- **RDP input is never local presence.** When the core's session is connected remotely
  (`WTS_REMOTE_CONNECT`, `WTSClientProtocolType != 0`), `GetLastInputInfo` advances for remote mouse
  and keyboard input. Because the session is marked non-console, that input does not transition to
  `Active` and never wakes physical monitors; raw input wake is disarmed while remote.
- **Interactive RDP holds `Away`.** While any interactive remote session is connected
  (`WTS_REMOTE_CONNECT` until `WTS_REMOTE_DISCONNECT`), `Drowsy` is inhibited and an existing
  `Drowsy` tier promotes immediately to `Away` (full compute, physical monitors unchanged). Once
  disconnected, compute activity governs `Away <-> Drowsy`.
- **SSH and non-interactive remote work.** An open idle shell does not inhibit `Drowsy`. As soon as
  remote work runs (even a single busy logical core), compute activity promotes `Drowsy -> Away`
  within the detection budget without powering physical monitors.

### 3. Transitions

Entry is slow (asymmetric thresholds and dwell time); exit is fast. Stale or missing evidence
resolves toward normal performance (`Active` if presence is uncertain, `Away` if unattended load or
remote state is uncertain).

| From | To | Condition | Dwell | Cause code |
|---|---|---|---|---|
| `Active` | `Away` | Console session locked (`WTS_SESSION_LOCK`) | `0 s` | `session_locked` |
| `Active` | `Away` | Console disconnected or switched to remote (`WTS_CONSOLE_DISCONNECT` / `WTS_REMOTE_CONNECT`) | `0 s` | `console_disconnected` / `remote_session_connected` |
| `Active` | `Away` | Local idle time >= effective Away idle threshold (unlocked console, threshold > 0) | Effective idle threshold (one-shot deadline) | `idle_timeout` |
| `Away` | `Drowsy` | Automatic tiers enabled, not paused, no manual override, no active RDP session, fresh load samples continuously satisfy `max_core_util <= drowsy_enter_core_pct` AND `total_util <= drowsy_enter_total_pct` | `drowsy_dwell` | `low_load_dwell` |
| `Drowsy` | `Away` | `max_core_util >= drowsy_exit_core_pct` OR `total_util >= drowsy_exit_total_pct` for `load_exit_confirm` consecutive samples | `load_exit_confirm` (`1 s` after trigger sample) | `sustained_load` |
| `Drowsy` | `Away` | Interactive remote session connects (`WTS_REMOTE_CONNECT`) | `0 s` | `remote_session_connected` |
| `Drowsy` | `Away` | Load sample stale/unreadable or remote-session state unreadable | `0 s` | `stale_evidence` |
| `Away` or `Drowsy` | `Active` | Local input on unlocked console (`WM_INPUT` or `UserPresence::Present` + advancing `GetLastInputInfo`) | `0 s` | `local_input` |
| `Away` or `Drowsy` | `Active` | Console session unlocked (`WTS_SESSION_UNLOCK` on local console) | `0 s` | `session_unlocked` |
| `Away` or `Drowsy` | `Active` | Console reconnected while unlocked (`WTS_CONSOLE_CONNECT`) | `0 s` | `console_connected` |
| `Away` or `Drowsy` | `Active` | Policy paused, tier engine disabled, or core shutting down | `0 s` | `policy_paused` / `policy_disabled` / `core_shutdown` |
| Any | `Away` | Manual debug override forces `Away` | `0 s` | `manual_override_away` |
| Any | `Drowsy` | Manual debug override forces `Drowsy` | `0 s` | `manual_override_drowsy` |
| `Away` or `Drowsy` | Re-evaluated (`Active` or `Away`) | Manual debug override released or expired | `0 s` | `manual_override_released` / `manual_override_expired` |

Automatic transitions never jump directly from `Active` to `Drowsy`; only the manual debug override
can do so.

#### Edge cases

- **Startup:** No manual override or pause is persisted. The core queries WTS lock/remote state,
  `GetLastInputInfo`, active power scheme, AC/DC source and initial power notifications. If
  unlocked at the console with idle time below the threshold (or if any query fails), it starts in
  `Active`; if already locked or remote/disconnected, it starts in `Away`. It never starts directly
  in `Drowsy` (`startup_initial`).
- **Suspend and resume:**
  - On `PBT_APMSUSPEND`: stop the load sampler, disarm raw input, cancel pending deadlines, mark
    observations stale, and clear any active manual override (no slow hardware writes inside the
    suspend handler).
  - On `PBT_APMRESUMEAUTOMATIC` (unattended wake): discard all pre-sleep CPU counters and
    timestamps, re-read power scheme and timeouts, and resolve to `Away` (`resume_automatic`) if
    locked or absent, starting a fresh `drowsy_dwell`.
  - On `PBT_APMRESUMESUSPEND` (user wake): discard pre-sleep baselines, clamp post-resume idle time
    to `min(GetLastInputInfo_delta, time_since_resume)`, and resolve to `Active` (`resume_user`) if
    unlocked on console or `Away` (`resume_locked`) if locked.
- **Idle timeout set to "never" (`0`):** When Windows' `GUID_VIDEO_POWERDOWN_TIMEOUT` is `0` and
  the user has not set a PowerTamer Away idle override, no idle-time deadline is armed (never
  hardcode a hidden timeout, Principle 1). `Active -> Away` still triggers on lock or console
  disconnect, and the status contract (#46) exposes code `away_idle_timeout_never`.
- **Power plan and AC/DC changes:** Re-read `PowerGetActiveScheme` and the active AC or DC
  `GUID_VIDEO_POWERDOWN_TIMEOUT` immediately on `GUID_ACDC_POWER_SOURCE`, `PBT_APMPOWERSTATUSCHANGE`
  and `GUID_POWERSCHEME_PERSONALITY` (and on every idle-deadline wakeup). If a shorter timeout is
  already exceeded by current idle time, clamp the rescheduled deadline to a minimum grace floor
  (`acdc_grace_sec`) so unplugging does not snap immediately to `Away`.
- **Races between events:**
  - The state machine is pure, single-threaded and driven by a monotonic clock inside the core
    event loop.
  - Presence beats idle/load: if local input or unlock arrives in the same tick as an `idle_timeout`
    or `low_load_dwell` deadline, `Active` wins.
  - Lock-key race (`Win+L`): trailing `WM_INPUT` key-up events arriving after `WTS_SESSION_LOCK`
    are ignored because local-input wake applies only when the console session is unlocked.
  - Out-of-order WTS events (`WTS_CONSOLE_DISCONNECT` vs `WTS_REMOTE_CONNECT`): tracked as
    independent flags (`console_attached`, `remote_connected`, `session_locked`), so arrival order
    does not change the resulting tier.
  - Stale timers and samples carry a monotonic generation counter incremented on every tier change
    and resume; callbacks with an older generation are dropped.

### 4. Timing values and thresholds

Windows' own display timeout (`GUID_VIDEO_POWERDOWN_TIMEOUT` for the active power scheme and active
AC/DC source) is read at the moment it matters and is never hardcoded. Every threshold added by
PowerTamer is a user setting with a validated range.

Every numerical value below is **proposed, owner to confirm**.

| Parameter | Proposed default | User setting? | Validated range | Notes |
|---|---|---|---|---|
| `away_idle_override_sec` | `None` (follow Windows display timeout) | Yes | `None`, or `60 s – 7200 s` | Optional override when Windows timeout is `"never"` (`0`) or differs from desired Away delay |
| `acdc_grace_sec` | `15 s` | No (internal safety floor) | `5 s – 60 s` | Minimum remaining deadline after an AC/DC or plan switch shortens the timeout |
| `drowsy_dwell_sec` | `120 s` | Yes | `30 s – 3600 s` | Continuous low-load dwell required for `Away -> Drowsy` |
| `drowsy_enter_core_pct` | `25%` | Yes | `5% – 50%` | Max single logical core utilization to qualify as low load |
| `drowsy_enter_total_pct` | `10%` | Yes | `2% – 40%` | Aggregate CPU utilization to qualify as low load |
| `drowsy_exit_core_pct` | `50%` | Yes | `20% – 95%` (must be `>= drowsy_enter_core_pct + 10%`) | Single logical core utilization that triggers fast exit `Drowsy -> Away` |
| `drowsy_exit_total_pct` | `20%` | Yes | `5% – 80%` (must be `>= drowsy_enter_total_pct + 5%`) | Aggregate CPU utilization that triggers fast exit `Drowsy -> Away` |
| `load_exit_confirm_samples` | `2` (initial trigger + 1 confirmation at `1 s`) | Yes (exposed as confirmation seconds `1 s – 10 s`) | `1 – 5` samples (`1 s – 10 s`) | Rejects sub-second OS blips while keeping worst-case detection `<= 5 s` |
| `drowsy_sample_interval_sec` | `2 s` | Derived from latency budget | `1 s – 5 s` | Steady-state sampler cadence in `Drowsy`; escalates to `1 s` on threshold crossing |
| `away_sample_interval_sec` | `5 s` (backs off to `10 s` while busy) | Derived from dwell window | `2 s – 15 s` | Steady-state sampler cadence in `Away` |
| `load_sample_stale_sec` | `2 × current_interval + 2 s` | Derived | `6 s` (`Drowsy`), `12 s` (`Away`), `22 s` (`Away` busy) | Missing/failing samples past this bound fail-safe to `Away` |
| `manual_override_ttl_sec` | `1800 s` (`30 min`) | Yes | `300 s – 14400 s` | Safety auto-expiry for debug overrides |

### 5. Principle 6, superseded: adaptive observation

Principle 6 of `docs/spec.md` is superseded by the following rule:

> **Event-driven by default; bounded adaptive sampling only where no event exists.** React to
> Windows notifications for every signal that emits one, and use one-shot deadlines for idle time.
> Where Windows emits no notification (chiefly compute load), a sampler is permitted only if it has
> a documented purpose, an interval bound derived from its response requirement, a measured overhead
> within budget, and an automatic stop as soon as nothing needs it (for example, load sampling stops
> whenever the user is `Active` or the tier engine is off).

#### Core compute-load sampler contract

- **Purpose:** Measure per-logical-processor (`max_core_util`) and aggregate (`total_util`) CPU
  utilization to detect low load (`Away -> Drowsy`) and single-core or aggregate workload resumption
  (`Drowsy -> Away`), including SSH and non-interactive remote work.
- **Bound derived from response requirement:** With `drowsy_exit_core_pct = 50%`, steady-state
  `T_drowsy = 2 s` and confirmation `T_confirm = 1 s`, a single logical core running at `>= 60%`
  starting at the worst phase offset misses at most one sample (`1.66 s`), triggers on the next
  (`+2.0 s`), and confirms `1.0 s` later (`4.66 s <= 5.0 s`). In `Away`, `5 s` cadence is sufficient
  for a `120 s` dwell and backs off to `10 s` while load is already above exit thresholds.
- **Measured overhead:** Must stay within Section 6's budgets; measured on Windows 11 in #13.
- **Stop condition:** Stopped immediately (`0` wake-ups) when in `Active`, when the tier engine is
  disabled or paused, while an interactive RDP session holds `Away`, while a manual override is
  active, during `Suspend`, or on shutdown.

#### Candidate Windows APIs for load sampling

| API | Scope | Cost class | Admin? | Role and caveats |
|---|---|---|---|---|
| `NtQuerySystemInformation(SystemProcessorPerformanceInformation)` (`ntdll.dll`) | Per logical processor (single processor group, `<= 64` logical CPUs) | **Very low** (single syscall, microseconds, pre-allocated buffer) | No | Documented on Microsoft Learn with a stability caveat; `KernelTime` includes `IdleTime` (`busy = (ΔKernel - ΔIdle) + ΔUser`). Proposed primary for `<= 64` logical CPUs. |
| `NtQuerySystemInformation(SystemProcessorPerformanceInformationEx)` (`0x8D`, `ntdll.dll`) | Per logical processor across all processor groups (`> 64` logical CPUs) | **Very low** | No | **Claim to verify:** absent from public `winternl.h`; do not use until verified on Windows 11. |
| PDH: `PdhOpenQueryW` + `PdhAddEnglishCounterW` (`\Processor Information(*,*)\% Processor Time`) + `PdhCollectQueryData` + `PdhGetFormattedCounterArrayW` (`pdh.dll`) | Per logical processor across all processor groups | **Low-to-medium** (higher per-call CPU and counter-registry memory than `ntdll`) | No | Fully documented Win32 API (Principle 8). Proposed multi-group path and documented fallback; **claim to verify:** exact overhead at `2 s` cadence in #13. If well within budget, PDH alone may replace `ntdll`. |
| `GetSystemTimes` (`kernel32.dll`) | Aggregate system-wide only | **Very low** | No | Documented Win32 API, but cannot detect a single busy logical core on high-core-count CPUs (e.g., `1 / 32 = 3.1%`). Diagnostic cross-check / last-resort fallback only. |
| WMI (`Win32_PerfRawData_PerfOS_Processor`) | Per logical processor | **High** (COM + `WmiPrvSE.exe` RPC) | No | Rejected. |
| ETW kernel CPU sampling | Per thread / core | **High** | Yes | Rejected (violates Principle 4 and footprint budget). |

### 6. Footprint and latency budgets

All budgets below are **proposed, owner to confirm**.

| Metric | Proposed budget | How #13 measures it |
|---|---|---|
| Core idle wake-ups (`Active`, nothing changing) | **`0` periodic wake-ups/min** (at most 1 one-shot deadline per idle-timeout period; `0` if timeout is `"never"`) | 10-minute quiet run in `Active`; count loop/timer wake-ups in `core.log` and cross-check with `wpr` / ETW trace |
| Core idle CPU (`Active`, nothing changing) | **`< 0.01%` average CPU** (`< 5 ms` CPU time per 10 min excluding external OS broadcasts) | `GetProcessTimes` (kernel + user delta) over a 10-minute quiet `Active` run |
| Core idle wake-ups (unattended sampler active) | **`<= 30`/min** in `Drowsy` (`2 s`), **`<= 12`/min** in `Away` (`5 s`), **`<= 6`/min** in `Away` busy back-off (`10 s`) | 10-minute runs in each steady tier; verify sampler counts in `core.log` and ETW trace |
| Core idle CPU (unattended sampler active) | **`< 0.1%` of one logical core** averaged over 10 min (`< 1 ms` CPU per sample at `2 s`) | `GetProcessTimes` delta over 10-minute `Drowsy` run; benchmark both `NtQuerySystemInformation` and PDH |
| Single busy logical core detection latency (`Drowsy -> Away`) | **`<= 5 s`** (p99 from workload start to `tier_changed` emission) | Virtual-clock phase-sweep tests in CI, plus `>= 20` real Windows 11 trials pinning a single-thread busy worker (`SetThreadAffinityMask`) at randomized offsets and comparing start `GetSystemTimePreciseAsFileTime` against `core.log` `tier_changed` `ts` |
| Exit latency to `Active` (state-machine decision) | **`<= 50 ms`** (p99 from `WM_INPUT`, `WTS_SESSION_UNLOCK`, or `UserPresence::Present` to `tier_changed` emission) | Virtual-clock tests (`0 ms`), plus Windows 11 timestamp delta between input/unlock receipt and `tier_changed` emission in `core.log` |
| End-to-end Active restore *(informational, module-dependent)* | **`<= 250 ms`** for OS power-plan restore (excludes physical DDC/CI monitor wake-up hardware latency) | Measured once profile application (#59) and journal (#36) connect |

### 7. Manual tier override (debugging)

- **Forced targets:** `Away` or `Drowsy`, triggered from the tray menu (#14) or the settings window
  (#46), plus an explicit **Release** action. (`Active` does not need a force target because Pause
  already holds normal performance.)
- **Interaction with local input and remote sessions:** Because this override exists for live
  debugging at the console (for example inspecting CPU/GPU telemetry while forcing `Drowsy`),
  ordinary local input and remote-session connect/disconnect events do **not** cancel the override
  while it is active. Underlying inputs continue to be tracked in the background so releasing the
  override immediately resolves to the true tier.
- **Guardrails:**
  - Never persisted across restarts (startup always begins with no override).
  - Cleared automatically on `PBT_APMSUSPEND` / resume.
  - Subject to a one-shot safety auto-expiry (`manual_override_ttl_sec`, proposed `30 min`, owner to
    confirm) so a forgotten debug override cannot stay active indefinitely.
  - Transition safety invariants (Section 8) still apply under an override.
- **Logging and visibility:** Every activation, release and expiry is logged in `core.log` with its
  cause code (`manual_override_away`, `manual_override_drowsy`, `manual_override_released`,
  `manual_override_expired`) and origin (`tray` or `ui`).
- **Tray icon (#63, #14):** The tray glyph **does not change** for any tier or for the debug
  override. The tray tooltip names the current tier in words and states when it is forced (via
  localized message keys per ADR 0003); the settings window shows the forced state and a Release
  control.

### 8. Safety and requirements on ADR 0005

- **Transition safety is independent of user profiles:** Reachability at every tier (Principle 3),
  fast exit to `Active`, fast promotion `Drowsy -> Away` on load or RDP, fail-safe fallback on
  stale/missing evidence, and immediate Pause/Release/Quit are core invariants. Every profile bound
  to a tier (#59) is validated against them before activation (for example, a Drowsy profile cannot
  trigger sleep, disable networking, mutate validated hardware baselines, or alter persistent
  per-process rules; an Away profile cannot apply transient compute throttling).
- **Transient-only rollback when leaving `Drowsy`:** Exiting `Drowsy` removes only transient
  tier-layer restrictions. Persistent per-process rules and validated hardware baselines remain
  unchanged across all tier transitions.
- **What this ADR needs from ADR 0005's mutation journal (#45)** *(without designing #45 here)*:
  1. **Policy-layer tagging:** distinguish `tier_policy` (transient) mutations from
     `hardware_baseline` and `per_process_policy` mutations so leaving `Drowsy` restores only
     transient tier mutations.
  2. **Ownership and yield reporting:** report when a module yields a machine-wide resource (for
     example Process Lasso owns the active power plan, or multiple interactive sessions are active
     per #45) without blocking or corrupting the tier state machine.
  3. **Partial-failure rollback:** if applying a `Drowsy` overlay fails partially, roll back or
     report the failure so the tier engine falls back to `Away` (normal performance) with a logged
     error code rather than remaining half-throttled.
  4. **Startup reconciliation first:** run crash recovery for orphaned transient tier mutations
     before the tier engine applies any initial overlay.
  5. **Non-blocking exit path:** restoration triggered by leaving `Drowsy` or `Away` must never
     block the core message loop (for example while a DDC/CI monitor wakes).

## Rejected

- **Fixed-interval polling:** Causes continuous wake-ups and CPU overhead while the user is `Active`
  and nothing changes.
- **S3 sleep, S0ix Modern Standby, or Windows Away Mode (`ES_AWAYMODE_REQUIRED`):** Forbidden by
  Principle 3; breaks reachability, remote sessions and running workloads.
- **Presence from a camera or human-presence radar:** Privacy-invasive, hardware-dependent
  (violates Principle 7), and keeps camera/USB hardware powered.
- **One combined "idle" signal:** Cannot separate unattended remote/background compute (`Away`) from
  truly quiet unattended time (`Drowsy`), and risks either throttling remote work or waking physical
  monitors on remote load.
- **Global low-level hooks (`SetWindowsHookEx` with `WH_KEYBOARD_LL` / `WH_MOUSE_LL`):** Intercepts
  every input event during active use/gaming, risks silent Windows hook removal on timeout, and
  triggers antivirus heuristics. Unattended-only `RegisterRawInputDevices(RIDEV_INPUTSINK)` avoids
  these costs.
- **Holding `Away` whenever an SSH connection is open:** An idle SSH shell left open overnight would
  permanently block `Drowsy`; detecting compute load handles SSH, WinRM, WSL and background agents
  uniformly without admin rights or socket polling.
- **Aggregate CPU only (`GetSystemTimes`):** On high-core-count CPUs, a single busy logical core is
  only a few percent of total CPU and is buried under aggregate noise.
- **WMI or kernel ETW for load sampling:** WMI adds heavy COM/RPC overhead (`WmiPrvSE.exe`); kernel
  ETW requires elevation (Principle 4) and high event volume.

## Consequences

- `docs/spec.md` Principle 6 and the "Tiers" section are updated to match this decision.
- #13 implements the tier engine as a pure, virtual-clock state machine with exhaustive deterministic
  tests before wiring Win32 adapters and measuring real Windows 11 budgets.
- #46 (section contracts) exposes the tier state, cause codes, forced-override state, and
  `away_idle_timeout_never` notice as language-neutral codes (ADR 0003).
- #45 (ADR 0005) and #59 (profile engine) build against the layer-tagging, yield, and validation
  boundaries stated in Section 8.

## Claims to verify (at implementation in #13)

- **`RegisterRawInputDevices` (`RIDEV_INPUTSINK`) under UIPI and lock transitions:** Verify whether
  `WM_INPUT` reaches a non-elevated hidden top-level window when an elevated window holds focus on
  an unlocked desktop, and confirm fallback behaviour if blocked.
- **Non-elevated WTS cross-session visibility:** Verify whether
  `WTSRegisterSessionNotification(..., NOTIFY_FOR_ALL_SESSIONS)` and
  `WTSEnumerateSessionsW` / `WTSQuerySessionInformationW` (`WTSClientProtocolType`,
  `WTSConnectState`, `WTSSessionInfoEx`) succeed from a standard non-elevated user process on
  Windows 11, and confirm `WTSSessionInfoEx` `SessionFlags` (`WTS_SESSIONSTATE_LOCK` vs
  `WTS_SESSIONSTATE_UNLOCK`) has no flag inversion on Windows 11.
- **Power-scheme and display-timeout change notifications:** Verify whether
  `RegisterPowerSettingNotification` delivers `GUID_VIDEO_POWERDOWN_TIMEOUT` changes and whether
  switching between two custom power plans sharing the same `GUID_POWERSCHEME_PERSONALITY` emits any
  notification (if not, document that out-of-band same-personality plan edits apply at the next
  one-shot deadline or power event).
- **`NtQuerySystemInformation(SystemProcessorPerformanceInformationEx)` (`0x8D`):** Verify struct
  layout, buffer sizing and non-elevated availability on Windows 11 multi-group systems (`> 64`
  logical CPUs), or rely exclusively on PDH for multi-group topologies.
- **PDH overhead and counter semantics:** Measure `PdhCollectQueryData` on
  `\Processor Information(*,*)\% Processor Time` vs `% Processor Utility` at `2 s` cadence on
  Windows 11 (CPU time, allocations, hybrid P+E core behaviour) and compare against
  `NtQuerySystemInformation(SystemProcessorPerformanceInformation)`.
- **`GUID_SESSION_USER_PRESENCE` when display timeout is `"never"` (`0`):** Verify whether Windows
  still emits `Inactive`/`Absent` transitions when `GUID_VIDEO_POWERDOWN_TIMEOUT == 0`.
- **Timer coalescing (`SetWaitableTimerEx`):** Verify whether a small tolerable delay (for example
  `250 ms` at `2 s` cadence, `1000 ms` at `5 s` / `10 s`) reduces system wake-ups without pushing
  single-core detection latency over `5 s`.

## Open questions (for the owner)

1. **Proposed defaults and budgets:** Confirm or adjust the proposed numbers in Sections 4 and 6
   (`drowsy_dwell = 120 s`, `25% / 10%` enter, `50% / 20%` exit, `1 s` confirmation, `2 s / 5 s / 10 s`
   adaptive intervals, `<= 5 s` single-core detection, `<= 50 ms` Active decision exit, idle CPU and
   wake-up budgets).
2. **Manual override vs local input:** Confirm that the debug override holds across local input
   (with a `30 min` auto-expiry and clear on suspend/restart) so you can inspect telemetry while
   forced, rather than cancelling immediately on local input (or after a short arming grace).
3. **Idle connected RDP session:** Confirm that any connected interactive RDP session holds `Away`
   until disconnect, rather than allowing `Drowsy` if the RDP session itself is idle with low load.
4. **PDH vs `NtQuerySystemInformation`:** If #13 benchmarks show PDH fits comfortably within the
   `< 0.1%` single-core CPU budget, should we use PDH exclusively (strictest Principle 8 adherence)
   instead of `ntdll.dll`?
5. **Future GPU compute signal:** Should a future GPU module (#37) be allowed to feed a "GPU busy"
   compute-activity hint into the tier state machine (for low-CPU/high-GPU workloads), or keep tier
   compute detection CPU-only?
