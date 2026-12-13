# Mock App Icon Sources (ADR 0018)

Vector sources for the simulated-instance settings window and taskbar icon.

- `app-mock-{16,24,32,48,256}.svg`: Fluent purple cube variant of `../app/app-*.svg` with fixed `#FCE100` yellow lightning bolt.
- Generated outputs live in `../generated/app-mock/` (`app-mock-{16,24,32,48,256}.png` and `powertamer-mock.ico`) and are embedded only in non-`stable` (`cfg(powertamer_mock)`) builds of `powertamer-ui`.
