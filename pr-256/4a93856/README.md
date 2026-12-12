# Customizable Home in the exploratory preview

Windows Tauri/WebView2, paired exploratory mock and local build channel.
Composition 4a93856e39d71ea6d598dc611faec1b968cb235e uses these published revisions.

1. Settings module and Keep-awake cup, #248 at 2585a2bc5a1ece6ab60dd7ae891c065c629e8d84.
2. Shared scenario selector, #254 at b99f9bbfbbd0d447ebcae29910ea0e5143814cc8.
3. Versioned SettingsCard, #253 at e0920cdbba5c75bc53508dfbbbc851bae900bc8d.
4. Scenario test compatibility and content slot, #254 at a830fec6431fd463e21d0ace257237089c21eca6 and dda7464a98b3e16d6b4dbee8db575e0b2e1a5d33.
5. Hardware exploration, #255 at f2c407a7d4a886ad612ab89a97ffcc688e6e5712.
6. Home dashboard, #256 at 0a2ce186980650c502cfaf5e83fab0396f1ca932 and 97ab9d930402a8822aab82418a85b8a6591e0852.
7. Rejected simulated verification and shared module preference key, #248 at 54275d24814586fe86ffdf3126db41c19e6ae45c.
8. Focus, narrow pointer drag and module-aware widgets, #256 at c1cee534128cb637b31ac150d129b40ff8969ef6.

The local composition retains both catalogues, component aliases and stable
exclusion checks. The final local change binds the Settings module preference
to the hardware space and its walkthrough. An off preference suppresses the
module's sample readings and curve controls. Authored scenario limitations
remain visible separately. The scenario contract uses the composed hardware
controls.

Windows Tauri/WebView2 passed 21 Home and 50 Settings geometry invariants.
The walk-through verified focus after moves in both directions, pointer
reordering and Escape, a 480 px drag at 200% text, preserving widget order
after module, scenario and locale changes, hiding the curve when Cooling is
disabled in Settings, and preserving the installed mock build after rejected
verification before a successful simulated downgrade.

- [Default Home, English light](default-en-light-1200.png)
- [Widget catalogue, English light](catalogue-en-light-1200.png)
- [All widgets, English light](customized-en-light-1200.png)
- [All widgets, French dark](customized-fr-dark-1200.png)
- [French dark at 480 px and 200% text](customized-fr-dark-480-200.png)
- [Dashboard geometry](dashboard-report.json)
- [Settings geometry](settings-report.json)

The mock core serves integrated sections. Scenario readings, timeline and
updates are illustrative. Widget preferences last for the verified connection.
The comparison capture uses a solid WinUI Mica fallback. Tier timing,
observation controls, production collection wiring, native Narrator and
Windows Contrast Themes still need verification or implementation.

Build with locked dependencies and POWERTAMER_BUILD_CHANNEL=local. Stage
the core from cargo build --release --locked -p powertamer and the UI from
pnpm --dir apps/ui exec tauri build --no-bundle -- --locked, then run both
geometry hosts using Capture-MockWindow.ps1 -MockProfile exploratory.

## SHA-256

- powertamer.exe D2449D9ADDABF44A2DB9AE6409082A849E1ED31485D9C3D28C24090F41F4C402
- powertamer-ui.exe 397B68A2B81CD4F71209A388B78AF74DD2DC0F809F22E830CC4ED7C2D511233F
