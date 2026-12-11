# PR 214 at 633af22, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode. CDP page
captures with the solid stand-in behind Mica and no title bar: the workstation was locked, so the
native title bar and Mica for each theme choice were not captured on screen.

Live-window review (three runs): 331 passed, 1 failed each time. The failing check is "Tab and
Shift+Tab follow the settings order" on General: the harness expects the language select then
"Build and diagnostics", but the Theme radio group is now a tab stop in between
(see geometry-tab-order-probe.json). Geometry: toggle-switch 48, select-card 72, overlay 66,
settings-geometry 3, all passing. geometry-theme-choice.json: Theme choices (Follow Windows, Light,
Dark) in FR and EN set the page theme, rapid successive choices end on the last one.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 93bd8915103c23cbb3c68a3ca093ec6586d3396789898a0569f4ff268a240862 |
| powertamer.exe | 38f5ca2b0f7b60e75a5188e9277736e108bd199a8d2a9929cf2ad1089b9a1683 |
