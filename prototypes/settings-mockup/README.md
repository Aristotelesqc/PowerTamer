# Settings window mockup (exploratory)

A static, clickable HTML mockup of the PowerTamer settings window. It has simulated data, inline CSS and JS, no build step, and no network.

It is **not product code**. The real window is Tauri 2 and Svelte 5 (ADR 0001, ADR 0002) and lives in [`apps/ui/`](../../apps/ui/).

| File | Role |
|---|---|
| `index.html` | The mockup. Open it through a local server, from the repository root, so the app icon path resolves: `python -I -m http.server 8765 --bind 127.0.0.1`, then open `http://127.0.0.1:8765/prototypes/settings-mockup/`. |

How it was made:
- The agy Gemini Neon orchestrator built it.
- Two adversarial Gemini Hydrogen reviews and a hands-on Codex review followed.
- The second pass first wrote a design draft, then rebuilt the mockup to it. That draft became the root `DESIGN.md` (PR #82).

Kept for reference: it is the historical settings mockup, and `DESIGN.md` came out of it. It is not updated to follow the real window.
