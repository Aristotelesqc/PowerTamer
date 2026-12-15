# ADR 0030: Move monitors in the Windows layout from the Monitors page

- Status: proposed
- Date: 2026-12-15
- Builds on: [ADR 0005](0005-mutation-journal.md) (what the journal owns),
  [ADR 0006](0006-contracts-protocol-mock.md) (section contracts, write outcomes),
  [ADR 0011](0011-monitor-capabilities.md) (discovery through `QueryDisplayConfig`),
  [ADR 0023](0023-main-application-interface.md) (main application interface)
- Issues: #16, #226 (the read-only Monitors section and page are PRs #288 and #289)

## Context

The Monitors page (PR #289, on the read-only `monitors` section of PR #288) draws the Windows
desktop layout as Windows Settings > Display does. By default the diagram uses each monitor's real
physical size (EDID) and the saved `layout_scale` setting (`physical` or `windows`) can switch to
Windows pixels. The saved `layout_anchor` setting (`start`, `center` or `end`) decides which edge
stays aligned when pixel positions are converted to real size. A monitor can be selected, nothing
more.

The owner wants to arrange monitors on this page like in Windows Settings: drag a monitor, and the
Windows layout changes. Today the only route is `ms-settings:display`.

This is a write to Windows display state, so it needs a decision. It is not a PowerTamer power
policy: PowerTamer does not trigger it, does not time it and does not need to take it back.
[ADR 0005](0005-mutation-journal.md) journals mutations that PowerTamer owns and must restore.
[ADR 0011](0011-monitor-capabilities.md) already says that detaching an output and restoring the
saved topology through `SetDisplayConfig` waits for that journal. A layout edit asked for by the
user is a different case.

## Decision

### 1. The page may move monitors, behind a setting

- Moving a monitor in the diagram changes the Windows desktop layout, one to one with Windows
  Settings > Display. Changes made in Windows show up on the page.
- A setting card under the diagram holds a toggle, **off by default**. Its description states
  plainly that moving a monitor changes Windows display settings. The setting is saved like
  `layout_scale` and `layout_anchor`.
- Off: monitors can only be selected, as today. On: a monitor can be moved by drag and drop and
  also with the keyboard (arrow keys move the selected monitor to the next valid position; the
  result is announced). Keyboard moves are required, not optional, so that the feature is
  reachable without a pointer.
- The UI sends a layout request to the core. It never calls a display API.

### 2. The core writes the layout

- The core process, not the UI process, applies the layout. It holds the monitor gate and already
  runs `QueryDisplayConfig`. A write from the UI process is rejected (see Rejected).
- The core reads the active configuration with `QueryDisplayConfig`, changes only the `position`
  of each source mode (`DISPLAYCONFIG_SOURCE_MODE`) and leaves paths, target modes, resolutions,
  refresh rates, rotation and scaling as read. It then calls `SetDisplayConfig` with
  `SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_SAVE_TO_DATABASE`. If the query used
  `QDC_VIRTUAL_MODE_AWARE`, the call adds `SDC_VIRTUAL_MODE_AWARE`.
- Windows documents these flags and this combination ("Set a specified display configuration and
  save to the database") in
  [SetDisplayConfig](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setdisplayconfig):
  `SDC_APPLY` sets the configuration, `SDC_USE_SUPPLIED_DISPLAY_CONFIG` uses the supplied arrays
  instead of the database, `SDC_SAVE_TO_DATABASE` persists the result and is valid only with
  `SDC_USE_SUPPLIED_DISPLAY_CONFIG`, and `SDC_VALIDATE` tests a configuration without setting it.
  By default the call never changes a supplied path or mode (it fails with
  `ERROR_BAD_CONFIGURATION`), and PowerTamer does not pass `SDC_ALLOW_CHANGES`. That Windows
  Settings uses the same path is an observation, not a documented fact (see Claims to verify).
- No elevation is needed (the spec already lists `SetDisplayConfig` as unprivileged). The call
  fails with `ERROR_ACCESS_DENIED` outside the console session, and the core reports that outcome.

### 3. Rules for a valid layout

- Monitors must touch: no gap and no overlap, as Windows enforces. A dropped monitor snaps to the
  nearest edge of another monitor, as Windows does.
- The primary monitor stays at (0,0). If the user moves a monitor so that the primary would no
  longer be at the origin, or a monitor ends up at a negative position, the core translates all
  positions so the primary is at (0,0) again.
- Before applying, the core calls `SetDisplayConfig` with `SDC_VALIDATE` and the same supplied
  arrays. If validation fails, nothing is applied, the layout on the page returns to the observed
  one and the page shows the Windows error code.
- The request carries the final desired positions in Windows pixels. The core checks the rules
  again and never trusts the UI's snapping.

### 4. Real-size drags map back to pixels

When the diagram is drawn at real size, a drop is converted to pixel positions with the same
anchor rule the diagram uses to place monitors:

- A neighbour is placed on the same side of the monitor it touches.
- An exact alignment Windows had (top, bottom or centre) is kept.
- Otherwise `layout_anchor` (`start`, `center` or `end`) decides which edge stays aligned.

The conversion lives in the shared UI logic that draws the diagram, so drawing and dropping cannot
disagree. The core receives pixels only.

### 5. Observation

Discovery already refreshes on display changes, so a layout changed in Windows, or by this feature,
reaches the page through the `monitors` section. After an apply, the core reads the layout back
and the page shows what Windows reports, not what was requested.

### 6. No restore journal, no revert prompt

This is a direct user edit, like Windows Settings. PowerTamer does not journal it, does not offer
to undo it and does not restore it after a crash or a restart. The user moves the monitor back.
Windows' own "keep these changes?" countdown applies to mode changes (resolution, refresh rate)
and is not involved, because no mode changes. Only source positions change.

This does not widen the journal. A future automatic or profile-driven layout change is a new
decision and goes through [ADR 0005](0005-mutation-journal.md).

## Rejected alternatives

- **No write at all.** Keeps the page read-only and the core simple. Rejected: the owner wants
  the Windows Settings experience on the page, and the read-only diagram duplicates a tool that
  already exists.
- **Only open `ms-settings:display`.** Already shipped as a button. Rejected as the whole answer:
  the user leaves the page and the Windows layout editor ignores PowerTamer's real-size view. The
  button stays.
- **Write from the UI process.** Rejected: the UI would hold a display-configuration capability,
  contrary to the thin-UI boundary, and could race the core's monitor gate and discovery.
- **Journal and auto-restore.** Rejected: the user asked for the change, so restoring it later
  would undo an intended edit. A restore would also need a rule for a layout the user changed in
  Windows in the meantime. It adds state with no safety gain here.
- **Write without `SDC_SAVE_TO_DATABASE`.** Rejected: the layout would be temporary and Windows
  would restore the saved one on the next topology change, which the user would read as a bug.

## Consequences

- PowerTamer can change a Windows setting that a bad drop can make awkward to use (a monitor
  placed where the pointer cannot reach it). The off-by-default toggle, the touching rule and the
  validation limit this; Windows Settings accepts the same risk.
- The `monitors` section gains a write action (the layout request) and an outcome set. The
  conformance mock accepts it and changes its simulated layout, so the page is testable without
  touching real displays. A contract change goes through [ADR 0006](0006-contracts-protocol-mock.md).
- A new saved setting and its card, with English and French strings.
- Simulated monitors never reach `SetDisplayConfig`.
- Open question: the layout of monitors that are connected but inactive, or of clone groups.
  The first version moves only active extended monitors and disables moving for a clone group.
- Open question: whether a layout change made while a PowerTamer monitor action is running (a
  planned Off or a restore under [ADR 0005](0005-mutation-journal.md)) must wait for the monitor
  gate. The core serializes both; the rule when a restore is pending needs to be settled at
  implementation.

## Claims to verify at implementation

- Whether `WM_DISPLAYCHANGE`, the current refresh trigger, fires on a position-only change made in
  Windows Settings and made by this feature. If it does not, the page needs another trigger.
- That Windows Settings applies a drag with the same `SetDisplayConfig` flags. Compare the saved
  layout after a drag in Windows Settings and after a PowerTamer move, across a restart.
- That a position-only apply does not cause a mode set, a flash or a hot-plug-like event on
  DisplayPort and HDMI, with the reference monitors (see [ADR 0011](0011-monitor-capabilities.md)).
- That `QDC_VIRTUAL_MODE_AWARE` and `SDC_VIRTUAL_MODE_AWARE` round-trip correctly on Windows 11.
- Behaviour with three or more monitors, mixed DPI, rotated monitors and a laptop panel.
- Keyboard moves and announcements with Narrator.

## Alignment on acceptance

- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: move this ADR from proposed to accepted.
- Add a dated `Extended by` note to [ADR 0011](0011-monitor-capabilities.md) and
  [ADR 0006](0006-contracts-protocol-mock.md) naming the new write action, and add the setting and
  the action to `docs/spec.md` and `docs/core-pipe-mock.md` with the implementing pull request.
