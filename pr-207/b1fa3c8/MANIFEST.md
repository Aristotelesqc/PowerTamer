# PR 207 at b1fa3c8, native review 2026-12-11

Windows Tauri/WebView2 release build against the core in `--mock` mode, captured with
`apps/ui/scripts/Capture-MockWindow.ps1`. Not composed: each build is the pushed commit.

- `default-*.png`, `default-report.json`: the existing live-window review, 332 passed, 0 failed.
- `state-*.png`: targeted states (switch on/off, restore dialogs, General language, custom limits).
- `before-ef04c1c/`: the same states on `dev` at ef04c1c.
- `geometry-*.json`: toggle-switch 48/48, select-card 72/72, overlay 66/66, settings-geometry
  fails `main-column-stable` (-15.333 px), identically on ef04c1c.

The captures are CDP page captures with the solid stand-in behind Mica, without the title bar.
The workstation was locked, so no on-screen capture with Mica was possible.

Build: `pnpm --dir apps/ui install --frozen-lockfile`, `cargo build --release --locked`,
`pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked`.

| Executable | SHA-256 |
| --- | --- |
| b1fa3c8 powertamer-ui.exe | a33ac41b59a83ca85a28eace311523e6fafb57eb7fe549b9c3bb819a2174fc23 |
| b1fa3c8 powertamer.exe | 399a4b1870b8a9427681f5711fb576cf12d2a0f7e7042725619b7421275e0af5 |
| ef04c1c powertamer-ui.exe | 758c52e1b4084dcf6644a61b04142f2b580abfc6d4d5d9a61be31d70ab542c7d |
| ef04c1c powertamer.exe | 413dfc3da48b5839d2dd8729359c1b83e75a9e221e1190641f6aeae0c48fc09c |
