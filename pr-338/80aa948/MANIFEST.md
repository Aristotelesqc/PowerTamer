# PR #338 at 80aa948: native recording of the navigation motion

Captured 2026-12-18 in native WebView2 (Tauri 2) on Windows 11, French, light theme, 1186 x 763 CSS px
at 150 %, against an isolated `--mock` core. All data is simulated. Transparent Mica areas are painted
with the README's light stand-in (#F3F3F3).

## Result

**The motion does not play in the release build.** The source tokens are `600ms`, `200ms` and `250ms`,
but the minified stylesheet of the built window contains `--motion-duration-indicator:.6s` (and `.2s`,
`.25s`). `NavigationView.svelte` and `SettingsView.svelte` read them with `Number.parseFloat`, so the
Web Animations get durations of 0.6 ms, 0.2 ms and 0.25 ms (read from `getComputedTiming()` in the
running window). Each navigation renders one frame with the pill still on the previous item and the
page header and rows fully transparent, then snaps to the end state.

To show the intended motion, the same build was also recorded with the three tokens overridden at
runtime to their source spelling (`document.documentElement.style.setProperty('--motion-duration-indicator', '600ms')`,
and likewise `200ms` and `250ms`). Files and runs marked **intended** use that override; they show what
the motion looks like once the parsing handles seconds, not what the PR ships.

## Files

| File | What it shows |
| --- | --- |
| `as-built-pill-*-fr-light-1186.png` | Pill, as built: on the old item at t = 0, on the new one from t = 50 ms |
| `as-built-page-*-fr-light-1186.png` | Page header and title, as built: blank at t = 0, final from t = 50 ms |
| `intended-pill-*-fr-light-1186.png` | Pill with the override: stretch toward the target for 200 ms (far edge fixed), then shrink onto it by 600 ms |
| `intended-page-*-fr-light-1186.png` | Page header and title with the override: rise 12 px and fade in over 250 ms; the `h1` moves with the header |
| `traces/<run>-trace.json` | Real-time sample on every animation frame: current item, pill `translate`/`scale` (`::before`), header and rows `opacity`/`translate`, `h1` top, running animations |
| `traces/<run>-events.json` | Click times (epoch seconds), clicked item, viewport, language, reduced-motion state |

Moves in the strips: `down-home-to-monitors` (Accueil to Écrans), `up-monitors-to-power-tiers`
(Écrans to Paliers d'alimentation), `settings-footer` (Paliers to Paramètres).

The strips are frames from the animations' own timeline: right after the click every running animation
is paused and stepped to t = 0, 50, ... 600 ms, with a screenshot at each step. The real-time runs are in
`traces/`; Chromium's screencast delivered only about 5 frames per second, too few to show a 600 ms move,
and desktop duplication (ffmpeg `ddagrab`) failed to start on this PC (DXGI access lost), so no video is
published. Accueil keeps a hover fill in the strips because the pointer rested on it after the setup click.

## Runs

| Run | Clicks | Observed |
| --- | --- | --- |
| `as-built-normal` | Accueil, Paliers, Maintien, Paramètres, Accueil, about 1.3 s apart | One frame at the start state, then the end state; one frame with header and rows at opacity 0 |
| `as-built-fast` | Six clicks about 110 to 200 ms apart | Same jump on every click |
| `intended-normal` | As `as-built-normal` | Pill 600 ms (stretch peak about x4 to x8 at 200 ms depending on distance), page 250 ms, `h1` 36 to 24 px |
| `intended-fast` | As `as-built-fast` | Each click cancels the move in flight; the new move starts from the previously selected item at normal height, so a stretched pill snaps back (x2.1 to x1, or a 120 px jump) in one frame, and the page restarts from opacity 0 |
| `reduced-motion-as-built`, `reduced-motion-intended` | Both plans | No pill move, no page entrance and no transparent frame |

Reduced motion was emulated through CDP (`page.emulateMedia({ reducedMotion: 'reduce' })`, the same
media feature the PR's motion contract uses). Chromium's `--force-prefers-reduced-motion` switch, passed
through `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, did not change `prefers-reduced-motion` in WebView2, and
the Windows animation setting was not changed.

## Build

Detached worktree at `80aa9485d37d4e13921efc01e781bc2d914a35a9` (head of `fix/winui-motion`), no
composition:

```powershell
$env:CARGO_TARGET_DIR = '<short path>'
pnpm --dir apps/ui install --frozen-lockfile
cargo build --release --locked -p powertamer
pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked
```

| Executable | Bytes | SHA-256 |
| --- | --- | --- |
| `powertamer.exe` (`0.1.0-local`) | 1467904 | `1cdf279e6ebb01395c4ae7927f237018d65740e3c59a979e268c8415bd49fb42` |
| `powertamer-ui.exe` | 10616832 | `e195d0c6bd5346f59cbb2470eae44a5e2b76ee21febfd94a083f423c2185d842` |

Run: `powertamer.exe --mock --mock-pipe=<tag>` and `powertamer-ui.exe --mock-pipe=<tag>` with
`WEBVIEW2_USER_DATA_FOLDER` set to a scratch profile and `--remote-debugging-port` on 127.0.0.1, then
Playwright (`playwright-core` from `apps/ui`) attached over CDP and clicked the visible navigation
buttons.

Not covered: dark theme, high contrast, English, a side-by-side with Windows Settings.
