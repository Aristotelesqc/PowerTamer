# PR 209 at bf2a5a4, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode. This head does
not contain #207's 7749607. `window-*.png` are on-screen captures of the real window (title bar and Mica, current Windows dark theme). Other captures are CDP page captures with the solid stand-in behind Mica.

Live-window review 332 passed, 0 failed. Geometry: toggle-switch 48/48, select-card 72/72,
settings-layout 262/262, number-input 48/48. radio-expander is intermittent: two of three runs
reported 79 pass and 9 unavailable (`geometry-radio-expander.json`), one passed 88/88.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 0b1a90d54b182c7c0c53e799571a26abacc7c30e45d57b7350c9b1df384ffe8b |
| powertamer.exe | 9d3cc478d7f5f3c21384cd1cd6031d947f64e224a748e55b5ced2a393257a80f |
