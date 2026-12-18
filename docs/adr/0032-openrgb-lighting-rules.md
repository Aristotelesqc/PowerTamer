# ADR 0032: OpenRGB lighting rules through the local SDK server

- Status: accepted
- Date: 2026-12-17
- Accepted: 2026-12-18
- Builds on: [ADR 0004](0004-tier-state-machine.md) (tiers and display state),
  [ADR 0005](0005-mutation-journal.md) and [ADR 0016](0016-persistent-mutations.md) (what is owned
  and how it is recovered), [ADR 0006](0006-contracts-protocol-mock.md) (section contracts),
  [ADR 0013](0013-collection-layer.md) (event delivery), [ADR 0014](0014-profiles.md) (profile
  and trigger precedence), [ADR 0023](0023-main-application-interface.md) (main interface)
- Issues: #70 (OpenRGB integration), #59, #13, #36, #364

## Context

The owner runs OpenRGB and the PC lights stay on all night while the displays are off. He wants
the lights off when Windows turns the displays off and back on when they wake. He also wants the
integration to go further: rules tied to PowerTamer events, a configurable choice of what each
rule does, and a Lighting page. Issue #70 already specifies a light integration, not a lighting
engine, and an independent review of #70 (2026-11-30) asked for clear ownership and restore
semantics because OpenRGB cannot always say which profile is active.

Facts checked in OpenRGB's `NetworkProtocol.h` (master, SDK protocol version 6):

- The SDK server listens on TCP port 6742 (default) after the user starts it. Packets start with
  the `ORGB` magic, then device index, packet ID and size.
- Profile packets exist: get profile list (150), save profile (151), load profile (152), delete
  profile (153), get active profile (156). Profile support dates from SDK protocol 2. The active
  profile query and its notifications are newer; this ADR treats them as optional and checks the
  negotiated version.
- A load packet gets no reply, whether or not the profile exists.
- There is no "unload profile" or "turn lights off" packet. "Off" is an ordinary profile.
- The server has no authentication.

## Decision

### 1. A bounded client of the local SDK server

- PowerTamer connects only to the loopback address (`127.0.0.1`), on OpenRGB's default SDK
  port 6742. The port is not a setting in this slice; making it one needs an amendment. No host
  name or remote address is configurable, stored or accepted from any input.
- The client negotiates the protocol version and requires profile support. It sends only these
  packets: protocol version (40), client name (50), get profile list (150), load profile (152),
  get active profile (156, only when the negotiated version offers it) and, on an explicit user
  action only, save profile (151). It never sends a device, LED, colour, mode, zone, plugin,
  settings, delete or upload packet in this slice. A closed allowlist in code and tests
  enforces this; widening it (for example for the §8 takeover) needs an amendment to this ADR.
- Save profile exists so that the user can capture the current lighting as a named profile from
  the Lighting page. It refuses a name that already appears in the profile list.
- The client is a small first-party implementation on `std::net` with no new dependency. Existing
  Rust crates are complete LED-control clients, which is the scope this ADR excludes.
- The client runs on a dedicated worker with a 1 s connect timeout and a 2 s read and write
  timeout, one attempt per triggering event, no tight retry and no polling. It never runs on the
  window message loop and never delays monitor off or restore (ADR 0004, ADR 0012).

### 2. Configuration, with no built-in profile names

- The integration is off by default. Turning it on grants nothing else.
- PowerTamer ships no profile name. Every profile is chosen by the user from the list the server
  returns. A stored name that is no longer in the list is shown as missing, never silently
  replaced.
- A **base profile** is the profile PowerTamer loads when no rule is active. The user must choose
  it before any rule can run, because OpenRGB cannot report or restore a previous state
  (§5). The Lighting page offers to capture the current lighting as the base profile.
- A **rule** is one trigger and one profile to load while it is active. A rule has no exit
  profile of its own: when it stops being active, the resolved target is recomputed (§4).
- Rules and the base profile live in the core's settings. Rule lists, names and profile lists are
  user data, not message catalog strings (ADR 0003).

### 3. Triggers

The trigger set is closed and each trigger comes from an observation the core already has:

| Trigger | Source | Slice |
|---|---|---|
| `display_off` | Windows console display state is `Off` (ADR 0004) | first |
| `tier` (`Active`, `Away`, `Drowsy`) | effective tier (ADR 0004) | later, once tiers are testable in the interface |
| `profile` | active PowerTamer profile (ADR 0014) | second |
| `session_locked` | session lock (ADR 0004 §§2–3) | second |
| `suspend`, `shutdown` | power events | not a rule: handled by §6 |

A new trigger needs an amendment. Schedules, running applications and power source wait for the
trigger boundary that ADR 0014 §2 reserves.

### 4. Resolution

- The core keeps the set of active rules and resolves one **target** profile: the active rule
  with the highest priority, or the base profile when none is active.
- **Priority.** The rules of priority between triggers below decide which active rule wins.
- The core sends a load command only when the resolved target changes. A repeat of the same
  target sends nothing. One worker thread runs the commands one at a time and a command's result
  is handled before the next starts, so no stale result can arrive in this slice.
- Rules never flicker: leaving one rule and entering another sends one command for the new
  target, not an exit followed by an enter.

#### Priority between triggers

The first use case is a PC left on overnight: the displays go off and the lights must go off with
them, whatever else PowerTamer is doing. The tier can change while the displays are off, and lock
or suspend events can arrive in any order.

1. **`display_off` outranks every other lighting trigger.** While Windows reports the console
   display state as `Off` and a `display_off` rule exists, its profile is the target. Tier,
   profile and lock changes during that time update the remembered state but send no command.
2. **Display `On` recomputes, it does not blindly return to the base profile.** When the state
   becomes `On`, the target is resolved again from the remaining active rules (for example a
   `Drowsy` rule that is still active), falling back to the base profile only when none is.
3. **`Dimmed` is not `Off`.** It changes nothing: if the displays were off, the off state and its
   target are kept until the state becomes `On`, whatever other trigger resolves meanwhile.
4. **Only the Windows console display signal counts.** A monitor that PowerTamer itself powers
   off over DDC/CI under ADR 0004 is not this signal. Whether Windows reports `Off` then is to
   be measured. A `tier` rule could cover that case later, but tiers are not yet testable in
   the interface, so that case is not covered by the first slice.
5. **Unknown state at start.** Until startup reconciliation (ADR 0004) gives a display state,
   nothing is sent. The first resolution uses that state.
6. **A user quit or disable still restores.** The final base-profile load of §6 applies even if
   the display is off at that moment, because PowerTamer no longer holds the rule that justified
   the change. A Windows shutdown, restart or logoff does not restore (§6).
7. **Order of other triggers.** Among `tier`, `profile` and `session_locked`, the manual or
   specific selection wins, then the active tier rule, then the lock rule, following ADR 0014 §2.
   The owner can change this order only through a later decision.

Worked example (no flicker, testable). Rules: display-off loads `N`; a tier rule for `Drowsy`
loads `D`; base profile `B`. Start: displays on, tier `Active`, nothing loaded by PowerTamer.

| Event | Resolved target | Command sent |
|---|---|---|
| Console display state `Off` | `N` (display-off wins) | load `N` (1) |
| `Dimmed` | unchanged: Dimmed does not clear the off state | none |
| Tier becomes `Drowsy` | still `N` (display-off outranks the tier rule) | none |
| Console display state `On` | `D` (the tier rule still active) | load `D` (2) |

Two commands in total, and `N` is loaded exactly once. If the tier had not changed, `On` would load
`B` (one command, same count). A command that fails is retried at the next event and the target is
not considered loaded (§5). The lock rule can never turn lights on over a sleeping display. Rule 4
leaves a gap in the first slice: lights stay on if only DDC/CI powers the screens off. Measure it
(issue #70) before relying on it.

### 5. Ownership and recovery

- Loading a profile is an owned change under ADR 0016 §1, "Other device or configuration
  changes". The journal records the integration enabled state, the base profile, the profile last
  requested, the time and the outcome. The **restore target is always the user's base profile**,
  never "the previous state", which OpenRGB cannot tell us.
- OpenRGB sends no reply to a load packet and ignores an unknown profile name. A sent load is
  therefore not proof of the real state. The state is **verified** only when the server supports
  the active profile query and it names the requested profile. Otherwise the interface says
  "requested, not verified". The client checks that the name is in the profile list before it
  sends the load.
- After a load, if the active profile query names another profile, the target is not in place.
  PowerTamer records the mismatch, keeps any restore owed and tries again at the next eligible
  event. It does not poll, so it cannot tell a change made in OpenRGB from a load that did not
  take, and it shows the observation on the page.
- If a command fails while lights are owed back to the base profile, the journal keeps the
  restore as owed. It is retried at the next event, at core start and on the page's **Retry**
  action, never on a timer.

### 6. Lifecycle

- Core start: an owed restore found in the journal waits for the first display state from startup
  reconciliation (§4, priority rule 5). If the displays are on, load the base profile once; if they
  are off, the display-off rule decides and the debt stays journaled. Otherwise send nothing; the
  first target is resolved from current observations at startup reconciliation.
- Disabling the integration, an explicit user quit (the tray menu or `core.quit`) and uninstall each
  send at most one final load of the base profile when a restore is owed, then stop. A failed final
  load leaves the debt in the journal. The offline uninstall path does not do this yet (#364).
- A Windows shutdown, restart or logoff (`WM_ENDSESSION`) sends nothing to OpenRGB and does not
  wait for it: the owed restore stays in the journal and is paid at the next start, once the
  display state is known. A night-time restart therefore never turns the lights on. Suspend sends
  nothing either; the display state after resume decides.
- OpenRGB not running, server stopped or protocol too old: the page shows "OpenRGB not
  reachable" or the cause. Nothing else in PowerTamer changes behaviour.

### 7. Contract and interface

- A `lighting` section (ADR 0006) carries the integration state, reachability, protocol version,
  the profile list, the active profile when known, rules, base profile and last outcomes. Writes
  change the settings and request **Retry** and **Capture current lighting** actions.
- The Lighting page lives under Hardware in the main interface (ADR 0023). The exploratory mock
  carries it first and the real capability is promoted on the owner's order, as for every page.

### 8. Coexistence with OpenRGB's own startup and profile settings

PowerTamer and OpenRGB can both change the lighting. Read from OpenRGB's source (`ProfileManager.cpp`,
`OpenRGBDialog.cpp`, `AutoStart-Windows.cpp`, master): OpenRGB keeps in its own settings file
(`OpenRGB.json`) a `ProfileManager` group with `open_profile`, `exit_profile`, `suspend_profile`,
`resume_profile`, `service_startup_profile` and `service_shutdown_profile`, and an `AutoStart` group
(start at login through a shortcut in the Windows Startup folder, start minimized, custom command
line arguments such as `--profile`). OpenRGB has no scheduler of its own: schedules come from
plugins or from Windows tasks outside OpenRGB.

- **Detect and show, never edit silently.** While the integration is on, the Lighting page lists
  the OpenRGB settings above that are set and says which can fight a PowerTamer rule (for example a
  suspend or resume profile around a display-off rule). PowerTamer states that its rules decide the
  lighting while the integration is on.
- **Import is read-only and explicit.** The page can propose rules from what it finds: the open
  profile as the base profile, and suspend and resume profiles as later rules. What does not map
  (exit profile, plugin schedules, Windows tasks, custom arguments) is listed as "not imported".
  Nothing is created until the user accepts each proposal.
- **Why PowerTamer takes the scheduling.** The owner's experience is that OpenRGB's own
  suspend, resume and startup options are unreliable because they depend on how Windows delivers
  those events to OpenRGB. PowerTamer's rule engine already observes those events (ADR 0004,
  ADR 0013) and becomes the single scheduler while the integration is on.
- **Takeover is a separate user action with a backup.** It clears the conflicting OpenRGB settings
  only through an OpenRGB mechanism that is safe while OpenRGB runs (its SDK settings packets, to
  verify, which needs the §1 allowlist amended) or with OpenRGB closed. It records the previous
  values in the journal so that turning the integration off can put them back, and it never touches
  an OpenRGB file that OpenRGB may rewrite on exit. The takeover is not part of the first slice.
- **Not decided here:** how to detect plugin schedulers and Windows tasks. They are reported as
  "possible conflict, not checked" until a reviewed detector exists.

### 9. Target architecture: lighting rules and meta-profiles

The display-off rule of this ADR is the first case of a general **lighting rule engine**. It is the
direction, not part of the first slice, and each step needs its own review.

- **Rules.** A rule is a trigger, an optional condition and a target OpenRGB profile (§§3–4). The
  closed trigger set grows with tiers (ADR 0004), PowerTamer profiles (ADR 0014), lock, suspend and
  resume. Priority stays fixed and documented (§4).
- **OpenRGB profiles stay "zone behaviour".** An OpenRGB profile describes what each device and zone
  does. PowerTamer never edits it (§1).
- **Lighting meta-profiles.** A named set of rules (and its base profile) that the user can save and
  switch, and that an ADR 0014 profile can reference as one more module, so that tiers and profiles
  can bring their own lighting. This needs the lighting module to be registered under ADR 0014 §1.
- **Tiers.** Tier rules wait until tiers are testable in the interface; the resolver already
  isolates priority so that adding them changes no other rule.
- **Windows Dynamic Lighting (Settings, Personalization, Dynamic lighting).** Windows 11 controls
  devices that implement the HID LampArray standard, and its "Background light control" setting
  orders which app controls the lights. Community reports show OpenRGB and Dynamic Lighting
  fighting over the same devices, and other RGB services (vendor apps) can also override either.
  PowerTamer's rules do not talk to LampArray in this ADR. A later decision will pick one of:
  show the Windows setting and its state next to the Lighting page and ask the user to choose one
  controller, or add a second backend that drives LampArray devices directly, behind the same rule
  engine. Until then the page may only report that Dynamic Lighting is active, when it can be read.
  Sources are community reports; no official Microsoft or OpenRGB document on the interaction was
  found, so this stays a claim to verify.

### 10. Finding, installing and updating OpenRGB

- **Several copies.** OpenRGB can be installed or portable, and several copies can run. PowerTamer
  lists the OpenRGB processes it can see with their executable paths and the SDK port each listens
  on, warns when more than one runs or two share a profile folder, and talks only to port 6742
  (§1). It never stops or starts an OpenRGB process on its own.
- **Install.** When no OpenRGB is found, the Lighting page can offer an install the user starts,
  with `winget install --id OpenRGB.OpenRGB --exact --source winget` (package ID to re-check at
  implementation time). It states that the installer may ask for elevation, that some devices need
  OpenRGB's SMBus driver or elevated mode, and that OpenRGB's SDK server still has to be started.
- **Updates.** PowerTamer may notify that a newer OpenRGB exists and offer a user-started
  `winget upgrade`. It never updates OpenRGB on its own, because an update can change the SDK
  protocol or device detection (§1 negotiates the version and refuses what lacks profile support).

## Rejected

- Launching `OpenRGB.exe` with a profile argument for each change: slow, spawns processes and
  cannot report errors.
- Sending LED colours or modes directly to turn lights off: makes PowerTamer a lighting driver,
  needs a device model and cannot restore what OpenRGB was showing.
- Hard-coded profile names such as "Off" and "Normal": the owner chooses what each rule loads.
- Another RGB suite: each is its own integration decision.

## Consequences

- The user must start the SDK server in OpenRGB and have at least a base profile; the page
  says so and can create the base profile from the current lighting.
- Exact previous-state restoration is impossible; the base profile is the documented fallback.
- The `lighting` section and mock fixtures are new contract surface.

## Claims to verify

- Whether OpenRGB's SDK settings packets (get and modify settings, protocol 6) can read and clear the
  `ProfileManager` and `AutoStart` keys from a local client while OpenRGB runs, and whether OpenRGB
  rewrites `OpenRGB.json` on exit.

- The active profile query (156) and its protocol version on the owner's OpenRGB build.
- That the SDK server stays reachable while Windows has displays off, and the time to load a
  profile with the owner's devices.
