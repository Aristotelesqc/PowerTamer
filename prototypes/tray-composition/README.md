# Tray menu composition rendering (prototype)

Evidence for issue #206: can the core's custom tray menu (#171) get the look of the modern XAML
menus (8 epx corners, a shadow strong below and light on the sides, a crisp 1 epx outline) without
WinUI or a WebView?

| Folder | Role |
|---|---|
| `.` (`tray-composition-probe`) | Popup rendered with Windows.UI.Composition: host backdrop and tint clipped to 8 epx, the WinUI directional shadow, a 1 epx stroke, Direct2D/DirectWrite rows and the slide from behind the taskbar |
| `dwm-shadow/` (`dwm-shadow-probe`) | Measures what DWM gives a Win32 popup: each corner preference with the current GDI approach, and a real `TrackPopupMenu` menu (`native`) |

Both probes show a window over a plain background, capture the screen with `BitBlt`, print edge,
corner and shadow profiles in grey levels and save the capture as a BMP. Flags are joined with `+`,
for example:

```powershell
cargo run --release -- dark+text+bg25+darkstroke out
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
- **Composition reproduces the XAML menu.** Measured against File Explorer's "See more" menu
  (a Windows App SDK `MenuFlyout`, Dark, over `#191919`): same 8 epx corners, same shadow within
  one or two grey levels on every side, no shadow above. The Dark stroke must be about black at
  67 % over the body (`darkstroke`), much darker than the `#33000000` value used today.
- **Slide:** moving the composition window under `Shell_TrayWnd` with `SetWindowPos` + `DwmFlush`
  shows no band and no grey first frame.
- **Gotchas:** the thread must pump messages while composing or nothing is presented, and
  `DwmExtendFrameIntoClientArea` must not be called, since it replaces the host backdrop with the
  DWM frame.

Detailed tables: the comments on issue #206. Not measured yet: the Light XAML stroke, high
contrast, 100 % and 200 %, mixed DPI, and memory and binary size in the core.
