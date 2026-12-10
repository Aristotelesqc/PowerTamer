# PowerTamer Phase 3 review preview

Built at 2026-12-10T19:00:22Z as an optimized local conformance mock.
The [composed source](https://github.com/Aristotelesqc/PowerTamer/commit/d41e475b1c355fed5fcacff84f408286e224ac1b)
is the published head of #197. The tree is 2ac0a9f7f24bece4e5533788e570ccc93dfe9ed3.

## Source and assembly

| Input | Published head |
| --- | --- |
| Main baseline | 13334361b5769ee983b7d8a525fc2ed69242f7b0 |
| #114 feat/ui-pages-1 | 0918f49145add44cbf94729cac0822e8be69875e |
| #141 feat/ui-ux-shell | f25cb39b905472fcf5b8ec0288acb18fb7c52d23 |
| #177 feat/ui-tiers-restructure | 4a59806463ba357272e8cc119da6ffe6b306db41 |
| #193 fix/ui-winui-polish | b509e2b6bd7690383883b4b723031eec0135c107 |
| #188 feat/isolated-mock-transport | b05df891defcd95e932966d07b17c833c42349a1 |
| #196 feat/ui-radio-group | 6e6120d4b8d4e7c4cf5935cd0e0953216c63a357 |
| #197 feat/ui-phase3 | d41e475b1c355fed5fcacff84f408286e224ac1b |

The #114/#141/#177 ancestry is present in the reconciliation 3fb79e578aeb251b6dd404d6c98de1f3d55427d0
with #193 (DESIGN.md, tokens, ToggleSwitch, NumberInput, and Tiers). Merge 64725ee16f2b9ca14447beeaca2fecf49db2c6c5
adds the #188 transport/host/launcher and preserves both UI catalogs. #197 includes #196
and merges this reconciliation at 739215f. Both executables were rebuilt from the exact
published #197 head above, with a clean source tree.

## Reproduce on Windows

Fetch feat/ui-phase3 and check out d41e475b1c355fed5fcacff84f408286e224ac1b in a detached worktree.
Uses Node v26.12.1, pnpm 10.28.0, and rustc 1.100.0 (0ef1bc386 2026-11-09).

    pnpm --dir apps/ui install --frozen-lockfile
    $env:POWERTAMER_BUILD_CHANNEL = 'local'
    $env:CARGO_TARGET_DIR = Join-Path ([IO.Path]::GetTempPath()) 'pt-review'
    cargo build --release --locked -p powertamer
    pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked

Copy both release executables and tools/Launch-Phase3.ps1 into a fresh directory.
From the source root, run apps/ui/scripts/Capture-MockWindow.ps1 with -BinaryDirectory
and -OutputDirectory. It starts only the paired mock on phase3-evidence and uses an
isolated WebView2 profile. The launcher uses phase3 and closes its own core.

## Result

332 checks passed, 0 failed, 0 console errors.
41 captures. The cold-disconnected mock identity check passed.
Captures use actual Windows Tauri/WebView2, emulated light/dark, and the solid WinUI
Mica fallback. Narrator, actual Windows Contrast Themes, process-attributed coexistence
with an installed core, hardware behavior and complete stable artifact exclusion remain open.

## Executable SHA-256
- powertamer.exe 8D33B464CD70D27D4CB2176A703119FFA816489F41F9A4A2A3949DAD67D54328
- powertamer-ui.exe DB5BD54AA7A78A07B49F5C0EB0F9B789800578D60A44DA13511AEE03B515B8C7
