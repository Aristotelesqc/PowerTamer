# Settings window mockup (exploratory)

A static, clickable HTML mockup of the PowerTamer settings window. It has simulated data, inline CSS and JS, no build step, and no network.

It is **not product code**. The real window is Tauri 2 and Svelte 5 (ADR 0001, ADR 0002), built in #51 and #52.

| File | Role |
|---|---|
| `index.html` | The mockup. Open it through a local server, from the repository root, so the app icon path resolves: `python -I -m http.server 8765 --bind 127.0.0.1`, then open `http://127.0.0.1:8765/prototypes/settings-mockup/`. |
| `DESIGN-DRAFT.md` | A precise draft of the visual language: tokens, type ramp, layout, components, content and accessibility rules. It is the first draft of the future `DESIGN.md` named in `AGENTS.md`. |

How it was made:
- The agy Gemini Neon orchestrator built it.
- Two adversarial Gemini Hydrogen reviews and a hands-on Codex review followed.
- The second pass first wrote `DESIGN-DRAFT.md`, then rebuilt the mockup to it.

Work in progress: kept on a branch so that nothing is lost, not ready to merge.
