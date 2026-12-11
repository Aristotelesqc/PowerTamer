# ADR 0023: Tray menu rendered with Windows.UI.Composition

- Status: proposed
- Date: 2026-12-11
- Builds on: [ADR 0003](0003-interface-language.md), [ADR 0006](0006-contracts-protocol-mock.md)
  §3 (tray status and menu data), [ADR 0018](0018-isolated-mock-instance.md) (mock tray), and the
  owner decision on #170 implemented by #171 (custom tray menu drawn by the core)
- Issues: #206 (this decision), #170, #171, #14

## Context

Under #170 the core draws its own tray menu in a short-lived Win32 popup (#171). It draws with GDI
and lets DWM supply the rounded corners, the transient acrylic backdrop, the border and the shadow.
The owner reviewed it on 2026-12-11. The menu should look like the modern XAML menus of
Windows 11 (File Explorer, the taskbar): 8 epx corners, a shadow that is strong below and light on
the sides, and a crisp 1 epx outline. The current menu has a heavy shadow on every side and an
outline that looks blurred.

The prototypes in [`prototypes/tray-composition/`](https://github.com/Aristotelesqc/PowerTamer/blob/0d8f84b28049d9faeb5feb6d3c661074838dfe8b/prototypes/tray-composition/README.md)
measured both options on Windows 11 build 26300 at 150 %:

- **DWM ties the shadow of a popup to its corner preference.**
  - `DWMWCP_ROUND` gives 8 epx corners and the large window shadow.
  - `DWMWCP_ROUNDSMALL` gives a small shadow and ~4 epx corners, the same as a classic
    `TrackPopupMenu` menu.
  - `DWMWCP_DONOTROUND` gives square corners and no shadow.
  - No other attribute, window style or region changes this. A window region does not clip the
    system backdrop. 8 epx corners with the XAML shadow are therefore out of reach for a window
    whose backdrop, corners and shadow come from DWM.
- **The blurred outline** comes from the `DWMWCP_ROUND` shadow, which darkens the pixels next to the
  stroke to about the stroke's own value.
- **A composition visual tree reproduces the XAML menu.** It was measured against File Explorer's
  "See more" menu, a Windows App SDK `MenuFlyout`, in Dark over `#191919`:
  - corners are the same 8 epx;
  - the shadow matches within one or two grey levels on every side, with none above;
  - the Dark stroke must be much darker than the `#33000000` value #171 uses.
- **The WinUI shadow recipe for menus** (microsoft-ui-xaml, `DropShadowRecipe.h`, `ElevationHelper.cpp`
  and `Popup.cpp`) is:
  - a single directional shadow at elevation 16 (translation Z 32);
  - blur radius 16 epx, offset 8 epx down;
  - black at 14 % in Light and 26 % in Dark;
  - drawn in window insets of 10, 2, 10 and 18 epx (left, top, right, bottom).

## Decision

### 1. Composition renderer

The core renders the tray menu popup with Windows.UI.Composition:

- **Window:** a `WS_EX_NOREDIRECTIONBITMAP` popup with a desktop window target
  (`ICompositorDesktopInterop::CreateDesktopWindowTarget`), `DWMWCP_DONOTROUND` and
  `DWMWA_USE_HOSTBACKDROPBRUSH`. The core does not call `DwmExtendFrameIntoClientArea` or
  `DWMWA_SYSTEMBACKDROP_TYPE` on it.
- **No new runtime:** no XAML, WinUI, Windows App SDK or WebView, and no extra process or thread.
- **Thread and lifetime:** the popup stays on the core thread with the lifetime and modal loop of
  #171. The loop keeps dispatching every thread message, which composition also needs to present
  frames.
- **While the menu is closed:** no compositor, dispatcher queue controller, Direct3D or Direct2D
  device, surface or window exists, as today. Keeping any of them between openings requires
  measurements posted on the implementing pull request and the owner's approval there.

### 2. Look

Values are in effective pixels, scaled by the menu monitor's DPI:

- **Backdrop:** `CreateHostBackdropBrush` with the #171 WinUI tint on top, both clipped to an 8 epx
  rounded rectangle (`OverlayCornerRadius`).
- **Solid fallback:** a solid fill replaces the backdrop when Windows transparency effects are
  off, and whenever Windows withholds the host backdrop (for example on battery saving or in a
  Remote Desktop session), as WinUI acrylic does.
- **Shadow:** the WinUI recipe from the Context. A `DropShadow` is cast by an opaque rounded
  caster, in transparent window insets of 10, 2, 10 and 18 epx. The popup's position and the
  taskbar gap from #171 refer to the menu body, not to the window.
- **Stroke:** 1 epx, snapped to whole device pixels, drawn on top of the content. Its color in
  each theme is the one measured on a Windows App SDK `MenuFlyout` on the same Windows build, not a
  value derived from the menu surface. Dark is about black at 67 % opacity. Light is measured before
  implementation.
- **High contrast:** no backdrop, no shadow, system colors only, as in #171, with a solid
  `COLOR_WINDOWTEXT` stroke.
- **Motion:** the #171 slide from behind the taskbar, moving the window under `Shell_TrayWnd`, with
  no band and no unpainted first frame. No slide when Windows animations are off.

### 3. Content

- **Drawing:** Direct2D draws the rows into a `CompositionDrawingSurface` on a Direct3D 11 BGRA
  device, with WARP when no hardware device is available.
- **Text:** DirectWrite, with the #171 font, metrics and grayscale antialiasing.
- **Icons:** the #171 icon sources (`Segoe Fluent Icons` and the Fluent SVG masks) are kept.
- **Hover and separators:** composition visuals or surface drawing, with the #171 metrics.
- **Unchanged:** items, order, labels (ADR 0003 catalogs), actions, keyboard, dismissal, UI
  Automation and at-most-once dispatch, as in #171. Only the presentation changes.

### 4. Fallback chain

The core tries composition first, then the #171 GDI and DWM renderer, then the classic
`TrackPopupMenu` menu, with the same items. The #171 rule applies to each step: a renderer may
fail only before an action is committed, after retiring its popup cleanly, and the core logs the
failure stage. A device loss while the menu is open dismisses it. The next opening starts again
from composition.

### 5. Dependencies

The renderer uses features of `windows` 0.62.2, which #171 adds for UI Automation, and its
`windows-numerics` companion, already in the lock file as a dependency of `windows`. It adds no
other crate. The implementing pull request names the added features under the AGENTS.md
dependency rule.

## Rejected

- **`DWMWCP_ROUNDSMALL`:** it matches classic Win32 menus, not the XAML menus the owner chose. Its
  corners differ from those menus.
- **`DWMWCP_ROUND` with a different stroke color:** the large shadow stays, and it still blurs the
  outline.
- **XAML islands or a WinUI 3 popup:** the Windows App SDK runtime, a heavier process and slower
  cold opening, for one menu.
- **A WebView window:** a separate process and opening latency. ADR 0001 keeps the WebView for the
  settings window.
- **A layered window with software blur:** no live backdrop blur behind the menu, CPU cost on every
  frame, and a shadow drawn by hand anyway.

## Consequences

- **Look:** the tray menu matches the XAML menus of Windows 11 in corners, shadow and outline.
- **Maintenance:** the core keeps three presentations: composition, GDI and DWM, and the classic
  menu. Tests cover the fallback order and the at-most-once dispatch across all three.
- **Opening cost:** each opening creates a compositor and graphics devices. Latency, memory and
  binary size are measured before acceptance of the implementation.
- **Mock tray:** the ADR 0018 mock tray uses the same renderer, so the mock instance shows the same
  look.

## Alignment on acceptance

- `docs/spec.md`, core row of the executables table: the core draws its context menu with
  Windows.UI.Composition in a short-lived Win32 window, falls back to the GDI renderer and then to
  the classic Windows menu.
- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: move this ADR from proposed to accepted.

## Claims to verify at implementation

- The Light stroke color, measured on a Windows App SDK `MenuFlyout` as in the Dark measurement.
- Rendering in all four contrast themes, at 100 %, 150 % and 200 %, and with mixed DPI across
  monitors.
- Behavior with transparency effects off, Battery Saver, Remote Desktop and a WARP-only adapter.
- The device-lost path, an Explorer restart while the menu is open, and Narrator across the slide.
- First and repeated opening latency, resident memory with the menu closed and open, and release
  binary size, each against #171.
