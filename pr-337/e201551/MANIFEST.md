# PR #337 at e201551: Updates card in Settings, native

Captured 2026-12-18 in native WebView2 (Tauri 2) on Windows 11 at 150 %, 1186 x 763 CSS px, against an
isolated `--mock` core. All data is simulated. Transparent Mica areas are painted with the README's
stand-ins (#F3F3F3 light, #202020 dark). Language and theme were switched with the page's own Display
language list and Theme radio buttons, through the mock core.

`e201551` already contains #303 (its history includes `dev` 36365fa, the #303 merge), so these captures
show the card after the WinUI alignment.

## Files

| File | What it shows |
| --- | --- |
| `updates-unavailable-settings-{en,fr}-{light,dark}-1186.png` | Windows integration, Updates and the About heading, cropped to the content column |
| `page-settings-{en,fr}-{light,dark}-1186.png` | The whole viewport of the Settings page (navigation included) |
| `updates-report.json` | Per variant: card and heading boxes, the Updates card text, its `data-update-phase`, whether the Update mode group is shown, and the live-region text |

## State shown

Only one updater state can be produced natively: the core reports the running build's own context,
and a pull request build is a local build. The card reads "This build does not update itself" /
"Ce build ne se met pas à jour lui-même", with the `non_release_build` explanation, and the Update mode
radio group is hidden, as the PR intends. The other five states of the PR (up to date, available,
downloading, staged, error) exist only as browser RenderRail scenarios through the `setUpdates`
fixture hook and are not covered here.

## Measured alignment (CSS px, identical in all four variants)

| | x | width | height | icon x |
| --- | --- | --- | --- | --- |
| Every card on the page, Updates included | 316 | 818.7 | 69.3 | 334.7 |
| Every section heading (Preferences, Windows integration, Updates, About) | 317 | | | |

The French Display language card wraps to 85.3 px. The gap between the last card of a section and the
first card of the next is 56 px around the Updates section.

## Build

Detached worktree at `e2015519ed0289806306feb39af96d552139cdb6` (head of `feat/updates-page`, based on
`feat/updater-contract`), no composition:

```powershell
$env:CARGO_TARGET_DIR = '<short path>'
pnpm --dir apps/ui install --frozen-lockfile
cargo build --release --locked -p powertamer
pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked
```

| Executable | Bytes | SHA-256 |
| --- | --- | --- |
| `powertamer.exe` (`0.1.0-local`) | 1472512 | `5db4a7f9501ba6ac9439f21aa7878621152d363d973bb6f23916dff066dd4dd5` |
| `powertamer-ui.exe` | 10618880 | `8a1a8bd56a6d13277dd5640d0a1de3d2eb725956a62eced78d06fddcf0cdecd3` |

Not covered: high contrast, narrow widths, text scaling, Narrator.
