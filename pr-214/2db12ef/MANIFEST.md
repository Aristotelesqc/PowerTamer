# PR 214 at 2db12ef, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode. CDP page
captures with the solid stand-in behind Mica and no title bar: the workstation was locked.

Live-window review 332 passed, 0 failed, 41 captures. The commit only changes the live-window
script (Theme radio in the General Tab order); the application code is that of 633af22, whose
theme captures and contracts are in [pr-214/633af22](../633af22/MANIFEST.md).

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 55e6d0e13c36c546b57f9b70f3d2c8eea7db272f1406bf600cd1addeeaeaf3a8 |
| powertamer.exe | 399b937c974ae2f439418e51f3df12b8a9e81f24d44f01a203f213577116adc0 |
