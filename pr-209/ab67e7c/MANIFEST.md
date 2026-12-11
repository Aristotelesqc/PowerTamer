# PR 209 at ab67e7c, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode. CDP page
captures with the solid stand-in behind Mica and no title bar: the workstation was locked.

Live-window review 332 passed, 0 failed. Geometry: toggle-switch 48, select-card 72, overlay 66,
settings-geometry 4, settings-layout 262, radio-expander 88, number-input 64, tab-order 32,
dialog-nav 64, all passing. tiers-custom-*: Busiest core set to 30 and saved, so the page shows the
Custom preset and the header reads "Custom · after 2 min · Modified" (FR: "Personnalisé · après
2 min · Modifié"). geometry-custom-save.json is that run's report.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | a085352db9f038e77b01e501cedabc9245e0a8f2c489274fd2ee3c55d1eba253 |
| powertamer.exe | 826901949e072d14bc3927ab1784af53e22a0e0bed50bd3608a661d2065c66ac |
