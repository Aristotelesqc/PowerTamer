# Processor, Graphics and Cooling in the exploratory preview

Windows Tauri/WebView2, paired exploratory mock and local build channel.
Composition 950e9ed7adc78f8e11bd5d146bd71fa1aedb682b uses these published inputs.

1. Settings and the Keep-awake cup, #248 at 2585a2bc5a1ece6ab60dd7ae891c065c629e8d84.
2. Initial scenario panel, #254 at b99f9bbfbbd0d447ebcae29910ea0e5143814cc8.
3. Versioned SettingsCard, #253 at e0920cdbba5c75bc53508dfbbbc851bae900bc8d.
4. Scenario compatibility and content slot, #254 at a830fec6431fd463e21d0ace257237089c21eca6 and dda7464a98b3e16d6b4dbee8db575e0b2e1a5d33.
5. Hardware spaces, #255 at f2c407a7d4a886ad612ab89a97ffcc688e6e5712.

The local composition keeps both test and localization sets and the Settings
connections. The scenario content slot supplies the same fixture to the
hardware space. The Vite aliases for exploratory-only styles are combined.

Twelve WebView2 geometry checks passed. The walkthrough verified hybrid and
uniform processors, physical and logical loads, stale readings, external
control, graphics device selection and device-scoped power, keyboard editing
and session save for the fan curve, denied access, and a disabled module.

- [Hybrid processor, English light](hybrid-processor-en-light-960.png)
- [Graphics devices, English light](multi-gpu-graphics-en-light-960.png)
- [Cooling and fan curve, English light](hybrid-cooling-en-light-960.png)
- [Uniform processor, French dark](simple-processor-fr-dark-480-200.png)
- [Graphics readings, French dark](multi-gpu-graphics-fr-dark-480-200.png)
- [Cooling sensor and permission gaps, French dark](sensor-gaps-cooling-fr-dark-480-200.png)
- [Native measurements](geometry-report.json)

French captures use 480 px and 200% text. Screenshots use the solid WinUI Mica
fallback. Telemetry, hardware capabilities, and curve effects are synthetic.
Settings module preferences and scenario capability states are separate.
Native Narrator and Windows Contrast Themes remain unverified.

## Rebuild

Compose the inputs in the listed order, install locked pnpm dependencies and
set POWERTAMER_BUILD_CHANNEL=local. Build the core with cargo build --release
--locked -p powertamer and the window with pnpm --dir apps/ui exec tauri build
--no-bundle -- --locked. Stage both release executables together. Use
Capture-MockWindow.ps1 -MockProfile exploratory -GeometryTest
apps/ui/scripts/hardware-spaces.contract.playwright.js and set the captures
property in -GeometryOptions to the evidence directory.

## Executable SHA-256

- powertamer.exe 068F4021C09BC382ABB909B977E9E11D538D0DF3A92D15393892C22B94BE05EA
- powertamer-ui.exe 6BAE2CF3D79B08FCB219148A99AB4092E66CAFF8F00316DFE63805903B0D031D
