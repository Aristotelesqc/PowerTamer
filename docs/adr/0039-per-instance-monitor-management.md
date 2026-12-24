# ADR 0039: Every monitor is managed per instance, with a persistent user override

- Status: accepted
- Date: 2026-12-21
- Accepted: 2026-12-22
- Partially supersedes: [ADR 0011](0011-monitor-capabilities.md) §1 (the model table as a source
  of advertised support); §2 (for a forced mode only: the suspension of unattended hard off on a
  contradiction, the requalification it requires and the re-test cooldown after a failure); §2
  storage and privacy (what the version 1 intent file means, for downgrade safety, and, for a forced
  mode only, the block of new hard off after a failed evidence transaction, with the matching
  sentence of §4); §3 (session
  risk acceptance, replaced by the forced mode of §3 below); §4 (for a forced Hard off only: the
  current hard-off wake Yes; for an explicitly enabled pre-timeout Off only: the controlled loop
  test and the verified locked-session wake event); §5 (the timing of the table's removal and the migration of the `v0.1.0` behaviour; its rule that
  learned records start empty survives);
  [ADR 0031](0031-monitor-facts-and-vcp-probes.md) §5 (the model table as a safe source)
- Builds on: [ADR 0005](0005-mutation-journal.md), [ADR 0011](0011-monitor-capabilities.md),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md),
  [ADR 0019](0019-monitor-loss-at-return.md), [ADR 0021](0021-dev-before-first-release.md),
  [ADR 0025](0025-update-modes-pinning-downgrade.md),
  [ADR 0031](0031-monitor-facts-and-vcp-probes.md), [ADR 0035](0035-command-line-client.md)
- Issues: #460 (this decision), #459, #461–#467, #16, #17, #18, #52

## Context

ADR 0011 replaces the per-model quirks table with per-instance discovery, learning from complete
Off/wake cycles, a mode chosen per monitor and a guided test. It keeps the table for the `v0.1.0`
build and retires it afterwards (§5). None of ADR 0011 is implemented on `dev` (checked at
97633e7): the core still decides eligibility for a protective Off from
`crates/powertamer/src/monitors/quirks.rs`, whose only entry is the owner's reference monitor
(`AUS2700`, DisplayPort hot-plug loop). No release has shipped
([ADR 0021](0021-dev-before-first-release.md)).

On 2026-12-21 the owner decided, on #459, that:

1. every monitor follows the per-instance method of ADR 0011, with no model list, before the first
   official release;
2. the user can override what was learned, and the override persists across restarts;
3. the reference monitor moves to the new path as a forced hard Off with its current settings.
   The owner clarified on 2026-12-22 (#459, #468) that this is a one-time setup on the owner's
   existing installation only; no build converts anything.

ADR 0011 does not allow (1) before `v0.1.0` ships, and limits any acceptance of hard-off risk to
one session that ends at restart, sign-out, suspend or contradictory evidence (§3). For the
reference monitor, that limit would hand the display back to Windows display-off after every
restart or contradiction, which is the trigger of its hot-plug loop.

## Decision

### 1. No model list decides what PowerTamer may do

- The per-model quirks table is removed as a source of advertised support, eligibility, default
  settings or command choice. Advertised support comes from the user's declarations (ADR 0011 §1),
  the Windows facts of ADR 0031 §2 (not as DDC/CI support) and per-code probe results as probed
  support (ADR 0031 §§3, 5). None of them authorizes a write. Windows facts, probe results, learned
  evidence and write authorization stay separate. Without any source, support is `unknown`.
- The removal happens before the first official release. No published build contains the table.
  `dev` builds keep it only until the mode slice (#464) ships under §5.
- The preventive probe exclusion list of [ADR 0031 §5](0031-monitor-facts-and-vcp-probes.md#5-safe-sources-and-mitigations-around-probing)
  is not a quirks table: it only withholds probes and stays.
- A model ID remains usable for discovery, display and redacted evidence (ADR 0011 storage and
  privacy). It never authorizes a write.

### 2. One choice per monitor, with defaults

*Extended on 2026-12-24 by [ADR 0045](0045-display-requests-at-lock.md#2-a-setting-per-monitor-hold-back-the-off-while-an-application-asks)
§2 (in effect with #536): one more setting per monitor, off by default, holds back the pre-timeout
Off at lock while an application asks to keep the displays on, or while that state is unknown. It is
offered only once a test on Windows passes.*

Each monitor instance, bound to its identity and connection (ADR 0011 §1), has one choice:
**Leave to Windows**, **Standby** (`0xD6 = 4`) or **Hard off** (`0xD6 = 5`).

- **Default: Leave to Windows.** Picking Standby or Hard off is the per-instance opt-in of
  ADR 0011 §4; picking Leave to Windows is the opt-out. The interface shows, beside the choice,
  what the core does now and why.
- **Standby** may be sent to an opted-in monitor while its standby results are `unknown`; its
  cycles build the evidence of ADR 0011 §2. After a No or Unreliable standby wake result,
  ordinary Standby is blocked with its reason and the monitor stays with Windows, unless the
  user forces Standby under §3. A per-instance setting, off by default, asks for a guided test
  before the first Standby.
- **Unattended Hard off** is sent only with a current hard-off wake Yes for the instance and connection:
  three consecutive usable observations under ADR 0011 §2, from normal use or guided tests.
  Standby evidence never qualifies Hard off. One supervised trial authorizes only that trial
  (ADR 0011 §3); its observations count toward the Yes like any other. Without the Yes, Hard off
  needs a forced mode (§3).
- When the chosen mode is not eligible, the core leaves the monitor to Windows, sends no
  substitute command and publishes the reason (ADR 0011 §4).
- The command, the timing and the wake are separate settings. Wake at the lock screen defaults to
  off. The pre-timeout Off at lock (ADR 0011 §4) is a separate choice, off by default, with a lead
  time of 10 seconds. The Off comes the lead time before the active lock-screen timeout; when that
  timeout is at most twice the lead time, it comes at half the timeout, and never earlier than one
  second after lock. A Windows timeout set to Never schedules none. No default comes from a
  model.
- A choice made on one connection does not apply on another. When the connection changes, or a
  confirmed replacement is detected, the monitor goes back to Leave to Windows, with a notice,
  even where its old mode would be eligible at once. A missing or ambiguous identity suspends the
  choice until continuity is established; a returning path alone does not establish it.

### 3. A forced mode overrides what was learned, and persists

*Extended on 2026-12-24 by [ADR 0045](0045-display-requests-at-lock.md#3-order-between-the-triggers)
§3 (in effect when #464 ships): it gives "the inhibitor rules in force for the Off trigger" below
for the pre-timeout Off at lock and for the Off sent when Windows reports its displays off. The first
ignores display requests and presentations by default (note on §4); the second does not check them
again. A forced mode does not change the setting of ADR 0045 §2.*

The user can force Standby or Hard off on one monitor through a separate action that names the
mode, explains physical recovery and asks the user to confirm that the monitor's power button, or
another display with working input, is within reach. That confirmation replaces the independent
recovery path ADR 0011 §3 required for accepting unattended hard-off risk. The
session risk acceptance of ADR 0011 §3 is retired; the forced mode replaces it.

A forced mode:

- applies its command at Windows display-off, and at the pre-timeout Off at lock when that is
  enabled (§4), without the learned result §2 would require, and despite a No or Unreliable
  result;
- does not change the wake at lock, the pre-timeout Off or the lead time. Forcing Standby never
  allows Hard off: changing the mode ends the force, and forcing Hard off is its own action;
- persists across core restart, sign-out, suspend and update, once durably saved. A failed save
  of the force or of the settings it depends on blocks new forced writes and is shown. A failed
  evidence transaction does not block a forced mode, because a forced mode does not rely on
  cached evidence; the failure is shown and the evidence is treated as `unknown`;
- ends when the user clears it or opts the monitor out, and when §2 sends the monitor back to
  Leave to Windows (connection change, confirmed replacement). It never moves to another monitor
  or connection;
- survives a contradiction. Learning still records the cycle, marks the property Unreliable and
  invalidates queued work; the queued write is authorized again against the current generation
  before dispatch, and may then proceed under the force. The interface, the tray status and
  `pwrtmr` show that the evidence contradicts the forced mode until the user confirms or clears
  it. This notice is separate from the ADR 0019 loss alert;
- skips the requalification and the re-test cooldown of ADR 0011 §2. A per-instance setting, off
  by default, keeps the cooldown under a forced mode.

A forced mode cannot lift, and no setting, developer mode or advanced option lifts:

- the ban on the DDC/CI capabilities request ([ADR 0031 §1](0031-monitor-facts-and-vcp-probes.md#1-the-ban-on-the-capabilities-request-stays-and-also-covers-a-users-request));
- the limit on written codes: `0xD6`, and `0x10` for dim-only only. Other codes wait for #296 and
  their own decision ([ADR 0031 §4](0031-monitor-facts-and-vcp-probes.md#4-writes-of-new-codes-are-out-of-scope-296));
- restore and recovery, which neither evidence nor a forced mode can delay or block (ADR 0005,
  ADR 0011 §4, ADR 0012, ADR 0019);
- an unresolved prior Off, which still bars a new Off for the instance (ADR 0019 §2);
- an unambiguous instance identity and continuity for every new write (ADR 0005 §1,
  ADR 0011 §1);
- one unattended Off per instance per lock, 60 seconds between attempts, and a new lock after a
  core restart before unattended hard off resumes (ADR 0011 §2);
- the yield to a remote-stream lease, explicit sleep, console ownership, the inhibitor rules in
  force for the Off trigger, and the journal guards of ADR 0005;
- the probe exclusion list and probe guards of ADR 0031.

### 4. The pre-timeout Off at lock can be enabled without verified wake

*Partially superseded on 2026-12-24 by [ADR 0045](0045-display-requests-at-lock.md#1-default-the-monitor-turns-off-at-lock-despite-a-display-request)
§§1–2 (in effect when #464 ships, the setting of §2 with #536): "the yields" below no longer include
display requests and presentations for the pre-timeout Off at lock, except display requests on a
monitor where the user turned on the setting of ADR 0045 §2. The other yields stay.*

ADR 0011 §4 makes the pre-timeout Off at lock wait for a controlled loop test and a verified
locked-session wake event. The user can enable it for one monitor before those are available.
The interface then says which of the two are missing, that wake at the lock screen may not work,
and how to recover with the power button. Everything else in ADR 0011 §4 holds: no deadline when
the timeout is Never, wake only from `probable_local` input on the physical console, the yields,
and no Off over an unowned DPMS state (the DPMS upgrade is retired).

### 5. No build migrates anything; the owner's installation is set up once by hand

- **Clean installation**, meaning no existing PowerTamer configuration, evidence or journal for
  the user. Every monitor starts on Leave to Windows, with no opt-in, forced mode,
  pre-timeout Off or other protective Off, including a clean install of a `dev` build on the same
  PC with the same monitor. The new build reads no authorization from the version 1 file or from
  the table: without saved settings under §2, a monitor is left to Windows.
- **No machine-specific setup in the product.** No source, build flag, bundled configuration,
  installer or first-run logic converts a previous protection or recognizes a monitor. Neither
  hardware detection nor the release channel triggers any setup. Normal updates keep saved
  settings, and clearing them never recreates them.
- **The owner's existing dogfooding installation.** The agent that installs the first build with
  the mode slice (#464) converts its current protection, once, into ordinary per-instance settings
  before replacing the working build:
  1. back up the local configuration, and identify the exact instance and connection that are
     actually protected; a model match or a version 1 opt-in alone is not enough;
  2. write that instance's settings: Hard off forced, pre-timeout Off at lock, its lead time
     (10 seconds today) and its actual saved wake-at-lock value (an explicit false stays false);
     leave the other monitors alone and keep pending journal records;
  3. check that the candidate build resolves those settings to the same Off command, Off time at
     lock and wake-at-lock behaviour, except for the DPMS upgrade at display-off that ADR 0011 §4
     retires; if identity, persistence or equivalence cannot be shown, keep the working build;
  4. verify lock, wake and crash recovery locally, with a way back to the working build.

  The identifiers and the resulting settings stay on that PC, outside Git and distributed
  artifacts. Its learned records start empty.
- **Older builds.** The version 1 file keeps `opted_in` true only for an instance whose choice is
  Hard off, and mirrors the wake-at-lock value. A Standby or Leave to Windows choice is written
  as not opted in there, so an older build that ignores the new files cannot turn it into Hard
  off.
- **Removal.** The table code is removed in the mode slice. The owner's setup above runs before
  that build replaces the working one, and the run on the reference PC shows that the hot-plug
  loop stays stopped and that recovery works during the pre-timeout gap and after a crash.

### 6. The interface and the command line expose the same choices

*Extended on 2026-12-24 by [ADR 0045](0045-display-requests-at-lock.md#2-a-setting-per-monitor-hold-back-the-off-while-an-application-asks)
§2: the Monitors page and `pwrtmr` also expose its setting, once its test on Windows passes (#536).*

The Monitors page and `pwrtmr` (ADR 0035) expose the same actions: the mode, forcing and clearing
it, wake at lock, the pre-timeout Off and its lead time, the guided-test and cooldown preferences,
resetting what was learned for one monitor, and the guided test of ADR 0011 §3 where it needs no
on-screen answer. Refusals use the same reason codes. The first build that can apply a forced mode
also shows it and lets the user clear it, at least through `pwrtmr` and a notice, even if the full
page (#465) comes later.

### 7. When this takes effect

Acceptance makes these rules the target of #461–#467. They take effect, and ADR 0011's
conditional amendments to ADR 0004, ADR 0005 and ADR 0006 take effect with them, when the mode
slice (#464) ships. Until then `dev` keeps the table.

## Rejected

- **Keep the table for the first release.** Only the reference monitor could be protected, and
  the first release would publish the rule ADR 0011 already rejected.
- **Session-only risk acceptance (ADR 0011 §3 as written).** After each restart or contradiction
  the reference monitor would go back to Windows display-off, which triggers its loop.
- **Migrate at start-up.** An automatic conversion would put machine-specific behaviour in every
  build, and an interrupted conversion retried at the next start could leave the reference
  monitor with Windows display-off, which brings back its loop. A version 1 opt-in on a model
  outside the table never sent an Off, so converting it would grant a power the user never had.
- **A forced mode that also bypasses identity, ownership or recovery rules.** It is a choice about
  one known monitor; it cannot be trusted for another monitor or delay a restore.

## Consequences

- The first release manages any monitor the user opts in, with learning, instead of one model.
- A user can keep a mode that the evidence does not support. The cost is a possible manual wake
  with the monitor's power button; the interface says so before forcing.
- README, spec (Monitors) and AGENTS.md describe the model table today. They are aligned when this
  decision is accepted, with the notes in ADR 0011 and ADR 0031.

## Claims to verify

- On the owner's dogfooding installation, after the one-time setup of §5: the forced Hard off
  keeps the hot-plug loop stopped across restart, sign-out, sleep and an update; recovery works
  during the pre-timeout gap and after a crash.
- On a clean install of the same build on the same PC: every monitor is on Leave to Windows, and
  no opt-in, forced mode or protective Off is sent until the user chooses one.
- A connection change (another port, a dock) sends the monitor back to Leave to Windows with the
  reason shown, including when its old Standby choice would be eligible.
- A confirmed exhausted loss after Off under a forced mode raises the ADR 0019 alert (one balloon
  per incident per core session, with its restart exception) and keeps the forced mode. An
  unknown discovery result is not a loss.
- An older build reading the version 1 file after the user chose Standby sends no Off.
- Tests: one successful trial, incomplete and negative trials, and a mode switch never authorize
  unattended Hard off without a Yes or a force.
