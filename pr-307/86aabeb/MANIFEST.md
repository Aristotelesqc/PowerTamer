# Native Windows review of #285 and #307

Composed WebView2 release build, simulated data, 2026-12-19 UTC. Conformance mock. Open Lighting at 960 by 850 in French dark. Focus Capture and press Enter, check the base profile, clear it and navigate Home and back. The English light 600 px image shows the state after clearing the base. The capture history remains visible. No live OpenRGB connection or writes.
The checks cover these paths and horizontal page overflow. Native Contrast Themes, Narrator and live hardware remain pending. The page background uses the solid theme fill for captures. Reduced motion is emulated.

Local assembly 81f21e3094ecca5d2e1e4eb6e9b41ad57d2f6c80, tree 41a0968a5802ddf421bb99f9b213efeace9c18f2. Shared dev base 7df1675. Pushed heads #285 03c6ce1dcc0279a6765e3e2e1fef0b98d51d2fc5 and #307 86aabeb3b6450930365f9e757d478e324f2987c4. No conflicts.

Rebuild in a disposable checkout with the two pushed heads available.

    git switch --detach 03c6ce1dcc0279a6765e3e2e1fef0b98d51d2fc5
    git merge --no-ff --no-commit 86aabeb3b6450930365f9e757d478e324f2987c4
    git commit -m "Local validation of #285 with #307"
    pnpm --dir apps/ui install --frozen-lockfile
    cargo build -p powertamer --locked --release
    pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked

Use apps/ui/scripts/Capture-MockWindow.ps1 with the paired binaries, the indicated profile and a focused geometry host exercising the steps above. The review host was local.

- powertamer-ui.exe 10665472 bytes, SHA-256 7167FB438F0E338FA05EF64225A8DE466A7697D687A8C01BD1D6C3506DBDC693
- powertamer.exe 1542144 bytes, SHA-256 80BFF24DD1CDC80D4BCB142557F18A66115CE5F9FE190B364501933D8348BAA9
