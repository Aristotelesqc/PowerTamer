# ADR 0039: Every monitor is managed per instance, with a persistent user override

- Status: proposed
- Date: 2026-12-21
- Partially supersedes: [ADR 0011](0011-monitor-capabilities.md) §1 (the model table as a source
  of advertised support), §3 (the session-only limit of risk acceptance, for a forced mode only),
  §4 (the evidence and verified-wake conditions, for a forced mode only) and §5 (timing and
  migration of the model table); [ADR 0031](0031-monitor-facts-and-vcp-probes.md) §5 (the model
  table as a safe source)
- Builds on: [ADR 0005](0005-mutation-journal.md), [ADR 0011](0011-monitor-capabilities.md),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md),
  [ADR 0019](0019-monitor-loss-at-return.md), [ADR 0021](0021-dev-before-first-release.md),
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

ADR 0011 does not allow (1) before `v0.1.0` ships, and limits any acceptance of hard-off risk to
one session that ends at restart, sign-out, suspend or contradictory evidence (§3). For the
reference monitor, that limit would hand the display back to Windows display-off after every
restart or contradiction, which is the trigger of its hot-plug loop.

## Decision

### 1. No model list decides what PowerTamer may do

- The per-model quirks table is removed as a source of advertised support, eligibility, default
  settings or command choice. Advertised support comes only from the user's declarations
  (ADR 0011 §1) and from the Windows facts and probe results of ADR 0031. Without any source it is
  `unknown`.
- The removal happens before the first official release. No published build contains the table.
  `dev` builds keep it only until the mode slice (#464) ships and is verified on the reference PC
  under §4.
- The preventive probe exclusion list of [ADR 0031 §5](0031-monitor-facts-and-vcp-probes.md#5-safe-sources-and-mitigations-around-probing)
  is not a quirks table: it only withholds probes and stays.
- A model ID remains usable for discovery, display and redacted evidence (ADR 0011 storage and
  privacy). It never authorizes a write.

### 2. One choice per monitor, with a default

Each monitor instance has one user choice: **Leave to Windows**, **Standby** (`0xD6 = 4`) or
**Hard off** (`0xD6 = 5`).

- **Default: Leave to Windows.** A monitor is managed only after the user picks Standby or Hard
  off. Picking either is the per-instance opt-in of ADR 0011 §4; picking Leave to Windows is the
  opt-out. Both are stored as in ADR 0011 (opt-in in the version 1 intent file, the mode in the
  separately versioned settings file).
- **Standby** may be sent to an opted-in monitor without a prior learned result. Its cycles build
  the evidence of ADR 0011 §2.
- **Hard off** is sent only when ADR 0011 §4 allows it (a current hard-off wake Yes for the
  instance and connection, or a guided-test result), or when the user forces it under §3.
- When the chosen mode is not eligible, the core leaves the monitor to Windows, sends no
  substitute command and publishes the reason (ADR 0011 §4).
- Wake at the lock screen and the protective lead time before Windows' display timeout are
  per-instance settings with defaults of off and 10 seconds. No default comes from a model.

### 3. A forced mode overrides what was learned, and persists

The user can force Standby or Hard off on one monitor. A forced mode:

- applies the chosen command without a learned Yes, and despite No or Unreliable;
- covers the protective Off at lock before Windows' display timeout and the wake at the lock
  screen with the mechanism in place, even while the locked-session wake event of ADR 0011 §4 is
  unverified. The interface says that the wake path is unverified;
- persists across core restart, sign-out, suspend and update;
- is shown as forced in the interface, the tray status and `pwrtmr`, with the evidence it
  overrides;
- ends when the user clears it, opts the monitor out, or when the monitor's identity or connection
  changes (ADR 0011 §1). It never moves to another monitor or connection;
- survives a contradiction or a loss after Off. The core keeps the forced mode, raises the alert
  of ADR 0019 when it applies, and shows that the evidence contradicts the forced mode until the
  user confirms or clears it. Learning continues and records the cycle;
- skips the re-test cooldown that ADR 0011 §2 applies to unattended hard off after a failure, but
  keeps one unattended Off per instance per lock and 60 seconds between attempts.

A forced mode cannot lift, and no setting, developer mode or advanced option lifts:

- the ban on the DDC/CI capabilities request ([ADR 0031 §1](0031-monitor-facts-and-vcp-probes.md#1-the-ban-on-the-capabilities-request-stays-and-also-covers-a-users-request));
- the limit on written codes: `0xD6`, and `0x10` for dim-only only. Other codes wait for #296 and
  their own decision ([ADR 0031 §4](0031-monitor-facts-and-vcp-probes.md#4-writes-of-new-codes-are-out-of-scope-296));
- restore and recovery, which neither evidence nor a forced mode can delay or block (ADR 0005,
  ADR 0011 §4, ADR 0012, ADR 0019);
- an unambiguous instance identity for every new write (ADR 0005 §1, ADR 0011 §1);
- the yield to a remote-stream lease, explicit sleep, the console rules and the journal guards of
  ADR 0005;
- the probe exclusion list and probe guards of ADR 0031.

### 4. The reference monitor migrates as a forced mode

- When the mode slice (#464) ships, an instance that is opted in under the table today gets
  Hard off as a forced mode, with the wake-at-lock behaviour and lead time it has today. Its
  learned records start empty (ADR 0011 §5). Pending journal records carry forward unchanged.
- The interface shows the migration once, with what is forced and why, and lets the user keep it,
  change the mode or clear the override.
- The table code is removed in the same slice, after a run on the reference PC shows that the
  hot-plug loop stays stopped, that crash recovery still restores the monitor and that other
  monitors stay with Windows until the user picks a mode.

### 5. The interface and the command line expose the same choices

The Monitors page and `pwrtmr` (ADR 0035) expose the same actions: the mode, forcing and clearing
it, wake at lock, lead time, resetting what was learned for one monitor, and the guided test of
ADR 0011 §3 where it needs no on-screen answer. Refusals use the same reason codes.

## Rejected

- **Keep the table for the first release.** Only the reference monitor could be protected, and
  the first release would publish the rule ADR 0011 already rejected.
- **Session-only risk acceptance (ADR 0011 §3 as written).** After each restart or contradiction
  the reference monitor would go back to Windows display-off, which triggers its loop.
- **A forced mode that also bypasses identity or recovery rules.** A forced mode is the user's
  choice about one known monitor; it cannot be trusted for another monitor or delay a restore.

## Consequences

- The first release manages any monitor the user opts in, with learning, instead of one model.
- A user can keep a hard Off that the evidence does not support. The cost is a possible manual
  wake with the monitor's power button; the interface says so before forcing.
- README, spec (Monitors) and AGENTS.md describe the model table today. They are aligned when
  this decision is accepted, with the notes in ADR 0011 and ADR 0031.

## Claims to verify

- On the reference PC: the forced Hard off keeps the hot-plug loop stopped across restart,
  sign-out, sleep and an update, and crash recovery restores the monitor.
- A connection change (another port, a dock) ends the forced mode and leaves the monitor to
  Windows with the reason shown.
- A loss after Off under a forced mode raises one ADR 0019 alert per incident and keeps the
  forced mode.
