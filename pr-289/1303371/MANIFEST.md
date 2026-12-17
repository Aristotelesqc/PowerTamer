# PR #289 at 1303371: native check, composed with #301, real core

Captured 2026-12-17 (UTC) on Windows 11, at 150 % scale, in the real WebView2 window, in French.

**Composed build, real integration, not the mock.**
- The binaries were built from a local merge, never pushed, of #289 `1303371` and #301 `15195bf` (`fix/monitors-view-config`). The composed HEAD is `355784e`.
- `powertamer-ui.exe` has SHA256 `391df74343c8ed0309fabbd1fa19441b5b8239de7b18c3e8989bec61867ccac6`. It ran beside the `powertamer.exe` from the same build, which was the real core.
- The monitors are the owner's reference PC, labelled as measured evidence: two 27-inch 4K panels and a 27-inch 1440p portrait one. Only model names and modes appear.

Rebuild:
1. Merge #301 into #289 in a detached checkout.
2. Run `cargo build --locked --release`.
3. Run `pnpm --dir apps/ui install --frozen-lockfile`.
4. Run `pnpm --dir apps/ui exec tauri build --no-bundle -- --locked`.
5. Run both executables from the same folder.

| File | State |
| --- | --- |
| `customize-open-pointer-monitors-fr-dark-968.png` | "Personnaliser le schéma" opened with a real pointer click (hover still on the button). |
| `pixels-drawing-monitors-fr-dark-968.png` | "Leur résolution" chosen with the pointer. The stage keeps its height and the 1440p portrait name stays whole. |
| `folded-keyboard-focus-monitors-fr-dark-968.png` | Folded with Shift+Tab ×2 then Enter. Focus stays on the disclosure button. |
| `reopened-monitors-fr-dark-968.png` | After Accueil and back to Écrans: folded, and the resolution drawing kept (saved by #301). |
| `identify-label{0,1,2}-fr-dark.png` | Identify labels on the three monitors, app dark (following Windows dark). Cropped inside the label window. |
| `app-light-windows-dark-monitors-fr-light-968.png` | Theme set to Clair in Paramètres while Windows stays dark. |
| `identify-label{0,1,2}-fr-light-windows-dark.png` | Identify labels with the app in Clair under dark Windows. The labels follow the app theme, not Windows. |
| `wide-{home,tiers,keep-awake,settings,monitors}-fr-dark-2560.png` | Maximized on the 4K display (about 2575 CSS px). Content column centered. |

**Deviation.** The request was Identify with the app dark under a light Windows, but Windows was in dark mode and this session does not change system settings. The mirror case (app light under dark Windows) shows the same property: the labels take the app's theme. The window captures are `PrintWindow` captures of the window alone, about 975 CSS px wide.

No material visual defect seen. The theme setting was restored to "Suivre Windows" afterwards.

Not covered: Contrast Themes, Narrator, and the literal light-Windows case.
