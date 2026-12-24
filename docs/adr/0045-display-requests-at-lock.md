# ADR 0045: At lock, the pre-timeout Off ignores display requests by default, with a setting per monitor

- Status: proposed
- Date: 2026-12-24
- Partially supersedes: [ADR 0011](0011-monitor-capabilities.md#4-apply-authorized-modes-and-recover-owned-changes)
  §4 (the yield of new Off actions to display-required and presentation inhibitors), for the
  pre-timeout Off at lock only
- Extends: [ADR 0039](0039-per-instance-monitor-management.md) §2 (one more setting per monitor), §3
  (this ADR gives the inhibitor rule in force for the pre-timeout Off at lock) and §6 (the same
  setting in the interface and in `pwrtmr`)
- Builds on: [ADR 0004](0004-tier-state-machine.md) §2, [ADR 0005](0005-mutation-journal.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0035](0035-command-line-client.md)
- Issues: #17 (owner decision of 2026-12-06), #464, #465, #466, #109 (pending evidence), #525
  (related: #19, #294)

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
- evidence was still pending, and the owner reopens the point if it contradicts the decision.

The code does this today, without the log entry. No ADR says it, so work that follows ADR 0011 for
#464 would undo it.

On 2026-12-24 the owner added a setting: the monitor still turns off by default, and the user can
choose, monitor by monitor, to leave it on for as long as a request lasts.

What is known about reading requests comes from
[desk research](../research/2026-12-06-locked-session-display.md); none of its experiments has been
run. Without elevation, Windows gives one answer for the whole system, not which application asks.
While the session is locked, the notification state reports "not present", which hides a
presentation or a full-screen game.

## Decision

### 1. Default: the monitor turns off at lock despite a display request

The pre-timeout Off at lock does not wait for display requests or presentations. This applies to
monitors where the user enabled that Off (off by default, ADR 0039 §2) and only while the session is
locked.

### 2. A setting per monitor: leave it on while an application asks

The user can choose, for each monitor, that the pre-timeout Off respects display requests. The
setting is **off by default** and follows the rules of the other choices of ADR 0039 §2: it is bound
to the instance and its connection, it is saved, and no build turns it on.

With the setting on, when the pre-timeout Off is due:

- **a display request is seen:** the core sends no Off for that monitor and shows the reason. While
  the session stays locked and Windows reports the displays on, it checks again 60 seconds later,
  with one timer for all monitors. When no request is seen any more, the Off is sent. A check without
  an Off is not an attempt under the limit of one Off per lock;
- **the state cannot be read, or is unknown:** the core treats it as a request, as ADR 0004 §2 does.
  An unknown state never counts as "nobody asks";
- **no request is seen:** the Off is sent as in §1.

The setting covers what the core can see, which is display requests. A presentation or a full-screen
program that holds no request does not count while the session is locked.

The setting only holds back PowerTamer's own Off. It does not keep the monitor on: Windows can still
turn the displays off, and the monitor's chosen mode then applies as ADR 0039 says.

**Condition.** The setting is offered only once a test on Windows shows that the core sees another
application's request while the session is locked (first claim below). Until then the interface and
`pwrtmr` do not offer it, and §1 applies. #464 does not wait for it. A user who wants Windows to
decide can already leave the pre-timeout Off disabled.

### 3. Order between the triggers

| Trigger | Display request |
|---|---|
| Pre-timeout Off at lock | Ignored by default; respected with the setting of §2 |
| Windows reports its displays off | Not checked again: Windows has already taken requests into account |
| Any Off while unlocked (`Away`, per-monitor timeouts) | Respected, as ADR 0004 §2 and ADR 0011 §4 say |

Neither the default nor the setting lifts a veto of ADR 0005, ADR 0011 §4 or ADR 0039 §3: a stream
lease, explicit sleep, console ownership, monitor identity, an unresolved Off and the journal guards
still come first. A forced mode does not change this setting.

### 4. Check again just before the command

Where this ADR or ADR 0011 makes an Off yield to requests, the state read when the timer was armed is
not enough. The core reads it again just before it sends the command, together with the lock state and
the current settings. A request, or an unknown state, cancels that Off. This check never delays or
blocks turning a monitor back on.

A request that arrives between this last check and the command is not seen. That gap is accepted.

### 5. The log says when a request was overridden or respected

At each pre-timeout Off at lock, with or without the setting, the core records whether a display
request was seen, not seen or unknown, and what it did. It uses a cause code, never the name or path
of a process. A failed read does not delay an Off under §1.

### 6. The owner's condition stays

The default of §1 was decided with evidence still pending: what Windows does while the session is
locked and an application holds a display request, to be captured under #109. If that capture
contradicts the reasons in the Context, the owner reopens §1. Any change then goes through a new ADR.

### 7. When this takes effect

§1 is what the core does today. The rest ships with the mode slice (#464) or after it, §2 under its
condition. Until #464 ships, `dev` keeps the model table (ADR 0039 §7).

## Not decided here

- **Reading a monitor before turning it back on after a deep sleep** (point 4 of the question in #17).
  It stays with ADR 0012 and #109.
- **Showing which application keeps the displays on, or turning them off for monitors without a
  pre-timeout Off** (#294).

## Rejected

- **Respect requests at lock by default** (ADR 0011 §4 as written). A forgotten video or a stuck
  request would leave the monitor to Windows' own display-off, the moment that starts the loop.
- **No setting.** The owner wants the behaviors decided here to be defaults that users can change.
- **One setting for all monitors.** The reason to leave one on is often particular to that monitor,
  such as a headset or a webcam on its USB hub.
- **Guess "no request" when the state is unknown.** The setting would then break its promise without
  a word.
- **Hold a display request of PowerTamer's own until the Off.** It would close the gap described
  below, but it would also hide the other applications' requests from the core.
- **An elevated service that lists every request.** It would not remove the last gap of §4, and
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
- PowerTamer's own keep-awake makes the state unknown to the core today
  (`crates/powertamer/src/keep_awake.rs`, `UnknownWhileOursActive`). With the setting on and
  keep-awake active, the pre-timeout Off is therefore not sent. The interface shows that reason.
- With the default, a request may also stop Windows from turning its displays off. Nothing then tells
  the core that the user is back before the unlock, so the time during which the mouse does not wake
  the monitor (#525) may last until then.
- The check every 60 seconds runs only while the session is locked, a request is seen or unknown, and
  the displays are on.

## Claims to verify

- **Condition for §2:** with the session locked, `CallNtPowerInformation(SystemExecutionState)` shows
  the display request of another application, made with `SetThreadExecutionState` and with
  `PowerSetRequest`, and shows when it ends (experiment T1.1 of the research).
- Whether the display part of that answer stays usable while PowerTamer holds only its own *system*
  request. If it does, keep-awake no longer makes it unknown.
- What Windows does at the lock-screen timeout while an application holds a display request, and how
  soon it turns the displays off once the request ends (#109, experiment T1.5).
- With a request held and the default Off sent: whether the monitor comes back at unlock, and whether
  input at the lock screen wakes it.
- What stops when each mode turns a monitor off: its speakers, and the devices on its hub.

## Alignment on acceptance

- [ADR 0011](0011-monitor-capabilities.md) §4 and [ADR 0039](0039-per-instance-monitor-management.md)
  §§2, 3 and 6: dated notes that name this ADR.
- `docs/spec.md`, Monitors: the default at lock and the setting.
- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: from proposed to accepted.
- Issues: #464 (default, check before the command, log), #465 and #466 (the setting in the page and
  in `pwrtmr`), #109 (the capture).
