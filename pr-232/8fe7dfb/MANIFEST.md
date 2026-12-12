# PR 232 at 8fe7dfb: native WebView2 captures

Release build of `8fe7dfb`, `local` channel, mock core on CHARLES-PC. Captured through CDP with a solid stand-in behind Mica, workstation locked, no title bar.

- `exploratory-*`: exploratory mock profile, every destination, FR and EN, light and dark, 960 and 600 px, plus the open drawer (116 files).
- `conformance-*`: default mock profile, same matrix over its four pages (36 files).
- `default-*`: the repository's native review (332 checks passed, 0 failed).

The "real profile" here means the default (conformance) mock profile: nothing was captured against a real core.

To open the exploratory window, `Capture-MockWindow.ps1` was patched locally (not committed): `--mock-profile=exploratory` on both core and window, and the cold-start check accepting the "PowerTamer (Exploration)" title.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 6d2cb6a205bd5d1bf2f69ddbf27def260c4fc7a1d8ecf54ff16a954cd596dee3 |
| powertamer.exe | f63948c9bdf5403affeb8aff22b13678a5364b39d549bc9e0d250f2c6569ab40 |
