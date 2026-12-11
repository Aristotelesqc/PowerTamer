# PR 214 at 9d7d067, theme setting, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode. Windows itself
stayed in dark app mode (`AppsUseLightTheme = 0`). On-screen captures of the real window with its
title bar, trimmed by a few pixels at the edges with transparent corners.

- `light-*`: theme forced to Light, four pages, FR and EN.
- `dark-*`: forced Dark, FR. `auto-*`: Follow Windows, FR.
- `light-after-restart.png`: window relaunched against the same mock core with Light saved.

The window requests the Mica backdrop (`DWMWA_SYSTEMBACKDROP_TYPE = 2`), but this PC's desktop is a
solid black color, so Mica renders as a flat #F3F3F3 or #202020. No wallpaper tint is shown.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 3157c0c3512d65be410c707a14c013ef911f30535462a5fea1ae614af8269e80 |
| powertamer.exe | e119bb869b0f4fac7be401f50b7cfd86a31d9989d3549d178ae9d1bf4e78edf1 |
