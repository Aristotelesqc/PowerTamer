# Cooling settings pages

Design brief for #127, part of #119. [ADR 0015](../adr/0015-fans.md) governs fan control.
[ADR 0007][helper-lifecycle] governs the elevated roles. [ADR 0016][fan-handback] governs
persistent mutations and fan handback. The core owns decisions about capabilities, ownership,
profile resolution and hardware writes.

**Durable and provisional parts.** Page structure, accessible curve editing, draft/confirmed
separation, capability, ownership, safety and recovery states are the durable design. The sketched
pipe keys, section payload shapes and Fluent keys are provisional until the implementation ADRs
and `powertamer-contracts` PRs land. The proposed slices are provisional and depend on the fan
section contract and qualified backend capabilities. The mock-backed UI and the Fan Control
delegation path do not wait for the native motherboard prototype (#125). Real writes stay gated
by their adapter and #78. Elevated paths also require #47.

## Navigation and enablement

- Add one top-level `Cooling` item after Tiers in the settings navigation. It stays visible when
  off. It selects the module landing page and stays selected on its child pages. Use the same
  vertical navigation in the narrow drawer. Profiles stays a top-level settings area under #59.
- The landing page starts with a single module switch, off by default. Turning it on makes
  qualified readings available on demand. Per-device control and automatic profile bindings
  start off. Enabling the module grants neither, and starts no driver installation.
- The four destination cards appear when enabled. When off, show the enablement description and
  any unresolved recovery. A direct child link while off opens the landing page. If the module
  itself is unavailable, show the core's reason in the switch card. Keep the landing entry
  reachable. Turning off fences new writes, clears overrides, ends fan-module collection and
  starts authorized handback. Keep recovery visible with the switch off. Disable and uninstall
  retain the helper, fan recovery task and any driver or capability path needed for unresolved
  manual fan handback until automatic mode is verified. Report pending, unverified or
  incomplete recovery and any deferred task removal.
  [ADR 0007 §1][helper-lifecycle], [ADR 0015 §5][fan-ownership], [ADR 0016 §4][mutation-lifecycle]
- Child pages begin with their own heading followed by a Back to Cooling action. Returning via that
  action restores focus to the destination card. If the module turns off on a child page, return to
  the landing heading and show the outcome. Live updates preserve focused controls and expanded
  state by stable local reference.

Wireframes use English catalog labels. Brackets denote controls, parentheses denote primitive
types or conditional content, and angle brackets denote data. All example readings, names and
profiles in the wireframes are fictitious.

```text
Cooling
  Cooling                              [Off / On] (SettingsCard, switch)
  Turn on to view sensor readings.
  (When enabled)
  Sensors                              [Open] (SettingsCard)
  Fans and controls                    [Open] (SettingsCard)
  Curves                               [Open] (SettingsCard)
  Custom sensors                       [Open] (SettingsCard)
  (Recovery InfoBar when action or attention is needed)
```

## Pages

### Sensors

Inspect current readings. Group cards by core-reported source even when two providers have
similar labels. Keep order stable as samples arrive. A sensor card shows its local display name,
quantity, value with unit and age. Expand for acquisition time, source and reason. Use the same
pattern for physical and custom readings, with a link to the custom definition when available.
Refresh discovery is a bounded one-shot request. Pause readings releases this page's live demand
and labels retained values as paused. Copying a label into a profile grants no binding.

```text
Sensors
  [Back to Cooling]  [Refresh discovery]  [Pause readings]
  <source>
    Inlet temperature                         42 °C (SettingsExpander)
      Source <provider>  Updated <time>  Age <duration>
    <sensor>                                  Unavailable
      <reason>
```

### Fans and controls

Answer who controls each fan and how fast it is running. List one SettingsExpander per
core-deduplicated fan. The collapsed header shows its name, measured speed or reason, and
current owner. Keep the first fan's summary in the first viewport at 960 × 760 and 600 × 760
in English and French, subject to the safety, text scaling and translation exceptions in
[DESIGN.md, Page Organization][page-organization]. Use device groups with Body Strong headings
when the page has more than three cards and at most five top-level cards per group by default.
Put an actionable recovery or ownership InfoBar above the list, including when the affected
fan is opted out. Keep unresolved recovery visible with the row collapsed.

Use one level of expansion. The fan is a complex control under Page Organization. Its
expanded card can have multiple labeled rows so the user can see the evidence and edit
coupled settings together. Keep secondary actions below the editing and override groups.

- **Current control.** Show the actual writer, effective mode with reason and start time,
  desired target and last verified target. Observed RPM is a separate reading.
- **Local control settings.** Backend and Allow control are local to the fan. Ordinary
  preferences commit immediately through the core. Backend switching and consent follow the
  preflight, handback and confirmation gates below. They use no profile Save action.
- **Profile revision.** Select a saved revision as the draft base. Edit curve assignment
  and tuning together. Label the action Save revision and explain beside it that the new
  revision is inactive until separately selected and activated through Profiles or Tiers.
  Saving preserves current pins and running control.
- **Session override.** Open a separate Manual override dialog with a Slider and NumberInput
  for one draft target in the current command unit. Only Apply requests a session override,
  subject to the core's current authorization and safety gates. Show the effective override
  and authorized Release override action inline. Release re-resolves the current profile.
  Show when the core ends an override due to a plan change, tier Pause/Disable, debug
  override, profile/module disable, safe start, yield, fault, suspend, exit or restart.

```text
Fans and controls
  [Back to Cooling]
  (InfoBar for actionable safety, ownership or recovery, visible with rows collapsed)
  <device>
    Case fan 1                         820 RPM · Device automatic (SettingsExpander)
      Current control
        Current owner <owner>   Effective mode <mode, reason, since>
        Desired target <value>   Verified target <value>   Safety floor <value>
      Local control settings
        Backend                        [Select backend]
        Allow control                  [Off / On]
      Profile revision                 [Select]  [Edit]
        (When editing)
          Control mode [Inherit / Device automatic / Curve]
          Curve [Select]   Command unit [Percent / RPM]   Paired speed sensor [Select]
          Minimum, offset, step up/down, start/stop [NumberInput for each]
          Allow zero-speed stop [Off / On]
          Saved revisions stay inactive until activated.
          [Save revision]  [Discard changes]
      Session override                 [Manual override]
        (When active) <effective override>  [Release override]
      [Calibrate]  [More actions] (PopupMenu)

Manual override (Dialog)
  <fan>   Target [Slider] [NumberInput]
  [Apply]  [Cancel]
```

Mode `Device automatic` explicitly masks lower-ranked commands. Curve and feedback fields are
inert in this mode. The core advertises available units, effective bounds, minimum running duty,
spin-up requirement and zero-speed eligibility. RPM requires an admitted command path, paired
tachometer and valid monotonic calibration covering the full running range. Treat RPM feedback
as its own reading. Show start/stop in percent demand, steps in percentage points per control tick,
signed offset in percentage points and the user minimum in percent. Put explicit Rearm and
Review external changes actions near their reasons when needed. The PopupMenu contains secondary
navigation to the bound curve and paired sensor and an authorized recovery retry if offered. It
contains no primary consent or override controls.

### Curves

Select a fan profile revision, then open a definition by name. List kind, inputs, usage and
validity in each card. New curve opens a draft with name and kind; kind is fixed for an existing
definition. Use a new definition for a different kind. Edit in a child view with the same
navigation behavior as the page. Duplicate makes an unsaved copy with a new ID on save. Delete
opens a confirmation and removes the definition from the new revision only. Core validation
blocks removal while another definition or control in that revision needs it.

```text
Curves
  [Back to Cooling]  Profile revision [Select]  [New curve]
  <curve name>                Graph · <sensor>    [Edit]  [More actions]

<curve name>
  [Back to Curves]
  Name [Text input]  Kind Graph  Temperature sensor [Select]
  Curve preview (figure)   [Pause readings]
    Fan demand (%)
    <point symbols, line, live marker with a different shape>
    Temperature (°C)
  Live operating point <temperature, demand, age> or <reason>
  Applicable fan limits (SettingsExpander)      <fan, floor, running range>
  [Select point]  [Add point]
  Curve points (table)
    Point | Temperature (°C) | Fan demand (%) | Actions
      1   | [36]             | [30]           | [Delete point]
      2   | [62]             | [72]           | [Delete point]
  Response settings (SettingsExpander)
    Hysteresis up/down [NumberInput]  Response time up/down [NumberInput]
    Ignore hysteresis at limits [Off / On]
  [Save revision]  [Discard changes]
```

### Custom sensors

Build named derived readings in the selected fan profile revision. Cards show type, source
count and output unit, resolved value, age and availability. Edit expands a form beneath the
card. Preserve input order and select by opaque local reference. Label ambiguous choices with
source context. The engine supplies validity and any live value for the exact effective
definition. An inactive or edited definition has no live reading until it matches an effective
one. Refresh discovery and Pause readings have the same demand behavior as on Sensors.

```text
Custom sensors
  [Back to Cooling]  Profile revision [Select]  [New custom sensor]
  [Refresh discovery]  [Pause readings]
  <sensor name>           Mix · <quantity> · <value or reason> (SettingsExpander)
    Name [Text input]    Kind [Mix / Time average]
    Operation [Maximum / Minimum / Average / Sum / Difference]
    <input rows> [Select] [Move up] [Move down] [Remove input]
    [Add input]
    (Time average instead) Input [Select]  Window [NumberInput]
    [Save revision]  [Discard changes]  [More actions]
```

Mix requires a nonempty input list. Every input must be fresh and valid, and all inputs must
share the same quantity and unit. Any missing, invalid or stale input makes the derived Mix
reading unavailable. Difference is first minus second and requires exactly two ordered inputs.
A time average requires a positive trailing window and complete fresh coverage. Show progress
as collecting coverage until the window fills, and show gaps or invalid inputs with their own
reason. Derived readings expire with their earliest expiring input. Show only engine-registered,
qualified kinds in the create form.
An unknown saved kind is inert and read-only. Duplicate and delete follow the Curves pattern.

### Profiles and Tiers

In Profiles, show `fans` as a module profile type labeled through `fans-module-name`. Use that
same label for the module contribution in a meta-profile and link to the corresponding fan
editors with the exact revision selected. Create an inactive profile, edit to a new immutable
revision, and explicitly choose which revision to pin. Keep the existing pins on edit or Keep.
Display pinned fan references with required/optional choice. Present nested meta-profile
provenance and block revision deletion while any saved reference, binding or live selection pins
it. Show inherited fields, explicit overrides including Device automatic, and runtime release
as distinct operations.

```text
Profiles
  [New profile]   Type [Cooling]
  <profile name> · <revision> · <state>          [Open]
    [Fans and controls]  [Curves]  [Custom sensors]
  <meta-profile name> (SettingsExpander)
    Cooling [Select pinned profile revision] [Required / Optional]
    [Preview changes]  [Activate manually]  [Release selection]
    Setting | Current value | Proposed value | Source | Result

Tiers
  (Existing tier controls)
  Profile bindings
    Active  [Select pinned revision or None]
    Away    [Select pinned revision or None]
    Drowsy  [Select pinned revision or None]
    [Preview changes]  [Enable profile bindings]
```

Use the shared #59 preview and preflight for manual activation and binding enablement. Show the
root and leaf revisions, trigger, contributing paths, effective desired values, masks, reasons
for skipped/conflicting fields and required failures. Show optional skips as degraded and
verified application separately. Eligible manual intent wins per setting, then the effective
tier, then still-eligible Away fields in Drowsy. Tier Pause/Disable releases claims; debug tier
override suspends the manual profile selection. Sensor viewing follows its own switch. Binding,
saving, importing and preview grant no module enablement, elevation, device consent or write
authority. On a blocked module, keep References and Preview available when the core allows them
and link to the module landing page to change enablement explicitly.

### Page and row states

Use an inline reason for a row or field and a page-level message for a whole-view state.
Reserve InfoBar for conditions that need attention or action. Keep loading and empty text in
cards. A data-gap label replaces the current value. If available, show the last reading and
its time as historical detail.

For each page the keys are listed in order of **empty, loading, stale, unavailable, read-only,
error**. Prefix suffixes with `fans-reason-`.

- **Landing** — `off`, `ui-loading`, `snapshot-old`, `module-unavailable`, `read-only`,
  `operation-failed` or `recovery-unverified`. Show `recovery-pending` during handback.
- **Sensors** — `no-sensors`, `discovering`, `sample-stale`, `source-unavailable`,
  `observation-only`, `sample-failed`.
- **Fans and controls** — `no-fans`, `discovering`, `sample-stale`, `unsupported-mode`,
  `safe-cooling-unverified` or an owner/backend reason, `operation-failed` or
  `recovery-unverified`.
- **Curves** — `no-curves`, `ui-loading`, `sample-stale` or `snapshot-old`, `missing-input`
  or `inactive-definition`, `read-only` or `keep-unreadable`, `invalid-definition`.
- **Custom sensors** — `no-custom-sensors`, `discovering` or `priming-window`, `sample-stale`,
  `missing-input` or `sample-gap`, `unknown-kind` or `read-only`, `invalid-definition`
  or `sample-failed`.
- **Profiles and Tiers fan contribution** — `no-profiles` or `no-binding`, `ui-loading`,
  `snapshot-old`, `off` or `missing-revision`, `keep-unreadable` or `read-only`,
  `profile-rejected`.

On disconnect reuse the shell reconnect notice. Flag the last snapshot as historical and block
submissions until reconnection and resync. Keep unsaved drafts on rejection, and on a revision
conflict offer Reload revision or Discard changes. Reload opens the new base after confirmation
if the draft is dirty. No automatic retry of writes. A disappeared fan or sensor referenced by
a profile stays visible with its binding reason. An unreferenced resource removed from a refreshed
list returns focus to the next row, then the previous row, then the page heading.

## Curve editing and accessible chart

Build Graph and Linear on #32's figure, live text, table and pause behavior. The diagram shows
the draft function, with axis labels, point handles and distinct outlines for selection and focus.
Label the live marker in a legend and show its values as text next to the figure. The marker is
the core-reported operating point of a selected effective fan and its applied definition. Show
it only when draft and effective definition match and both coordinates belong to the same fresh
evaluation. A Select near the chart picks the fan if more than one uses the definition. On
pause, staleness, yield or missing evidence remove the marker and show the reason. Show target
and feedback separately on Fans and controls. Never derive a verified value from the diagram.

- Click a handle to select. Drag to edit both coordinates in the draft, snapped to admitted
  step sizes and constrained to the legal interval between adjacent temperatures. Release to
  accept the draft move. Escape during drag, pointer cancellation or lost capture reverts it.
  A blank-plot click leaves points unchanged. Double-clicking blank plot space opens Add point
  with the snapped coordinates filled in, subject to the same validation as keyboard entry.
- Keep one chart tab stop at the selected handle, initially the first point. Page Up/Down
  selects previous/next, Home/End selects first/last, with no wrap. The separate Select point
  control offers all points in temperature order and synchronizes highlighting. Left/Right
  decreases/increases temperature, Down/Up decreases/increases demand. Shift with an arrow
  moves ten steps. Stop at the nearest legal value along that axis. Keep these shortcuts on
  handle focus only. Let Tab leave the chart in document order.
  Tests must verify focus isolation from table and dialog inputs, no global interception,
  Tab exit, keyboard-only editing, Narrator announcements and chart/table synchronization.
- Add point opens a dialog with two NumberInputs. Without a plot coordinate, prefill the
  midpoint of the first available legal gap in temperature order, including outside the
  endpoints when space allows, snapped within the gap, with the draft demand at that
  temperature. Insert into sorted order and select the new point. The dialog Cancel returns to
  its opener. Delete on a focused handle and Delete point in a table row both remove that point
  from the draft. Select the next point or the previous one when the last is removed and keep
  focus in the chart or table respectively. Disable add at capacity or without a legal slot and
  delete at the two-point minimum. Linear permits neither operation.
- The points table stays visible below the figure. Give it a caption, column headers and
  stable point row headers. Type exact values in its NumberInputs and commit the field to the
  draft with Enter or on leaving the field. Escape clears the field edit. Keep field-level
  errors adjacent to the input and preserve the last valid draft value for the graph. Highlight
  the corresponding handle on row focus. Use the expanded labels and one entry per row at narrow
  widths while retaining table semantics. The table and buttons support all mutations.
- Announce focus using the handle name with index, count and both values. Use one polite, atomic
  status for accepted keyboard changes, pointer release, add/delete and an attempted move blocked
  at a limit. Coalesce key repeats into one announcement on settling. A selection that already
  changes focus uses its focus announcement. Link errors via `aria-describedby`. Announce
  safety/freshness state transitions once through their status surface. Keep periodic values out
  of live regions. Narrator can read current values and the table on demand.
- Every editor uses a local draft and explicit Save revision. The core atomically validates the
  definition plus dependency graph. Temperatures must be strictly increasing, finite and
  representable at the admitted resolution. Use supplied bounds, steps and point count limits.
  Demand is 0–100%. Do not reorder existing points during a move or silently repair typed
  values. Nonnegative hysteresis and response times obey advertised bounds. A field error
  identifies the field and allowed value/range. Required errors prevent Save; rejected saves
  preserve the draft and focus the first invalid field after the notice.
- Treat curve output as demand. Show per-fan running minimum, active safety floor and maximum
  in Applicable fan limits, with a reason when those limits cannot be verified. A profile
  minimum can raise the effective lower bound. The curve, profile minimum, manual override and
  calibration cannot lower the validated device floors. Show the core's admitted results or
  blocked reason in preview. Respect the verified zero-speed exception and graded control
  pipeline of ADR 0015 §2. Delegated plans must express the thermal-safety max and floors in
  Fan Control or the core rejects them. Do not draw a single device floor on a shared curve.

- **Graph** — Temperature source, editable plot and table with two or more points. Straight
  segments and endpoint holds outside the domain.
- **Linear** — Same chart and table with exactly two endpoints and constant demand beyond them.
- **Mix** — Operation and ordered child curve Select rows, with the mix sensor operation
  labels. Require nonempty inputs and exactly two for difference. Show each child state and
  the clamped result as text.
- **Trigger** — Temperature source and a two-row table of editable low/high thresholds and
  demands. Show a read-only threshold figure with a distinct latch marker and a text latch
  state. Require low temperature below high and low demand at most high.
- **Flat** — Demand NumberInput with a linked Slider and independent thermal-safety input
  status for each applicable fan.
- **Sync** — Leader control Select, last verified leader demand and age, follower limits, and
  a reason for stale, missing, yielded or failed leaders.

Graph, Linear and Trigger show rising/falling hysteresis in temperature differences and
rising/falling response times as durations. The Ignore hysteresis at limits description says
that the response timer still runs. Show current direction and remaining qualification time
only when the core supplies them. Trigger shows the latch state, including whether a crossing
is pending. Mix, Flat and Sync have no filter of their own. Show any filtering inherited from
their inputs or leader through the input details. Reject dependency cycles and incompatible
units or modes. Mix, Flat and Sync have no single temperature axis. Show their structured
input/output values in labeled rows, without inventing graph points.

## Backends, ownership and supervised actions

1. **Pick a backend per fan.** Offer Native and Fan Control delegation in a Select. Show which
   backend is selected and which actually controls the fan. Include relevant unavailable
   choices with a readable reason beside the Select. When authority spans a device or
   configuration, the confirmation lists the affected fans and the unrelated controls to preserve.
   A confirmed switch first verifies release from the previous backend, including automatic
   handback for owned control, then stores the new choice with control off. The user opts in
   again after fresh checks. A blocked or unverified handback leaves the switch incomplete.
   Keep the previous capability path available for recovery and surface the outcome. Keep
   unrelated settings out of the transaction unless the core can preserve and verify them at
   whole-file scope.
   [ADR 0015 §5][fan-ownership], [ADR 0016 §4][mutation-lifecycle], [§5][fan-handback]
2. **Report the current owner and yield.** Show PowerTamer (native), Fan Control (delegated),
   Fan Control (external), iCUE, Corsair Service, a vendor tool, device automatic or unknown.
   Add an owner reason for a conflicting or ambiguous tool or another session. Cancel new
   writes on yield and show that control was handed over only when verified. Keep readings
   where available. Explain how to release the current owner in that tool and show Rearm only
   through its core descriptor. Rearm always rechecks current hardware and authority. A return
   to device automatic is a safety handback, and the UI reports its confirmation separately.
3. **Explain the native read-only gate.** Show which device, backend and mode the evidence
   covers. Put a read-only reason under each unqualified mode. The qualified mechanism can
   be autonomous return to automatic, validated retained cooling or independent supervised
   restore within a validated deadline. Before opt-in to a supervised mode, explain that it
   needs Windows and a surviving supervisor. Show restore progress and distinguish safe cooling
   requested, restoring, verified automatic mode, deadline missed and unresolved recovery.

   Before opening the device, the recovery role needs positive fencing. Confirm the former
   writer cannot resume and submitted native I/O cannot land after handback. A timeout or
   cancellation alone leaves exclusion unproven. If fencing misses the qualified deadline,
   report unresolved recovery and keep the mode read-only. Privileged gates and durable claims
   live in the ADR 0007 protected store.
   [ADR 0007 §5][fan-recovery-role], [§6][helper-journal], [ADR 0015 §5][fan-ownership],
   [ADR 0016 §4][mutation-lifecycle], [§5][fan-handback]
4. **Disclose delegation on opt-in.** Before confirming Allow control with Fan Control selected,
   disclose that fans stay at their last speed if Fan Control crashes. Show the exact qualifying
   app version and its recorded behavior for freeze, clean exit, crash and sensor loss. Label
   unknown observations. Include reported warm-restart and sleep limitations when applicable.
   Continue confirms delegation for the listed targets. The independent thermal-safety
   curve and validated floors apply to every delegated control, including flat demand and a
   manual override. If any required setting cannot be translated safely or the switch cannot
   preserve unrelated ownership, show the core's blocking reason and leave control off.
   Unsupported zero-speed stop and stall handling are unavailable for delegation.
   [ADR 0015 §5][fan-ownership], [ADR 0016 §5][fan-handback]
5. **Review external edits.** Show a persistent caution InfoBar and Review external changes
   for the affected profile/configuration. The dialog names the profile and shows both
   consequences. Overwrite backs up the changed content and asks the core to generate a fresh
   file from pinned intent. Keep preserves the file and, when faithfully readable, creates a
   new inactive PowerTamer revision for review. It never moves a pin. Escape defers and leaves
   automatic switching and regeneration paused for that target. Resolve against the exact
   core-reported conflict generation. If it changed, show the refreshed conflict before any
   retry. If keeping cannot be translated faithfully, show the affected profile read-only.
   For an unknown app or format version or an unreadable format, show the detected app and
   format and the tested versions. Disable Overwrite and all affected integration writes.
   PowerTamer-format revisions outside that read-only profile remain editable.
6. **Remap a missing sensor explicitly.** Mark the stored binding missing or ambiguous in
   each dependent definition. The Remap sensor dialog shows the missing source label if known,
   dependent curves and fans, and compatible live choices with unit and source. Save binding
   stores a local mapping with current discovery revision. Revalidate all affected references
   and show remaining blockers before a separate authorized activation or rearm. Until then,
   dependent curves are disabled and blocked configurations cannot load. Match neither by
   similar name nor by row order. A changed expression uses Save revision instead.
7. **Ask before installing PawnIO.** Only explicit activation of the native motherboard path
   can lead here, after #125 qualifies it. Reuse an existing compatible installation if
   reported. Otherwise use a Dialog with the kernel-driver purpose, administrator requirement,
   anecdotal anti-cheat warning, and a link to bundled removal instructions. Cancel or Escape
   leaves the motherboard path unavailable. Install PawnIO consents to the pinned official
   installer for this operation. The core verifies it before requesting elevation. Show
   verification and installation progress, UAC cancellation, incompatible version and failure
   with reasons. On success refresh capabilities and return to the enablement card. Device
   control still needs separate opt-in. Removal instructions require verified automatic handback
   before detaching PawnIO or removing the capability path. While a manual handback is unresolved,
   explain which components must stay and show the recovery outcome.
   [ADR 0015 §4][native-adapters], [ADR 0016 §4][mutation-lifecycle]
8. **Calibrate one fan under supervision.** From its fan row open a Dialog naming the fan,
   paired tachometer, bounded running range and automatic handback. Start calibration requires
   opt-in, current ownership, verified safety and fresh feedback. Show step count, commanded
   duty, observed RPM and state (settling, checking stability, restoring). Keep Cancel
   calibration available while running. Escape, window close or loss of the supervising
   connection requests core cancellation and bounded handback. Avoid closing the dialog
   while cancellation and restore can still be observed. Show the final result and evidence,
   including unresolved restore. Commit only a successful table and retain the previous
   valid table on cancellation, timeout, stale feedback, stall, thermal trip or yield.
   Show the last valid table and its qualification in an expander after close. Requalification
   is required on identity, firmware, provider or capability change. Each probe uses the
   prevalidated high-to-low sequence and stability windows supplied by the core.

```text
Delegate to Fan Control (Dialog)
  <fan or affected fan list>   Detected version <version>
  <limitation text and version-specific behavior>
  [Continue]  [Cancel]

Review external changes (Dialog)
  <profile>   <changed configuration reason>
  <overwrite consequence>   <keep consequence>
  [Overwrite]  [Keep]

Calibrate (Dialog)
  <fan>   Paired speed sensor <sensor>   Running range <values>
  <instructions / phase>   <step>   <commanded duty>   <observed speed>
  [Start calibration] [Cancel]  /  [Cancel calibration]  /  [Close]
```

## Language, accessibility and visual design

Use Segoe UI Variable, system accent, existing card surfaces, system focus and quiet status
text from [DESIGN.md](../../DESIGN.md). Use Windows 11 Settings and WinUI Gallery at the pin in
[apps/ui/AGENTS.md](../../apps/ui/AGENTS.md) as the visual and behavioral references. Use the Toolkit's
SettingsCard for individual settings and navigation, and SettingsExpander for one level of
related details. Use a ToggleSwitch for an immediate binary setting, Select for enumerated
choices, NumberInput for exact editing and Slider for a bounded draft adjustment. Use
ContentDialog for consent and supervision, MenuFlyout behavior for secondary actions and
InfoBar for actionable conditions. Apply the local resource references for these controls.
[Toolkit templates][toolkit], [WinUI resources][winui], [Windows settings guidance][settings]

Use restrained line work, visible focus, text and distinct marker shapes. Exclude neon, RGB,
speedometer gauges, dark-only styling and “boost” wording. Feature parity covers concepts and
behavior. Follow the [ADR 0017 decision][icon-sources] for monochrome icons. Use supported
Segoe Fluent Icons glyphs first, then Fluent UI System Icons SVGs, then custom monoline SVGs.
Exclude deprecated `E0xx`–`E5xx` glyphs. The Cooling navigation icon uses the custom fan SVG
specified by the ADR, with owner review before shipping.

Keep one heading and a named main landmark per page. Keyboard order is the shell skip link and
navigation, page heading on navigation, Back, page actions in reading order, notice actions,
then cards top to bottom with their open contents. In the editor use definition fields, live
controls, chart, point selection and add, table rows, response settings, Save and Discard.
For a modal, focus its heading first, contain Tab and Shift+Tab, and return to the opener or
nearest stable target. Escape closes menus and returns to their trigger. A disabled action's
reason remains readable even when the action leaves the tab order. Name repeat actions with
their target and associate field units, limits and error text. [Keyboard guidance][keyboard]

Keep the 760 px shell breakpoint and use container adaptation for everything inside it. Stack
controls and dialog actions under labels where space is tight. Keep two-column point values
only where both fields and row labels fit. Preserve labeled entries, focus order, table
semantics and equivalent data when stacked. Allow long French labels and OS text scaling
without clipping or horizontal page scroll. Use tabular numerals and 3:1 visible focus.
Verify light, dark, Aquatic, Desert, Dusk and Night sky, with system colors for focus, plot and
controls in forced colors. Verify reduced motion and prevent the chart from announcing or
animating each telemetry tick. [Contrast guidance][contrast]

Normalize to °C, percent and RPM. Use temperature differences in °C, rate steps in
percentage points per tick and durations in ms, s or min according to the field's declared
unit and precision. Format using `Intl` and the requested regional locale, even when the
catalog falls back to English. Format percent from the correctly scaled fraction. Use localized
RPM (tr/min in French), percentage-point units, and accessible spoken units. Maintain French
nonbreaking spacing and admit the locale's decimal separator for exact number entry. Round
display to source precision while preserving the admitted edit resolution. Announce timestamps
in the local display zone. Keep user labels, device labels and version numbers as local data.

### Catalog map

The Fluent keys sketched here are provisional until the implementation ADRs and
`powertamer-contracts` PRs land. The implementation slices will supply the shipping catalogs
using the fan section contract.

Follow [ADR 0003](../adr/0003-interface-language.md) and
[ADR 0010](../adr/0010-message-catalogs.md). Use `fans.ftl` in each locale for module copy and
`profiles.ftl` / `tiers.ftl` for shared profile and tier messages. The single name value is
`fans-module-name`: Cooling / Refroidissement (owner decision, 2026-12-05). The
internal module identifier stays `fans`. Reference it in navigation, the landing
heading and switch, Back, and the module type wherever it appears. Do not derive an app name
from the selected backend. Resolve every visible and spoken label from both catalogs, including
headings, descriptions, action reasons, options, table headers, chart axes, notices, dialog
bodies, accessible attributes and screen-reader-only text. Core payloads carry codes and typed
arguments. Match argument names and types in both languages. Localize on render and use one
Fluent selector per plural or value family. Reuse existing shell vocabulary where applicable,
including `ui-on`, `ui-off`, `ui-loading`, `ui-disconnected`, `ui-disconnected-message`,
`ui-reconnect`, `ui-simulated`, `ui-simulated-message` and `ui-unknown`.

Main copy below is proposed for both catalogs. A Fluent placeable such as `{ $index }` marks
a placeholder. Pass localized display values unless a raw selector is specified.

- `$index` and `$count` are the one-based position and total for a point or step.
- `$unit` is the unit label. `$temperature`, `$demand`, `$min` and `$max` are formatted
  values with units.
- `$field` and `$action` are localized labels. `$target`, `$input` and `$owner` are the
  resolved display names. `$versions` is the formatted list of tested versions.

Slash-separated choices in wireframes are individually keyed. For each implementation slice,
parse both actual Fluent catalogs and check matching message IDs, attributes and placeholder
names. Check the supplied argument types against the contract.

- `fans-module-name` — Cooling / Refroidissement
- `fans-back-to-module` — Back to Cooling / Retour au refroidissement
- `fans-enable-description` — Turn on to view sensor readings. /
  Activez ce module pour consulter les relevés des capteurs.
- `fans-sensors-title` — Sensors / Capteurs
- `fans-controls-title` — Fans and controls / Ventilateurs et commandes
- `fans-curves-title` — Curves / Courbes
- `fans-custom-sensors-title` — Custom sensors / Capteurs personnalisés
- `fans-refresh-discovery` — Refresh discovery / Actualiser la détection
- `fans-pause-readings` — Pause readings / Mettre les relevés en pause
- `fans-resume-readings` — Resume readings / Reprendre les relevés
- `fans-backend` — Backend / Mode de pilotage
- `fans-backend-native` — Native / Natif
- `fans-backend-delegated` — Fan Control delegation / Délégation à Fan Control
- `fans-allow-control` — Allow control / Autoriser le pilotage
- `fans-current-control` — Current control / Pilotage actuel
- `fans-local-control-settings` — Local control settings / Réglages locaux du pilotage
- `fans-current-owner` — Current owner / Responsable du pilotage
- `fans-device-automatic` — Device automatic / Mode automatique de l’appareil
- `fans-effective-mode` — Effective mode / Mode en vigueur
- `fans-desired-target` — Desired target / Cible demandée
- `fans-verified-target` — Verified target / Cible vérifiée
- `fans-session-override` — Session override / Pilotage temporaire de la session
- `fans-manual-override` — Manual override / Pilotage manuel temporaire
- `fans-release-override` — Release override / Mettre fin au pilotage manuel
- `fans-rearm` — Rearm / Réarmer
- `fans-safety-floor` — Safety floor / Seuil minimal de sécurité
- `fans-curve-preview` — Curve preview / Aperçu de la courbe
- `fans-curve-points` — Curve points / Points de la courbe
- `fans-temperature-axis` — Temperature (`{ $unit }`) / Température (`{ $unit }`)
- `fans-demand-axis` — Fan demand (`{ $unit }`) / Demande de ventilation (`{ $unit }`)
- `fans-live-operating-point` — Live operating point / Point de fonctionnement actuel
- `fans-select-point` — Select point / Sélectionner un point
- `fans-add-point` — Add point / Ajouter un point
- `fans-point-name` — Point `{ $index }` of `{ $count }`, `{ $temperature }`, `{ $demand }` /
  Point `{ $index }` sur `{ $count }`, `{ $temperature }`, `{ $demand }`
- `fans-point-added` — Point added at `{ $temperature }`, `{ $demand }`. /
  Point ajouté à `{ $temperature }`, `{ $demand }`.
- `fans-point-removed` — Point `{ $index }` deleted. / Point `{ $index }` supprimé.
- `fans-point-limit` — Point `{ $index }` has reached the limit. /
  Le point `{ $index }` a atteint la limite.
- `fans-point-moved` — Point `{ $index }` moved to `{ $temperature }`, `{ $demand }`. /
  Point `{ $index }` déplacé à `{ $temperature }`, `{ $demand }`.
- `fans-point-number-label` — `{ $field }`, point `{ $index }` /
  `{ $field }`, point `{ $index }`
- `fans-row-action-label` — `{ $action }` for `{ $target }` /
  `{ $action }` pour `{ $target }`
- `fans-save-revision` — Save revision / Enregistrer la révision
- `fans-save-revision-description` — Saved revisions stay inactive until activated. /
  Les révisions enregistrées restent inactives jusqu’à leur activation.
- `fans-discard-changes` — Discard changes / Abandonner les modifications
- `fans-ignore-hysteresis` — Ignore hysteresis at limits / Ignorer l’hystérésis aux limites
- `fans-ignore-hysteresis-description` — The response timer still runs at the limits. /
  Le délai de réponse s’applique aussi aux limites.
- `fans-delegate-title` — Delegate to Fan Control / Déléguer à Fan Control
- `fans-delegate-limitation` — If PowerTamer stops, Fan Control keeps using the cooling
  curve while it is running. If Fan Control crashes, fans stay at their last speed.
  Fan Control normally restores automatic cooling on a clean exit. /
  Si PowerTamer s’arrête, Fan Control continue d’utiliser la courbe de refroidissement
  tant qu’il fonctionne. Si Fan Control plante, les ventilateurs gardent leur dernière
  vitesse. Fan Control rétablit normalement le mode automatique lors d’une fermeture normale.
- `fans-supervised-restore-limitation` — This recovery requires Windows and a supervising
  process to keep running. / Cette récupération exige que Windows et un processus de
  surveillance continuent de fonctionner.
- `fans-external-edit-title` — Review external changes / Examiner les modifications externes
- `fans-external-overwrite` — Overwrite / Remplacer
- `fans-external-overwrite-description` — Back up the changes and regenerate the configuration
  from the pinned revision. / Sauvegarder les modifications et régénérer la configuration à
  partir de la révision épinglée.
- `fans-external-keep` — Keep / Conserver
- `fans-external-keep-description` — Keep the file and create an inactive revision for review
  if the changes can be read. / Conserver le fichier et créer une révision inactive à examiner
  si les modifications peuvent être lues.
- `fans-tested-versions` — Tested versions `{ $versions }` / Versions testées `{ $versions }`
- `fans-remap-sensor` — Remap sensor / Associer un autre capteur
- `fans-save-binding` — Save binding / Enregistrer l’association
- `fans-install-pawnio` — Install PawnIO / Installer PawnIO
- `fans-pawnio-purpose` — PawnIO is a kernel driver for access to supported motherboard sensors
  and fans. Installation requires administrator approval. / PawnIO est un pilote en mode noyau
  qui donne accès aux capteurs et ventilateurs de certaines cartes mères. Son installation
  exige l’autorisation d’un administrateur.
- `fans-pawnio-anti-cheat` — Some players have reported anti-cheat reactions in online games
  after installing PawnIO. These reports are anecdotal. / Des joueurs ont signalé des réactions
  de systèmes antitriche dans des jeux en ligne après l’installation de PawnIO. Ces signalements
  sont anecdotiques.
- `fans-calibrate` — Calibrate / Étalonner
- `fans-calibration-start` — Start calibration / Démarrer l’étalonnage
- `fans-calibration-cancel` — Cancel calibration / Annuler l’étalonnage
- `fans-calibration-step` — Step `{ $index }` of `{ $count }` /
  Étape `{ $index }` sur `{ $count }`
- `profiles-preview-changes` — Preview changes / Aperçu des modifications
- `profiles-activate-manually` — Activate manually / Activer manuellement
- `profiles-release-selection` — Release selection / Désactiver la sélection
- `tiers-profile-bindings` — Profile bindings / Associations de profils
- `tiers-enable-profile-bindings` — Enable profile bindings / Activer les associations de profils

The English example pairs the visible Delete point text with its accessible `.label` attribute.

```fluent
fans-delete-point = Delete point
    .label = Delete point { $index }
```

The French example uses the same structure and placeholder.

```fluent
fans-delete-point = Supprimer le point
    .label = Supprimer le point { $index }
```

Reason keys use the `fans-reason-` prefix. The contract maps each core reason code to an exact
key, with a generic fallback for newer codes. The same key can describe a disabled action,
an inline state or a notice body. Use the narrowest applicable reason.

- `off` — This module is off. / Ce module est désactivé.
- `snapshot-old` — Settings may have changed. / Les paramètres ont peut-être changé.
- `module-unavailable` — This module is unavailable. / Ce module est indisponible.
- `read-only` — These settings are read-only. / Ces paramètres sont en lecture seule.
- `observation-only` — This source provides readings only. /
  Cette source fournit uniquement des relevés.
- `no-sensors` — No sensors detected. / Aucun capteur détecté.
- `no-fans` — No fans detected. / Aucun ventilateur détecté.
- `no-curves` — This revision has no curves. / Cette révision ne contient aucune courbe.
- `no-custom-sensors` — This revision has no custom sensors. /
  Cette révision ne contient aucun capteur personnalisé.
- `no-profiles` — No profiles of this type. / Aucun profil de ce type.
- `no-binding` — No profile bound. / Aucun profil associé.
- `discovering` — Detecting devices… / Détection des appareils…
- `sample-stale` — The reading is out of date. / Le relevé est périmé.
- `sample-paused` — Readings are paused. / Les relevés sont en pause.
- `source-unavailable` — The source is unavailable. / La source est indisponible.
- `sample-failed` — Could not read the source. / Impossible de lire la source.
- `sample-gap` — Some readings are missing. / Certains relevés sont manquants.
- `priming-window` — Collecting readings for the averaging window… /
  Collecte des relevés pour la période de calcul de la moyenne…
- `missing-input` — The input `{ $input }` could not be found. /
  L’entrée `{ $input }` est introuvable.
- `ambiguous-input` — More than one source matches `{ $input }`. /
  Plusieurs sources correspondent à `{ $input }`.
- `inactive-definition` — This definition is inactive. / Cette définition est inactive.
- `invalid-definition` — Check the highlighted settings. /
  Vérifiez les paramètres signalés.
- `unknown-kind` — This kind is unsupported. / Ce type n’est pas pris en charge.
- `missing-revision` — The pinned revision is missing. / La révision épinglée est introuvable.
- `profile-rejected` — The profile cannot be activated. / Le profil ne peut pas être activé.
- `unsupported-mode` — This mode is unavailable for this fan. /
  Ce mode est indisponible pour ce ventilateur.
- `safe-cooling-unverified` — Read-only. Safe cooling if control or readings stop has not
  been verified for this mode. / Lecture seule. Le refroidissement sûr en cas d’arrêt du
  pilotage ou des relevés n’a pas été vérifié pour ce mode.
- `external-owner` — `{ $owner }` controls this fan. Release it there before rearming. /
  `{ $owner }` pilote ce ventilateur. Libérez-le dans cet outil avant de le réarmer.
- `owner-unknown` — The current owner is uncertain. / Le responsable du pilotage est incertain.
- `other-session` — Another Windows session has control. /
  Une autre session Windows détient le contrôle.
- `unknown-version` — This version of Fan Control has not been qualified. /
  Cette version de Fan Control n’a pas été validée.
- `unknown-format` — This configuration format cannot be used for writes. /
  Ce format de configuration ne permet pas les modifications.
- `keep-unreadable` — Changes were kept. This profile is read-only because they could
  not be translated. / Les modifications ont été conservées. Ce profil est en lecture seule
  parce qu’elles n’ont pas pu être transposées.
- `external-edit` — Automatic switching is paused until you review these changes. /
  Le changement automatique est en pause jusqu’à l’examen de ces modifications.
- `recovery-pending` — Waiting to restore automatic cooling. /
  En attente du rétablissement du refroidissement automatique.
- `recovery-unverified` — Automatic cooling could not be confirmed. /
  Impossible de confirmer le refroidissement automatique.
- `operation-failed` — The operation failed. / L’opération a échoué.
- `revision-conflict` — This revision changed. Reload before saving. /
  Cette révision a changé. Rechargez-la avant d’enregistrer.
- `bounds` — Enter a value from `{ $min }` to `{ $max }`. /
  Entrez une valeur comprise entre `{ $min }` et `{ $max }`.
- `point-order` — Temperatures must increase from one point to the next. /
  Les températures doivent augmenter d’un point à l’autre.

Remaining catalog inventory. Each suffix in the following lists gets a message in both
catalogs. Use its matching wireframe term where present. For the code families indicated, use
a Fluent selector with an unknown fallback and the same data signature in both locales.

- `fans-` shared labels and commands: `open`, `edit`, `more-actions`, `duplicate`, `delete`,
  `confirm-delete`, `confirm-discard`, `cancel`, `close`, `continue`, `apply`, `retry-recovery`,
  `reload-revision`, `name`, `kind`, `source`, `quantity`, `reading`, `updated`, `age`,
  `last-reading`, `profile-revision`, `technical-details`, `device-group`, `unknown-input`,
  `unavailable`.
- `fans-` control labels: `choose-backend`, `switch-backend`, `affected-fans`,
  `preserved-controls`, `owner` (selector for the listed owners), `control-mode`, `inherit`,
  `curve`, `paired-speed-sensor`, `open-paired-sensor`, `open-bound-curve`,
  `command-unit`, `command-percent`, `command-rpm`, `measured-speed`, `minimum`, `offset`,
  `step-up`, `step-down`, `start-demand`, `stop-demand`, `allow-zero-speed`,
  `running-range`, `running-minimum`, `spin-up`, `manual-target`, `manual-active`,
  `manual-ended` (selector for override release causes, including the lifecycle list),
  `cooling-mechanism` (selector for the three qualifying mechanisms),
  `supervised-restore-state` (waiting, restoring, verified, deadline missed, unresolved),
  `safe-cooling-requested`, `automatic-cooling-verified`, `apply-state` (selector for ADR
  0006 resource states), `apply-confidence` (confirmed, presumed, uncertain).
- `fans-` curve labels: `new-curve`, `back-to-curves`, `curve-kind` (selector for six kinds),
  `temperature-sensor`, `operating-fan`, `operating-point-values`, `applicable-fan-limits`,
  `point`, `actions`, `point-instructions`, `response-settings`, `hysteresis-up`,
  `hysteresis-down`, `response-up`, `response-down`, `response-direction`,
  `response-remaining`, `low-temperature`, `high-temperature`, `low-demand`,
  `high-demand`, `trigger-latch` (low, high, qualifying), `child-curve`, `flat-demand`,
  `thermal-inputs`, `sync-leader`, `leader-demand`, `inherited-filter`.
- `fans-` custom sensor labels: `new-custom-sensor`, `sensor-kind` (mix, time average, and each
  qualified future kind), `operation`, `mix-operation` (maximum, minimum, average, sum,
  difference), `input`, `input-name` (row index and source), `input-count` (plural selector
  with raw count and formatted count), `add-input`, `remove-input`, `move-up`, `move-down`,
  `window`, `window-coverage`, `output-unit`, `mixed-result`, `used-by`.
- `fans-` dialog labels and copy: `detected-version`, `detected-format`, `delegation-behavior`
  (event and recorded result codes for freeze, clean exit, crash, sensor loss, warm restart
  and sleep), `dependent-items`,
  `replacement-sensor`, `pawnio-removal`, `pawnio-phase` (verifying, waiting for
  administrator, installing, ready), `calibration-description` (stay with the fan during
  calibration and expect automatic handback), `calibration-phase` (settling, stability check,
  cancelling, restoring, success, cancelled, failed), `calibration-duty`, `calibration-rpm`,
  `calibration-table`, `calibration-qualification`.
- `fans-` display units: `unit-celsius`, `unit-percent`, `unit-rpm`, `unit-points`,
  `unit-points-per-tick`, `unit-milliseconds`, `unit-seconds`, `unit-minutes`. Each unit
  message has a `.spoken` attribute. Format any additional qualified quantity with its own
  unit message.
- Additional `fans-reason-` keys: `number`, `step`, `point-limit`, `point-slot`,
  `point-minimum`, `definition-in-use`, `cycle`, `mixed-units`, `input-count`,
  `trigger-order`, `unsafe-target`, `missing-feedback`, `safety-trip`, `stalled-fan`,
  `safe-cooling-no-auto`, `safe-cooling-no-retained-output`, `no-rpm-command`,
  `safe-cooling-no-supervised-restore`, `restore-deadline-missed`,
  `calibration-invalid`, `calibration-timeout`, `leader-unavailable` (missing, stale, yielded,
  failed), `no-automatic-handback`, `projection-unavailable`, `configuration-conflict`,
  `backend-missing`, `helper-unavailable`, `journal-unavailable`, `rearm-required`,
  `recovery-incomplete`, `task-removal-deferred`,
  `pawnio-cancelled`, `pawnio-incompatible`, `pawnio-verification-failed`,
  `pawnio-install-failed`, `profile-conflict`, `revision-pinned`, `unknown`.
- `profiles-` shared labels: `title`, `new-profile`, `type`, `select-pinned-revision`,
  `revision`, `required`, `optional`, `setting`, `current-value`, `proposed-value`,
  `source`, `result`, `trigger`, `active`, `inactive`, `masked`, `skipped`, `degraded`,
  `revision-state` (include missing and read-only), `pin-revision`, `open`.
  Reuse the existing Active, Away and Drowsy labels. Use `tiers-profile-binding-none` for None.

For names in the wireframes supplied by local data, expose an accessible localized label when
the data is absent. A known third-party product name can appear inside an owner or backend
message. A vendor-supplied label is data. New contract enums add both locale messages before
exposure. Test locale switches with an editor and a dialog open.

## Contract needs for #46

The pipe keys and section payload shapes sketched here are provisional until the implementation
ADRs and `powertamer-contracts` PRs land.

The current wire format supplies the envelope, action authorization and delivery rules. Add the
following through [ADR 0006][contracts] and [ADR 0013][collection].

1. **Sections and identity.** Add one `fans` section, advertised in the handshake, even when
   disabled or unsupported. Use it for all four child pages and module enablement. Extend
   `profiles` with the `fans` type and `tiers` with pinned bindings. Existing Status and tray
   may consume the core's reduced fan health/recovery summary using existing severity and
   badge precedence. Include section revision, catalog generation, current plan and ownership
   generations, and per-resource descriptors with `allowed`, reason code and typed arguments.
   Keep telemetry sequence distinct from editable revisions.
2. **Observed context.** Bounded scoped catalog reads for opaque device, fan and sensor
   references, local labels, quantity, unit, resolution, source, topology, paired feedback,
   supported modes and detected owners. Supply sample value, validity, acquisition time, age
   and expiry, plus source availability and reason. Include backend version, format, tested
   versions, external edit generation and exact version limitation facts. Generic telemetry
   uses scoped opaque references. Keep names, paths, raw IDs and configuration contents out
   of generic events, logs and exports.
3. **Effective control and capability.** Supply module enablement, selected backend and actual
   writer, scope, consent, handback and rearm state, yield and safety causes, command unit and
   ownership confidence. Include the qualified cooling mechanism, its limitations and
   supervised restore phase, deadline and verification outcome. Include admitted ranges,
   steps, tick units, floors, spin-up, zero-speed eligibility, verified RPM support, pairing,
   calibration and PawnIO readiness.
   Include override state and termination cause. Provide evaluated definition/config revision,
   input and demand, freshness, filter direction, pending response time and trigger latch,
   keyed by fan and evaluation generation for the live point.
4. **Desired settings and verified application.** Return local choices and bindings, pinned
   profile and schema revisions, typed partial settings, whole curve/sensor definitions and
   calibration evidence with dependencies, and immutable draft base references. Include preview
   diff and provenance from ADR 0014, required/optional group outcomes and reasons. Supply
   command sent, observed value and verification confidence/time separately, plus operation
   progress, configuration load evidence, rollback and unresolved recovery. Keep error and
   validation metadata structured by field or dependent reference, with bounds and constraint
   codes. Include state for unsupported or unknown definitions so the UI can display them.
5. **Writes and actions.** Use revision-checked `section.patch` for declarative profile edits
   with explicit base revision and typed inherit/override/release semantics. Save new inactive
   revisions. Validate a whole definition and affected group atomically. Add core-authorized
   `section.action` descriptors for set enabled, discover, select backend with preflight,
   set per-fan opt-in, delegation consent, rearm, remap, manual override apply/release,
   conflict overwrite/keep, PawnIO activation with consent, calibration start/cancel and
   recover when permitted. Extend profile create, revise/delete, preview, pin-bind, enable,
   activate and release through #59. Pass only scoped references and typed values. Revalidate
   evidence generations and authority at execution. Return operation identity for longer
   actions and make progress resumable for display after reconnect without replaying writes.
6. **Events and demand.** Subscribe to `section.changed` for capabilities, ownership, plan
   changes, operation phases and outcomes, errors and journal status. Subscribe separately to
   `telemetry.sample` for requested visible readings and matched operating points. Negotiate
   signal selection, accepted cadence and scope. Start at up to 1 Hz within measured limits.
   Reuse shared acquisitions, including qualified NVML observations, and add no second
   hardware poll for delegated targets. Drop telemetry demand on pause, hide, navigation away,
   module off or disconnect. Use no continuous sampling for snapshots, profile previews or
   disconnected views. Native control demand remains core-owned while eligible, and Fan Control
   evaluates delegated plans. Use bounded delivery, coalesced state and telemetry gap counters.
   Reconnect with fresh snapshots and re-subscribe only where visible. Keep stale samples as
   explicit gaps. Supervised calibration uses the supervising connection for cancellation,
   with core-bounded cleanup independent of the UI.

### Mock-core scenarios

Build on the Rust mock behind the real pipe and run the shared deterministic fixtures against
the mock and non-destructive adapter-backed core. Show the existing simulated notice, with
`welcome.mode = "mock"`, `origin: "mock"` and simulated capabilities and observations. Fixtures
use a virtual clock and synthetic data. They perform no hardware, installer, configuration
file or real journal mutations. The Svelte UI uses its normal client for every scenario.

- Module off plus unresolved recovery, enabled with no devices, initial discovery, fresh and
  paused readings, expiry, failed read, vanished/ambiguous sensor, gaps, disconnect/reconnect,
  coalesced changes and bounded telemetry drop, with demand teardown.
- Two providers report the same fan, device-wide arbitration, successful verified handback and
  rearm, denied handoff, native read-only mode, authority loss to each competing owner, helper
  loss, sensor loss, successful safe cooling and unresolved recovery. Pending, presumed and
  verified states produce distinct copy. For supervised restore, simulate a fresh recovery-only
  helper, automatic restore within deadline, a missed deadline and loss of supervision. Include
  unconfirmed fencing of a former writer or native I/O. Show deferred removal and retained
  recovery when manual handback remains unresolved.
- Qualified delegation with version-specific disclosure, unqualified version or format,
  unsupported projection and whole-file conflict. External changes: Overwrite, readable
  Keep, unreadable Keep, changed conflict generation, and remap with explicit reacquisition.
- Point changes by drag, keyboard and exact entry, boundary validation, six curve kinds, mixed
  units, cycles and incomplete average windows. Operating marker appears for matching
  effective values and disappears for draft changes, stale or yielded control. Exercise RPM
  bounds, override release and watchdog behavior via synthetic outcomes.
- Start with a Maximum Mix sensor using two fresh, valid temperature readings. Advance the
  virtual clock until the hotter reading expires and verify that the Mix result becomes
  unavailable while the cooler reading stays fresh. Repeat with the hotter reading invalid
  or missing and verify the same result.
- Existing PawnIO, informed consent, cancellation, failed verification, incompatible install
  and success. Calibration starts, progresses, completes and aborts, including timeout,
  thermal trip, stall, supervision loss, owner takeover and failed restore. Retain the old
  table on failure.
- Inactive edit and stale revision, immutable pins, nested/shared references, optional skips,
  required rejection, manual versus tier precedence, Drowsy fallback, masked modes, rollback
  and unresolved recovery. Verify shell and state behavior in both languages throughout.

## Proposed slices

Provisional: the first slice is a small executable one; slices do not have to ship together.

Each slice follows its relevant ADRs and needs section contracts and a release-ready subset
of the primitives from #31/#55 and shell from #51. Gate actual writes on their qualified backend
and #78. Carry bilingual catalog parity, keyboard, Narrator, six themes, large text, narrow
layout and reduced motion checks through each slice.

1. **Read-only Sensors and module landing.** Depends on #46, #112 and the mock boundary.
   Verify off-by-default, explicit enablement, discovery/empty states, gaps, pause and
   teardown. Measure visible telemetry at the accepted rate up to 1 Hz. Ship when a qualified
   read source exists. Use the pipe mock to exercise states while real discovery is pending.
2. **Fans and controls with first delegation.** Depends on #121, #122, #78 and #59's minimal
   profile path plus per-fan contracts. Start with a qualified read-only inventory and a
   supported, pinned plan that the backend can safely project. Verify consent and version
   detail, one writer, automatic handback, explicit rearm, external edits and sensor remapping
   without touching user-owned files. Gate each mode independently.
3. **Graph and Linear editors.** Depends on #32, #121 and draft/profile contracts. Verify
   equivalent draft edits in plot and table, focus, bounded steps and localized exact values,
   Narrator without telemetry flooding, validation and a matching live marker. Verify saved
   revisions stay inactive and all applied paths respect per-fan floors. #122 gates delegation
   of these curves.
4. **Other curves and custom sensors.** Depends on #121 and per-kind contracts, #32 for the
   Trigger figure, and #122 for delegated parity. Verify typed support for Mix, Trigger,
   Flat and Sync, custom mixes and time averages, gap and leader expiry reasons, cycle and unit
   validation, and unknown kinds staying inert. Add further derived kinds only after
   inventory and qualification.
5. **Profile composition and bindings.** Depends on #59, #121, #78 and profile contracts.
   Verify pinned nested references, preview, required/optional outcomes, explicit activation
   and release, tier precedence, provenance and verified application. Show core behavior with
   settings closed.
6. **Native control and supervised operations.** Depends on #121 and each qualified adapter
   #123–#125, #126 for PawnIO, #47 for elevated paths, #78 and operation contracts. Turn on
   eligible controls individually. Verify the native safe-cooling gate by device and mode,
   owner yield, accessible progress and cancellation, valid calibration and bounded automatic
   handback. For #125 measure from writer loss or stall through fencing, restore and verified
   automatic mode against the admitted thermal margin. Verify journal-backed restore from the
   recovery-only role without the dead writer's in-memory state. Unsupported modes remain
   inspectable. Verify the removal hold with #56 and #126.

## Owner decisions

- 2026-12-05: the module's display name is Cooling / Refroidissement. It covers sensors and
  cooling control; upstream levers such as power limits stay with Tiers. The name lives in the
  single `fans-module-name` key and never uses a third-party product name.

## Open qualification questions

1. **#122.** Which Fan Control versions should qualify first? Which owner-selected local setup
   may be used to verify automatic handback?
2. **#121 and #122.** Which additional derived sensor kinds should the first parity slice
   prioritize after inventory and qualification?
3. **#37 and #112.** What active CPU, memory and wake-up budgets should the module adopt once
   the backend measurements are available?
4. **#47, #78 and #125.** Which protected mechanism establishes positive fencing of the former
   writer and submitted native I/O? Which device, backend and mode combinations pass the
   end-to-end restore deadline?

[contracts]: ../adr/0006-contracts-protocol-mock.md
[helper-lifecycle]: ../adr/0007-elevated-helper.md#1-roles-and-lifetime
[fan-recovery-role]: ../adr/0007-elevated-helper.md#5-recovery-only-fan-role
[helper-journal]: ../adr/0007-elevated-helper.md#6-journal-audit-and-status
[collection]: ../adr/0013-collection-layer.md
[native-adapters]: ../adr/0015-fans.md#4-backend-b-native-adapters
[fan-ownership]: ../adr/0015-fans.md#5-ownership-privilege-and-recovery
[mutation-lifecycle]: ../adr/0016-persistent-mutations.md#4-ownership-and-lifecycle-recovery
[fan-handback]: ../adr/0016-persistent-mutations.md#5-fan-handback-adrs-0007-and-0015
[icon-sources]: ../adr/0017-icon-sources.md#decision
[page-organization]: ../../DESIGN.md#page-organization
[toolkit]: ../references/winui3/community-toolkit/
[winui]: ../references/winui3/microsoft-ui-xaml/
[settings]: ../references/winui3/windows-design-docs/app-settings/guidelines-for-app-settings.md
[keyboard]: ../references/winui3/windows-design-docs/accessibility/keyboard-accessibility.md
[contrast]: ../references/winui3/windows-design-docs/accessibility/high-contrast-themes.md
