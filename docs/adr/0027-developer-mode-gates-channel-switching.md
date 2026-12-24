# ADR 0027: Developer mode gates channel switching

- Status: accepted
- Date: 2026-12-13
- Accepted: 2026-12-13
- Amends: [ADR 0009](0009-releases-channels-updater.md) §3 (channel switching and the signed
  manifest schema) and [ADR 0025](0025-update-modes-pinning-downgrade.md) §3 (access to the
  retained-build list and the confirmation for reverting to a Stable without developer mode)
- Builds on: [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0025](0025-update-modes-pinning-downgrade.md)
- Issues: #57, #248

*Extended by [ADR 0028](0028-in-app-mock-launcher.md) (2026-12-14), §§1–5: on mock-capable
builds (`local`, `pr`, `dev`), `developer_mode` on the real core also gates the in-app conformance
and exploratory mock launchers in both the real tray menu and `powertamer-ui`; `stable` builds
exclude the launcher at compile time regardless of `developer_mode`.*

*Extended by [ADR 0029](0029-pr-mock-preview-launcher.md#decision) (2026-12-16): on mock-capable
real cores (`local`, `pr`, `dev`), `developer_mode` also gates the Preview Manager (without
granting silent build/launch approval), and `Dev` target selection during an explicit `local` ->
signed channel transition remains gated on `developer_mode == true`; `stable` excludes the
Preview Manager at compile time regardless of `developer_mode`.*

*Extended by [ADR 0044](0044-source-install-through-core.md#3-developer-mode-a-live-stream-and-an-open-mock)
(2026-12-24): on every channel, `stable` included, `developer_mode` also gates a source install over
an installed core (`developer_mode_off` otherwise). It approves nothing by itself, and a first
install and "Revert to previous version" do not depend on it.*

## Context

ADR 0009 offers two update channels, `Stable` (default) and `Dev` (opt-in), and lets any user switch
from the tray menu or from Settings -> General. PowerTamer writes to monitors and system power
settings, so a `Dev` build can do more harm than an ordinary application's pre-release. An
ordinary user of the `Stable` application should not meet a branch or version choice in the
normal update settings.

On 2026-12-13, the owner chose a **developer mode** that users can enable in Settings to switch
from `Stable` to `Dev`. It starts off on `Stable` and is required on `Dev`.

## Decision

### 1. The setting

The `developer_mode` setting lives in the `general` section next to the update controls.
**Dev channel implies developer mode on.** This applies to the installed build's channel and
the selected update channel. A `Stable` installation defaults to `false`. Every installed
`Dev` build starts with developer mode on from its first launch, including after a direct
install or a revert to a `Dev` build. While developer mode is off, the update channel is `Stable`.

Developer mode gates channel selection and access to the retained-build list. The security
boundary remains in the core. All ADR 0009 §3 checks still apply, and the compile-time exclusion
of mock and exploratory content from `stable` is independent of the setting
([ADR 0021](0021-dev-before-first-release.md), [ADR 0022](0022-mock-profiles.md)).

### 2. What it controls

| | Developer mode off | Developer mode on |
|---|---|---|
| Channel choice (`Stable` / `Dev`) | Hidden. The selected channel is `Stable`. The installed build's identity is displayed. | Shown |
| Pick from the list of retained builds ([ADR 0025](0025-update-modes-pinning-downgrade.md) §3) | Not shown | Shown, for the selected channel |
| "Revert to previous version" ([ADR 0025](0025-update-modes-pinning-downgrade.md) §3) | Shown, with the normal revert eligibility checks | Shown, with the normal revert eligibility checks |
| Update modes (Automatic, Ask me, Manual) | Shown | Shown |

Developer mode never blocks "Revert to previous version". The local install record identifies
the previous build, including its channel, and ADR 0025 §3 governs its eligibility. An intact,
verified `.prev` needs no network. When the target is a `Stable` build without the developer-mode
interface, the confirmation tells the user that the interface will be unavailable in that
version. This recovery action does not require the signed manifest capability used in §4.

### 3. Turning it on

Turning developer mode on asks one confirmation that says what changes: `Dev` builds are not
released versions and can behave differently around monitors and power settings, and the previous
build can be restored. Turning it on changes neither the selected channel nor the installed
build.

### 4. Turning it off

The selected update channel can change before an installation succeeds. The installed build's
channel determines what turning developer mode off does.

| Installed build | Selected channel | Turning developer mode off |
|---|---|---|
| `Stable` | `Stable` or `Dev` | Reset the selected channel to `Stable`, discard any pending `Dev` update (including downloaded or staged builds), and hide the developer controls. No install is required. |
| `Dev` | `Dev` or `Stable` | Require a confirmed return to `Stable`, including when `Stable` is already selected. |

The return follows [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater).
The core offers the newest eligible `Stable` build only if its signed manifest declares
`developer-mode` in `capabilities`. A missing field means the capability is absent. The
confirmation names the target version, label and publication time. The target may be older than
the installed build. Confirmation waives only the running-version comparison for that target.
Signature, schema, architecture, Stable high-water marks, monotonic publication time, the
Stable base floor and all other ADR 0009 §3 safety and recovery gates still apply.

After confirmation, the core persists the intent to turn developer mode off before starting the
install. The mode stays on until the install succeeds at the ADR 0009 §3 readiness commit point.
The restarted `Stable` core applies the intent and selects `Stable` after that commit
([ADR 0025 §4](0025-update-modes-pinning-downgrade.md#4-restart-of-the-core-after-any-install-result)).
Cancellation, refusal or failure, including a rollback to `.prev`, leave the mode and selected
channel as they were before the attempt. A failed or cancelled intent cannot apply on a later
launch. The channel return preserves the user's update mode. An explicit downgrade through
ADR 0025 §3 still sets the update mode to Manual.

### 5. Contract and tray

The core owns `developer_mode` and its effects in `general`. While it is off, the core refuses
`updates.set_channel` and `updates.install_build` for a retained-list selection with
`unavailable_reason` set to `developer_mode_off`. The separate revert action remains available
under §2. On `Dev`, the core authorizes a request to turn the mode off only through §4.

The core computes `can_leave_dev` for the §4 return. When false, it supplies one of these
language-neutral reasons:

| Reason | Condition |
|---|---|
| `checking` | The core is determining whether a return is available. |
| `offline` | The network is unavailable or the Stable manifest cannot be reached. |
| `no_stable` | No Stable is published or none passes the ADR 0009 §3 eligibility guards, including signature, schema, architecture and anti-replay checks. |
| `stable_lacks_developer_mode` | The newest eligible Stable does not declare `developer-mode`, including when `capabilities` is missing, as with Stable 0.1.0. |

On an installed `Dev` build, the switch is disabled whenever `can_leave_dev` is false. It
renders disabled from the start of the check and enables only after the core confirms eligibility.
The window displays the core's result and does not determine eligibility. The explanation is
visible in an always-present area with reserved height sized for both locales, so check and result
states cause no layout shift or flicker. Associate the switch with that area using
`aria-describedby` and provide matching English and French catalog entries under
[ADR 0003](0003-interface-language.md).

Issue #57 defines the wire contract for this rule, following
[ADR 0025 §5](0025-update-modes-pinning-downgrade.md#5-contract). Any tray channel switch follows
the same authorization rule and is hidden while developer mode is off.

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

- A directly installed `Dev` build reports `developer_mode = true` from its first launch, even
  if the previous setting was off. Either channel being `Dev` requires the mode to be on.
- On `Stable`, enabling the mode requires one confirmation and leaves both channels as they were.
  Turning it off resets the selected channel to `Stable`, discards pending `Dev` updates and
  hides the channel and retained-list controls. The core refuses actions for those hidden controls.
- On `Dev`, turning the mode off requires the exact Stable target confirmation even when
  `Stable` is already selected. Cancellation, refusal and install failure leave the mode on and
  preserve the prior selection.
- The core persists the exit intent before installation. After a successful return, the
  restarted `Stable` core reports `developer_mode = false` and selected channel `Stable`.
  After a rollback to `.prev`, the restarted `Dev` core reports `developer_mode = true`.
- "Revert to previous version" works with developer mode off when the previous build is
  eligible, including offline with a verified `.prev`. Reverting to `Dev` starts with the mode
  on. Reverting to a `Stable` build without the interface names that consequence in the
  confirmation and does not require the exit capability.
- The core reports all four unavailable reasons. An absent or empty `capabilities` array in an
  otherwise eligible Stable manifest leaves the switch disabled. Throughout the check, the switch
  stays disabled until an eligible result arrives.
  The localized explanation is accessible through `aria-describedby` and fits the reserved area
  without shifting the layout or flickering.
