# Consolidated Cooling workspace in the exploratory mock

PowerTamer 332f568 (`feat/cooling-convergence`, PR #293), Windows WebView2, local channel, exploratory mock profile. All values are simulated. Captures are full-page; a modal dialog is positioned on the viewport, so it sits mid-page in tall captures.

Built with `CARGO_TARGET_DIR=C:/ptcap`, `cargo build --release` and `pnpm --dir apps/ui exec tauri build --no-bundle -- --locked`, then `apps/ui/scripts/Capture-MockWindow.ps1 -MockProfile exploratory -GeometryTest apps/ui/scripts/cooling-v2.contract.playwright.js` with the captures option. The separate mock instance and profile were used; no installed or running PowerTamer was touched.

Covers EN and FR, dark and light, 1440, 960 and 480 CSS px, the calibration dialog open, and French at 200% text (480 px). Geometry: 6 checks passed ([report](cooling-report.json)). Native Contrast Themes and Narrator are not verified.

- [cooling-calibration-en-dark-1440](cooling-calibration-en-dark-1440.png)
- [cooling-calibration-fr-dark-1440](cooling-calibration-fr-dark-1440.png)
- [cooling-calibration-fr-dark-480-200](cooling-calibration-fr-dark-480-200.png)
- [cooling-calibration-fr-light-960](cooling-calibration-fr-light-960.png)
- [cooling-en-dark-1440](cooling-en-dark-1440.png)
- [cooling-en-dark-960](cooling-en-dark-960.png)
- [cooling-en-light-1440](cooling-en-light-1440.png)
- [cooling-en-light-480](cooling-en-light-480.png)
- [cooling-fr-dark-1440](cooling-fr-dark-1440.png)
- [cooling-fr-dark-480-200](cooling-fr-dark-480-200.png)
- [cooling-fr-dark-480](cooling-fr-dark-480.png)
- [cooling-fr-light-1440](cooling-fr-light-1440.png)
- [cooling-fr-light-960](cooling-fr-light-960.png)
