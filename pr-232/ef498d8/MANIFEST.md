# PR 232 at ef498d8: native WebView2 captures

Release build of `ef498d8`, `local` channel, mock core on a Windows 11 PC. Captured through CDP with a solid stand-in behind Mica, workstation locked, no title bar. The repository's `Capture-MockWindow.ps1 -MockProfile` was used unmodified.

- `exploratory-*`: exploratory mock profile, every destination, FR and EN, light and dark, 960 and 600 px, plus the open drawer (116 files).
- `conformance-*`: default mock profile, same matrix over its four pages (36 files).
- `default-*`: the repository's native review on the default profile (332 passed, 0 failed).

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | 4fe89c641487f8ae9b65ef6a22a6d1d02e4bd48dee6c7dc59322b7194383f7e0 |
| powertamer.exe | aa522f54a1a8d251e6148cdfdf26be78162d1dde1e1c7d9f19dd276a06dfa3e4 |
