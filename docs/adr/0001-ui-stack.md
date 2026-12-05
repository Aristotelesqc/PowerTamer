# ADR 0001: Settings window stack

- Status: accepted
- Date: 2026-11-27
- Research: [UI stack decision](../research/2026-11-27-ui-stack-decision.md) (Gemini 4 Neon, with
  caller verification notes); fact-check by Gemini 4 Hydrogen posted on
  [PR #2](https://github.com/Aristotelesqc/PowerTamer/pull/2#issuecomment-7226999777).

## Context

`powertamer-ui` is the settings window: started on demand from the tray menu, fully closed when
the window closes, no logic of its own. It must look like Windows 11 Settings, open fast, cost
little while open with live telemetry, and be accessible (keyboard, Narrator, high contrast). Most
code will be written by AI agents.

## Decision

| Concern | Choice |
|---|---|
| Shell | Tauri 2 on evergreen WebView2, Windows 11 only |
| Framework | Svelte 5 in runes mode (`runes: true`), TypeScript strict, Vite |
| Styling | Plain modern CSS: cascade layers, custom properties, nesting, container queries, `light-dark()`, `forced-colors`. No Tailwind |
| Components | About 10–12 in-house Svelte components on native HTML (`<dialog>`, `[popover]`, `<select>` with `appearance: base-select`, `<input type="range">`, `<details>`, switches on `<input type="checkbox" role="switch">` since the `switch` attribute is not in Chromium), styled after WinUI 3 theme resources |
| Icons | Monochrome. Segoe Fluent Icons, the Windows system symbol font (not bundled), first; Fluent UI System Icons SVGs, only those used, where it has no glyph; a custom monoline SVG as a last resort (amended 2026-12-05, see below) |
| Charts | uPlot, wrapped in `<figure>` with a text table and a pause control |
| Windows integration | Mica backdrop, native title bar (`decorations: true`), accent ramp read in Rust (WinRT `UISettings`) and pushed as custom properties, system font Segoe UI Variable |
| IPC | The UI's Rust side is the only client of the core's named pipe; Tauri commands for settings, a Tauri `Channel` for telemetry |
| Security | Strict local CSP (`default-src 'none'`, local scripts and styles only, `require-trusted-types-for 'script'; trusted-types 'none'`), Svelte `fragments: 'tree'`, no `{@html}`, no remote content, minimal capabilities scoped to the window, `withGlobalTauri: false`, `freezePrototype: true` |
| Design language | Root `DESIGN.md` in Google's DESIGN.md format, using its canonical front matter and sections so `@google/design.md lint` passes; Fluent 2 as on Windows 11 |

## Amendment: icon sources (owner decision, 2026-12-05)

Windows 11 Settings is the UX reference. Its pages use monoline symbols from Segoe Fluent Icons;
its colored navigation icons are not published. The pinned
[iconography guidance](../references/winui3/windows-design-docs/iconography/) reserves color for
app icons. Icons therefore come, in order, from:

1. **Segoe Fluent Icons**, through `--font-symbol` (`"Segoe Fluent Icons", "Segoe MDL2 Assets"`).
   The font ships with Windows 11 and is used from the system, never bundled.
2. **Fluent UI System Icons**, monochrome (regular or filled) SVGs only, bundled one by one, when
   Segoe Fluent Icons has no fitting glyph. A check of the planned modules on 2026-12-05 found
   three gaps: GPU (only a game controller, rejected as gamer styling), temperature and fans.
   The SVG set covers the first two (`developer_board`, `temperature`).
3. **A custom monoline SVG** that follows the same iconography guidance, when neither set has one.
   Fans need one.

Color navigation icons may come later, as in Windows Settings. The monochrome set stays the
high-contrast rendering: under `forced-colors`, icons use system colors only.

## Rejected

- React 19 and Fluent UI React v9: heaviest runtime, CSS-in-JS, targets Fluent 2 for the web.
- Fluent UI Web Components v3, Lit: Shadow DOM breaks ID-based ARIA references; Fluent 2 for the
  web, not WinUI 3.
- Tailwind CSS 4 (initial proposal): native controls are styled through pseudo-elements
  (`::picker(select)`, `::backdrop`, slider parts), which Tailwind expresses poorly; agents drift to
  its default palette. Note: the research's claim that Tailwind's `@theme` cannot follow a runtime
  accent is wrong; the decision rests on the other reasons.
- Custom title bar: breaks Windows 11 Snap Layouts.

## Consequences

- A CSS architecture with reusable classes and enforced rules is needed (research pending; its
  rules go into `AGENTS.md` with a follow-up ADR).
- `require-trusted-types-for 'script'` needs Svelte's `fragments: 'tree'` (Svelte 5.33+). Svelte's
  `{@html}` still writes `innerHTML`, so it is not used; if it ever becomes necessary, it needs a
  named, audited Trusted Types policy instead of `trusted-types 'none'`.
- Tauri injects its bootstrap through WebView2's `AddScriptToExecuteOnDocumentCreated`. Its asset CSP
  processing adds hashes and nonces to `script-src` and `style-src`. The first prototype must test
  whether its scripts or `@tauri-apps/api` touch a Trusted Types sink.
