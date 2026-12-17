# PR #289 at f50f226: Monitors canvas, real core

Captured 2026-12-17T03:58Z on Windows 11 in the real WebView2 window (French, dark theme).

**Real integration, not the mock.** Unlike the rest of this branch, these captures show the
owner's reference PC, labelled as measured evidence: the `powertamer-ui.exe` built from `f50f226`
connected to a real core built from `feat/monitors-page` + #301 (`fix/monitors-view-config`), so
the diagram preference was saved through the real `monitors-view.json` path. Three monitors:
two 27-inch 4K and 1440p portrait panels beside a 27-inch 1440p landscape one. Only model names
and modes appear; no device paths, serial numbers or instance IDs.

| File | State |
| --- | --- |
| `physical-monitors-fr-dark-1462.png` | Default physical-dimensions drawing, customization folded, Identify visible. `PrintWindow` capture of the window alone, 1462 px physical width. |
| `pixels-customize-monitors-fr-dark-968.png` | Customization unfolded, "Leur résolution" chosen; the 1440p portrait name stays whole in caption text. Cropped from an on-screen capture, about 968 px. |
| `keyboard-focus-monitors-fr-dark-968.png` | ArrowRight moved the selection from CS2740 to PA278QV; focus ring visible. Same source and crop. |

Exercised on the real desktop and not captured: Identify showed its label on each monitor;
switching drawings animated inside a stage of constant height while the commands and details
stayed put; the window's native bounds did not change between pages.

Checks at `f50f226`: `svelte-check` 0 warnings, lint, architecture, tokens, `design.md lint`,
119 frontend tests and 2935 geometry invariants in 356 scenarios, including the new
`profiles-monitors` checks for radio header spacing, stable canvas edges during and after the
animation, and whole-word monitor names in both drawings.

Not covered: Contrast Themes, Narrator and the light theme on the real core.

Rebuild: in a checkout of `f50f226`, `pnpm --dir apps/ui exec tauri build --no-bundle -- --locked`,
then place `powertamer-ui.exe` beside the running real `powertamer.exe` (the window verifies
that its pipe server is its sibling executable).
