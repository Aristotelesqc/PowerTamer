# ADR 0045: At lock, the pre-timeout Off ignores display requests by default, with a setting per monitor

- Status: accepted; takes effect when #464 ships, the setting of §2 with #536
- Date: 2026-12-24
- Accepted: 2026-12-24
- Partially supersedes: [ADR 0011](0011-monitor-capabilities.md#4-apply-authorized-modes-and-recover-owned-changes)
  §4 (the yield of new Off actions to display-required and presentation inhibitors), for two
  triggers only: the pre-timeout Off at lock, and the Off sent when Windows reports its displays
  off; [ADR 0039](0039-per-instance-monitor-management.md) §4 ("the yields"), for display requests
  and presentations, at the pre-timeout Off at lock only. Every other yield stays
- Extends: [ADR 0039](0039-per-instance-monitor-management.md) §2 (one more setting per monitor), §3
  (this ADR gives the inhibitor rules in force for the two triggers above) and §6 (the same
  setting in the interface and in `pwrtmr`)
- Builds on: [ADR 0004](0004-tier-state-machine.md) §2, [ADR 0005](0005-mutation-journal.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0035](0035-command-line-client.md)
- Issues: #17 (owner decision of 2026-12-06), #464, #536, #465, #466, #109 (pending evidence), #525
  (related: #19, #80, #294)

## Context

An application can ask Windows to keep the displays on, for example a video player or a call. In
this ADR, that is a *display request*.

When the user has enabled it for a monitor, PowerTamer turns that monitor off shortly before the
Windows lock-screen timeout (the *pre-timeout Off* of ADR 0011 §4 and ADR 0039 §2). It exists for
monitors that start a hot-plug loop when Windows turns them off. A DDC/CI command goes straight to
the monitor, so it turns it off even when Windows would have kept it on for a request.

ADR 0011 §4 says that new Off actions respect display requests and presentations, without
distinguishing the lock. On 2026-12-06 the owner decided the opposite for the lock, in #17:

- the pre-timeout Off at lock still turns the monitor off when another application holds a request.
  The lock screen hides the desktop, the lock is an explicit sign that the user is away, and the
  protection against the loop depends on this Off;
- unlocked, new Off actions yield to requests;
- the core records in its log when it saw such a request;
- when Windows itself turns its displays off, it has already taken requests into account;
- evidence was still pending, and the owner reopens the point if it contradicts the decision.

Three points stayed open there: the order between the triggers when a request appears late (point 2),
a fresh check just before the command (point 3), and reading a monitor before turning it back on
(point 4). This ADR proposes an answer to point 2 and, for the setting below, to point 3. The test
before the setting is offered, counting an unknown state as a request, and the check every 60 seconds
were proposals too. The owner accepted them with this ADR on 2026-12-24.

For the monitors that it manages today (opted in and listed in the model table), the code already
turns them off at lock without looking at requests, and does not record them at that moment. No ADR
says it, so work that follows ADR 0011 for #464 would undo it.

On 2026-12-24 the owner added a setting: the monitor still turns off by default, and the user can
choose, monitor by monitor, to leave it on for as long as a request lasts.

What is known about reading requests comes from [desk
research](../research/2026-12-06-locked-session-display.md) of 2026-12-06; none of its experiments
had been run by then. Without elevation, Windows gives one answer for the whole system, not which
application asks. Microsoft documents that the notification state reports "not present" while the
session is locked, which hides a presentation or a full-screen game.

## Decision

### 1. Default: the monitor turns off at lock despite a display request

The pre-timeout Off at lock does not wait for display requests or presentations. This applies to
monitors where the user enabled that Off (off by default, ADR 0039 §2) and only while the session is
locked.

### 2. A setting per monitor: hold back the Off while an application asks

The user can choose, for each monitor, that the pre-timeout Off respects display requests. The
setting is **off by default** and follows the rules of the other choices of ADR 0039 §2: it is bound
to the instance and its connection, it is saved, and no build turns it on. It does not cover
presentations: Windows hides that state while the session is locked.

With the setting on, the core reads the state when the Off is due, just before it sends the command,
and checks the lock state and the current settings again at that moment:

- **a display request is seen:** no Off is sent for that monitor, and the reason is shown;
- **the state cannot be read, or is unknown:** same thing. Unknown never counts as "nobody asks";
- **no request is seen:** the Off is sent as in §1.

Windows sends no event when a request ends. While an Off is held back, the core therefore checks again
every 60 seconds, with one timer for all monitors and the current settings each time. The timer exists
only while the session is locked and Windows reports the displays on. Unlock, displays off, suspend,
or a lock-screen timeout that becomes Never ends it; a change of power source does not restart the
wait. It also ends when no Off is held back any more. If the displays come back on during the same
lock, the pre-timeout Off is scheduled as usual and the setting applies to it, within the limit of one
Off per lock. A check without an Off is not an attempt under the limit of one Off per lock.

The setting only holds back PowerTamer's own Off. It does not keep the monitor on: Windows can still
turn the displays off, and the monitor's chosen mode then applies as ADR 0039 says. A request that
arrives after the last read is not seen; that gap is accepted. Nothing here delays or blocks turning a
monitor back on.

**Condition.** The setting is offered only once a test on Windows shows, with the session locked, that
the core sees another application's display request and its end, both without and with PowerTamer's own
keep-awake active (first two claims below). This is not certain: one third-party test cited in the
research did not see the display flag. Until then the interface and `pwrtmr` do not offer the setting,
and §1 applies. If the test fails, the setting does not ship and the question goes back to the owner.
#464 does not wait for it.

### 3. Order between the triggers

| Trigger | Display request |
|---|---|
| Pre-timeout Off at lock | Ignored by default; respected with the setting of §2 |
| Windows reports its displays off | Not checked again: Windows has already taken requests into account |
| Any other new Off (`Away`, per-monitor timeouts), locked or not | Respected: ADR 0004 §2 and ADR 0011 §4 do not change |

Neither the default nor the setting lifts a veto of ADR 0005, ADR 0011 §4 or ADR 0039 §3: a stream
lease, explicit sleep, console ownership, monitor identity, an unresolved Off and the journal guards
still come first. A forced mode does not change this setting.

### 4. The log says when a request was overridden or respected

When a pre-timeout Off at lock is due, with or without the setting, the core records whether a display
request was seen, not seen or unknown, and what it did. While an Off is held back, it records only
changes. "Not seen" does not mean that none exists. It uses a cause code, never the name or path of a
process. A failed read does not delay an Off under §1.

### 5. The owner's condition stays

If the capture under #109 of what Windows does while locked, with an application holding a display
request, contradicts the reasons in the Context, the owner reopens §1. Any change then goes through a
new ADR.

### 6. When this takes effect

With the mode slice (#464), except the setting of §2, which has its own issue (#536) and its condition.
Until then `dev` keeps the model table (ADR 0039 §7) and its present behavior.

## Not decided here

- **Reading a monitor before turning it back on after a deep sleep** (point 4 of the question in #17).
  It stays with ADR 0012 and #109.
- **The fresh check before an Off while unlocked** (the rest of point 3), and what PowerTamer's own
  keep-awake means there. It stays with #13 and #19.
- **Showing which application keeps the displays on, or turning them off for monitors without a
  pre-timeout Off** (#294).

## Rejected

- **Respect requests at lock by default** (ADR 0011 §4 as written). A forgotten video or a stuck
  request would leave the monitor to Windows' own display-off, the moment that can start the loop.
- **No setting.** The owner wants the behaviors decided here to be defaults that users can change.
- **One setting for all monitors.** The reason to leave one on is often particular to that monitor,
  such as a headset or a webcam on its USB hub.
- **Guess "no request" when the state is unknown.** The setting would then break its promise without
  a word.
- **Hold a display request of PowerTamer's own until the Off.** It would close the gap described
  below, but it would also hide the other applications' requests from the core.
- **An elevated service that lists every request.** It would not remove the last gap of §2, and
  nothing here needs the name of the application.

## Consequences

- The picture itself is not a reason to use the setting: at lock, Windows hides the desktop, so a
  video or a call is not visible on any monitor. What the setting can keep is what depends on the
  monitor being on, such as its speakers or the devices on its USB hub.
- With the default, sound that goes through that monitor, or a headset on its hub, may stop during a
  call. The setting's text says so.
- With the setting on, a monitor that has a hot-plug loop loses part of its protection. When the
  request ends, Windows may turn the displays off before the core's next check. The interface says
  this beside the setting.
- With the setting on, the Off can come long after the lock, when a request ends. If the user is then
  at the lock screen, the monitor turns off in front of them, and the mouse may not wake it before the
  unlock (#525).
- Some applications release their request when the session locks. The Off is then sent even if the
  sound goes on.
- PowerTamer's own keep-awake makes the state unknown to the core today (`UnknownWhileOursActive` in
  `crates/powertamer/src/keep_awake.rs`), and a display hold of ADR 0011 §4 would do the same. The setting
  would then never let the Off go, which is why the condition of §2 covers keep-awake.
- With the default, a request may also stop Windows from turning its displays off. Nothing then tells
  the core that the user is back before the unlock, so the time during which the mouse does not wake
  the monitor (#525) may last until then.
- The check every 60 seconds is a periodic wake-up, limited to the case described in §2.

## Claims to verify

- **Condition for §2:** with the session locked, `CallNtPowerInformation(SystemExecutionState)` shows
  the display request of another application, made with `SetThreadExecutionState` and with
  `PowerSetRequest`, and shows when it ends (experiment T1.1 of the research).
- **Condition for §2:** the display part of that answer stays usable while PowerTamer holds only its
  own *system* request (keep-awake).
- What Windows does at the lock-screen timeout while an application holds a display request, and how
  soon it turns the displays off once the request ends (#109, experiment T1.5).
- With a request held and the default Off sent: whether the monitor comes back at unlock, and whether
  input at the lock screen wakes it.
- What stops when each mode turns a monitor off: its speakers, and the devices on its hub.

## Alignment on acceptance

- [ADR 0011](0011-monitor-capabilities.md) §4 and [ADR 0039](0039-per-instance-monitor-management.md)
  §§2, 3, 4 and 6: dated notes that name this ADR.
- `docs/spec.md`, Monitors: the default at lock, the setting, and its check every 60 seconds as the one
  exception to "Events, no polling".
- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: from proposed to accepted.
- Issues: #17 (its decision points to this ADR), #464 (default and log), #536 (the setting and its test), #465 and #466 (the setting in the
  page and in `pwrtmr`), #80 (its rule on requests, for the lock), #109 (the capture).
