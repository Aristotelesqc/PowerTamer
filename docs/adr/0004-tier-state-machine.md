# ADR 0004: Tier state machine and adaptive observation

- Status: proposed
- Date: 2026-11-30
- Supersedes: Principle 6 of [docs/spec.md](../spec.md)
- Issues: #44 (this ADR), #13 (implementation), #11 (parent); coordinates with #12, #14, #23, #25, #37, #45, #46, #59, #60, #63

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

1. **Context detection (this ADR):** observes independent system inputs, computes the **detected
   context** and **effective policy state** (`Tier` plus control state), and emits a
   language-neutral cause code ([ADR 0003](0003-interface-language.md)).
2. **Profile resolution (#59):** maps the effective tier (and any active profile selection) to a
   resolved diff of typed module settings.
3. **Journaled application (#45 / #36):** each module applies only the settings it owns and is
   authorized to write.

**Detected context is separate from effective policy state.** Control states (`Pause`, `Disabled`,
`Shutdown`, `Manual override`, and `Passive / Yielded` when another active unlocked local session
holds the console) govern what PowerTamer applies, and are **never** evidence of local physical
presence. Holding normal performance (`Active` baseline) under `Pause`, `Disabled` or
`Passive / Yielded` does not mean a user is physically at the console.

Module behaviour per non-automatic control state:

- **`Disabled`:** stops tier sampling and idle/dwell deadlines, and restores transient tier overlays
  to baseline; independent non-tier modules (such as keep-awake #12) remain governed by their own
  switches (Principle 9).
- **`Paused`:** cancels any active manual override immediately, stops tier sampling and deadlines,
  and restores transient tier overlays to baseline; independent non-tier modules keep their own
  switches unless a separate global-pause scope is added in #14/#46.
- **`Passive / Yielded`:** entered when another active unlocked local session holds the console;
  stops tier sampling and touches neither physical monitors nor machine-wide CPU/GPU settings (#45).
  Session-scoped features (tray, local channel, keep-awake) keep working in this session.
- **`Shutdown`:** cancels any manual override immediately, stops all sampling and timers, and
  restores transient tier overlays through the mutation journal (#45).

| Tier | Meaning | May change (intent) | May not change (intent) |
|---|---|---|---|
| `Active` | Local presence at the console (or baseline held under a control state) | Apply the user's Active profile/baseline (by default, the active Windows plan as-is); hold keep-awake if enabled | Impose transient CPU/GPU throttling or force displays off |
| `Away` | Unattended, normal compute | Apply the Away profile/overlay: unattended display policy (for example per-monitor DDC/CI timeouts and quirks when OS evidence permits, or optional refresh-rate reduction while displays are on; held during manual override); hold keep-awake if enabled | Throttle CPU or GPU compute below normal performance; enter S3, S0ix or Away Mode; power physical monitors on in response to remote work or compute load |
| `Drowsy` | Unattended, low load | Apply the Drowsy profile/overlay on top of Away: transient, reversible low-load restrictions (for example CPU drowsy profile settings; optional GPU limits #23 only when enabled, supported and relevant load is known); keep Away display policy (held during manual override) and keep-awake | Enter S3, S0ix or Away Mode; break network or remote reachability; apply GPU-affecting restrictions while relevant load is unknown; alter persistent per-process rules or validated hardware baselines (such as voltage curves, #59); disable safety mechanisms |

Modules own the concrete mechanisms; tiers only select profiles or overlays from #59. Leaving
`Drowsy` removes only transient tier-layer restrictions.

### 2. Independent inputs

Independent input domains feed the state machine, plus supporting system power context. Every input
has its own Windows source, event model and fail-safe staleness rule.

| Input | Sub-signal | Windows source | Event-driven? | Staleness / failure rule |
|---|---|---|---|---|
| **Physical presence** | Session lock / unlock | `WM_WTSSESSION_CHANGE` (`WTS_SESSION_LOCK`, `WTS_SESSION_UNLOCK`) via `WTSRegisterSessionNotification(..., NOTIFY_FOR_THIS_SESSION)` (own session only); startup/resume query via `WTSQuerySessionInformationW(..., WTSSessionInfoEx, ...)`, comparing `SessionFlags` strictly with `==` | Yes | Invalidated on suspend/resume or API error; unknown resolves to **unlocked / present** (`Active`) |
| **Physical presence** | OS user presence | `WM_POWERBROADCAST` (`PBT_POWERSETTINGCHANGE`, `GUID_SESSION_USER_PRESENCE`) via `RegisterPowerSettingNotification` (`Present`, `Absent`, `Inactive`) | Yes (delivers initial value) | Invalidated on suspend/resume or registration error; unknown resolves to **present** |
| **Physical presence** | Local idle duration & input change | `GetLastInputInfo` (`LASTINPUTINFO.dwTime`, 32-bit wrapping tick count) + monotonic clock (`QueryPerformanceCounter` / `GetTickCount64`) | No — **one-shot deadline** from remaining time in `Active`; `dwTime` change detection while unattended | Because `dwTime` wraps after `49.7` days, detect local input while unattended strictly by `dwTime != last_seen_dwTime`, never by comparing idle duration against a threshold. On API error or across suspend/resume, treat idle duration as `0` (`Active`) |
| **Physical presence** | Fast local-input wake while unattended | `RegisterRawInputDevices` (`RIDEV_INPUTSINK`, keyboard `0x01/0x06` + mouse `0x01/0x02`) delivering `WM_INPUT`, armed **only** in `Away`/`Drowsy` on an unlocked local console and unregistered immediately on exit. Collects **no key data**; mouse ignores zero deltas and requires `>= mouse_wake_min_counts` or a click/wheel event | Yes (when armed) | If registration fails (log warning) or `WM_INPUT` is blocked (e.g. UIPI), fall back to `GUID_SESSION_USER_PRESENCE`, `GUID_CONSOLE_DISPLAY_STATE`, and **`dwTime` advancing on an unlocked local console** (checked on sampler ticks and presence/display events) |
| **Display state** | Console display power | `WM_POWERBROADCAST` (`GUID_CONSOLE_DISPLAY_STATE`: `Off`, `On`, `Dimmed`). Deliberately chosen over `GUID_SESSION_DISPLAY_STATUS` to track physical console monitors even when disconnected or over RDP | Yes (delivers initial value) | Invalidated on suspend/resume or error; unknown resolves to **On** (conservative for display/GPU actions). Never forces `Active` or `Away` on its own; `On` on an unlocked console triggers a `dwTime` check |
| **Display state** | Away inhibitors (display-required / presentation / fullscreen) | On-demand check at idle deadline: `CallNtPowerInformation(SystemExecutionState, ...)` (`ES_DISPLAY_REQUIRED`) and `SHQueryUserNotificationState` (`QUNS_RUNNING_D3D_FULL_SCREEN`, `QUNS_PRESENTATION_MODE`) *(claims to verify)* | No — checked at idle deadline (zero polling in `Active`) | On API error, treat as **inhibited** (do not enter timeout-based `Away`). While inhibited, re-check on `GUID_CONSOLE_DISPLAY_STATE` / `GUID_SESSION_USER_PRESENCE` events or next deadline. In default mode (`away_idle_override_sec == None`), DDC/CI monitor-off also requires Windows' own evidence (`GUID_CONSOLE_DISPLAY_STATE != On` or `GUID_SESSION_USER_PRESENCE != Present`) |
| **Compute activity** | Per-logical-processor & aggregate CPU load; optional `aux_compute_busy` | Adaptive PDH sampler (Section 5, `\Processor Information(*,*)\% Processor Time` only), producing clamped `[0%, 100%]` per-core utilization, `max_core_util`, `total_util`, and `busy_core_equivalents = Σ core_util_i`; runs **only** while unattended. Optional `aux_compute_busy` extension point for future modules (e.g. GPU compute in #23/#25; **not implemented in #13**) | No — **adaptive sampling** (stopped in `Active` and control states) | Sample stale after `2 × current_sample_interval + 2 s` (**provisional**), or invalid on suspend/resume, anomalous monotonic delta (`dt <= 0` or `dt > stale_bound`), counter regression, or PDH error. Stale/missing/failed PDH or stale/true `aux_compute_busy` resolves to **busy** (`Away`, no `Drowsy`, explicit error logged, degraded state shown in #46). While relevant load is unknown, GPU-affecting restrictions are inhibited |
| **Remote and other local sessions** | Interactive RDP & Fast User Switching | Own-session `WM_WTSSESSION_CHANGE` (`WTS_REMOTE_CONNECT`, `WTS_REMOTE_DISCONNECT`, `WTS_CONSOLE_CONNECT`, `WTS_CONSOLE_DISCONNECT`, `WTS_SESSION_LOGON`, `WTS_SESSION_LOGOFF`); startup, session-change and resume inspection via `WTSGetActiveConsoleSessionId()`, `WTSEnumerateSessionsW` and `WTSQuerySessionInformationW` (`WTSClientProtocolType`, `WTSConnectState`, `WTSSessionInfoEx` compared with `==`) | Yes (enumeration only at startup, session change and resume) | Unknown/failed cross-session query resolves fail-safe to **normal performance and no machine-wide restriction** (no `Drowsy`, yields machine-wide writes per #45, never wakes physical monitors) |
| **Remote sessions** | SSH and non-interactive remote work (OpenSSH, WinRM, WSL, background agents) | Covered by **Compute activity** (no socket/process polling) | No (via load sampler) | Inherits compute activity staleness rule (stale/missing resolves to `Away`) |
| **Policy** | Enabled/disabled, pause, manual debug override | Core config and runtime commands from tray (#14) or settings window (#46) | Yes (timed expiry uses one-shot deadline) | Control states only (never evidence of physical presence). Pause and manual override are in-memory only and never persisted; invalid config falls back to conservative defaults |
| **Power context** *(supporting)* | Active power scheme, AC/DC/`PoHot` source, suspend/resume | `RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE)` (`PBT_APMSUSPEND`, `PBT_APMRESUMESUSPEND`, `PBT_APMRESUMEAUTOMATIC`); `RegisterPowerSettingNotification` for `GUID_ACTIVE_POWERSCHEME`, `GUID_ACDC_POWER_SOURCE` (`PoAc`, `PoDc`, `PoHot` mapped to DC), `PBT_APMPOWERSTATUSCHANGE`; on-demand reads via `PowerGetActiveScheme` + `PowerReadACValueIndex` / `PowerReadDCValueIndex` (`GUID_VIDEO_SUBGROUP`, `GUID_VIDEO_POWERDOWN_TIMEOUT`) | Yes (events) + on-demand reconciliation | Unreadable timeout treated as `"never"` (`0`): no automatic idle-time entry into `Away` |

#### Remote and multi-session rules

- **Own-session subscription only:** The core subscribes with `NOTIFY_FOR_THIS_SESSION` and makes no
  global cross-session claim until non-elevated WTS inspection is verified in #13.
- **Fast User Switching and other local sessions:** On `WTS_CONSOLE_DISCONNECT`,
  `WTS_REMOTE_CONNECT`, startup, and resume, the core inspects `WTSGetActiveConsoleSessionId()` and
  that session's state. If another active unlocked local session holds the console, `Away` and
  `Drowsy` are inhibited and this core instance enters **`Passive / Yielded`** (touching neither
  physical monitors nor CPU/GPU settings). If activity or state in another session is unknown, fail
  safe to normal performance and no machine-wide restrictions (#45).
- **Remote connect alone does not prove an empty local console:** Local console attachment and the
  active console session state are evaluated independently rather than assuming `WTS_REMOTE_CONNECT`
  leaves the local console empty.
- **RDP input is never local presence:** When this session is connected remotely
  (`WTS_REMOTE_CONNECT`, `WTSClientProtocolType != 0`), `GetLastInputInfo` advances for remote mouse
  and keyboard input. Because the session is non-console, that input does not transition to
  `Active` and never wakes physical monitors; raw-input wake is disarmed while remote.
- **Interactive RDP holds `Away` (v1):** While a connected interactive RDP session is active (and no
  other active unlocked local session holds the console), `Drowsy` is inhibited and an existing
  `Drowsy` promotes immediately to `Away` until `WTS_REMOTE_DISCONNECT`. An optional setting to allow
  `Drowsy` during idle RDP may come after v1.
- **SSH and non-interactive remote work:** An open idle shell does not inhibit `Drowsy`. Real
  compute load (including a single migrating thread) promotes `Drowsy -> Away` without powering
  physical monitors.

### 3. Transitions

**Control precedence:** `Shutdown > Disabled > Pause > Manual override > Automatic`. Ownership
yields (#45) apply at every level, including Manual override. Within Automatic mode, another active
unlocked local session yields to `Passive / Yielded`.

Entry is slow (asymmetric thresholds and dwell time); exit is fast. Stale or missing evidence
resolves toward normal performance (`Active` or `Passive / Yielded` if presence or other-session
state is uncertain, `Away` if unattended load or remote state is uncertain).

| From | To | Condition | Dwell | Cause code |
|---|---|---|---|---|
| `Active` | `Away` | Console session locked (`WTS_SESSION_LOCK`), no other active unlocked local session | `0 s` | `session_locked` |
| `Active` | `Away` | Console disconnected or switched to remote (`WTS_CONSOLE_DISCONNECT` / `WTS_REMOTE_CONNECT`), no other active unlocked local session | `0 s` | `console_disconnected` / `remote_session_connected` |
| `Active` | `Away` | Local idle time >= effective Away idle threshold (unlocked console, threshold > 0, no Away inhibitor, no other active unlocked local session) | Effective idle threshold (one-shot deadline) | `idle_timeout` |
| `Away` | `Drowsy` | Automatic mode, no active RDP, no other active unlocked local session, PDH healthy, not in `apply_failed` cooldown, `aux_compute_busy != true` (and fresh if registered), and fresh CPU samples satisfy `max_core_util <= drowsy_enter_core_pct` AND `total_util <= drowsy_enter_total_pct` AND `busy_core_equivalents <= drowsy_enter_busy_cores` | `effective_drowsy_dwell` (includes anti-flapping backoff) | `low_load_dwell` |
| `Drowsy` | `Away` | `max_core_util >= drowsy_exit_core_pct` OR `total_util >= drowsy_exit_total_pct` OR `busy_core_equivalents >= drowsy_exit_busy_cores` OR `aux_compute_busy == true` for `load_exit_confirm_samples` consecutive samples | `(load_exit_confirm_samples - 1) × 1 s` (`1 s` default) | `sustained_load` |
| `Drowsy` | `Away` | Interactive remote session connects (`WTS_REMOTE_CONNECT`) | `0 s` | `remote_session_connected` |
| `Drowsy` | `Away` | Load sample stale/anomalous, PDH failed, `aux_compute_busy` stale (when registered), or remote/cross-session state unreadable | `0 s` | `stale_evidence` / `pdh_unavailable` |
| `Drowsy` | `Away` | Partial or full failure applying the `Drowsy` overlay (after rollback) | `0 s` (starts `apply_failed` cooldown) | `apply_failed` |
| `Away` or `Drowsy` | `Active` | Local input on unlocked console (`WM_INPUT` passing anti-jitter, or fallback `dwTime != last_seen_dwTime` on unlocked local console) | `0 s` | `local_input` |
| `Away` or `Drowsy` | `Active` | Console session unlocked (`WTS_SESSION_UNLOCK` on local console) | `0 s` | `session_unlocked` |
| `Away` or `Drowsy` | `Active` | Console reconnected while unlocked (`WTS_CONSOLE_CONNECT`) | `0 s` | `console_connected` |
| Any (Automatic) | `Passive / Yielded` | Another active unlocked local session holds the console | `0 s` | `other_session_active` |
| Any | Control state (`Active` baseline) | Policy paused, tier engine disabled, or core shutting down (cancels any manual override; does **not** imply local presence) | `0 s` | `policy_paused` / `policy_disabled` / `core_shutdown` |
| Any (not `Shutdown`/`Disabled`/`Paused`) | `Forced Away` | Manual debug override forces `Away` (display policy held) | `0 s` | `manual_override_away` |
| Any (not `Shutdown`/`Disabled`/`Paused`) | `Forced Drowsy` | Manual debug override forces `Drowsy` (display policy held; ownership yields and `apply_failed` fallback still enforced) | `0 s` | `manual_override_drowsy` |
| `Forced Away` or `Forced Drowsy` | Re-evaluated (`Active`, `Passive / Yielded`, or `Away`) | Manual debug override released or expired; discards stale samples, resolves conservatively (starts fresh `drowsy_dwell` if unattended) | `0 s` | `manual_override_released` / `manual_override_expired` |

Automatic transitions never jump directly from `Active` to `Drowsy`; only the manual debug override
can do so.

#### Edge cases

- **Startup:** No manual override or pause is persisted. The core queries WTS lock, remote, and
  active-console state (`SessionFlags` compared with `==`), `GetLastInputInfo`, active power scheme,
  AC/DC/`PoHot` source, Away inhibitors, and initial power notifications:
  - Another active unlocked local session -> `Passive / Yielded` (`startup_other_session`).
  - Already locked, or remote/disconnected with no other active unlocked local session -> `Away`
    (`startup_initial_away`).
  - Unlocked on console with idle time `>=` effective Away threshold and no Away inhibitor: if
    Windows already reports `GUID_CONSOLE_DISPLAY_STATE != On` or
    `GUID_SESSION_USER_PRESENCE != Present`, start in `Away` (`startup_initial_away`, fresh
    `drowsy_dwell`); otherwise (display still `On`), start in `Active` (`startup_initial_active`)
    with a one-shot `acdc_grace_sec` deadline (`15 s` provisional) that re-checks Away inhibitors
    before entering `Away`.
  - Unlocked on console with idle time `<` threshold, or if any startup query fails -> `Active`
    (`startup_initial_active`).
  - Never starts directly in `Drowsy`.
- **Suspend and resume (`RegisterSuspendResumeNotification`):**
  - Subscribed via `RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE)` so Modern
    Standby (S0ix) transitions are delivered reliably.
  - On `PBT_APMSUSPEND`: stop the load sampler, disarm raw input, cancel pending deadlines, mark
    observations stale, and clear any active manual override (no slow hardware writes inside the
    suspend handler).
  - On `PBT_APMRESUMEAUTOMATIC` (unattended wake): discard all pre-sleep CPU counters and
    timestamps, re-read power scheme and timeouts, check WTS/lock state, and wait for a short
    stabilisation window (`resume_stabilize_sec`, provisional `1 s`) before applying any `Away`
    overlay. If `PBT_APMRESUMESUSPEND` or local presence arrives during stabilisation, resolve
    directly to `Active` (`resume_user`) when unlocked on the console without an `Away -> Active`
    round trip; otherwise, resolve to `Passive / Yielded` if another local session is active, or
    `Away` (`resume_automatic`) with a fresh `drowsy_dwell`.
  - On `PBT_APMRESUMESUSPEND` (user wake): cancel any pending stabilisation, discard pre-sleep
    baselines, reset `last_seen_dwTime` / clamp post-resume idle time to
    `min(GetLastInputInfo_delta, time_since_resume)`, and resolve to `Active` (`resume_user`) if
    unlocked on console, `Passive / Yielded` if another local session is active, or `Away`
    (`resume_locked`) if locked.
- **Idle timeout set to "never" (`0`):** When Windows' `GUID_VIDEO_POWERDOWN_TIMEOUT` is `0` and
  the user has not set a PowerTamer Away idle override, no idle-time deadline is armed (never
  hardcode a hidden timeout, Principle 1). `Active -> Away` still triggers on lock or console
  disconnect (when no other local session is active), and #46 exposes `away_idle_timeout_never`.
- **Power plan, AC/DC/`PoHot` changes, and bounded reconciliation:** Subscribe to
  `GUID_ACTIVE_POWERSCHEME`, `GUID_ACDC_POWER_SOURCE` (mapping `PoHot` to DC), and
  `PBT_APMPOWERSTATUSCHANGE`. Re-read `PowerGetActiveScheme` and the active AC or DC
  `GUID_VIDEO_POWERDOWN_TIMEOUT` immediately on those notifications, on session/display/presence
  transitions, on every idle-deadline wakeup, and when the settings window queries status (#46). If
  a shorter timeout is already exceeded by current idle time, clamp the rescheduled deadline to
  `acdc_grace_sec`.
  - *Documented limitation with safe behaviour:* If Windows emits no notification for an in-place
    edit to `GUID_VIDEO_POWERDOWN_TIMEOUT` within the already-active plan while the timeout is
    `"never"` (no idle deadline armed), PowerTamer adds **no** polling in `Active`; it stays safely
    in `Active` until the next power, session, display, presence, or settings-window event
    reconciles the timeout (if #13 verifies `GUID_VIDEO_POWERDOWN_TIMEOUT` notification delivery,
    subscribe to it directly).
- **Anti-flapping backoff and apply-failure cooldown:**
  - If `Drowsy -> Away` (`sustained_load`) occurs within `drowsy_short_stay_sec` (provisional `30 s`)
    of entering `Drowsy`, increment `flap_count` and set the next dwell to
    `min(drowsy_dwell_sec × 2^flap_count, drowsy_backoff_max_sec)`. Reset `flap_count` to `0` after
    a stable stay (`>= drowsy_stable_stay_sec`, provisional `300 s`), on exit to `Active`, or across
    suspend/resume.
  - If `Drowsy -> Away` occurs due to `apply_failed`, inhibit `Drowsy` re-entry for
    `apply_fail_cooldown_sec` (provisional `300 s`, doubling on consecutive failures up to `1800 s`),
    resetting on config/ownership change or exit to `Active`.
- **Races between events:**
  - The state machine is pure, single-threaded and driven by a monotonic clock inside the core
    event loop.
  - Presence beats idle/load: if local input or unlock arrives in the same tick as an `idle_timeout`
    or `low_load_dwell` deadline, `Active` wins.
  - Lock-key race (`Win+L`): trailing `WM_INPUT` key-up events arriving after `WTS_SESSION_LOCK`
    are ignored because local-input wake applies only when the console session is unlocked.
  - Out-of-order WTS events (`WTS_CONSOLE_DISCONNECT` vs `WTS_REMOTE_CONNECT`): tracked as
    independent flags (`console_attached`, `remote_connected`, `session_locked`,
    `other_console_session_active`), so arrival order does not change the resulting tier.
  - Stale timers and samples carry a monotonic generation counter incremented on every tier change
    and resume; callbacks with an older generation are dropped.
- **Transition record structure (#60):** Every logged transition and decision record reserves fields
  for `schema_version`, strictly monotonic `seq`, UTC `ts` and monotonic timestamp,
  `correlation_id` (#46/#60), `detected_context`, `effective_state` (`from_tier`, `to_tier`, control
  state), language-neutral `cause` code (ADR 0003), optional error code (such as `pdh_unavailable`
  or `apply_failed`), and `origin` (`auto`, `tray`, or `ui`) — never raw keystrokes, secrets, or
  machine-identifying paths.

### 4. Timing values and thresholds

Windows' own display timeout (`GUID_VIDEO_POWERDOWN_TIMEOUT` for the active power scheme and active
AC/DC/`PoHot` source) is read at the moment it matters and is never hardcoded. Every threshold added
by PowerTamer is a user setting with a validated range.

Every numerical value below is a **provisional hypothesis, to be measured and validated in #13 and
#37**. `drowsy_sample_interval_sec`, `load_exit_confirm_samples`, and timer coalescing are validated
jointly: the `<= 5 s` latency budget in Section 6 applies only to default settings; custom values
compute and expose their derived worst-case detection bound.

| Parameter | Proposed default | User setting? | Validated range | Notes |
|---|---|---|---|---|
| `away_idle_override_sec` | `None` (follow Windows display timeout) | Yes | `None`, or `60 s – 7200 s` | Optional override when Windows timeout is `"never"` (`0`) or differs from desired Away delay |
| `acdc_grace_sec` | `15 s` | No (internal safety floor) | `5 s – 60 s` | Minimum remaining deadline after an AC/DC or plan switch shortens the timeout, or on unlocked-and-idle startup |
| `resume_stabilize_sec` | `1 s` | No (internal) | `0.5 s – 3 s` | Post-`PBT_APMRESUMEAUTOMATIC` stabilisation before applying an `Away` overlay |
| `mouse_wake_min_counts` | `6` counts | No (internal) | `4 – 16` counts | Anti-jitter minimum raw mouse delta for `WM_INPUT` wake (zero deltas ignored; clicks/wheel/keys wake immediately) |
| `drowsy_dwell_sec` | `120 s` | Yes | `30 s – 3600 s` | Base low-load dwell required for `Away -> Drowsy` |
| `drowsy_short_stay_sec` | `30 s` | No (internal) | `10 s – 120 s` | `Drowsy -> Away` load exit shorter than this increments `flap_count` |
| `drowsy_backoff_max_sec` | `1800 s` (`30 min`) | No (internal) | `300 s – 7200 s` (`>= drowsy_dwell_sec`) | Cap on exponential anti-flapping dwell backoff (`×2` per short stay) |
| `drowsy_stable_stay_sec` | `300 s` (`5 min`) | No (internal) | `60 s – 1800 s` | Stable `Drowsy` stay duration that resets `flap_count` |
| `apply_fail_cooldown_sec` | `300 s` (`5 min`) | No (internal) | `60 s – 1800 s` | Initial `Drowsy` inhibition after `apply_failed` (backs off up to `1800 s`) |
| `drowsy_enter_core_pct` | `25%` | Yes | `5% – 50%` | Max single logical core utilization to qualify as low load |
| `drowsy_enter_total_pct` | `10%` | Yes | `2% – 40%` | Aggregate CPU utilization to qualify as low load |
| `drowsy_enter_busy_cores` | `0.50` core-equivalents | Yes | `0.10 – 2.00` | Sum of per-logical-processor utilizations (`Σ core_util_i`) to qualify as low load |
| `drowsy_exit_core_pct` | `50%` | Yes | `20% – 95%` (must be `>= drowsy_enter_core_pct + 10%`) | Single logical core utilization that triggers fast exit `Drowsy -> Away` |
| `drowsy_exit_total_pct` | `20%` | Yes | `5% – 80%` (must be `>= drowsy_enter_total_pct + 5%`) | Aggregate CPU utilization that triggers fast exit `Drowsy -> Away` |
| `drowsy_exit_busy_cores` | `0.90` core-equivalents | Yes | `0.30 – 4.00` (must be `>= drowsy_enter_busy_cores + 0.25`) | Sum of per-core utilizations (`Σ core_util_i`); catches migrating unpinned single threads |
| `load_exit_confirm_samples` | `2` (trigger + `1` confirmation at `1 s`) | Yes (exposed as confirmation seconds `0 s – 10 s`) | `1 – 5` samples (`0 s – 10 s` delay; `1` sample = `0 s`) | Confirmation timer uses **no coalescing**; default `2` rejects sub-second blips within `<= 5 s` |
| `drowsy_sample_interval_sec` | `2 s` | Derived / advanced | `1 s – 5 s` | Steady-state cadence in `Drowsy` (coalescing `0 ms` or capped `<= 100 ms`); escalates to `1 s` confirmation on crossing |
| `away_sample_interval_sec` | `5 s` (backs off to `10 s` while busy) | Derived | `2 s – 15 s` | Steady-state cadence in `Away` (coalescing up to `1000 ms` permitted) |
| `load_sample_stale_sec` | `2 × current_interval + 2 s` | Derived | `6 s` (`Drowsy`), `12 s` (`Away`), `22 s` (`Away` busy) | Missing/anomalous samples past this bound fail-safe to `Away` |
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

- **Purpose:** Measure clamped `[0%, 100%]` per-logical-processor utilization (`max_core_util`),
  aggregate (`total_util`), and `busy_core_equivalents = Σ core_util_i` (plus the optional
  `aux_compute_busy` extension point, not implemented in #13) to detect low load (`Away -> Drowsy`)
  and single-core, migrating-thread or aggregate workload resumption (`Drowsy -> Away`), including
  SSH and non-interactive remote work.
- **Counter choice (`% Processor Time`, never `% Processor Utility`):** Load detection uses
  `\Processor Information(*,*)\% Processor Time` and **never** `% Processor Utility`. Because
  `% Processor Utility` normalizes by base clock frequency, a saturated single-core workload under a
  throttled `Drowsy` clock reads far below `50%` and can fail to exit `Drowsy`. `% Processor Time`
  measures active vs idle time at the current clock, keeping `Drowsy -> Away` exit reliable; the
  anti-flapping backoff handles modest background tasks whose `% Processor Time` rises under
  throttled clocks.
- **Clamping and anomaly checks:** Clamp every per-core reading strictly to `[0%, 100%]` (and guard
  any raw subtraction with `max(0, ...)` against tick skew) before computing `max_core_util`,
  `total_util` and `busy_core_equivalents`. Treat `NaN`/infinite readings, counter regressions, or
  anomalous monotonic deltas (`dt <= 0` or `dt > stale_bound`) as invalid/stale (`Away`).
- **Bound derived from response requirement and coalescing:** Under default settings (`T_drowsy = 2 s`,
  `T_confirm = 1 s`, `load_exit_confirm_samples = 2`, **no coalescing on the `1 s` confirmation
  timer**, and `0 ms` or `<= 100 ms` coalescing on the steady-state `Drowsy` timer):
  - At `u = 100%` (`1.0` core): worst-case initial miss `1.00 s` + trigger `2.00 s` + confirm `1.00 s`
    = `4.00 s` (`<= 4.10 s` with `100 ms` coalescing).
  - At `u = 60%`: worst-case initial miss `1.67 s` + `2.00 s` + `1.00 s` = `4.67 s` (`<= 4.77 s <= 5.0 s`).
  - At borderline `u = 51%`: `1.96 s + 2.00 s + 1.00 s = 4.96 s` (no room for confirmation
    coalescing). This is why the confirmation timer never coalesces and the `<= 5 s` budget applies
    to default settings and sustained load (`>= 60%` single core or `>= 1.0` core-equivalent).
  - In `Away`, `5 s` cadence suffices for a `120 s` dwell and backs off to `10 s` while load is
    already above exit thresholds.
- **Measured overhead:** Must stay within Section 6's budgets; measured on Windows 11 in #13.
- **Stop condition:** Stopped immediately (`0` wake-ups) in `Active`, `Disabled`, `Paused`,
  `Passive / Yielded`, while an interactive RDP session holds `Away`, while a manual override is
  active, during `Suspend`, or on shutdown. While stopped, the status contract (#46) shows that
  **sampling is suspended**, never a frozen load value.

#### Load-sampling Windows API (PDH only)

- **Nominal and sole CPU load source:** PDH (`pdh.dll`: `PdhOpenQueryW` + `PdhAddEnglishCounterW`
  on `\Processor Information(*,*)\% Processor Time` + `PdhCollectQueryData` +
  `PdhGetFormattedCounterArrayW`), requiring no admin rights and covering all processor groups
  natively under Principle 8 (documented APIs first). No `ntdll` path is used.
- **Failure handling:** If PDH fails (for example because performance counters are corrupt or
  disabled on the machine), PowerTamer never falls back to undocumented APIs and never enters
  `Drowsy`: the machine stays at `Away` (normal compute), logs an explicit error code
  (`pdh_unavailable` / `pdh_query_failed` with the `PDH_STATUS` code), and surfaces the degraded
  state in the settings window (#46).

### 6. Footprint and latency budgets

All budgets below are **provisional hypotheses, to be measured and validated in #13 and #37**.

**Uniform CPU unit:** All CPU budgets use **process CPU time (`kernel + user` via `GetProcessTimes`)
per logical CPU over a `10`-minute (`600 s`) window** (not divided across `N` logical CPUs). The
stricter per-sample PDH limit is specified separately.

| Metric | Proposed budget | How #13 / #37 measures it |
|---|---|---|
| Core idle wake-ups (`Active`, nothing changing) | **`0` periodic wake-ups/min** (at most 1 one-shot deadline per idle-timeout period; `0` if timeout is `"never"`) | 10-minute quiet run in `Active`; count loop/timer wake-ups in `core.log` and cross-check with `wpr` / ETW trace |
| Core idle CPU (`Active`, nothing changing) | **`<= 0.01%` of one logical CPU** (`<= 60 ms` process CPU time per 10 min, excluding external OS broadcasts) | `GetProcessTimes` (kernel + user delta) over a 10-minute quiet `Active` run |
| Core idle wake-ups (unattended sampler active) | **`<= 30`/min** in `Drowsy` (`2 s`), **`<= 12`/min** in `Away` (`5 s`), **`<= 6`/min** in `Away` busy back-off (`10 s`) | 10-minute runs in each steady tier; verify sampler counts in `core.log` and ETW trace |
| Core CPU (unattended sampler active, steady `Drowsy`) | **`<= 0.1%` of one logical CPU** (`<= 600 ms` process CPU time per 10 min at `2 s` cadence; averages `<= 2.0 ms` total process CPU per sample interval) | `GetProcessTimes` delta over a 10-minute `Drowsy` run with PDH |
| Per-sample PDH CPU cost *(separate stricter limit)* | **`<= 1.0 ms` median / `<= 2.0 ms` p95** process CPU time per `PdhCollectQueryData` + array read | Measured across the 300 samples of a 10-minute `Drowsy` run on Windows 11 |
| Sustained-load detection latency (`Drowsy -> Away`) | **`<= 5 s`** (p99 from workload start to `tier_changed` emission, **default settings only**, for sustained load `>= 60%` single-core or `>= 1.0` core-equivalent) | **CI:** virtual-clock worst-phase sweeps (pinned, migrating, bursty). **#13 integration smoke test** *(not p99 evidence)*: `>= 20` randomized-offset Windows 11 trials each for (1) pinned worker (`SetThreadAffinityMask`), (2) **unpinned worker** (migrating across hybrid P/E cores and groups), (3) **bursty workloads** (compiler/agent bursts), and (4) **I/O-bound and low-CPU/high-GPU workloads** (to map false negatives). **#37 statistical p99 validation:** `>= 300–500` independent trials per class with reported quantiles and confidence intervals |
| Exit latency to `Active` (state-machine decision) | **`<= 50 ms`** (p99 from `WM_INPUT`, `WTS_SESSION_UNLOCK`, or `UserPresence::Present` receipt to `tier_changed` emission, **outside UIPI blocking**) | Virtual-clock tests (`0 ms`), plus Windows 11 timestamp delta in `core.log`; raw-input registration and fallback wake latency under UIPI (`GUID_SESSION_USER_PRESENCE`, `GUID_CONSOLE_DISPLAY_STATE`, sampler-tick `dwTime`) measured separately |
| End-to-end performance restoration *(informational, module-dependent)* | **`<= 250 ms`** for OS power-plan restore (excluding physical DDC/CI monitor wake-up hardware latency) | Measured for both `Drowsy -> Away` compute restore and `Active` restore once profile resolution (#59) and journal (#36/#45) connect |

### 7. Manual tier override (debugging)

- **Forced targets:** `Away` or `Drowsy`, triggered from the tray menu (#14) or the settings window
  (#46), plus an explicit **Release** action.
- **Precedence:** `Shutdown > Disabled > Pause > Manual override > Automatic`. **Pause, Disabled,
  Release, and Quit (Shutdown) cancel the override immediately.**
- **What it bypasses:** Holds across ordinary local input, compute load, and RDP connect/disconnect
  events so live debugging at the console (such as inspecting telemetry while forcing `Drowsy`)
  works uninterrupted. Underlying presence and session inputs continue to be tracked in the
  background; load sampling is suspended while forced.
- **Display policy held while forced:** A forced `Away` or `Drowsy` tier **does not turn physical
  monitors off**; unattended display policy is held so local debugging stays usable.
- **What it never bypasses:** Reachability (Principle 3), ownership yields (#45, including
  multi-session read-only yield and external tool ownership), `apply_failed` rollback and fallback to
  `Away`, and immediate Pause, Disabled, Release or Quit.
- **Guardrails:** Never persisted across restarts; cleared automatically on `PBT_APMSUSPEND` /
  resume; subject to one-shot `manual_override_ttl_sec` (provisional `30 min`).
- **Conservative re-evaluation on release or expiry:** Discard all stale pre-override load samples
  and re-evaluate conservatively — `Active` if local presence is observed, `Passive / Yielded` if
  another active unlocked local session holds the console, otherwise `Away` starting fresh load
  sampling and a fresh `drowsy_dwell` before any automatic `Drowsy`.
- **Logging and visibility (#46, #60, #63, #14):** Every activation, release and expiry is logged
  with `schema_version`, `seq`, `cause` (`manual_override_away`, `manual_override_drowsy`,
  `manual_override_released`, `manual_override_expired`) and `origin` (`tray` or `ui`). The tray
  glyph **does not change** (#63); the tooltip names the tier and forced state via localized keys
  (ADR 0003). The settings window (#46) shows the forced state, a Release control, and explicitly
  shows that **load sampling is suspended** rather than displaying a frozen value.

### 8. Safety and requirements on ADR 0005

- **Unconditional core invariants (apply in both Automatic mode and Manual override):**
  - Reachability at every tier (Principle 3: no S3, S0ix, Away Mode, or broken network/remote access);
  - Ownership yields (#45: never write settings owned by another tool or machine-wide settings while
    multiple interactive sessions are active or uncertain);
  - Apply-failure rollback and fallback (`apply_failed -> Away`, never half-throttled);
  - Transient-only rollback when leaving `Drowsy` (persistent per-process rules and validated
    hardware baselines remain unchanged across all tier transitions);
  - Immediate Pause, Disabled, Release and Quit;
  - Profile validation (#59): every profile bound to a tier is validated against these invariants
    before activation, and GPU-affecting restrictions are inhibited while relevant load is unknown.
- **Automatic-mode transition invariants (independent of user profiles whenever automatic transitions
  govern):**
  - Fast exit to `Active` on local presence;
  - Fast promotion `Drowsy -> Away` on sustained load or interactive RDP;
  - Fail-safe fallback toward normal performance (`Active`, `Passive / Yielded`, or `Away`) on
    stale, missing or failed evidence (including PDH failure and Away inhibitors).
- **What this ADR needs from ADR 0005's mutation journal (#45)** *(without designing #45 here)*:
  1. **Policy-layer tagging:** distinguish `tier_policy` (transient) mutations from
     `hardware_baseline` and `per_process_policy` mutations so leaving `Drowsy` restores only
     transient tier mutations.
  2. **Ownership and yield reporting:** report when a module yields a machine-wide resource (for
     example Process Lasso owns the active power plan, or multiple interactive sessions are active
     per #45) without blocking or corrupting the tier state machine.
  3. **Partial-failure rollback:** if applying a `Drowsy` overlay fails partially, roll back and
     report the failure so the tier engine falls back to `Away` (`apply_failed` + cooldown) with a
     logged error code rather than remaining half-throttled.
  4. **Startup reconciliation first:** run crash recovery for orphaned transient tier mutations
     before the tier engine applies any initial overlay.
  5. **Non-blocking exit path:** restoration triggered by leaving `Drowsy` or `Away` must never
     block the core message loop (for example while a DDC/CI monitor wakes).

## Rejected

- **`NtQuerySystemInformation` / `NtQuerySystemInformationEx` (`ntdll.dll`):** Rejected under
  Principle 8 (documented APIs first). `SystemProcessorPerformanceInformation` carries a stability
  caveat and covers only one processor group (`<= 64` logical CPUs);
  `SystemProcessorPerformanceInformationEx` (`0x8D`) is not the multi-group mechanism; true
  multi-group queries require undocumented `NtQuerySystemInformationEx` (class `0x08` per
  processor group). PDH provides a single documented Win32 API across all processor groups, with
  fail-safe degradation to `Away` if counters are broken.
- **`% Processor Utility` for load detection:** Normalizes by base clock frequency, hiding
  saturated single-core workloads when `Drowsy` throttles CPU clocks.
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
  these costs and collects no key data.
- **Holding `Away` whenever an SSH connection is open:** An idle SSH shell left open overnight would
  permanently block `Drowsy`; detecting compute load handles SSH, WinRM, WSL and background agents
  uniformly without admin rights or socket polling.
- **Aggregate CPU only (`GetSystemTimes`):** On high-core-count CPUs, a single busy logical core is
  only a few percent of total CPU and is buried under aggregate noise.
- **WMI or kernel ETW for load sampling:** WMI adds heavy COM/RPC overhead (`WmiPrvSE.exe`); kernel
  ETW requires elevation (Principle 4) and high event volume.

## Consequences

- `docs/spec.md` "Tiers" section is updated to match this decision (Principle 6 already matches).
- #13 implements the tier engine as a pure, virtual-clock state machine (separating detected context
  from effective policy state, adding `busy_core_equivalents`, anti-flapping backoff, `apply_failed`
  cooldown, Away inhibitors, `Passive / Yielded`, PDH-only sampling, and the `aux_compute_busy`
  extension point) with deterministic tests before verifying the Windows 11 claims and running the
  integration smoke tests and overhead benchmarks.
- #37 runs full statistical p99 validation (`>= 300–500` trials per workload class) and
  energy/responsiveness validation.
- #46 (section contracts) exposes detected context vs effective policy state, cause codes,
  forced-override state, **sampling-suspended** state, PDH degraded state,
  `away_idle_timeout_never`, and derived detection bounds as language-neutral codes (ADR 0003).
- #60 builds on the reserved `schema_version`, `seq`, and `correlation_id` fields in transition
  records.
- #23/#25 can wire `aux_compute_busy` later; until then, GPU-affecting restrictions stay inhibited
  whenever relevant load is unknown.
- #45 (ADR 0005) and #59 (profile engine) build against Section 8's boundaries.

## Claims to verify (at implementation in #13)

- **`RegisterRawInputDevices` (`RIDEV_INPUTSINK`) under UIPI and lock transitions:** Verify whether
  `WM_INPUT` is blocked by UIPI for a non-elevated hidden top-level window when an elevated window
  holds focus on an unlocked desktop, measure fallback wake latency (`GUID_SESSION_USER_PRESENCE`,
  `GUID_CONSOLE_DISPLAY_STATE`, sampler-tick `dwTime`) separately from the `<= 50 ms` decision
  budget, and tune `mouse_wake_min_counts` anti-jitter on real hardware.
- **Away inhibitors (`SystemExecutionState` and `SHQueryUserNotificationState`):** Verify on Windows
  11 whether `PowerSetRequest(PowerRequestDisplayRequired)` surfaces as `ES_DISPLAY_REQUIRED` in
  `CallNtPowerInformation(SystemExecutionState)`, and verify `SHQueryUserNotificationState`
  (`QUNS_RUNNING_D3D_FULL_SCREEN`, `QUNS_PRESENTATION_MODE`) for fullscreen/borderless controller
  games and presentations from a non-elevated background process.
- **Non-elevated WTS cross-session inspection and `SessionFlags`:** Verify whether
  `WTSGetActiveConsoleSessionId()`, `WTSEnumerateSessionsW`, and `WTSQuerySessionInformationW`
  (`WTSClientProtocolType`, `WTSConnectState`, `WTSSessionInfoEx`) succeed across sessions from a
  standard non-elevated user process on Windows 11 (for Fast User Switching and RDP detection), and
  confirm `WTSSessionInfoEx.SessionFlags` exact values (`WTS_SESSIONSTATE_LOCK == 0`,
  `WTS_SESSIONSTATE_UNLOCK == 1`, `WTS_SESSIONSTATE_UNKNOWN == 0xFFFFFFFF`) with no Windows 7-era
  inversion.
- **`GUID_CONSOLE_DISPLAY_STATE` during RDP:** Verify that `GUID_CONSOLE_DISPLAY_STATE` reliably
  delivers physical console monitor power transitions while the core's session is connected over
  RDP or disconnected.
- **Modern Standby (`RegisterSuspendResumeNotification`) and double resume:** Verify delivery of
  `PBT_APMSUSPEND`, `PBT_APMRESUMEAUTOMATIC`, and `PBT_APMRESUMESUSPEND` via
  `RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE)` on S0ix machines, and
  verify whether `resume_stabilize_sec` (`1 s`) prevents an `Away -> Active` round trip on user
  wake.
- **Power-scheme, `PoHot`, and display-timeout change notifications:** Verify that
  `RegisterPowerSettingNotification(GUID_ACTIVE_POWERSCHEME)` fires for switches between custom
  plans sharing the same personality, verify `GUID_ACDC_POWER_SOURCE` `PoHot` (`2`) behaviour on
  UPS-backed desktops, and test whether
  `RegisterPowerSettingNotification(GUID_VIDEO_POWERDOWN_TIMEOUT)` delivers in-place edits to the
  active plan's display timeout.
- **PDH overhead, `% Processor Time` semantics, and failure modes:** Measure `PdhCollectQueryData` +
  `PdhGetFormattedCounterArrayW` on `\Processor Information(*,*)\% Processor Time` at `2 s` cadence
  on Windows 11 (process CPU time per 10 min, per-sample median/p95 cost, allocations, hybrid P+E
  core and multi-group behaviour under `Drowsy` throttling), and verify clean fail-safe degradation
  to `Away` when PDH counters are disabled or unavailable.
- **`GUID_SESSION_USER_PRESENCE` when display timeout is `"never"` (`0`):** Verify whether Windows
  still emits `Inactive`/`Absent` transitions when `GUID_VIDEO_POWERDOWN_TIMEOUT == 0`.
- **Timer coalescing (`SetWaitableTimerEx`):** Verify whether capped tolerable delay on steady-state
  timers (`<= 100 ms` in `Drowsy` or `0 ms`; `<= 1000 ms` in `Away`), with **no coalescing** on the
  `1 s` confirmation timer, cuts wake-ups without pushing default sustained-load detection over
  `5 s`.

## Open questions (for the owner)

1. **New provisional defaults and budgets:** Confirm whether the added provisional starting
   hypotheses for #13 measurement look right (`busy_core_equivalents` `0.50` enter / `0.90` exit,
   anti-flapping `30 s` short stay / `1800 s` cap / `300 s` stable reset, `apply_failed` `300 s`
   cooldown, `resume_stabilize_sec = 1 s`, `mouse_wake_min_counts = 6`, and normalized CPU budgets
   `<= 60 ms / 10 min` = `0.01%` in `Active`, `<= 600 ms / 10 min` = `0.1%` in `Drowsy`,
   `<= 1.0 ms` median per sample).
2. **Unlocked-and-idle startup rule:** Confirm the two-branch startup rule when the unlocked
   console is already past the idle threshold (start in `Away` if Windows already reports display
   not `On` or presence not `Present`, else start in `Active` with `acdc_grace_sec = 15 s` and
   Away-inhibitor check).
3. **Tier-pause scope vs non-tier modules (#14/#46):** Confirm that pausing the tier engine restores
   transient tier overlays and stops tier sampling while leaving independent modules (such as
   keep-awake #12) under their own switches.
