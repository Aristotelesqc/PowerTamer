# PR #303 at 09fb2a2: WinUI/Fluent alignment of cards, headings, expanders and controls

Captured 2026-12-17T04:34Z to 04:39Z on Windows 11 build 26300, French, in the real WebView2
window built from `09fb2a2` (patch) and from `2d6ec36` (`dev`, baseline, files prefixed
`baseline-2d6ec36-`), each paired with its own isolated conformance mock core
(`powertamer.exe --mock --mock-pipe=<tag>`). All data is simulated. Light and dark come from the
app's own Theme setting (Paramètres > Thème), which also sets the native title bar and Mica.

**Display scale: 150 %.** Both monitors of the capture machine run at 150 % (144 dpi), so every
native capture is at 150 % (devicePixelRatio 1.5, 960 x 760 CSS px viewport, 1462 px window
width including the frame). Native 100 % was not produced: it needs a Windows display-scale
change. Native window captures use `PrintWindow` on the PowerTamer window alone.

| File | State |
| --- | --- |
| `native-keep-awake-fr-dark-1462.png` | Maintien en éveil, dark. Card outlines darker than the page (sampled 29 vs page 32, card fill 43), 4 px band between cards. |
| `native-keep-awake-fr-light-1462.png` | Same page, light. |
| `forced-colors-keep-awake-fr-dark-1462.png` | Same page with **emulated** `forced-colors: active` (CDP `Emulation.setEmulatedMedia`, dark palette). Not a real Windows contrast theme. |
| `native-nav-pane-fr-dark-470.png`, `native-nav-pane-fr-light-470.png` | Navigation pane crops of the two Keep awake captures: SemiBold "Automatisation" group heading, labels 44 px from the row edge. |
| `custom-limits-tiers-fr-dark-1462.png` | Paliers d'alimentation, "Limites personnalisées de Somnolence" expanded: header on the card fill, body on the secondary fill (sampled 43 / 39). |
| `focus-switch-x4-keep-awake-fr-dark-360.png` | Keyboard focus (Tab) on the "Garder le PC éveillé" switch, cropped and enlarged 400 % (nearest neighbour): white outer ring, dark inner ring. |
| `native-reset-dialog-fr-dark-870.png` | "Rétablir les valeurs par défaut de cette page ?" dialog, accent "Rétablir" focused by keyboard. |
| `focus-accent-x4-reset-dialog-fr-dark-516.png` | Its accent button, 400 %: white outer ring, black inner ring on the accent fill. |
| `card-edge-x4-before-after-keep-awake-fr-dark-730.png` | 400 % crop of the gap between two Keep awake cards, dark. Left `2d6ec36`, right `09fb2a2`. |
| `baseline-2d6ec36-native-keep-awake-fr-dark-1462.png` | Same Keep awake dark capture on `dev` without the patch (card edge sampled 39, lighter than the page). |
| `fixture-chrome-detections-keep-awake-fr-{dark,light}-960.png` and the `baseline-2d6ec36-` pair | **Browser fixture, not native evidence.** `scripts/fixtures/settings-pages.html?system=fr` in Chrome 159 at 100 %, "Autres outils de maintien en éveil" expanded with the fixture's PowerToys Awake and Caffeine detections. The conformance mock never reports competing tools, so this expander cannot be opened in the native window without the real core. |
| `baseline-2d6ec36-tray-menu-over-{dark,light}-window-fr-495.png` | Baseline mock tray menu (`--mock --tray`, class `#32768`) over a dark and a light PowerTamer window, Windows in dark app mode. Screen-region capture containing only the menu and the PowerTamer window. The menu was opened by posting the icon's own `WM_CONTEXTMENU` callback to the mock tray window, not by a pointer click. |
| `baseline-2d6ec36-tray-menu-corner-x4-over-{dark,light}-window-fr-320.png` | Top-left menu corner of those two captures at 400 %. |
| `geometry-run-summary.json` | `pnpm --dir apps/ui run test:geometry` at `09fb2a2`. |

Checks at `09fb2a2`: stylelint clean, `svelte-check` 0 errors and 0 warnings (203 files),
`check:architecture` 6/6, `check:tokens` 7/7, `design.md lint` 0 errors and 1 warning (the
InfoBar info-icon contrast warning, identical on `2d6ec36`), `test:frontend` 105/105,
`test:geometry` 21 contracts, 2924 invariants in 351 scenarios, 0 failed. The manual
`scripts/settings-pages.playwright.js` browser script (not run by CI) times out waiting for the
heading "Général" after the locale switch; it fails identically on `2d6ec36`.

Not covered: native 100 % scale; a real Windows contrast theme; the Detections expander in the
native window; the tray menu with Windows in light mode; the tray on the patched build (the patch
does not touch the tray).

Executables (SHA-256):

- `09fb2a2` `powertamer-ui.exe` `fcc2a91a6c1325ffd7937c7a464a31a2f59941aa4c88678cfdaf4bb7f546e287`
- `09fb2a2` `powertamer.exe` `05d53e1d6bdc4a87ca19ff0c2982569d2f6adbf2bd09e9f29775b265014ed349`
- `2d6ec36` `powertamer-ui.exe` `7cc9b0476fef6370a1de30a5b99f3ae6daf2e397e63132052d41087d3afd584e`
- `2d6ec36` `powertamer.exe` `456d191e8b9969e76b64965bf7680a6d0ec2139c794d8287f6a2b24379b694ad`

Rebuild: in a checkout of the commit, `cargo build --release --locked` and
`pnpm --dir apps/ui exec tauri build --no-bundle -- --locked`; put both executables in one folder,
start `powertamer.exe --mock --mock-pipe=<tag>` (add `--tray` for the tray), then
`powertamer-ui.exe --mock-pipe=<tag>`.
