# PowerTamer UI screenshots

Screenshots of the real settings window (Tauri 2, WebView2) driven by Playwright over the WebView2
debugging port, against the core in `--mock` mode. All data is simulated; nothing comes from a
real machine. The window uses Mica, so each capture paints WinUI's `SolidBackgroundFillColorBase`
(#F3F3F3 light, #202020 dark) behind the page as a stand-in.

This branch holds screenshots and their review evidence and is never merged. Folders: `pr-<number>/<commit>/`.
File names: `<scenario>-<page>-<lang>-<scheme>-<width>.png`; `<scenario>-report.json` lists
the checks that passed and failed.

## Runs

- [pr-551/f244375/chrome](pr-551/f244375/chrome/) - Chrome captures from CI, not the real window. [Details](pr-551/f244375/chrome/MANIFEST.md).

- [pr-551/4b1d685/chrome](pr-551/4b1d685/chrome/) - Chrome captures from CI, not the real window. [Details](pr-551/4b1d685/chrome/MANIFEST.md).

- [pr-551/fda4a15/chrome](pr-551/fda4a15/chrome/) - Chrome captures from CI, not the real window. [Details](pr-551/fda4a15/chrome/MANIFEST.md).

- [pr-544/d11763a/chrome](pr-544/d11763a/chrome/) - Chrome captures from CI, not the real window. [Details](pr-544/d11763a/chrome/MANIFEST.md).

- [pr-544/d6837ca/chrome](pr-544/d6837ca/chrome/) - Chrome captures from CI, not the real window. [Details](pr-544/d6837ca/chrome/MANIFEST.md).

- [pr-541/1c9f826/chrome](pr-541/1c9f826/chrome/) - Chrome captures from CI, not the real window. [Details](pr-541/1c9f826/chrome/MANIFEST.md).

- [pr-541/e8ce227/chrome](pr-541/e8ce227/chrome/) - Chrome captures from CI, not the real window. [Details](pr-541/e8ce227/chrome/MANIFEST.md).

- [pr-512/fddec4a/chrome](pr-512/fddec4a/chrome/) - Chrome captures from CI, not the real window. [Details](pr-512/fddec4a/chrome/MANIFEST.md).

- [pr-500/e7f01c3/chrome](pr-500/e7f01c3/chrome/) - Chrome captures from CI, not the real window. [Details](pr-500/e7f01c3/chrome/MANIFEST.md).

- [pr-500/9e4f840/chrome](pr-500/9e4f840/chrome/) - Chrome captures from CI, not the real window. [Details](pr-500/9e4f840/chrome/MANIFEST.md).

- [pr-503/b9b7f9d/chrome](pr-503/b9b7f9d/chrome/) - Chrome captures from CI, not the real window. [Details](pr-503/b9b7f9d/chrome/MANIFEST.md).

- [pr-503/9d6e833/chrome](pr-503/9d6e833/chrome/) - Chrome captures from CI, not the real window. [Details](pr-503/9d6e833/chrome/MANIFEST.md).

- [pr-500/a2bf982/chrome](pr-500/a2bf982/chrome/) - Chrome captures from CI, not the real window. [Details](pr-500/a2bf982/chrome/MANIFEST.md).

- [pr-503/0476cd8/chrome](pr-503/0476cd8/chrome/) - Chrome captures from CI, not the real window. [Details](pr-503/0476cd8/chrome/MANIFEST.md).

- [pr-500/07a3ac0/chrome](pr-500/07a3ac0/chrome/) - Chrome captures from CI, not the real window. [Details](pr-500/07a3ac0/chrome/MANIFEST.md).

- [pr-500/e5a94fb/chrome](pr-500/e5a94fb/chrome/) - Chrome captures from CI, not the real window. [Details](pr-500/e5a94fb/chrome/MANIFEST.md).

- [Lighting #307 at f497d26](pr-307/f497d26/MANIFEST.md) with a pending restore outside the console session, French dark and English light.

- [pr-338/e448492](pr-338/e448492/) - Navigation motion in the release build after the duration-parsing fix: pill 600 ms and page entrance 250 ms in light and dark, fast repeated navigation, frame strips, per-frame traces and window captures. [Details](pr-338/e448492/MANIFEST.md).

- [pr-338/80aa948](pr-338/80aa948/) - Navigation motion in native WebView2: as built the pill and page entrance do not play (duration tokens minified to seconds, parsed as milliseconds); frame strips and real-time traces with the tokens overridden show the intended motion, fast repeated navigation and reduced motion. [Details](pr-338/80aa948/MANIFEST.md).

- [pr-337/e201551](pr-337/e201551/) - Updates card on the Settings page, EN/FR, light/dark, with card alignment measured against the other cards after #303. Only the non-release-build state is producible natively. [Details](pr-337/e201551/MANIFEST.md).
- [Cooling #285](pr-285/03c6ce1/) and [Lighting #307](pr-307/86aabeb/) in a composed native mock. Add menu, split and modal curve editors, keyboard capture and return after clearing the base profile.

- [pr-307/27e1db5](pr-307/27e1db5/) - Lighting page in the native mock: OpenRGB reachable, capture succeeded, unreachable. Restore owed and failed capture cannot be produced by the mock. [Details](pr-307/27e1db5/MANIFEST.md).

- [pr-289/1303371](pr-289/1303371/) - Native check composed with #301 on the real core: disclosure opened by pointer, drawing switch, keyboard fold, reopen, Identify in dark and in app-light under dark Windows, five pages at a maximized 4K window. [Details](pr-289/1303371/MANIFEST.md).

- [pr-303/09fb2a2](pr-303/09fb2a2/) - WinUI/Fluent alignment of cards, headings, expanders and controls: native WebView2 at 150 % (FR, light, dark, emulated forced colors), Tiers custom limits, focus rings at 400 %, card-edge before/after against `dev` 2d6ec36, baseline tray menu. 2924 geometry invariants passed. [Details](pr-303/09fb2a2/MANIFEST.md).

- [pr-289/f50f226](pr-289/f50f226/) - Monitors canvas with Identify in view, on the real core (owner's reference PC, labelled as measured evidence), French dark. Physical and resolution drawings, keyboard focus. [Details](pr-289/f50f226/MANIFEST.md).

- [pr-289/0a42e35](pr-289/0a42e35/) - Seven French WebView2 conformance mock captures of Monitors and Settings, 520 to 1920 px. [Layout checks](pr-289/0a42e35/layout-report.json).

- [review/eacef7e](review/eacef7e/) - Composed local assembly of #289 (`feat/monitors-page` + `origin/dev`) and #285 (`feat/cooling-v2` / #293 convergence). 6 dark-mode Cooling captures in WebView2 (`--mock`), 30/30 unit tests, 6 `cooling-v2` and 25 `profiles-monitors` geometry checks passed; live desktop #289 Monitors + `Identify` validation, Contrast Themes, and Narrator remain open. [Conflict resolutions](review/eacef7e/assembly-resolutions.patch).

- [pr-293/332f568](pr-293/332f568/) - Consolidated Cooling workspace (#285 and #276 convergence), EN/FR, light/dark, 1440/960/480 px, calibration dialog, 200% text. 6 geometry checks passed in WebView2.

- [pr-276/eb9f73f](pr-276/eb9f73f/) - Compact fan workspace, XY curves and sensor recipes. 16 WebView2 checks passed.

- [pr-276/4d6d305](pr-276/4d6d305/) - Exploratory fans, calibration and curves. All 16 hardware checks passed in WebView2.

- [pr-248/66da8c3](pr-248/66da8c3/) — developer mode following ADR 0027: greyed switch with each reason, return-to-Stable confirmation. [Details](pr-248/66da8c3/README.md).

- [review/4fe5634](review/4fe5634/) - Composed updates, dashboard, hardware, observation and monitor review. 103 WebView2 checks passed.

- [pr-254/f3cb553](pr-254/f3cb553/) — Native exploratory scenario walkthrough, composed with Settings and versioned SettingsCard.

- [pr-248/2585a2b](pr-248/2585a2b/) — Keep-awake coffee cup in native Windows WebView2.

- [pr-248/ceb1c0d](pr-248/ceb1c0d/) — Exploratory Settings and update walkthrough. Native Windows WebView2, 31 captures and 50 passing geometry checks.

- [pr-238/db8e1a7](pr-238/db8e1a7/) — native review on the exploratory and default mock profiles. [Details](pr-238/db8e1a7/MANIFEST.md).
- [pr-232/ef498d8](pr-232/ef498d8/) — new Graphics and Alerts glyphs, native -MockProfile exploratory. [Details](pr-232/ef498d8/MANIFEST.md).
- [pr-232/8fe7dfb](pr-232/8fe7dfb/) — exploratory and default mock profiles, FR/EN, light/dark, wide/narrow. [Details](pr-232/8fe7dfb/MANIFEST.md).
- [pr-214/900931c](pr-214/900931c/) — 2026-12-11, on-screen captures of the real window in forced Light, forced Dark and Follow Windows, startup flash check, live-window review 332 passed, 0 failed. [Details](pr-214/900931c/MANIFEST.md).
- [pr-209/ab67e7c](pr-209/ab67e7c/) — 2026-12-11, adversarial review fixes and Custom header reserve, 332 checks and nine geometry contracts passed. [Details](pr-209/ab67e7c/MANIFEST.md).
- [pr-214/2db12ef](pr-214/2db12ef/) — 2026-12-11, Tab-order check fixed, live-window review 332 passed, 0 failed. [Details](pr-214/2db12ef/MANIFEST.md).
- [pr-214/633af22](pr-214/633af22/) — 2026-12-11, theme read-only, applyTheme order and Follow Windows; 331 checks passed, 1 failed (stale Tab-order check), four geometry contracts passed. [Details](pr-214/633af22/MANIFEST.md).
- [pr-207/0edea33](pr-207/0edea33/) — 2026-12-11, overlay and restore-dialog fixes, 332 checks and four geometry contracts passed. [Details](pr-207/0edea33/MANIFEST.md).
- [pr-209/746760f](pr-209/746760f/) — 2026-12-11, Tiers header reserve, 332 checks and nine geometry
  contracts passed. [Details](pr-209/746760f/MANIFEST.md).
- [pr-209/df75339](pr-209/df75339/) — 2026-12-11, header separator fix, 332 checks passed, 0 failed.
  [Details](pr-209/df75339/MANIFEST.md).
- [pr-209/187ccc8](pr-209/187ccc8/) — 2026-12-11, Tiers header status line, 332 checks passed, 0 failed.
  [Details](pr-209/187ccc8/MANIFEST.md).
- [pr-214/9d7d067](pr-214/9d7d067/) — 2026-12-11, theme setting: forced Light, forced Dark and Follow Windows on the
  real window. [Details](pr-214/9d7d067/MANIFEST.md).
- [pr-207/7749607](pr-207/7749607/) — 2026-12-11, real window with Mica and title bar, 332 checks passed, 0 failed.
  [Details](pr-207/7749607/MANIFEST.md).
- [pr-209/bf2a5a4](pr-209/bf2a5a4/) — 2026-12-11, real window with Mica and title bar, 332 checks passed, 0 failed.
  [Details](pr-209/bf2a5a4/MANIFEST.md).
- [pr-181/a1d66e7](pr-181/a1d66e7/) — 2026-12-11, composed capture of the custom tray menu.
  [Details](pr-181/a1d66e7/MANIFEST.md).
- [pr-207/b1fa3c8](pr-207/b1fa3c8/) — layout fixes (#199, #200) and Restore defaults, 2026-12-11. 332 checks passed,
  0 failed; before states on `dev` ef04c1c. [Details](pr-207/b1fa3c8/MANIFEST.md).
- [pr-209/fe95091](pr-209/fe95091/) — reserved space for Tiers feedback (#213), 2026-12-11. 323 checks passed,
  1 failed. [Details](pr-209/fe95091/MANIFEST.md).
- [pr-197/d41e475](pr-197/d41e475/) — Pass 3 native Windows settings review, scenario default, 2026-12-10.
  332 checks passed, 0 failed. Includes all four pages in English and French,
  wide and narrow, plus state and keyboard examples. Compare the [prior settings shell](pr-141/a67f27b/).
  [Published source and executable hashes](pr-197/d41e475/MANIFEST.md).
- [pr-196/d41e475](pr-196/d41e475/) — Shared radio primitive in the actual Tiers page on the same
  composed #197 build. Includes the checked disabled Custom option and French text at 200 percent.

- [pr-114/4681bf8](pr-114/4681bf8/) — PR #114, first settings pages, scenario `default`, 2026-12-05:
  276 checks passed, 1 failed (focus after Escape in the narrow drawer).
- [pr-141/a67f27b](pr-141/a67f27b/) — PR #141, #133 slice 1 (navigation shell to spec), scenario
  `default`, 2026-12-05: 289 checks passed, 0 failed.
- [comparisons/nav-icons-2026-12-05](comparisons/nav-icons-2026-12-05/) — navigation icon options for #141: Windows icon font
  (current), Fluent SVG monochrome, Fluent SVG color; light, dark and forced colors. Static Chromium page using
  the app's own CSS, not the WebView2 window.
