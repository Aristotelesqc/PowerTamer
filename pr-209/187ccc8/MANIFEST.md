# PR 209 at 187ccc8, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode.

- `window-tiers-limits-*`: on-screen captures of the real window (dark, Windows theme; the desktop
  is solid black so Mica looks flat), closed, open and with an invalid draft, FR and EN.
- `state-tiers-limits*`, `default-*`: full-page CDP captures, light and dark.

Live-window review 332 passed, 0 failed. Geometry: toggle-switch 48, select-card 72, overlay 66,
settings-geometry 4, settings-layout 262, radio-expander 88, number-input 64, tab-order 32,
dialog-nav 64, all passing.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | e70aaa279a5aeb1e880af3126f196d3740e7ec87d2f7880842a6e4abb584c5f2 |
| powertamer.exe | a8d740f269c6735cba66aafef88d0f3c23e8eaf777bdcbaa495f36a9f33723d4 |
