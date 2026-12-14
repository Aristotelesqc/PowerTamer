# Mock App Icon Sources (ADR 0018)

Vector sources for the simulated-instance settings window and taskbar icon.

- `app-mock-{16,24,32,48,256}.svg`: Fluent purple cube variant of `../app/app-*.svg` with fixed `#FCE100` yellow lightning bolt.
- Generated outputs live in `../generated/app-mock/`. Mock-capable builds of `powertamer-ui`
  embed the 16, 20, 24, 32, 48, 64, and 96 px PNGs for the window icon.
- The generator also retains the complete multiresolution `powertamer-mock.ico` and the 30, 36,
  40, 60, 72, 80, and 256 px PNGs for development shortcuts and possible shell relaunch icons.
  These files are available as generated assets. The current UI embeds only the PNGs listed above.
