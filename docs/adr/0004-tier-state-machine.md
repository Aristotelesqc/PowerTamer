# ADR 0004: Tier state machine and adaptive observation

- Status: accepted
- Date: 2026-11-30
- Supersedes: Principle 6 of [docs/spec.md](../spec.md)
- Issues: #44 (this ADR), #13 (implementation), #11 (parent); coordinates with #12, #14, #23, #25,
  #37, #45, #46, #59, #60, #63, #75, #76

## Context

PowerTamer keeps a Windows 11 PC reachable when keep-awake is enabled (no S3, S0ix or Away Mode)
while cutting idle power when nobody is at the desk. A single "idle" flag cannot distinguish two
different unattended situations:

- a remote user, SSH session, stream or background agent needs full compute while physical monitors
  stay off;
- the PC is genuinely quiet, so transient low-load CPU and optional GPU restrictions can apply
  without hurting responsiveness.

Original Principle 6 ("no fixed-interval polling") leaves a gap: Windows emits notifications for
session lock, display power, user presence and AC/DC changes, but emits none for CPU load.
Detecting sustained load on even one logical core while unattended therefore requires bounded,
measured, adaptive observation that stops completely whenever nothing needs it.

*Amended on 2026-12-05 by [ADR 0008](0008-process-rules.md), [ADR 0013](0013-collection-layer.md),
[ADR 0014](0014-profiles.md), and [ADR 0015](0015-fans.md):*
- *[ADR 0013](0013-collection-layer.md) (§§1–2, §4, Alignment): `sampling stopped` and
  `unattended-only` rules in Context, §§1–3, §5, §7, and Consequences govern **tier sampling
  demand**; only `Suspend` and `Shutdown` stop all collection. Section 2 freshness and §§3–5
  cadence/reset/confirmation rules remain isolated for tier evidence under shared consumers; §6
  quiet limits apply with extra demand off, and tier response targets still hold with it on. The
  WMI/kernel ETW rejection applies to tier observation, not separately qualified process-lifecycle
  sources.*
- *[ADR 0008](0008-process-rules.md) (Alignment) and [ADR 0014](0014-profiles.md) (§§1–4,
  Alignment): Active and tier rollback remove only transient `tier_policy` overlays; validated
  hardware baselines and `per_process_policy` keep independent lifecycles. Section 1, §3, and
  §§7–9 incorporate the `Active`/`Away`/`Drowsy` binding stack, independent manual profile
  selection (distinct from §7's debug tier override, which suspends manual profile contributions),
  required/optional activation groups, and independent module shutdown/resume cleanup.*
- *[ADR 0015](0015-fans.md) (Alignment): adds tier-eligible `fans` intent and startup/shutdown
  handback in §§1 and 3, distinguishes active fan-curve demand from tier sampling/budgets in
  §§5–6, and distinguishes debug override from manual fan override in §§7–9. Core state machine
  precedence (`Shutdown > Disabled > Pause > Manual override > Remote-stream lease > Automatic`),
  reachability, and fail-safe normal-performance fallbacks stand.*

*Partially superseded by [ADR 0016](0016-persistent-mutations.md) (2026-12-05), §7: the
default Active baseline is no longer the active Windows plan as-is. While the power
management module is enabled, tiers write their owned values into the PowerTamer scheme, a
copy of the user's active scheme; every other setting stays the user's. The tier contract,
inputs, transitions and safety rules stand.*


*Amended by [ADR 0035](0035-command-line-client.md) (2026-12-19), decision 2C: a core started by `pwrtmr start --paused` receives the
internal startup input `powertamer.exe --background --start-paused` and resolves its first tier as
paused, so a locked or remote session never puts it in `Away` before the pause holds. Every other
startup rule stands.*

## Decision

### 1. Tier contract and separation of concerns

Context detection, profile resolution and hardware application remain separate layers. Four
separately observable concepts are preserved across #46, #59 and #60:

1. **Observed context (this ADR):** independent OS/sensor signals and language-neutral cause codes
   ([ADR 0003](0003-interface-language.md)). Unknown evidence is never reported as positively
   observed local presence.
2. **Effective tier and control mode (this ADR):** `Active`, `Away` or `Drowsy`, plus control states
   (`Disabled`, `Paused`, `Manual override`, `Remote-stream lease`, `Passive / Yielded`, `Shutdown`).
3. **Resolved desired settings (#59):** typed module diff mapped from the effective tier and active
   profile selection.
4. **Verified applied settings (#45 / #36):** actual hardware/OS state, which may lag or diverge due
   to ownership yields, capabilities, pending writes or apply failures. Never present the selected
   tier as proof of successful application.

Control states (`Disabled`, `Paused`, `Shutdown`, `Manual override`, `Remote-stream lease`,
`Passive / Yielded`) are **never** evidence of local physical presence:

- **`Disabled`:** stops tier sampling and deadlines, and restores transient tier overlays to
  baseline; independent modules (such as keep-awake #12) keep their own switches (Principle 9).
- **`Paused`:** cancels any manual override immediately, stops tier sampling and deadlines, and
  restores transient tier overlays to baseline. Independent modules keep their own switches: **only
  keep-awake's own switch, quitting the core, or the end of a keep-awake schedule window (#76, once
  implemented) releases keep-awake**. Tray (#14) and UI (#46)
  expose the pause-tiers intent (never global pause) and show tier and keep-awake states separately
  via ADR 0003 keys.
- **`Remote-stream lease`:** holds `Away` (full compute, `Drowsy` inhibited, sampling stopped) and
  yields display policy (#45) across concurrent leases; see Section 2 and Section 3.
- **`Passive / Yielded`:** entered when another active unlocked local session holds the console;
  stops tier sampling and touches neither physical monitors nor machine-wide CPU/GPU settings (#45).
  Session-scoped features (tray, local channel, keep-awake) continue in this session.
- **`Shutdown`:** triggered on `WM_ENDSESSION(TRUE)` (Section 3); cancels any manual override, stops
  new mutations and runs bounded best-effort restoration of transient overlays.

| Tier | Meaning | May change (intent) | May not change (intent) |
|---|---|---|---|
| `Active` | Local presence at the console (or baseline held under a control state) | Apply the user's Active profile/baseline (by default, the active Windows plan as-is); hold keep-awake if enabled | Impose transient CPU/GPU throttling or force displays off |
| `Away` | Unattended, normal compute | Apply the Away profile/overlay: unattended display policy (e.g. DDC/CI timeouts/quirks when OS evidence permits, or refresh-rate reduction while displays are on; held during manual override and yielded during any live remote-stream lease); hold keep-awake if enabled | Throttle CPU or GPU compute below normal performance; enter S3, S0ix or Away Mode; power physical monitors on in response to remote work, streaming or compute load |
| `Drowsy` | Unattended, low load | Apply the Drowsy profile/overlay on top of Away: transient, reversible low-load restrictions (CPU drowsy profile settings; optional GPU limits #23 only when enabled, supported and relevant load is known); keep Away display policy (held during manual override, yielded during any live lease) and keep-awake | Enter S3, S0ix or Away Mode; break network or remote reachability; apply GPU-affecting restrictions while relevant load is unknown; alter persistent per-process rules or validated hardware baselines (voltage curves, #59); disable safety mechanisms |

Modules own concrete mechanisms; leaving `Drowsy` removes only transient tier-layer restrictions.

*Once the replacement in [ADR 0011](0011-monitor-capabilities.md#supersedes) (accepted 2026-12-03)
ships, instance- and connection-scoped evidence replaces model quirks in the `Away` display policy
above.*

**Away display policy and HPD:** Turning a monitor off over DDC/CI on DisplayPort can drop Hot Plug
Detect (HPD), which Windows treats as an unplug and which breaks DXGI Desktop Duplication capture.
For remote streaming with physical monitors off, the recommended setup is a virtual display (IddCx or
dummy plug) plus a remote-stream lease, or DDC/CI on a link that keeps HPD (e.g. HDMI, or DP with
deep sleep disabled). Per-model HPD retention feeds the monitor quirks table in `docs/spec.md` as
detected data, never assumed.

*The [Monitors section of the spec](../spec.md#monitors) describes the v0.1 quirk policy. Once the
replacement in [ADR 0011](0011-monitor-capabilities.md#supersedes) (accepted 2026-12-03) ships, HPD
evidence is scoped to the instance and connection.*

### 2. Independent inputs

The core receives window broadcasts and input notifications on a hidden top-level window
(`WS_EX_TOOLWINDOW`, never shown; merged in `main` via PR #72), never a message-only
(`HWND_MESSAGE`) window, because `HWND_MESSAGE` misses top-level broadcasts (`WM_DISPLAYCHANGE`,
`WM_POWERBROADCAST` broadcasts, `TaskbarCreated`; *claim to verify*).

| Input | Sub-signal | Windows source | Event-driven? | Staleness / failure rule |
|---|---|---|---|---|
| **Physical presence** | Session lock / unlock | `WM_WTSSESSION_CHANGE` (`WTS_SESSION_LOCK`, `WTS_SESSION_UNLOCK`) via `WTSRegisterSessionNotification(..., NOTIFY_FOR_THIS_SESSION)` (own session only); startup/resume query via `WTSQuerySessionInformationW(..., WTSSessionInfoEx, ...)` (`SessionFlags` compared with `==`) | Yes | Invalidated on suspend/resume or error; unknown resolves fail-safe to `Active` baseline (not positive presence) |
| **Physical presence** | OS user presence | `WM_POWERBROADCAST` (`GUID_SESSION_USER_PRESENCE`: `Present`, `Absent`, `Inactive`) | Yes (delivers initial value) | Invalidated on suspend/resume or error; unknown resolves fail-safe to normal performance |
| **Physical presence** | Local idle & input timestamp | `GetLastInputInfo` (`dwTime`, 32-bit wrapping tick count) + monotonic clock (`QueryPerformanceCounter` / `GetTickCount64`) | No — one-shot deadline in `Active`; `dwTime` change (`dwTime != last_seen_dwTime`) while unattended | Avoids 49.7-day wrap by comparing `dwTime != last_seen_dwTime`. Outside a live stream lease, `dwTime` advancing without matching physical raw input is `unknown_origin` (fail-safe `Active` baseline). Under a live lease, `unknown_origin` is suppressed. API error or resume resets idle to `0` |
| **Physical presence** | Fast local-input wake while unattended | `RegisterRawInputDevices` (`RIDEV_INPUTSINK`, keyboard `0x01/0x06` + mouse `0x01/0x02`) delivering `WM_INPUT`, armed **only** in `Away`/`Drowsy` on an unlocked local console (including leased `Away`), unregistered on `Active`. Collects **no key data**; classifies origin (`probable_local`, `identified_remote_or_injected`, `unknown_origin`); mouse uses bounded cumulative displacement (`>= mouse_wake_min_counts` within `mouse_wake_window_ms`, ignoring zero deltas; clicks/wheel/keys wake immediately) | Yes (when armed) | Registration failure (log warning) or UIPI blocking falls back outside a lease to `GUID_SESSION_USER_PRESENCE`, `GUID_CONSOLE_DISPLAY_STATE`, and `dwTime` advancing (`unknown_origin`). Under a live lease, `unknown_origin` is suppressed; recovery from UIPI blocking uses leaving the elevated window or manual lease release |
| **Display state** | Console display power | `WM_POWERBROADCAST` (`GUID_CONSOLE_DISPLAY_STATE`: `Off`, `On`, `Dimmed`), deliberately chosen over `GUID_SESSION_DISPLAY_STATUS` to track physical console monitors even over RDP | Yes (delivers initial value) | Invalidated on suspend/resume or error; unknown resolves to **On**. Never forces `Active`/`Away` alone; `On` on unlocked console checks `dwTime`. Tier entry is distinct from DDC/CI write permission: default mode (`away_idle_override_sec == None`) requires `Off`/`Dimmed` or non-`Present` before DDC/CI monitor-off |
| **Display state** | Away inhibitors (display-required / fullscreen / presentation) | On-demand check at idle deadline: `CallNtPowerInformation(SystemExecutionState, ...)` (`ES_DISPLAY_REQUIRED`) and `SHQueryUserNotificationState` (`QUNS_RUNNING_D3D_FULL_SCREEN`, `QUNS_PRESENTATION_MODE`) *(claims to verify)* | No — checked at idle deadline (zero polling in `Active`) | API error treats as **inhibited**. When inhibited, re-arm a single one-shot deadline at `max(effective_away_threshold, 60 s)` (`powercfg` allows Windows timeouts under 60 s) alongside `GUID_CONSOLE_DISPLAY_STATE` / `GUID_SESSION_USER_PRESENCE` events (never re-arming an already-expired deadline; `<= 1` deadline per idle-timeout period) |
| **Compute activity** | Per-logical-CPU & aggregate load; optional `aux_compute_busy` | Off-thread PDH sampler (Section 5, `\Processor Information(*)\% Processor Time`, dropping `_Total` pseudo-instances), clamped `[0%, 100%]`, producing `max_core_util`, `total_util`, and noise-floored `busy_core_equivalents`; runs **only** while unattended. Optional `aux_compute_busy` hook for future modules (#23/#25; **not in #13**) | No — adaptive sampling (stopped in `Active` and control states) | Stale after `2 × current_interval + 2 s` (**provisional**), or invalid while starting, on partial/empty array, bad `CStatus`/non-finite value, suspend/resume, anomalous monotonic delta (`dt <= 0` or `dt > stale_bound`), counter regression, or PDH error/timeout. Invalid/unready/failed PDH or stale/true `aux_compute_busy` resolves to `Away` (no `Drowsy`, logged error, degraded UI state #46). Unknown relevant GPU load inhibits GPU restrictions |
| **Remote & other local sessions** | Interactive RDP & Fast User Switching | Own-session `WM_WTSSESSION_CHANGE`; startup/change/resume query via `WTSGetActiveConsoleSessionId()`, `WTSEnumerateSessionsW`, `WTSQuerySessionInformationW` (`==`) | Yes (enumeration only at startup, change, resume) | Unknown/failed cross-session query resolves fail-safe to normal performance, no machine-wide restriction (#45), never wakes physical monitors |
| **Remote sessions** | Passive virtual-only display *(post-#13 extension)* | `WM_DISPLAYCHANGE` + `QueryDisplayConfig` showing only virtual outputs (IddCx/virtual adapter) and no active physical monitor *(unverified extension)* | Yes (`WM_DISPLAYCHANGE`, zero polling) | Error/uncertain topology does not assert virtual-only mode. Never grants an indefinite lease without a defined limit and release path (`WM_DISPLAYCHANGE` physical restore, suspend/resume, or manual release) |
| **Remote sessions** | SSH & non-interactive remote work | Covered by **Compute activity** (no socket/process polling) | No (via load sampler) | Inherits Compute activity staleness rule |
| **Policy** | Enabled/disabled, pause, manual override | Core config and tray/UI commands (#14/#46) | Yes (one-shot TTL) | In-memory only (pause/override never persisted); invalid config uses conservative defaults |
| **Policy** | Remote-stream lease(s) | Generic in-memory lease(s) via ADR 0006 (#46, optional CLI for `do`/`undo` hooks), with stable ID/token, requester ownership, owner/age display, and manual release (one or all) in tray/UI: **bound** (acquired host process handle, no timer) or **unbound** (scripts/fallback, `1800 s` default, renewable, max `14400 s`) | Yes (IPC, kernel process wait, TTL expiry, manual release) | Cleared on suspend/resume, `WM_ENDSESSION(TRUE)`, core restart, host handle exit (bound), TTL expiry (unbound), or manual release. Never persisted; logged with ID and source; see Section 2 lifecycle rules |
| **Power context** *(supporting)* | Scheme, overlays, Energy Saver, AC/DC/`PoHot`, suspend/resume, shutdown | `RegisterSuspendResumeNotification`, `GUID_ACTIVE_POWERSCHEME`, `GUID_ACDC_POWER_SOURCE` (`PoHot` -> DC), `GUID_POWER_SAVING_STATUS` (Energy Saver, 24H2+ AC/DC), `PBT_APMPOWERSTATUSCHANGE`, `WM_QUERYENDSESSION` / `WM_ENDSESSION`; on-demand `PowerGetActiveScheme` + `PowerReadAC/DCValueIndex`, plus effective overlay APIs (`PowerGetEffectiveOverlayScheme`, `PowerRegisterForEffectivePowerModeNotifications` for #59/#45, *claims to verify*) | Yes (events) + on-demand reconciliation | Unreadable timeout = `"never"` (`0`). PowerTamer reads Energy Saver without fighting it and never treats it as low load or presence |

#### Input-origin classification

Raw Input handles and timestamps are not categorical physical-presence oracles: Microsoft Learn notes
that Precision Touchpads can produce a `NULL` `hDevice`, virtual HID drivers produce non-`NULL`
handles, and `GetLastInputInfo` is session-wide and reflects `SendInput`. PowerTamer therefore
classifies wake evidence into three normalized states:

- **`probable_local`:** `WM_INPUT` from a non-excluded HID device carrying a non-`NULL` `hDevice`
  (and passing `RIDI_DEVICENAME` filtering if required by #13), passing the mouse
  cumulative-displacement filter or click/wheel/key check.
- **`identified_remote_or_injected`:** `WM_INPUT` identified as `SendInput` or a known virtual HID
  device, or `GetLastInputInfo` while connected over RDP. Always ignored for waking to `Active`.
- **`unknown_origin`:** `GetLastInputInfo` (`dwTime`) advance without matching `probable_local`
  `WM_INPUT` (e.g. under UIPI blocking or `hDevice == NULL` Precision Touchpad until verified).
  - *Outside a live stream lease:* resolves fail-safe to **`Active` baseline** (normal performance,
    never reported as positive physical presence; #13 tests whether `GetLastInputInfo` + UIPI leaks
    `SendInput` when unleased).
  - *Under a live stream lease:* **suppressed**; display yield holds regardless of classification,
    and only `probable_local` input or a manual action returns to `Active`.

No key codes are ever logged or stored, and no low-level hooks (`WH_*_LL`) are used.

#### Remote, multi-session, and stream-lease rules

- **Own-session subscription (`NOTIFY_FOR_THIS_SESSION`):** Subscribes to own session only. Under Fast
  User Switching, if user B takes the console (`WTS_CONSOLE_DISCONNECT` -> `Passive / Yielded`) and
  later locks or logs off without our session reconnecting, our session gets no notification and
  remains fail-safe in `Passive / Yielded` until an own-session event or resume; `NOTIFY_FOR_ALL_SESSIONS`
  with strict `lParam` filtering remains a later option.
- **RDP & SSH:** `WTS_REMOTE_CONNECT` alone never proves an empty local console; RDP input never
  counts as local presence; an interactive RDP session holds `Away` until disconnect (v1; opt-in
  idle-RDP `Drowsy` may come later); idle SSH does not block `Drowsy`.
- **Remote-stream lease lifecycle (#46, #45, #75):**
  - *Concurrency & identity:* Each lease gets a stable ID/token and verified requester identity via
    #46; `acquire`, `renew` and `release` are idempotent and lease-scoped. Full compute (`Away`,
    `Drowsy` inhibited) and **display-policy yield** hold while **any** lease is live.
  - *Orphan risk & bound vs unbound:* A process-bound lease holds an **acquired process handle**
    (never a bare PID) and has no timer; because a host process can stay running for days if a stop
    hook is missed, tray (#14) and settings (#46) show each lease's **owner and age** with manual
    release (**release one** in settings, **release all** in tray and settings). Process exit is the
    crash fallback; hosts supporting a stream-specific handle or explicit renew may use it. Unbound
    leases (scripts/service fallback) default to `1800 s`, renewable, max `14400 s` (`4 h`).
  - *Local input while leased:* `probable_local` input (or manual action) moves the tier to `Active`,
    and **the tier stays `Active` until the last live lease ends** (under a lease `Active` and `Away`
    both keep full compute and display yield; no separate lease presence tracker is added). When the
    last lease ends, re-evaluate normally.
  - *Display handoff (#45, #75):* At acquisition, cancel or reconcile queued/in-flight display writes
    before the yield takes effect; PowerTamer never silently wakes physical displays for a stream. At
    final release, never restore a stale pre-stream topology over the host's own restore — reconcile
    after a bounded stabilization (`lease_handoff_stabilize_sec`, provisional `2 s`), coordinated with
    #45 and #75.
  - *Precedence, override & lifecycle:* Display yield holds for **any live lease regardless of
    precedence**. Forcing `Drowsy` during a lease is allowed for debugging, with a localized UI/tray
    warning (#46/#14) that it throttles the stream. `Pause` and `Disabled` hold baseline `Active`
    while keeping live leases tracked (preserving display yield). `PBT_APMSUSPEND`, `WM_ENDSESSION(TRUE)`,
    and core restart clear all in-memory leases; after a restart, the host must reacquire via #46,
    with safe fallback to normal performance and no display writes until settled.

### 3. Transitions

**Control precedence:** `Shutdown > Disabled > Pause > Manual override > Remote-stream lease > Automatic`.
Ownership yields (#45) and **live-lease display yield** apply at every precedence level.

| From | To | Condition | Dwell | Cause code |
|---|---|---|---|---|
| `Active` | `Away` | Console locked (`WTS_SESSION_LOCK`), disconnected (`WTS_CONSOLE_DISCONNECT`), or remote (`WTS_REMOTE_CONNECT`), with no other active unlocked local session; under a live lease the target is `Away (Remote-stream lease)` | `0 s` | `session_locked` / `console_disconnected` / `remote_session_connected` |
| `Active` | `Away` | Idle time >= effective Away threshold (unlocked, threshold > 0, no Away inhibitor, no other active unlocked local session, no live stream lease: the idle deadline is not armed while a lease is live) | Effective idle threshold (one-shot) | `idle_timeout` |
| `Away` | `Drowsy` | Automatic mode, no RDP, no live stream lease (or virtual-only mode), no other active local session, PDH healthy, not in `apply_failed` cooldown/breaker, `aux_compute_busy != true` (fresh if registered), and fresh samples satisfy enter thresholds (`max_core`, `total`, `busy_core_equivalents`) | `effective_drowsy_dwell` | `low_load_dwell` |
| `Drowsy` | `Away` | `max_core >= exit_core` OR `total >= exit_total` OR `busy_core_equivalents >= exit_busy_cores` OR `aux_compute_busy == true` for `load_exit_confirm_samples` | `(samples - 1) × 1 s` (`1 s` default) | `sustained_load` |
| `Drowsy` | `Away` | Interactive RDP connects, sample invalid/stale/PDH unready/failed, `aux_compute_busy` stale, or cross-session unreadable | `0 s` | `remote_session_connected` / `stale_evidence` / `pdh_unavailable` |
| `Drowsy` | `Away` | Partial/full required overlay apply failure (after rollback) | `0 s` (`apply_failed` cooldown; breaker at `3` transient failures) | `apply_failed` |
| `Away` or `Drowsy` | `Active` | `probable_local` raw input on unlocked console; or `unknown_origin` (`dwTime` advance) when no lease is live | `0 s` | `local_input` |
| `Away` or `Drowsy` | `Active` | `WTS_SESSION_UNLOCK` (only when no lease is live; if leased, arms physical `WM_INPUT` without waking monitors) or unlocked `WTS_CONSOLE_CONNECT` | `0 s` | `session_unlocked` / `console_connected` |
| `Active` (no live lease), `Away`, or `Drowsy` (not `Shutdown`/`Disabled`/`Paused`/`Manual override`) | `Away (Remote-stream lease)` | Stream lease acquired (or passive virtual-only topology detected, post-#13) | `0 s` | `remote_stream_lease_acquired` / `virtual_display_only` |
| `Away (Remote-stream lease)` | `Active` | `probable_local` raw input on unlocked console, or manual action; **stays `Active` until last live lease ends** (display yielded throughout) | `0 s` | `local_input` / `remote_stream_lease_overridden` |
| `Away` or `Active` *(when last live lease ends)* | Re-evaluated (`Active`, `Passive / Yielded`, or `Away`) | Last lease released, expired, or process handle exited (or physical display restored); reconciles display after `lease_handoff_stabilize_sec`; discards stale samples and starts fresh `drowsy_dwell` if unattended | `0 s` (+ bounded display handoff) | `remote_stream_lease_released` / `remote_stream_lease_expired` / `remote_stream_process_exited` / `virtual_display_ended` |
| `Active` held under a live lease | `Active` (unchanged) | Another lease acquired; the new lease joins the live set and never resets local presence established during the earlier lease | `0 s` | `remote_stream_lease_acquired` |
| Any (Automatic or Lease) | `Passive / Yielded` | Another active unlocked local session holds the console | `0 s` | `other_session_active` |
| Any | Control state (`Active` baseline) | Policy paused, disabled, or `WM_ENDSESSION(TRUE)` shutdown (cancels manual override; does **not** imply local presence) | `0 s` | `policy_paused` / `policy_disabled` / `core_shutdown` |
| Any (not `Shutdown`/`Disabled`/`Paused`) | `Forced Away` / `Forced Drowsy` | Manual debug override (display policy held, or yielded if any stream lease is live; #45/`apply_failed` enforced) | `0 s` | `manual_override_away` / `manual_override_drowsy` |
| `Forced Away` or `Forced Drowsy` | Re-evaluated | Manual override released/expired; discards stale samples, resolves conservatively (fresh `drowsy_dwell` if unattended) | `0 s` | `manual_override_released` / `manual_override_expired` |

Automatic transitions never jump directly from `Active` to `Drowsy`.

#### Edge cases

- **Startup:** Nothing transient is persisted (override, pause, leases). Query WTS lock/remote/active
  console (`==`), `GetLastInputInfo`, power scheme/source, Away inhibitors, and initial power state:
  - Another active unlocked local session -> `Passive / Yielded` (`startup_other_session`).
  - Locked or remote/disconnected (no other local console session) -> `Away` (`startup_initial_away`).
  - Unlocked with effective Away threshold `== 0` (`"never"`) -> always `Active` (`startup_initial_active`).
  - Unlocked with effective Away threshold `> 0`, idle `>=` threshold, and no inhibitor: if
    `GUID_CONSOLE_DISPLAY_STATE == Off`, start in `Away` (`startup_initial_away`, fresh dwell,
    immediately arming `WM_INPUT` and recording `dwTime`); if `On`, `Dimmed`, or `Unknown`, start in
    `Active` with a one-shot `acdc_grace_sec` (`15 s`) deadline re-checking inhibitors.
  - Otherwise or on query error -> `Active` (`startup_initial_active`). Never starts in `Drowsy`.
- **Two-phase OS shutdown (`WM_QUERYENDSESSION` / `WM_ENDSESSION`):** Processes loading `user32.dll`
  do not receive `CTRL_SHUTDOWN_EVENT` / `CTRL_LOGOFF_EVENT` (*claim to verify*):
  - `WM_QUERYENDSESSION`: return `TRUE` promptly; perform no shutdown and no hardware cleanup.
  - `WM_ENDSESSION` (`wParam == TRUE`): trigger `core_shutdown`, stop new mutations, clear in-memory
    leases/overrides, and perform bounded best-effort restoration; incomplete cleanup recovers at the
    next eligible startup via ADR 0005 (#45).
  - `WM_ENDSESSION` (`wParam == FALSE`): shutdown cancelled; continue normal operation or reconcile
    any reversible preparation.
- **Suspend and resume (`RegisterSuspendResumeNotification`):**
  - `PBT_APMSUSPEND`: stop sampler, disarm raw input, cancel timers, mark observations stale, clear
    manual override and in-memory leases; no slow hardware writes (transient overlays remain recorded
    via ADR 0005; see Section 9).
  - `PBT_APMRESUMEAUTOMATIC`: release any pre-sleep transient `Drowsy` overlay at once (never kept
    throttled through stabilisation), discard pre-sleep counters, re-read scheme/timeouts, check WTS,
    and wait `resume_stabilize_sec` (`1 s`) only before applying a new `Away` overlay; if `PBT_APMRESUMESUSPEND` or
    `probable_local` presence arrives during stabilisation, resolve directly to `Active` without an
    `Away -> Active` round trip.
  - `PBT_APMRESUMESUSPEND`: cancel stabilisation, discard baselines, clamp idle to
    `min(GetLastInputInfo_delta, time_since_resume)`, resolve to `Active`, `Passive / Yielded`, or `Away`.
- **Power scheme, overlays, Energy Saver & timeout `"never"`:** When effective Away threshold is `0`,
  arm no idle deadline (`away_idle_timeout_never` in #46). Re-read `GUID_VIDEO_POWERDOWN_TIMEOUT`
  on `GUID_ACTIVE_POWERSCHEME`, `GUID_ACDC_POWER_SOURCE` (`PoHot` -> DC), `PBT_APMPOWERSTATUSCHANGE`,
  session/display/presence transitions, idle wakeups, and #46 status queries; clamp shortened
  deadlines to `acdc_grace_sec`. Limitation: if Windows emits no event for an in-place edit to
  `GUID_VIDEO_POWERDOWN_TIMEOUT` while `"never"`, PowerTamer adds no `Active` polling and reconciles
  at the next event.
- **Anti-flapping, failure isolation & circuit breaker:**
  - *Anti-flapping:* `effective_backoff_cap = max(drowsy_dwell_sec, drowsy_backoff_max_sec)` (never
    shortens configured dwell); on `sustained_load` within `drowsy_short_stay_sec` (`30 s`), double
    next dwell up to `effective_backoff_cap`. Reset `flap_count = 0` after `drowsy_stable_stay_sec`
    (`300 s`), return to `Active`, or suspend/resume.
  - *Failure classification & breaker:* Separate **transient** apply failures (cooldown
    `apply_fail_cooldown_sec`, tripping a circuit breaker after `3` consecutive transient failures)
    from **structural** failures (unsupported capability, missing authorization, yielded ownership —
    **never retried in a loop**, surfaced immediately). Failure count resets on verified `Drowsy`
    apply or `Active`; breaker clears on profile/config/ownership/capability change or `Active`; an
    explicit manual debug retry is permitted while tripped. Failures are isolated per resource: an
    optional integration failing never disables required CPU policy; whole-tier rollback applies only
    to required/compute-affecting transactions per #45/#59.
- **Races & structured record (#60):** Single-threaded monotonic state machine; presence beats
  idle/load; `Win+L` trailing `WM_INPUT` ignored after `WTS_SESSION_LOCK`; out-of-order WTS flags
  tracked independently; generation counter drops stale timers/samples. Every logged record reserves
  `schema_version`, monotonic `seq`, UTC `ts`, monotonic timestamp, `correlation_id`,
  `detected_context`, `effective_state`, `cause`, error code, `origin`, and `source` — never raw
  key data or machine-identifying paths.

### 4. Timing values and thresholds

Windows' `GUID_VIDEO_POWERDOWN_TIMEOUT` is read at use time and never hardcoded. All numerical
defaults below are **provisional hypotheses to calibrate in #13 and #37**; `drowsy_sample_interval_sec`,
`load_exit_confirm_samples` and coalescing are validated jointly.

| Parameter | Proposed default | User setting? | Validated range | Notes |
|---|---|---|---|---|
| `away_idle_override_sec` | `None` (follow Windows) | Yes | `None`, or `60 s – 7200 s` | Override when Windows timeout is `"never"` (`0`) or differs |
| `acdc_grace_sec` | `15 s` | No (internal) | `5 s – 60 s` | Safety floor on shortened timeout or unlocked-idle startup (`On`/`Dimmed`/`Unknown`) |
| `resume_stabilize_sec` | `1 s` | No (internal) | `0.5 s – 3 s` | Post-`PBT_APMRESUMEAUTOMATIC` stabilisation before `Away` overlay |
| `lease_handoff_stabilize_sec` | `2 s` | No (internal) | `0.5 s – 5 s` | Bounded display reconciliation delay after last stream lease ends |
| `mouse_wake_min_counts` | `6` counts | No (internal) | `4 – 16` counts | Cumulative mouse displacement threshold within `mouse_wake_window_ms` |
| `mouse_wake_window_ms` | `300 ms` | No (internal) | `100 ms – 1000 ms` | Short accumulation window for mouse anti-jitter (tuned in #13) |
| `drowsy_dwell_sec` | `120 s` | Yes (Balanced) | `30 s – 3600 s` | Base low-load dwell for `Away -> Drowsy` |
| `drowsy_short_stay_sec` | `30 s` | No (internal) | `10 s – 120 s` | Early `sustained_load` exit shorter than this increments `flap_count` |
| `drowsy_backoff_max_sec` | `1800 s` (`30 min`) | No (internal) | `300 s – 7200 s` | Nominal cap; `effective_backoff_cap = max(drowsy_dwell_sec, drowsy_backoff_max_sec)` |
| `drowsy_stable_stay_sec` | `300 s` (`5 min`) | No (internal) | `60 s – 1800 s` | Stable `Drowsy` duration that resets `flap_count` |
| `apply_fail_cooldown_sec` | `300 s` (`5 min`) | No (internal) | `60 s – 1800 s` | Cooldown after transient `apply_failed` |
| `apply_fail_breaker_threshold` | `3` failures | No (internal) | `2 – 5` | Consecutive transient failures before circuit breaker trips |
| `busy_core_floor_pct` | `10%` | No (internal) | `5% – 20%` | Per-core floor for `busy_core_equivalents` |
| `drowsy_enter_core_pct` | `25%` | Yes (Balanced) | `5% – 50%` | Max single logical core utilization for low load |
| `drowsy_enter_total_pct` | `10%` | Yes (Balanced) | `2% – 40%` | Aggregate CPU utilization for low load |
| `drowsy_enter_busy_cores` | `0.50` core-eq | Yes (Balanced) | `0.10 – 2.00` | Noise-floored sum of logical cores `> busy_core_floor_pct` |
| `drowsy_exit_core_pct` | `50%` | Yes (Balanced) | `20% – 95%` (`>= enter + 10%`) | Single logical core utilization triggering `Drowsy -> Away` |
| `drowsy_exit_total_pct` | `20%` | Yes (Balanced) | `5% – 80%` (`>= enter + 5%`) | Aggregate CPU utilization triggering `Drowsy -> Away` |
| `drowsy_exit_busy_cores` | `0.80` core-eq | Yes (Balanced) | `0.30 – 4.00` (`>= enter + 0.25`) | Noise-floored sum triggering `Drowsy -> Away` |
| `load_exit_confirm_samples` | `2` (`1 s` confirm) | Yes (Balanced) | `1 – 5` samples at `1 s` (`0 s – 4 s` delay) | Single source of truth (`1` sample = `0 s`); **no coalescing** on confirmation timer |
| `drowsy_sample_interval_sec` | `2 s` | Derived / advanced | `1 s – 5 s` | Steady `Drowsy` cadence (`0 ms` or `<= 100 ms` coalescing); `1 s` confirm on crossing |
| `away_sample_interval_sec` | `5 s` (`10 s` busy) | Derived | `2 s – 15 s` | Steady `Away` cadence (`<= 1000 ms` coalescing permitted) |
| `load_sample_stale_sec` | `2 × interval + 2 s` | Derived | `6 s` / `12 s` / `22 s` | Fail-safe staleness bound -> `Away` |
| `manual_override_ttl_sec` | `1800 s` (`30 min`) | Yes | `300 s – 14400 s` | Safety auto-expiry for debug overrides |
| `remote_stream_lease_ttl_sec` | `1800 s` (`30 min`) | No (unbound cap) | `60 s – 14400 s` | Unbound lease default (renewable, max `4 h`); bound leases have no timer |

#### `busy_core_equivalents` heuristic and UI presets (#46)

```text
busy_core_equivalents = Σ (core_util_i / 100)   for all i where core_util_i > busy_core_floor_pct
```

- **Empirical heuristic, not a guarantee:** The hard `10%` cutoff is discontinuous (`10.0% -> 0`,
  `10.1% -> 0.101`, causing step jumps on high-core-count CPUs). Counterexamples exist: a `100%`-busy
  thread spread evenly across `10` cores (`10%` each) produces `0.0`, so `1.0` true core-equivalent
  is never guaranteed to cross `0.80`. In #13 and #37, compare this v1 hypothesis on recorded traces
  against a continuous excess-over-noise alternative `B = Σ max(0, core_util_i - floor) / 100`
  (without reusing `0.50`/`0.80` uncalibrated).
- **Worked 32-CPU fixture (all at `2.81%` aggregate):** uniform `2.81%` noise -> `0.00` (quiet
  32-/64-thread machines enter `Drowsy`); `90%` on 1 CPU -> `0.90`; `30%` on 3 CPUs -> `0.90`
  (caught by `0.80` exit with `0.10` margin). Used as a deterministic unit fixture and UI preview.
- **Two-level UI settings (#46):** Simple selector (**Cautious**, **Balanced** *(default)*, **Saver**)
  plus an **Advanced** section constrained to validated ranges (`exit` strictly above `entry`).
  Internal safety parameters are not user settings. **Saver is not assumed to save energy:** slowing
  work can raise energy-to-completion; #37 evaluates watts and joules per completed task.

| Parameter | Cautious | Balanced *(default)* | Saver |
|---|---|---|---|
| `drowsy_dwell_sec` | `300 s` | `120 s` | `60 s` |
| `drowsy_enter_core_pct` | `15%` | `25%` | `35%` |
| `drowsy_enter_total_pct` | `5%` | `10%` | `15%` |
| `drowsy_enter_busy_cores` | `0.30` | `0.50` | `0.75` |
| `drowsy_exit_core_pct` | `40%` | `50%` | `65%` |
| `drowsy_exit_total_pct` | `15%` | `20%` | `30%` |
| `drowsy_exit_busy_cores` | `0.65` | `0.80` | `1.10` |
| `load_exit_confirm_samples` | `1` (`0 s`) | `2` (`1 s`) | `3` (`2 s`) |

### 5. Principle 6, superseded: adaptive observation

Principle 6 of `docs/spec.md` is superseded by the following rule:

> **Event-driven by default; bounded adaptive sampling only where no event exists.** React to
> Windows notifications for every signal that emits one, and use one-shot deadlines for idle time.
> Where Windows emits no notification (chiefly compute load), a sampler is permitted only if it has
> a documented purpose, an interval bound derived from its response requirement, a measured overhead
> within budget, and an automatic stop as soon as nothing needs it (for example, load sampling stops
> whenever the user is `Active` or the tier engine is off).

#### Core compute-load sampler and PDH worker contract

- **Counter & filtering:** Uses PDH (`pdh.dll`: `PdhOpenQueryW` + `PdhAddEnglishCounterW` on
  `\Processor Information(*)\% Processor Time` + `PdhCollectQueryData` +
  `PdhGetFormattedCounterArrayW`; *exact wildcard syntax is a claim to verify*), never
  `% Processor Utility` (which normalizes by base clock and hides saturated work under `Drowsy`
  throttling) and never `ntdll` (Principle 8). Drop all instances ending in `_Total` (`_Total`,
  `0,_Total`, `1,_Total`), clamp per-core readings to `[0%, 100%]` (`max(0, ...)` on raw deltas),
  and reject `NaN`/infinite values, counter regressions, or anomalous monotonic deltas (`dt <= 0` or
  `dt > stale_bound`).
- **Off-thread execution & concurrency:** Initialization, `PdhCollectQueryData` and array retrieval
  all run off the Win32 message-loop thread on a bounded worker (its CPU/wake-ups count in Section 6
  budgets). Allow **at most one call in flight per query**; never spawn unbounded replacement workers
  when an older call blocks; generation-check results; **logical stop is immediate** even if an
  in-flight Win32 call finishes late.
- **Priming, completeness & states:** Prime rate counters before accepting samples (re-priming after
  stop/resume/invalidation). Validate each retained instance's `CStatus`, finite value, uniqueness
  and completeness against detected logical-processor topology (including group changes). **A partial
  or empty array is never low load.** Expose sampler states (`starting`, `healthy`, `suspended`,
  `stale`, `unavailable`, `failed`) in #46/#60 with bounded exponential backoff on failure (never a
  tight retry loop).
- **Nominal latency bound (timing model, not a measurement):** Under Balanced defaults (`2 s` steady, `1 s` confirm, no
  confirm coalescing, `0–100 ms` steady coalescing), ideal worst-phase arithmetic gives `4.00 s` at
  `100%` and `4.67 s` at `60%` (`<= 5.0 s`). This is a conditional, nominal bound omitting scheduling,
  PDH collection, dispatch, accumulated coalescing across successive intervals, and hardware restore.
- **Stop condition:** Stopped immediately (`0` logical wake-ups) in `Active`, `Disabled`, `Paused`,
  `Passive / Yielded`, during RDP/stream lease/manual override, `Suspend`, or shutdown; #46 shows
  **sampling suspended**, never a frozen load value.

### 6. Footprint and latency budgets

All budgets are **provisional hypotheses to calibrate in #13 and #37**, using one uniform CPU unit:
**process CPU time (`kernel + user` via `GetProcessTimes`, including PDH worker) per logical CPU over
a 10-minute (`600 s`) window**.

| Metric | Proposed budget | How #13 / #37 measures it |
|---|---|---|
| Core idle wake-ups (`Active`) | **`0` periodic wake-ups/min** (`<= 1` one-shot per timeout; `0` if `"never"`) | 10-min quiet `Active` run (`core.log` + `wpr` / ETW) |
| Core idle CPU (`Active`) | **`<= 0.01%` of one logical CPU** (`<= 60 ms / 10 min`, excluding OS broadcasts) | `GetProcessTimes` delta over 10-min quiet `Active` run |
| Sampler wake-ups (unattended) | **`<= 30`/min** (`Drowsy`), **`<= 12`/min** (`Away` `5 s`), **`<= 6`/min** (`Away` `10 s`) | 10-min runs in each steady tier (`core.log` + ETW) |
| Core CPU (steady `Drowsy`, `2 s`) | **`<= 0.1%` of one logical CPU** (`<= 600 ms / 10 min`, `<= 2.0 ms` avg/interval) | `GetProcessTimes` delta over 10-min `Drowsy` run with PDH |
| Per-sample PDH CPU cost | **`<= 1.0 ms` median / `<= 2.0 ms` p95** per collect + array read | 300 samples across 10-min `Drowsy` run |
| Sustained-load detection (`Drowsy -> Away`) | **Nominal bound** (timing model): `<= 5 s` under Balanced defaults, sustained `>= 60–80%` core or `>= 1.0` core-eq crossing thresholds over actual windows, no confirm coalescing; custom settings show their own nominal bound. **Measured target** (statistic): p99 `<= 5 s` over the #37 trials, reported with missed detections | **CI:** virtual-clock phase sweeps + 32-CPU fixture. **#13 smoke test** *(not p99 evidence)*: `>= 20` randomized trials each for pinned, unpinned migrating, bursty, and I/O or low-CPU/high-GPU (false-negative mapping). **#37 statistical & energy validation:** `>= 300–500` trials/class; measure decision and verified restoration separately; report missed detections; measure wall/system watts, C-state residency if reliable, wake-ups and joules/task |
| Exit decision to `Active` | **`<= 50 ms`** p99 (receipt -> `tier_changed`, outside UIPI blocking) | Virtual clock (`0 ms`) + `core.log` delta; OS input-to-receipt and UIPI fallback measured separately |
| End-to-end performance restore *(info)* | **`<= 250 ms`** OS power-plan restore (excludes DDC/CI monitor wake latency) | Measured for `Drowsy -> Away` and `Active` restore once #59/#36 connect |

### 7. Manual tier override (debugging)

- **Targets & precedence:** `Away` or `Drowsy` from tray (#14) or settings (#46), plus **Release**.
  Precedence: `Shutdown > Disabled > Pause > Manual override > Remote-stream lease > Automatic`.
  `Pause`, `Disabled`, `Release` and `Shutdown` cancel immediately.
- **Behaviour:** Holds across local input, compute load and RDP events; suspends load sampling; holds
  display policy (never turns physical monitors off). Never bypasses reachability (Principle 3), #45
  ownership yields, live-lease display yield, `apply_failed` fallback, or `Pause`/`Disabled`/`Release`/`Quit`.
  Forcing `Drowsy` during a live stream lease is allowed for debugging, with a localized UI/tray
  warning (#46/#14) that it throttles the stream.
- **Guardrails & release:** Never persisted; cleared on suspend/resume; `manual_override_ttl_sec`
  (`30 min`). On release/expiry, discard stale samples and re-evaluate conservatively (never directly
  to automatic `Drowsy`). Logged with `schema_version`, `seq`, `cause`, `origin`; tray glyph
  unchanged (#63); UI shows **sampling suspended**.

### 8. Safety and requirements on ADR 0005

- **Unconditional invariants (Automatic and Manual override):** reachability (Principle 3); ownership
  yields (#45); transient-only rollback leaving `Drowsy`; immediate `Pause`/`Disabled`/`Release`/`Quit`;
  profile validation (#59); GPU restrictions inhibited when relevant GPU load is unknown.
  Normal-performance fallback is an **intent**, never reported as achieved when rollback failed
  (report the unresolved resource and keep recovery data).
- **Automatic-mode invariants:** fast exit to `Active` on local presence; fast `Drowsy -> Away` on
  load/RDP; fail-safe fallback toward normal performance on stale/missing/failed evidence.
- **Boundary requirements on ADR 0005 (#45 / #36 / #59):**
  1. **Policy-layer tagging:** separate `tier_policy` (transient) from `hardware_baseline` and
     `per_process_policy`.
  2. **Asynchronous mutation convergence:** per-resource mutation serialization, generation-tagged
     desired-state reconciliation, verification after late completions, and journal-backed
     convergence to the latest authorized state (so a late `Drowsy` apply never leaves the PC
     throttled after `Active`). Ownership changes and live stream display yields invalidate queued
     writes and safely reconcile in-flight writes. #46 surfaces `pending`, `applied`, `verified` and
     `failed` states; mock delayed completions test races deterministically.
  3. **Ownership, yield & overlays:** report external-owner yields, multi-session read-only yield,
     live-lease display yield (reconciling after `lease_handoff_stabilize_sec` on release), and
     Windows 11 effective power mode overlays.
  4. **Failure isolation & rollback:** isolate failures per resource (optional integrations never
     disable required CPU policy; whole-tier rollback only for required/compute transactions per
     #45/#59).
  5. **Startup reconciliation & bounded shutdown cleanup:** recover orphaned transient mutations on
     startup (including after interrupted `WM_ENDSESSION(TRUE)` or hibernation/cold boot) before
     applying any initial overlay; run bounded best-effort non-blocking cleanup on `WM_ENDSESSION(TRUE)`.

### 9. Coexistence with sleep and hibernation

- **Explicit sleep/hibernation never blocked:** Start menu sleep/hibernate, power button, lid close,
  and `shutdown /h` always work. Keep-awake (#12) blocks only idle-timeout sleep; PowerTamer never
  initiates sleep (Principle 3).
- **Keep-awake is optional (Principle 9):** When keep-awake is off, Windows' own sleep timeout
  applies and PowerTamer's tiers run normally until Windows suspends.
- **On suspend (`PBT_APMSUSPEND`):** No slow hardware writes inside the handler. Live transient
  overlays remain recorded in ADR 0005's journal so they are restored at resume or at the next
  startup — covering hibernation followed by power loss or cold boot, and hybrid sleep resuming from
  its hibernation file.
- **Unattended wake (WoL, wake timers, scheduled tasks):** Arrives as `PBT_APMRESUMEAUTOMATIC` and
  enters `Away` through `resume_stabilize_sec`. With keep-awake on, the PC stays awake and
  reachable; with keep-awake off, Windows returns to sleep after its unattended-wake idle period
  unless another factor holds it (such as an active RDP session). PowerTamer adds no special logic.
- **Fast Startup:** A Windows shutdown with Fast Startup ends the user session (`WM_ENDSESSION(TRUE)`)
  and hibernates the kernel; to the core this is a normal `WM_ENDSESSION` shutdown followed by a
  cold start and ADR 0005 startup reconciliation.
- **Keep-awake schedules:** Time-based schedules (e.g. staying awake by day and allowing sleep at
  night) are out of scope here and tracked in #76.

## Rejected

- **`NtQuerySystemInformation` / `NtQuerySystemInformationEx` (`ntdll.dll`):** Rejected under
  Principle 8 (`SystemProcessorPerformanceInformation` is single-group with stability caveats;
  `0x8D` is single-group; multi-group requires undocumented `0x08`).
- **`% Processor Utility`:** Normalizes by base clock and hides saturated work under `Drowsy`.
- **Fixed-interval polling, S3/S0ix/Away Mode, camera/radar presence, single combined idle flag,
  holding `Away` for idle SSH, `GetSystemTimes` alone, WMI/kernel ETW:** Rejected for footprint,
  reachability (Principle 3), privacy/hardware assumptions (Principle 7), elevation (Principle 4),
  or missed single-core work.
- **Global low-level hooks (`WH_KEYBOARD_LL` / `WH_MOUSE_LL`):** High active-use latency and silent
  hook removal. Unattended-only `RegisterRawInputDevices(RIDEV_INPUTSINK)` avoids these costs,
  though a hidden window sinking global keyboard raw input stays sensitive to Defender/EDR heuristics
  on unsigned binaries (mitigated by `Away`/`Drowsy`-only arming, zero key-code reads, and future
  binary signing).

## Consequences

- `docs/spec.md` `Tiers` aligns with this ADR (Principle 6 already matches).
- #13 implements the pure virtual-clock state machine, off-thread PDH sampler, input-origin
  classification, lease lifecycle, two-phase shutdown, and smoke/race fixtures, then verifies claims.
- #37 validates statistical p99 detection, false negatives, and watts / joules / wake-ups.
- #46, #14, #45, #59, #60 and #75 build against the four observable concepts, lease/control APIs,
  async convergence requirements, display handoff, and structured log fields.
- #12 owns Modern Standby / battery keep-awake behaviour, and #76 owns keep-awake schedules, as
  separate dependencies.

## Claims to verify (at implementation in #13)

- **Hidden top-level window broadcasts & two-phase shutdown (`main` has PR #72):** Verify
  `WM_DISPLAYCHANGE`, `WM_POWERBROADCAST` and `TaskbarCreated` on `WS_EX_TOOLWINDOW` (confirming
  `HWND_MESSAGE` misses them), and test `WM_QUERYENDSESSION` (`TRUE`), `WM_ENDSESSION(FALSE)`
  cancellation, `WM_ENDSESSION(TRUE)` bounded cleanup, forced termination, and startup recovery.
- **Raw Input origin, UIPI & cumulative mouse filter:** Test mouse, keyboard, Precision Touchpad
  (`0x0D/0x05`, which Microsoft Learn notes can report `hDevice == NULL`), touch screen
  (`0x0D/0x04`), `SendInput`, virtual HID drivers (ViGEmBus, HID brokers) with `RIDI_DEVICENAME`,
  UIPI blocking (`<= 50 ms` receipt-to-decision vs separate fallback latency), `GetLastInputInfo`
  under `SendInput`, and tune `mouse_wake_min_counts` / `mouse_wake_window_ms`.
- **EcoQoS on hidden process:** Verify `WM_INPUT -> tier_changed <= 50 ms` p99 under `Drowsy` plus
  hidden-process EcoQoS; if exceeded, test `SetProcessInformation(ProcessPowerThrottling)` opt-out
  and re-measure idle CPU budgets.
- **Watched-process exit wait for stream leases:** Verify non-elevated `OpenProcess(SYNCHRONIZE, ...)`
  against user, elevated, and service hosts; confirm fallback to unbound caller-capped leases (`<= 4 h`).
- **Passive virtual-only display *(post-#13 extension)* & DP HPD quirks:** Verify `WM_DISPLAYCHANGE` +
  `QueryDisplayConfig` IddCx detection and per-model DP HPD behaviour under `VCP 0xD6 = 4/5`.
  *Once the replacement in [ADR 0011](0011-monitor-capabilities.md#supersedes) (accepted
  2026-12-03) ships, verify DP HPD behaviour per instance and connection.*
- **Away inhibitors & display timeout `"never"`:** Verify `SystemExecutionState` (`PowerRequestDisplayRequired`),
  `SHQueryUserNotificationState`, and `GUID_SESSION_USER_PRESENCE` when video timeout is `0`.
- **WTS cross-session inspection, `GUID_CONSOLE_DISPLAY_STATE` under RDP, `RegisterSuspendResumeNotification`,
  power schemes / `PoHot` / Energy Saver (`GUID_POWER_SAVING_STATUS`) / effective overlays:** Verify
  non-elevated WTS queries (`SessionFlags` with `==`), `GUID_CONSOLE_DISPLAY_STATE` during RDP, S0ix
  double-resume stabilisation, `GUID_ACTIVE_POWERSCHEME`, `PoHot` (`2`), 24H2+ Energy Saver, and
  `PowerGetEffectiveOverlayScheme` / `PowerRegisterForEffectivePowerModeNotifications`.
- **PDH path, `_Total` filtering, priming, off-thread worker & estimator traces:** Verify
  `\Processor Information(*)\% Processor Time` syntax, `_Total` filtering, priming, `CStatus`/topology
  checks, off-thread `PdhAddEnglishCounterW` timeout on damaged counters, CPU/wake-up cost at `2 s`,
  and compare cutoff vs continuous `busy_core_equivalents` on recorded traces.
- **Timer coalescing (`SetWaitableTimerEx`):** Verify steady-state coalescing (`<= 100 ms` `Drowsy`,
  `<= 1000 ms` `Away`) with zero coalescing on the `1 s` confirmation timer.

## Open questions (for the owner)

None. All design questions are settled; provisional parameters, heuristics and Win32 claims are
calibrated and verified in #13 and #37.
