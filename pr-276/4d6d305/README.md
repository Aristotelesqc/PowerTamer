# Fans in the exploratory mock

PowerTamer 4d6d305826208e2c0c231e3022da31c926a66ea3, Windows WebView2, local channel. All values are simulated. The English light captures use the hybrid scenario. The French dark capture uses 480 CSS px and 200% text. The report includes 600 CSS px too. Chrome additionally ran with forced colors. Windows Contrast Themes, Narrator and real hardware remain unverified.

Build the local core and Tauri application from the same revision. Use Capture-MockWindow.ps1 with -MockProfile exploratory, -GeometryTest apps/ui/scripts/hardware-spaces.contract.playwright.js and the captures option pointing to the output directory.

[16 checks passed](fans-report.json)

- [fans-calibration-en-light-960](fans-calibration-en-light-960.png)
- [fans-fr-dark-480-200](fans-fr-dark-480-200.png)
- [fans-overview-en-light-960](fans-overview-en-light-960.png)
- [hybrid-cooling-en-light-960](hybrid-cooling-en-light-960.png)
- [sensor-gaps-cooling-fr-dark-480-200](sensor-gaps-cooling-fr-dark-480-200.png)
