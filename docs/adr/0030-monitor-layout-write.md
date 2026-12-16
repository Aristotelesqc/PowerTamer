# ADR 0030: Move monitors in the Windows layout from the Monitors page

- Status: proposed
- Date: 2026-12-16
- Builds on: [ADR 0005](0005-mutation-journal.md) (what the monitor journal owns),
  [ADR 0006](0006-contracts-protocol-mock.md) (section contracts, write outcomes),
  [ADR 0011](0011-monitor-capabilities.md) (discovery through `QueryDisplayConfig`, monitor gate),
  [ADR 0016](0016-persistent-mutations.md) (general persistent mutation and recovery contract),
  [ADR 0023](0023-main-application-interface.md) (main application interface)
- Supersedes in part (scoped interactive exception, on acceptance):
  [ADR 0016](0016-persistent-mutations.md) §§1–4 (the persistent-mutation and lifecycle-recovery
  rules for "Other device or configuration changes" / display settings, solely for user-confirmed,
  position-only desktop layout edits) and [ADR 0005](0005-mutation-journal.md) (creating no
  monitor restore ownership for those edits)
- Issues: #16, #226 (the read-only Monitors section and page are PRs #288 and #289; this ADR
  governs the later layout-write slice and preserves #289 promotion independently)

## Context

The Monitors page (PR #289, on the read-only `monitors` section of PR #288) draws the Windows
desktop layout as Windows Settings > Display does. By default the diagram uses each monitor's real
physical size (EDID) and the saved `layout_scale` setting (`physical` or `windows`) can switch to
Windows pixels. The saved `layout_anchor` setting (`start`, `center` or `end`) decides which edge
stays aligned when pixel positions are converted to real size. A monitor can be selected, nothing
more.

The owner wants to arrange monitors on this page like in Windows Settings: adjust monitor positions
and apply the new Windows layout without leaving the page. Today the only route is
`ms-settings:display`.

This writes to Windows display state, so it needs an explicit decision and a clear boundary against
PowerTamer's mutation journals. [ADR 0005](0005-mutation-journal.md) journals DDC/CI monitor
mutations that PowerTamer owns and must restore. [ADR 0016](0016-persistent-mutations.md) is the
general persistent mutation contract for all other owned configuration changes, including display
settings under §1 ("Other device or configuration changes").
[ADR 0011](0011-monitor-capabilities.md) governs monitor discovery and detaching/restoring through
`SetDisplayConfig`. Unlike a power policy or tier-driven change, a user-confirmed, position-only
layout edit is requested directly by the user as a permanent Windows arrangement and must not be
undone on exit, suspend, or restart.

## Decision

### 1. The page edits layout via Draft + Apply in Windows pixel coordinates, behind a setting

- Moving a monitor in the diagram changes the Windows desktop layout, one to one with Windows
  Settings > Display. External layout changes made in Windows show up on the page through
  discovery.
- A setting card under the diagram holds a toggle, **off by default**. Its description states
  plainly that moving a monitor changes Windows display settings. The setting is saved like
  `layout_scale` and `layout_anchor`.
- **Off:** monitors can only be selected, as today.
- **On (Draft + Apply):** a monitor can be moved in a **local UI draft** by pointer drag-and-drop
  and also with the keyboard (arrow keys move the selected monitor in defined pixel steps or to the
  next valid position; the result is announced). Keyboard moves are required, not optional, so that
  the feature is reachable without a pointer.
  - **Explicit Draft + Apply:** Pointer drags and keyboard arrow moves edit only the local draft and
    never issue native `SetDisplayConfig` calls per pointer move or single arrow key press.
  - **Apply:** An explicit **Apply** button sends a single `LayoutRequest` for the completed draft
    to the core.
  - **Cancel / Escape:** Both a **Cancel** button and the **Escape** key discard the draft and
    restore the preview to the last observed Windows layout.
  - If an observed topology change arrives from the core while a draft is open, the draft is marked
    stale against the new topology generation so stale coordinates cannot be applied.
- **Coordinate space for editing (first implementation):** Layout editing (both pointer
  drag-and-drop and keyboard arrow moves) operates **exclusively in Windows pixel coordinates**
  (`layout_scale = "windows"`), which maps bijectively 1:1 with
  `DISPLAYCONFIG_SOURCE_MODE.position`. The physical-size view (`layout_scale = "physical"` /
  `realSize`) remains available **read-only**. Direct editing in physical-size view is kept as a
  **planned future extension** (see §4).
- The UI sends a typed layout request to the core over the local pipe. It never calls a display API.

### 2. The core validates, fences, and writes the layout

- The core process, not the UI process, applies the layout. It owns the monitor gate and already
  runs `QueryDisplayConfig`. A write from the UI process is rejected (see Rejected).
- **Request identity and generation:** Every `LayoutRequest` carries:
  - `expected_topology_generation` (an observed topology generation token from the core's
    `monitors` snapshot); and
  - target positions `(x, y)` in `i32` Windows pixels keyed by **stable live source identity**
    (`adapter_luid` + `source_id`, with a validated active target mapping from the core's live
    snapshot) — never by UI display name, array index, or connector ordinal.
- **Fencing and restore priority (normative):**
  - Layout edits serialize on the core's monitor gate (`monitors.lock` / monitor worker gate) under
    the following rule: **Recovery has strict admission/dispatch priority. Refuse a new layout edit
    when recovery is pending or in flight; recheck before each native mutation and never start a
    subsequent Apply when recovery has become pending. A synchronous native call already in flight
    is not assumed cancellable. Preserve actual native-call ownership, fence conflicting work,
    report residual contention honestly, and follow the qualified recovery path without allowing UI
    work or an unbounded gate wait to consume P0 shutdown/recovery budgets. Do not enable layout
    writes on a configuration where this coexistence cannot be qualified.**
  - The core **refuses** a layout edit (fails closed, never queues behind or preempts recovery, and
    never retries stale requested positions against a changed topology) whenever:
    - any relevant owned monitor restore or unresolved recovery record is pending or in flight, or
      the monitor journal is degraded/unreadable;
    - the session is in suspend, shutdown, remote, or otherwise disallowed console/session state;
    - display topology is currently unstable or `expected_topology_generation` does not match the
      current observed topology generation; or
    - the requested source set does not exactly match the active extended sources, targets an
      inactive/detached output, or involves a clone / duplicate-source group (layout moves are
      disabled for clone groups in the first version).
- **Validate-then-Apply sequence (`SetDisplayConfig`):**
  1. Under the monitor gate, check session eligibility, authorization, no pending/in-flight
     relevant restore, and topology stability.
  2. Query the live configuration fresh (`QueryDisplayConfig` with `QDC_ONLY_ACTIVE_PATHS`, plus
     `QDC_VIRTUAL_MODE_AWARE` if discovery uses it). Verify `expected_topology_generation` matches,
     the exact active source set matches the request (`adapter_luid` + `source_id` and validated
     target mapping, no duplicate sources/clones), and all non-position fields (paths, target modes,
     resolutions, refresh rates, rotation, scaling) are unchanged from the live read.
  3. Run checked normalization and geometry validation (§3). Reject before calling Windows if invalid.
  4. Modify only `DISPLAYCONFIG_SOURCE_MODE.position` for each active source and call
     `SetDisplayConfig` with `SDC_VALIDATE | SDC_USE_SUPPLIED_DISPLAY_CONFIG` (adding
     `SDC_VIRTUAL_MODE_AWARE` if queried with `QDC_VIRTUAL_MODE_AWARE`) **without
     `SDC_SAVE_TO_DATABASE`** and without `SDC_ALLOW_CHANGES`. If validation fails, abort, leave
     Windows state untouched, report the typed outcome and Windows error code, and publish the
     observed layout.
  5. **Recheck immediately before applying:** verify authorization, session eligibility, no pending
     recovery, and current topology generation again. Fail closed on any mismatch.
  6. Call `SetDisplayConfig` with
     `SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_SAVE_TO_DATABASE` (plus
     `SDC_VIRTUAL_MODE_AWARE` if applicable, still without `SDC_ALLOW_CHANGES`).
  7. **Fresh read-back:** query the active configuration again after apply and report the typed
     outcome (`verified`, `mismatch`, `unavailable`, or `failed`), publishing the **observed**
     Windows layout rather than what was requested.
- Windows documents these flags and combinations ("Set a specified display configuration and save to
  the database") in
  [SetDisplayConfig](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setdisplayconfig):
  `SDC_APPLY` sets the configuration, `SDC_USE_SUPPLIED_DISPLAY_CONFIG` uses the supplied arrays
  instead of the database, `SDC_SAVE_TO_DATABASE` persists the result and is valid only with
  `SDC_USE_SUPPLIED_DISPLAY_CONFIG`, and `SDC_VALIDATE` tests a configuration without setting it.
  Without `SDC_ALLOW_CHANGES`, `SetDisplayConfig` does not alter supplied paths or modes (failing
  with `ERROR_BAD_CONFIGURATION`).
- **Unavoidable cross-process race:** Windows offers no atomic cross-process transaction across
  `SDC_VALIDATE` and `SDC_APPLY`. If an external actor (such as Windows Settings) changes display
  topology between PowerTamer's validation and apply calls, `SetDisplayConfig` may reject the call
  or apply against a changed topology. PowerTamer does not claim cross-process atomicity; it
  detects any discrepancy in the post-apply read-back, reports the observed state, and never retries
  stale coordinates.
- No elevation is needed (the spec already lists `SetDisplayConfig` as unprivileged). The call
  fails with `ERROR_ACCESS_DENIED` outside the console session, and the core reports that outcome.

### 3. Coordinate validity and checked arithmetic

- **Negative coordinates are normal and valid:** Displays positioned to the left of or above the
  primary monitor have negative `x` or `y` coordinates in Windows pixel space.
- **Primary normalization only:** The primary monitor sits at `(0, 0)`. If a request leaves the
  primary source at `(px, py) != (0, 0)`, the core normalizes **only** by subtracting `(px, py)`
  from every source's `(x, y)` so the primary returns to `(0, 0)`. The core **never** translates
  positions to force all coordinates positive.
- **Rectangle validity and connectedness (PowerTamer policy):**
  - Source widths and heights come strictly from the live `QueryDisplayConfig` source modes and must
    be positive (`width > 0`, `height > 0`).
  - All active source rectangles must be **pairwise non-overlapping** (zero positive-area
    intersection).
  - The active source rectangles must form **one connected graph where edges represent positive
    shared-edge contact** (a shared boundary segment of positive length `> 0`; corner-only point
    contact does not connect two monitors). Every pair does not need to touch; the set of monitors
    must form a single connected component.
  - **Policy attribution:** Requiring one connected graph of positive shared-edge contact (and
    snapping dropped monitors to touching edges in the UI) is **PowerTamer's stricter policy, not
    an established Windows guarantee**; Windows itself enforces non-overlap and primary-at-origin.
- **Defined bounds and checked `i32` arithmetic:** Every normalization subtraction
  (`pos - primary_pos`), rectangle edge computation (`x + width`, `y + height`), overlap check, and
  shared-edge adjacency check uses **checked `i32` arithmetic** (or widened `i64` checks rejecting
  any value whose position or far edge overflows `i32`). Any overflow or out-of-bounds coordinate is
  rejected before calling `SetDisplayConfig`.
- The core checks all of these rules server-side and never trusts UI snapping.

### 4. Physical-size view stays read-only; future direct editing

- The physical-size view (`realSize` from PR #289) uses traversal, collision pushing, and estimated
  physical-size fallbacks for monitors lacking valid EDID dimensions. Because distinct Windows pixel
  layouts can project to the same physical diagram, that projection is lossy and non-invertible.
- For the first implementation, the physical-size view remains **read-only**. Moving monitors
  (pointer drag-and-drop and keyboard arrow moves) is available only in Windows pixel coordinates
  (`layout_scale = "windows"`), where each drag or arrow step maps 1:1 to `DISPLAYCONFIG_SOURCE_MODE.position`.
- **Planned future extension:** Direct editing in the physical-size view remains a planned future
  extension. Rather than attempting to invert the current `realSize` heuristic, that follow-up work
  will explore **inter-monitor anchor relationships** (for example, preserving explicit touching
  sides and alignment anchors between neighbours) and settle deterministic snapping and conflict rules
  in its own review before enabling edits in physical view.

### 5. Observation

Discovery already refreshes on display changes, so a layout changed in Windows, or by this feature,
reaches the page through the `monitors` section. After an apply, the core reads the layout back
and the page shows what Windows reports, not what was requested.

### 6. Normative interactive exception to ADR 0016 (and ADR 0005 / ADR 0011)

- **Normative rule:** *"A user-confirmed, position-only desktop layout edit is a direct OS
  configuration action, not an owned policy mutation. It creates no restore ownership. No
  automatic, scheduled, profile- or tier-driven operation may use this exception. All existing
  monitor recovery records and fences remain in force."*
- PowerTamer does not journal this edit, does not offer to restore it after a crash, restart, or
  uninstall, and does not trigger Windows' mode-change "keep these changes?" countdown (only
  `DISPLAYCONFIG_SOURCE_MODE.position` changes; no resolution, refresh rate, or path changes).
- **No other exception:** There is **no** journal exception for resolution, refresh rate, rotation,
  scaling, HDR/advanced colour, input source, or disabling/detaching display paths. Any write
  changing those settings, and any automatic, scheduled, profile-driven, or tier-driven layout
  change, requires its own ADR and full compliance with [ADR 0016](0016-persistent-mutations.md)
  (and [ADR 0005](0005-mutation-journal.md) / [ADR 0011](0011-monitor-capabilities.md)).

## Rejected alternatives

- **No write at all.** Keeps the page read-only and the core simple. Rejected: the owner wants
  the Windows Settings layout-arrangement experience on the page without leaving PowerTamer.
- **Only open `ms-settings:display`.** Already shipped as a button. Rejected as the whole answer:
  the user leaves the page to perform simple position edits. The button stays.
- **Write from the UI process.** Rejected: the UI would hold a display-configuration capability,
  contrary to the thin-UI boundary, and could race the core's monitor gate and discovery.
- **Journal and auto-restore.** Rejected: the user asked for the change, so restoring it later
  would undo an intended edit. A restore would also need a rule for a layout the user changed in
  Windows in the meantime. It adds state with no safety gain here.
- **Write without `SDC_SAVE_TO_DATABASE`.** Rejected: the layout would be temporary and Windows
  would restore the saved one on the next topology change, which the user would read as a bug.
- **Live `SetDisplayConfig` per pointer move or arrow key press.** Rejected: floods the Windows
  display stack during multi-monitor rearrangements, leaves partial intermediate states in the
  database, and cannot be cleanly cancelled with Escape. Draft + Apply avoids intermediate native
  writes.
- **Invert `realSize` for physical-view editing in v1.** Rejected: `realSize` is non-invertible and
  can introduce unintended shifts on non-dragged screens or silent no-ops; Windows pixel editing is
  exact, while anchor-based physical editing is deferred as a future extension.
- **Translate all monitors to force positive coordinates.** Rejected: monitors left of or above the
  primary monitor legitimately have negative Windows coordinates; only subtracting the primary's
  position preserves `(0, 0)` at the primary.

## Consequences

- PowerTamer can change a Windows setting that a bad drop can make awkward to use (a monitor
  placed where the pointer cannot reach it smoothly). The off-by-default toggle, Draft + Apply with
  Cancel/Escape, connected positive-edge policy, and `SDC_VALIDATE` limit this; Windows Settings
  accepts the same risk.
- The `monitors` section gains a layout write action (`LayoutRequest` with
  `expected_topology_generation` and stable source identity) and typed outcome set. The conformance
  mock accepts it, validates the same rules, and updates its simulated layout without touching real
  displays. Contract changes go through [ADR 0006](0006-contracts-protocol-mock.md).
- A new saved setting and its card, with English and French strings under
  [ADR 0003](0003-interface-language.md).
- Simulated monitors never reach `SetDisplayConfig`.
- Open question: layout of monitors that are connected but inactive, or of clone groups. The first
  version moves only active extended monitors and disables moving for a clone group.
- Read-only PR #289 promotion remains independent and unblocked by this ADR.

## Claims to verify and test cases at implementation

- **Windows behaviour to verify on hardware:**
  - Whether `WM_DISPLAYCHANGE`, the current refresh trigger, fires on a position-only change made in
    Windows Settings and made by this feature. If it does not, the page needs another trigger.
  - That Windows Settings applies a drag with the same `SetDisplayConfig` flags. Compare the saved
    layout after a drag in Windows Settings and after a PowerTamer move, across a restart.
  - That a position-only apply does not cause a mode set, a flash, or a hot-plug-like event on
    DisplayPort and HDMI, with the reference monitors (see [ADR 0011](0011-monitor-capabilities.md)).
  - That `QDC_VIRTUAL_MODE_AWARE` and `SDC_VIRTUAL_MODE_AWARE` round-trip correctly on Windows 11.
  - Behaviour with three or more monitors, mixed DPI, rotated monitors, negative coordinates, and a
    laptop panel.
  - Keyboard moves and announcements with Narrator, plus Draft + Apply, Cancel, and Escape flow.
- **Required unit, mock, and integration test cases:**
  - **Hotplug / topology change during drag or open draft:** topology generation increments, stale
    `expected_topology_generation` is rejected, draft is invalidated without retrying stale
    positions.
  - **Topology change between `SDC_VALIDATE` and `SDC_APPLY`:** pre-apply recheck rejects changed
    generation before `SDC_APPLY`; external cross-process change after recheck is surfaced via
    post-apply read-back as `mismatch` with observed layout published.
  - **Duplicate source / clone group:** layout edit is rejected and editing controls are disabled
    for clone groups.
  - **Negative positions:** monitors left of or above primary `(0, 0)` pass checked `i32` validation
    and normalize only relative to primary without positive-coordinate shifting; arithmetic overflow
    is rejected cleanly.
  - **Partial or failed read-back:** post-apply read-back failure reports `unavailable` or
    `mismatch` honestly without claiming `verified` or echoing requested coordinates as observed.
  - **Hardware coexistence qualification:** Verify on the reference hardware configuration that
    layout edits and P0 recovery satisfy strict admission/dispatch priority without UI work or
    unbounded gate waits consuming P0 shutdown/recovery budgets before enabling layout writes.
  - **Pending restore before admission:** when an owned restore or unresolved recovery record is
    already pending or in flight, a layout edit is refused immediately with zero native
    `SetDisplayConfig` calls.
  - **Restore arriving during blocked `SDC_VALIDATE`:** pre-apply recheck detects pending recovery
    and never starts `SDC_APPLY`, while preserving actual native-call ownership until `SDC_VALIDATE`
    returns.
  - **Restore arriving during blocked `SDC_APPLY`:** no fictitious cancellation or premature gate
    release; actual native-call ownership is preserved until `SetDisplayConfig` returns, conflicting
    work is fenced, residual contention is reported honestly, and the qualified recovery path
    proceeds without UI work or an unbounded gate wait consuming P0 shutdown/recovery budgets.
  - **Suspend / shutdown and late read-back:** suspend/shutdown refuses new admission and respects
    P0 shutdown/recovery budgets while keeping in-flight native ownership intact; late read-back
    never reports requested coordinates as `verified` after topology change or fencing, treating
    topology generation and native in-flight ownership independently.
  - **Unrelated resolved or non-blocking state:** behaves according to the gate rules without
    blocking normal layout admission.

## Alignment on acceptance

- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: move this ADR from proposed to accepted.
- Add dated `Partially superseded by` / `Scoped interactive exception` notes to
  [ADR 0016](0016-persistent-mutations.md) (naming §§1–4 for user-confirmed, position-only desktop
  layout edits, preserving all other mutation and recovery rules) and
  [ADR 0005](0005-mutation-journal.md), plus dated `Extended by` notes to
  [ADR 0011](0011-monitor-capabilities.md) and [ADR 0006](0006-contracts-protocol-mock.md) naming
  the new layout write action and fencing rules (those earlier ADRs are not edited in this pull
  request).
- Add the setting, Draft + Apply flow, fencing rules, and `monitors` layout write action to
  `docs/spec.md` and `docs/core-pipe-mock.md` with the implementing pull request.
