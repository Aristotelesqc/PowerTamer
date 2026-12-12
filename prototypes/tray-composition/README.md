# Tray menu composition rendering (prototype)

Evidence for issue #206: can the core's custom tray menu (#171) get the look of the modern XAML
menus (8 epx corners, a shadow strong below and light on the sides, a crisp 1 epx outline) without
WinUI or a WebView?

| Folder | Role |
|---|---|
| `.` (`tray-composition-probe`) | Popup rendered with Windows.UI.Composition like a windowed WinUI `MenuFlyout`: the WinUI acrylic recipe over the host backdrop (`src/effects.rs`), clipped 1 epx inside with radius 7.5, the WinUI directional shadow, a translucent 1 epx stroke, Direct2D/DirectWrite rows and the 250 ms slide from behind the taskbar |
| `dwm-shadow/` (`dwm-shadow-probe`) | Measures what DWM gives a Win32 popup: each corner preference with the current GDI approach, and a real `TrackPopupMenu` menu (`native`) |

Both probes show a window over a plain background, capture the screen with `BitBlt`, print edge,
corner and shadow profiles in grey levels and save the capture as a BMP. Flags are joined with `+`,
for example:

```powershell
cargo run --release -- dark+text+bg25 out
cargo run --release -- dark+text+nobg out at=975,472 size=258,349 hold=8000
cargo run --release --manifest-path dwm-shadow/Cargo.toml -- light+opaque+roundsmall out
```

Each folder is a standalone crate outside the product workspace, so the workspace checks do not
build it. They are prototypes: no error handling to speak of, global state, fixed geometry.

## Findings (Windows 11 build 26300, 150 %)

- **DWM ties the shadow to the corner preference.** `DWMWCP_ROUND` gives the large window shadow
  (Dark tint, white background: darkness 112 / 85 / 65 below at 1 / 8 / 16 epx, 64 / 29 on the
  sides, 39 above). `DWMWCP_ROUNDSMALL` gives a small one and ~4 epx corners, identical to a real
  `TrackPopupMenu` menu. `DWMWCP_DONOTROUND` gives none. No other DWM attribute, window style or
  region changes it, and a window region does not clip the system backdrop.
- **The current outline looks blurred** because the `DWMWCP_ROUND` shadow darkens the pixels next
  to it to about the stroke's own value.
- **Composition reproduces the XAML menu, material included.** Reference: File Explorer's
  "Sort" menu, a Windows App SDK `MenuFlyout` with the desktop acrylic system backdrop, Dark, over
  a contrast pattern (black, white, grey, pure red, green and blue, sharp edges). File Explorer's
  "See more" menu, used first, is a `CommandBar` overflow with in-app acrylic: from a windowed
  popup it cannot see the desktop and renders opaque, so it is not a `MenuFlyout` reference.
- **The menu material is the WinUI acrylic recipe, without noise**
  (`AcrylicBackgroundFillColorDefaultBrush`): a luminosity blend with the luminosity color, then a
  color blend with the tint. Over black, white, grey, red, green and blue the real menu gives:
  - Dark (#2C2C2C, luminosity 0.96, tint 0.15): 42, 52, 47, (135, 7, 7), (7, 77, 7),
    (21, 21, 223);
  - Light (#FCFCFC, luminosity 0.85, tint 0): 214, 252, 233, (255, 213, 213), (210, 255, 210),
    (214, 214, 255).

  It looks opaque over grey content and lets colors through. The blur is Gaussian with a standard
  deviation of about 30 px at 150 %. The probe's effect graph over the host backdrop gives the same
  twelve values and the same edge profiles. Direct2D `Blend` takes the foreground as input 0.
- **Ring and shadow.** With the backdrop inset 1 epx (radius 7.5, soft edge), a caster 1 epx
  inside (radius 8, blur 17 epx, offset 8 epx, alpha `0x42` Dark, `0x23` Light) and the stroke
  (`#33000000` Dark, `#0F000000` Light) in the ring, the probe's shadow matches the real menu
  within 3 grey levels on every side over white and black, in both themes. The edge pixels differ
  by at most about 15 levels, from sub-pixel placement.
  - The caster must not be drawn: only its shadow. Drawn, it shows as a dark line through the
    backdrop's soft edge (WinUI punches it out). The probe uses a Direct2D rounded surface as the
    `DropShadow` mask on a visual with no brush.
  - A `LayerVisual` clips its shadow to its own bounds, so it is not used.
- **Slide:** moving the composition window under `Shell_TrayWnd` with `SetWindowPos` + `DwmFlush`
  shows no band and no grey first frame. The probe uses the `MenuPopupThemeTransition` values:
  half the menu height, 250 ms, cubic-bezier(0, 0, 0, 1).
- **Gotchas:** the thread must pump messages while composing or nothing is presented, and
  `DwmExtendFrameIntoClientArea` must not be called, since it replaces the host backdrop with the
  DWM frame.

Detailed tables: the comments on issue #206. Not measured yet: high contrast, 100 % and 200 %,
mixed DPI, and memory and binary size in the core.
