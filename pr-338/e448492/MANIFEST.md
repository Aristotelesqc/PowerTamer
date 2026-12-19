# PR #338 at e448492: navigation motion in the release build

Captured 2026-12-19 in native WebView2 (Tauri 2) on Windows 11, French, light and dark, 1186 x 763 CSS
px at 150 %, against an isolated `--mock` core. All data is simulated. Transparent Mica areas are
painted with the README's stand-ins (#F3F3F3 light, #202020 dark). The theme was switched with the
Settings page's own Theme radio buttons. **No motion token was overridden**: everything here is the
release build as it ships, with the minified `--motion-duration-indicator:.6s` in its stylesheet.

## Result

The fix works. `cssTimeMs` reads `.6s`, `.2s` and `.25s`, and the running window reports Web Animations of
600 ms (pill, `::before`) and 250 ms (page header and rows), where `80aa948` gave 0.6 ms and 0.25 ms.

| Run | Pill | Page header and title |
| --- | --- | --- |
| `light-normal` | 590 to 596 ms, about 40 frames; stretch toward the target then settle | 233 to 245 ms; opacity 0 to 1, rises 12 px, `h1` top 36 to 24 px |
| `dark-normal` | 595 to 599 ms | 245 to 246 ms |
| `light-fast`, `dark-fast` (clicks about 170 to 180 ms apart) | Each click cancels the move in flight; the next move starts on the previously selected item at normal height, so a pill stretched to x2.0 to x2.5 drops back in one frame. The last move runs its full 600 ms | Restarts from opacity 0 on every click; the last entrance runs its full 250 ms |

All runs end with the right item selected, the right heading and no running animation.

## Files

| File | What it shows |
| --- | --- |
| `pill-*-fr-{light,dark}-1186.png` | Pill, frames from the animation's own timeline (paused and stepped to t = 0, 50, ... 600 ms) |
| `page-*-fr-{light,dark}-1186.png` | Page header with the title, t = 0 to 250 ms |
| `traces/<run>-trace.json` | Real-time sample on every animation frame (median interval 17.5 ms): pill `translate`/`scale`, header and rows `opacity`/`translate`, `h1` top, running animations |
| `traces/<run>-events.json` | Click times, clicked item, viewport, language, theme, reduced-motion state |
| `video/window-capture-<run>-fr-1186.mp4` | Real-time capture of the window (see the limit below) |

Moves in the strips: `down-home-to-monitors`, `up-monitors-to-power-tiers`, `settings-footer` (as in
`pr-338/80aa948`, so the two runs compare directly).

## Video limit

The MP4s were recorded with ffmpeg's `gfxcapture` (Windows.Graphics.Capture, by window handle, 60 fps
output), started outside the desktop app's package container. On this PC the WebView presented only about
one new frame every 250 to 270 ms during the motion, whether the window was covered or topmost and
whether Chromium's occlusion throttling was disabled or not; the Chromium screencast of the first run had
the same rate, so the limit is upstream of the recorder. The videos therefore show two or three
intermediate frames per navigation (a stretched pill part-way to its target, a blank then restored
header), which already rules out the snap of `80aa948`; the timings above come from the traces, not the
videos.

## Not covered

The side-by-side with Windows Settings (does WinUI's NavigationView also restart from the previously
selected item when a selection arrives during the move?) was not recorded: it needs the owner's approval
to drive the Settings app, which was not available during this run. Reduced motion was checked at
`80aa948` and the code path did not change; high contrast and English were not captured.

## Build

Detached worktree at `e448492adb3b2520cf902a432f0e3e2dcbcedf9d` (head of `fix/winui-motion`), no
composition, `0.1.0-local`:

```powershell
$env:CARGO_TARGET_DIR = '<short path>'
pnpm --dir apps/ui install --frozen-lockfile
cargo build --release --locked -p powertamer
pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked
```

| Executable | Bytes | SHA-256 |
| --- | --- | --- |
| `powertamer.exe` | 1467904 | `a2c61413eb2387cd9574b3de67db975c02d642ad56f101ae0c87102ca255d3c7` |
| `powertamer-ui.exe` | 10616832 | `b549e48374c628ff884e0c59d0b87efa582ca563b42254494f7e2ab62213b654` |
