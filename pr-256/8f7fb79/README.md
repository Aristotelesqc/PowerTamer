# Customizable Home in the exploratory preview

Windows Tauri/WebView2, paired exploratory mock and local build channel.
Composition 8f7fb7998edb93db3a749a54da98545e8257c9fe uses these published revisions.

1. Settings module and Keep-awake cup, #248 at 2585a2bc5a1ece6ab60dd7ae891c065c629e8d84.
2. Shared scenario selector, #254 at b99f9bbfbbd0d447ebcae29910ea0e5143814cc8.
3. Versioned SettingsCard, #253 at e0920cdbba5c75bc53508dfbbbc851bae900bc8d.
4. Scenario test compatibility and content slot, #254 at a830fec6431fd463e21d0ace257237089c21eca6 and dda7464a98b3e16d6b4dbee8db575e0b2e1a5d33.
5. Hardware exploration, #255 at f2c407a7d4a886ad612ab89a97ffcc688e6e5712.
6. Home dashboard, #256 at 0a2ce186980650c502cfaf5e83fab0396f1ca932 and 97ab9d930402a8822aab82418a85b8a6591e0852.

The local merges keep both component aliases, both catalogs, route types and
the stable exclusion checks. They reuse the verified Settings epoch on Home,
pass the scenario selection into the hardware spaces, and target the full
hardware controls in the composed scenario contract.

Eighteen WebView2 geometry invariants passed. The same run exercised keyboard
reordering, pointer drag, Escape cancellation, catalogue preview, adding and
removing widgets, resizing, saving, canceling and restoring defaults. It also
verified that the layout follows the session across navigation, scenario
changes, language changes and narrow text-scaled viewports.

- [Default Home, English light](default-en-light-1200.png)
- [Widget catalogue, English light](catalogue-en-light-1200.png)
- [All nine widgets, English light](customized-en-light-1200.png)
- [All nine widgets, French dark](customized-fr-dark-1200.png)
- [French dark at 480 px and 200% text](customized-fr-dark-480-200.png)
- [Native measurements](geometry-report.json)

The window uses a solid Mica fallback for these captures. The integrated status
and Keep-awake paths use the existing mock core. Widget observations and the
example timeline are synthetic. Layout changes are kept in the verified session.
Module preferences and authored scenario availability still have separate state.
Tier timing, observation and pausing need runtime evidence or contracts. Native
Narrator, actual Windows Contrast Themes and hardware behavior remain unverified.

## Rebuild

Compose the revisions in the listed order, install locked pnpm dependencies
and set POWERTAMER_BUILD_CHANNEL=local. Build the core with cargo build
--release --locked -p powertamer and the window with pnpm --dir apps/ui exec
tauri build --no-bundle -- --locked. Stage both executables alongside the launcher.
Use Capture-MockWindow.ps1 -MockProfile exploratory -GeometryTest
apps/ui/scripts/exploratory-dashboard.contract.playwright.js and pass a capture
directory in the captures property of -GeometryOptions.

## Executable SHA-256

- powertamer.exe 8EC674B1EFEF4C6375DEA58578D61EEF31F573E44D4048A8D452F3C7BD254F84
- powertamer-ui.exe 52650222351C96F801704003608C33521CFD904395349FF8172F817A47FABD38
