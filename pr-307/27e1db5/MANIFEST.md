# PR #307 at 27e1db5: Lighting page, native mock

Captured 2026-12-17 (UTC) on Windows 11, at 150 % scale, in the real WebView2 window, in French dark.

**Mock, not integration evidence.** The build is the #307 head `27e1db5` alone, not composed with #306. `powertamer.exe --mock --mock-pipe=rf307` ran with `powertamer-ui.exe --mock-pipe=rf307`. All data is simulated.

| File | State |
| --- | --- |
| `reachable-lighting-fr-dark-2560.png` | Normal scenario: OpenRGB reachable, no base profile yet, so the switch is disabled with its InfoBar. |
| `capture-succeeded-lighting-fr-dark-2560.png` | After pressing Capturer: the base profile becomes "Capture PowerTamer 1" and the switch is enabled. |
| `unreachable-lighting-fr-dark-2560.png` | `--mock-state=lighting=unknown`: "OpenRGB est injoignable" and every control disabled. This scenario also marks the whole section unknown, so the section-unknown InfoBar shows too. |

**Not captured, because the mock cannot produce them:**
- **restore owed:** `mock_lighting` hard-codes `restore_owed: false`;
- **failed capture:** the mock's capture never fails.

No UI fixture covers these two states. Real OpenRGB writes were not used.

Layout note: at this width the content column is left-aligned. Centering arrives with #289's `SettingsView` (`justify-self: center`), which the OpenRGB stack is to be rebased on.
