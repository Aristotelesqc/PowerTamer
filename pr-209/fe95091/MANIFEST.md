# PR 209 at fe95091, native review 2026-12-11

Windows Tauri/WebView2 release build against the core in `--mock` mode, captured with
`apps/ui/scripts/Capture-MockWindow.ps1`. This head does not yet contain #207's b1fa3c8.

- `default-*.png`, `default-report.json`: live-window review, 323 passed, 1 failed (Tiers
  preset check: strict-mode violation on the new hidden sizer spans); 38 captures.
- `state-*.png`: targeted states.
- `geometry-*.json`: toggle-switch 48/48, select-card 72/72, settings-layout 262/262,
  radio-expander 88/88, number-input 48/48.

CDP page captures with the solid stand-in behind Mica, without the title bar (locked workstation).

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 865d93d1240f0c42825a1e59b7af047162b9cd23459bc41a69edf25d6e249ef9 |
| powertamer.exe | 3e2f73b681eb514e8fa7221803bdee8674532e6f39b519bce0a7e6f153718bfe |
