# Composed Cooling and Monitors assembly in Windows WebView2

**Composed local assembly** `eacef7eea508a526637c5d5a662ded7aa1cc80ab` (tree `7bbbcba12eebc3cb8b79b8783b1c3b5901c2e93a`), captured on `2026-12-16` in native Windows WebView2 against the core in exploratory `--mock` mode. All machine telemetry, cooling curves, and monitor topologies shown are simulated.

## Assembly composition and rebuild

- **Assembly `HEAD`:** `eacef7eea508a526637c5d5a662ded7aa1cc80ab`
- **Tree SHA:** `7bbbcba12eebc3cb8b79b8783b1c3b5901c2e93a`
- **Parent 1 (`#289`, `feat/monitors-page` merged with `origin/dev`):** `7ae1e0eada1cb97313eab5b60c8962744006b12d`
- **Parent 2 (`#285`, `origin/feat/cooling-v2` / `#293` convergence):** `b0d13d825b0aee4ec519339c88537c4b8e0976da`
- **`origin/dev` base:** `4a93b5ba5995e1edc11548a27478613f7714cbbd`
- **Conflict resolutions:** [assembly-resolutions.patch](assembly-resolutions.patch) (verbatim diffs for `apps/ui/package.json` and `apps/ui/src/views/exploration/ScenarioPanel.svelte`)

To reconstruct and rebuild cleanly from the constituent parent commits:

```powershell
git checkout --detach 7ae1e0eada1cb97313eab5b60c8962744006b12d
git merge --no-commit b0d13d825b0aee4ec519339c88537c4b8e0976da
# Apply conflict resolutions from assembly-resolutions.patch (tree 7bbbcba12eebc3cb8b79b8783b1c3b5901c2e93a)
pnpm --dir apps/ui install --frozen-lockfile
cargo build --locked --release
pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked
```

## Binary digests

- `powertamer.exe`: `1,467,904` bytes, `SHA-256: 8032F1776D57C4DC33F4150579F43F2BB0E4C1ED2453F26C2AAA56ABFA09FEEA`
- `powertamer-ui.exe`: `10,613,248` bytes, `SHA-256: FCE90EC3601CB26764F543185B648F8D20BEB623B8E17F949CCA38E9ADC399EB`

## Checks run on the assembly

- Unit tests: `30/30` passed (`cooling-prototype.test.mjs` + `monitors-layout.test.mjs`)
- `cooling-v2` geometry contract: `6` checks / `3` scenarios passed
- `profiles-monitors` geometry contract: `25` checks / `10` scenarios passed

## Captures (Cooling, dark mode, exploratory mock)

- [01-calibration-fr-dark-480-200](01-calibration-fr-dark-480-200.png) — French calibration dialog at 480 px and 200% text scale
- [01b-calibration-fr-dark-480-200-scrolled](01b-calibration-fr-dark-480-200-scrolled.png) — French calibration dialog scrolled view at 480 px and 200% text scale
- [02-aggregate-16cores-dark-1440](02-aggregate-16cores-dark-1440.png) — 16-core aggregate view at 1440 px
- [03-curve-editor-split-dark-1440](03-curve-editor-split-dark-1440.png) — Curve editor split layout at 1440 px
- [04-curve-editor-dialog-dark-960](04-curve-editor-dialog-dark-960.png) — Curve editor dialog at 960 px
- [05-rpm-manual-and-tuning-dark-1440](05-rpm-manual-and-tuning-dark-1440.png) — RPM manual mode and tuning controls at 1440 px

## Limits and open validations

- Captures cover the exploratory mock Cooling workspace in dark mode only.
- Windows Contrast Themes and Narrator checks remain open.
- Owner live desktop validation of `#289` Monitors + `Identify` (and live native `Identify` captures) has not yet been performed and remains open pending owner verification at the PC.
