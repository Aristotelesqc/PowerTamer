# ADR 0024: Tray menu rendered with Windows.UI.Composition

- Status: accepted
- Date: 2026-12-11
- Accepted: 2026-12-17
- Builds on: [ADR 0003](0003-interface-language.md), [ADR 0006](0006-contracts-protocol-mock.md)
  §3 (tray status and menu data) as partially superseded by
  [ADR 0019](0019-monitor-loss-at-return.md) (tray menu items),
  [ADR 0018](0018-isolated-mock-instance.md) (mock tray), and the
  owner decision on #170 implemented by #171 (custom tray menu drawn by the core)
- Issues: #206 (this decision), #170, #171, #14

## Context

Under #170 the core draws its own tray menu in a short-lived Win32 popup (#171). It draws with GDI
and lets DWM supply the rounded corners, the transient acrylic backdrop, the border and the shadow.
The owner reviewed it on 2026-12-11. The menu should look like the modern XAML menus of
Windows 11 (File Explorer, the taskbar): 8 epx corners, a shadow that is strong below and light on
the sides, and a crisp 1 epx outline. The current menu has a heavy shadow on every side and an
outline that looks blurred.

The prototypes in [`prototypes/tray-composition/`](https://github.com/Aristotelesqc/PowerTamer/blob/23f9f945b116da238ff7e9ee3723ed39dc9a2d66/prototypes/tray-composition/README.md)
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
- **A composition visual tree reproduces the XAML menu, material included.** The reference is
  File Explorer's "Sort" menu, a Windows App SDK `MenuFlyout`, in Dark and Light over a contrast
  pattern (black, white, grey, pure red, green and blue, sharp edges):
  - **Material:** the WinUI acrylic recipe without noise (`AcrylicBackgroundFillColorDefaultBrush`):
    a luminosity blend with the luminosity color, then a color blend with the tint. Over the six
    colors the real menu gives, in Dark (`#2C2C2C`, luminosity 0.96, tint 0.15), 42, 52, 47,
    (135, 7, 7), (7, 77, 7) and (21, 21, 223); in Light (`#FCFCFC`, luminosity 0.85, tint 0),
    214, 252, 233, (255, 213, 213), (210, 255, 210) and (214, 214, 255). The menu looks opaque over
    grey content and lets colors through. The backdrop blur is Gaussian, with a standard deviation
    of about 30 px at 150 %. The prototype's effect graph over the host backdrop gives the same
    twelve values and the same blur profiles.
  - **Edges:** the shadow matches within 3 grey levels on every side over white and black, with
    none above, in both themes. The edge pixels differ by at most about 15 levels, from sub-pixel
    placement.
  - **Wrong reference avoided:** File Explorer's "See more" menu is a `CommandBar` overflow with
    in-app acrylic. From a windowed popup it cannot see the desktop and renders opaque. #171's
    opaque tint matched it, not a `MenuFlyout`.
- **The WinUI recipe for a windowed `MenuFlyout`** (microsoft-ui-xaml at `fb2f4541`; full audit
  with sources on #206):
  - **Material:** `MenuFlyoutPresenter` has a transparent background; the material is the
    `MenuFlyoutSystemBackdrop` desktop acrylic only.
  - **Backdrop clip:** 1 epx inside the menu (the border thickness), corner radius 8 - 1/2 = 7.5,
    soft edge (`Popup.cpp`, `ApplyRootRoundedCornerClipToSystemBackdrop`).
  - **Shadow:** a single directional shadow at elevation 16, cast by a rounded rectangle 1 epx
    inside the menu, blur 16 + 1 epx, offset 8 epx down, black at alpha `0x23` Light and `0x42`
    Dark, in window insets of 10, 2, 10 and 18 epx (left, top, right, bottom). WinUI punches the
    caster out of the shadow so it never shows through the translucent backdrop.
  - **Stroke:** `SurfaceStrokeColorFlyout`, `#0F000000` Light and `#33000000` Dark, in the ring
    the backdrop leaves free, over the shadow and the desktop.
  - **Motion:** `MenuPopupThemeTransition`, 250 ms over half the menu height,
    cubic-bezier(0, 0, 0, 1), backdrop, content and shadow moving together.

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

- **Backdrop:** the WinUI acrylic recipe applied to `CreateHostBackdropBrush` with a
  `CompositionEffectBrush`: a luminosity blend with the luminosity color, then a color blend with
  the tint, no noise. Dark: `#2C2C2C`, tint opacity 0.15, luminosity opacity 0.96 (measured equal
  to the real menu). Light: `#FCFCFC`, tint opacity 0, luminosity opacity 0.85, the WinUI
  `AcrylicBackgroundFillColorDefaultBrush` values (also measured equal to the real menu).
  The backdrop is clipped 1 epx inside the menu with a 7.5 epx radius and a soft edge. The #171
  opaque tint is not drawn.
- **Solid fallback:** the `AcrylicBackgroundFillColorDefaultBrush` fallback color (`#F9F9F9` Light,
  `#2C2C2C` Dark, to confirm against microsoft-ui-xaml at implementation) replaces the backdrop when
  Windows transparency effects are off, when Battery Saver is on, and in a remote session, as WinUI
  acrylic does. The core reads these on opening (`UISettings.AdvancedEffectsEnabled`,
  `PowerManager.EnergySaverStatus`, `GetSystemMetrics(SM_REMOTESESSION)`) and redraws if one
  changes while the menu is open.
- **Shadow:** the WinUI recipe from the Context, in transparent window insets of 10, 2, 10 and
  18 epx. Only the shadow is drawn, never the caster: a rounded rectangle drawn with Direct2D is
  the `DropShadow` mask of a visual with no brush. A drawn caster shows as a dark line through the
  backdrop's soft edge, and a `LayerVisual` clips its shadow to its own bounds. The popup's
  position, the taskbar gap from #171, hit testing, dismissal and UI Automation bounds refer to the
  menu body, not to the window: a click in the insets dismisses the menu as a click outside it does.
- **Stroke:** `#33000000` Dark and `#0F000000` Light, 1 epx, in the ring between the menu edge and
  the backdrop clip, over the shadow and the desktop. It is a translucent brush, not an opaque
  color derived from the menu surface.
- **High contrast:** no backdrop, no shadow, system colors only, as in #171, with a solid
  `COLOR_WINDOWTEXT` stroke.
- **Motion:** the #171 slide from behind the taskbar, moving the window under `Shell_TrayWnd`, with
  no band and no unpainted first frame, with the WinUI timing: 250 ms over half the menu height,
  cubic-bezier(0, 0, 0, 1). No slide when Windows animations are off.

### 3. Content

- **Drawing:** Direct2D draws the rows into a `CompositionDrawingSurface` on a Direct3D 11 BGRA
  device, with WARP when no hardware device is available.
- **Text:** DirectWrite, with the #171 font, metrics and grayscale antialiasing. Colors are the
  WinUI brushes with their alpha: `TextFillColorPrimary` (`#E4000000` Light, `#FFFFFF` Dark) and
  `TextFillColorSecondary` (`#9E000000`, `#C5FFFFFF`) for the check mark and the status row.
- **Icons:** the #171 icon sources (`Segoe Fluent Icons` and the Fluent SVG masks) are kept.
- **Hover and separators:** composition visuals or surface drawing, with the #171 metrics.
  Hover is `SubtleFillColorSecondary` (`#09000000`, `#0FFFFFFF`); separators are
  `DividerStrokeColorDefault` (`#0F000000`, `#15FFFFFF`). Keyboard focus and the pressed state
  follow the WinUI menu item (focus ring, `SubtleFillColorTertiary`); the implementing pull request
  lists any divergence.
- **Unchanged:** items, order, labels (ADR 0003 catalogs), actions, keyboard, dismissal, UI
  Automation and at-most-once dispatch, as in #171. Only the presentation changes.

### 4. Fallback chain

The core tries composition first, then the #171 GDI and DWM renderer, then the classic
`TrackPopupMenu` menu, with the same items. The #171 rule applies to each step: a renderer may
fail only before an action is committed, after retiring its popup cleanly, and the core logs the
failure stage. A device loss while the menu is open dismisses it. The next opening starts again
from composition.

### 5. Dependencies

The renderer uses features of `windows` 0.62.2 and `windows-core`, which #171 adds for UI
Automation, and the `windows-numerics` companion, already in the lock file as a dependency of
`windows`. The acrylic effects need the `Graphics_Effects` and
`Win32_System_WinRT_Graphics_Direct2D` features, to describe Direct2D `Blend` and `Flood` effects
without Win2D. It adds no other crate. The implementing pull request names the added features under the AGENTS.md
dependency rule.

## Rejected

- **`DWMWCP_ROUNDSMALL`:** it matches classic Win32 menus, not the XAML menus the owner chose. Its
  corners differ from those menus.
- **`DWMWCP_ROUND` with a different stroke color:** the large shadow stays, and it still blurs the
  outline.
- **XAML islands or a WinUI 3 popup:** the Windows App SDK runtime, a heavier process and slower
  cold opening, for one menu.
- **A WebView window:** a separate process and opening latency. ADR 0001 keeps the WebView for the
  main window.
- **A layered window with software blur:** no live backdrop blur behind the menu, CPU cost on every
  frame, and a shadow drawn by hand anyway.

## Consequences

- **Look:** the tray menu matches the XAML menus of Windows 11 in material, corners, shadow,
  outline and motion.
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
- `DESIGN.md`: a short "Tray menu" section recording the owner decision (the tray menu matches
  the Windows 11 XAML menus) and pointing to this ADR for its values, without copying them. The
  tray menu is drawn by the core, outside the main window and its tokens, so no token changes.
- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: move this ADR from proposed to accepted.

## Claims to verify at implementation

- Creating and shutting down the dispatcher queue controller, compositor and devices on the core
  thread at every opening: 100 consecutive openings without failure, handle or memory growth,
  with `ShutdownQueueAsync` completed by the modal loop before the next opening. If it fails, the
  fallback is to keep only the queue controller for the thread's lifetime, with the owner's
  approval as §1 provides.
- Rendering in all four contrast themes, at 100 %, 150 % and 200 %, and with mixed DPI across
  monitors.
- Behavior with transparency effects off, Battery Saver, Remote Desktop and a WARP-only adapter.
- The device-lost path, an Explorer restart while the menu is open, and Narrator across the slide.
- First and repeated opening latency, resident memory with the menu closed and open, and release
  binary size, each against #171.
