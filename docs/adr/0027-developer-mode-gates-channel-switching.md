# ADR 0027: Developer mode gates channel switching

- Status: accepted
- Date: 2026-12-13
- Accepted: 2026-12-13
- Amends: [ADR 0009](0009-releases-channels-updater.md) (the "Channels" paragraph of "Channels,
  Principle 9 autonomy, and non-release guards": where and when a user switches channel) and
  [ADR 0025](0025-update-modes-pinning-downgrade.md) §3 (who sees the list of retained builds)
- Builds on: [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0025](0025-update-modes-pinning-downgrade.md)
- Issues: #57, #248

## Context

ADR 0009 offers two update channels, `Stable` (default) and `Dev` (opt-in), and lets any user switch
from the tray menu or from Settings -> General. PowerTamer writes to monitors and system power
settings, so a `Dev` build can do more harm than an ordinary application's pre-release. An
ordinary user of the `Stable` application should not meet a branch or version choice in the
normal update settings.

The owner decided on 2026-12-13: the `Stable` application has a **developer mode**, off by
default, that the user can turn on in the settings to switch to the `Dev` channel, and back from
`Dev`. Outside developer mode, nobody changes branch.

## Decision

### 1. The setting

Each installation has a `developer_mode` setting, `false` by default, in the `general` section
next to the update controls. It is a presentation and authorization gate for channel switching
and the version list. It is not a security boundary: signature, channel, architecture and the
other ADR 0009 §3 checks apply identically, and the compile-time exclusion of mock and exploratory
content from `stable` ([ADR 0021](0021-dev-before-first-release.md),
[ADR 0022](0022-mock-profiles.md)) is unrelated to it. Changing the setting never touches the
installed build or the update mode ([ADR 0025](0025-update-modes-pinning-downgrade.md) §1).

A `Dev` build installed directly (installer, manual dogfooding, or a build from before this
setting existed) does not make the setting `true`. The two are independent: a `Dev` build with
`developer_mode` off is a valid state. There the channel stays `Dev` and updates keep following
it, the channel choice and the retained-build list stay hidden, and the only way off `Dev` is
turning developer mode on and switching, or "Revert to previous version". An implementation may
show a read-only line naming the current channel, but must not hide the fact that the build is
`Dev`.

While `developer_mode` is off, the selected channel always equals the installed build's channel.
Any install that changes the installed build's channel while the mode is off (a "Revert to
previous version" onto a build of the other channel) sets the selected channel to match, in the
same transaction.

### 2. What it controls

| | Developer mode off | Developer mode on |
|---|---|---|
| Channel choice (`Stable` / `Dev`) | Not shown; the selected channel is kept (`Stable`, or `Dev` for a directly installed `Dev` build) and the installed build's identity is displayed | Shown |
| Pick from the list of retained builds ([ADR 0025](0025-update-modes-pinning-downgrade.md) §3) | Not shown | Shown, for the selected channel |
| "Revert to previous version" ([ADR 0025](0025-update-modes-pinning-downgrade.md) §3) | Shown | Shown |
| Update modes (Automatic, Ask me, Manual) | Shown | Shown |

"Revert to previous version" stays in every case. It is the way back from a bad build, not a
version picker, and it needs no network when `.prev` is intact.

### 3. Turning it on

Turning developer mode on asks one confirmation that says what changes: `Dev` builds are not
released versions and can behave differently around monitors and power settings, and the previous
build can be restored. Turning it on changes neither the selected channel nor the installed build. An installation on
`Stable` stays on `Stable` until the user selects `Dev`.

### 4. Turning it off

Two values matter: the **installed build's channel** (I) and the **selected update channel** (C).
The selected channel can change before an installation succeeds; the installed one changes only
when an install completes. The decision is made on I, not on what a dropdown shows.

| Developer mode | I | C | Turning it off |
|---|---|---|---|
| on | `Stable` | `Stable` or `Dev` | Hides the controls and resets C to `Stable`; nothing to install |
| on | `Dev` | `Dev` or `Stable` | Confirmed `Dev -> Stable` switch below, including when C is already `Stable` |

Whenever I is `Dev`, turning it off means leaving `Dev`: the controls are not merely hidden while
the installed build stays `Dev`. Cancellation, a refusal by the core or a failed installation
leave developer mode on and are never reported as a completed exit.

- On `Stable` (I), turning it off hides the controls and resets C to `Stable`; a `Dev` update
  that was downloaded or staged but not installed is discarded.
- On `Dev` (I), turning it off is a channel switch to `Stable`. It follows the confirmed
  `Dev -> Stable` switch of [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)
  and its guards unchanged: one confirmation names the target `Stable` version, label and
  publication time, which can be older than the running build. If the user cancels, developer
  mode stays on and nothing changes. The core persists the intent to turn the mode off before the
  install starts; the restarted `Stable` build applies it once it runs (ADR 0025 §4), and a
  rollback to `.prev` leaves the mode on. The mode is not forced to Manual by this switch; only a
  confirmed downgrade does that ([ADR 0025](0025-update-modes-pinning-downgrade.md) §3). This
  channel transition is distinct from an ordinary explicit downgrade (Manual). The signature,
  schema, architecture and replay checks of ADR 0009 §3 stay hard gates.

### 5. Contract and tray

The core computes the setting and its effects, as in
[ADR 0025](0025-update-modes-pinning-downgrade.md) §5: `developer_mode` is a `general` field, the
core refuses every channel change (`updates.set_channel`) and `updates.install_build` for a
retained list while it is off (`unavailable_reason`: `developer_mode_off`). The `Dev -> Stable`
exit of §4 runs while the mode is still on and turns it off only after the `Stable` build is
installed. And the window never decides
eligibility. Exact field names are defined with the contract extension of #57. This decision does
not change the tray menu. A tray channel switch, if one exists, follows the same rule and stays
hidden while developer mode is off.

## Rejected

- **Keep the channel choice visible to everyone.** An ordinary user would see a choice that can
  expose hardware-writing pre-release builds.
- **Remove the version list and the channel switch from `Stable` entirely.** A developer or the
  owner would need a reinstall to follow `dev`. The owner wants to switch from the settings.
- **A separate `Dev` application.** Two applications would double packaging and the signed
  update path for a switch that ADR 0009 already supports.

## Consequences

- Wording is aligned with this acceptance: dated amendment notes in ADR 0009 and ADR 0025, the
  index and the decisions digest.
- #248 shows the developer-mode switch, the confirmation and the gated controls in the exploratory
  Settings. The mock does not decide eligibility for the core.
- The real `general` contract and the updater controls land with #57.

## Claims to verify at implementation

- A `Stable` install with developer mode off exposes no channel or version-list control and the
  core refuses a request for either.
- Turning developer mode off on `Dev` shows the `Stable` confirmation and leaves the mode on when
  cancelled.
- "Revert to previous version" works in both states, including a directly installed `Dev` build
  with developer mode off.
- A directly installed `Dev` build with developer mode off keeps channel `Dev`, shows its
  identity and hides the controls; enabling the mode changes neither I nor C.
- A revert from a `Dev` build onto a retained `Stable` build with developer mode off leaves
  C = `Stable` and offers no `Dev` update.
- After a successful `Dev -> Stable` exit the restarted `Stable` core reports
  `developer_mode = false`; after a rollback to `.prev` it reports `true`.
- With I = `Dev` and C = `Stable`, turning the mode off runs the confirmed `Stable` installation;
  cancel, refusal and failed installation leave the mode on and report no success.
