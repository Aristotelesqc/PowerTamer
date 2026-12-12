# Shared machine scenarios in the exploratory preview

Windows Tauri/WebView2, verified paired exploratory mock, local build channel.
Composition f3cb55365fcfc58754c0ab27c72354d1f4aec72c uses published product branches.

1. Settings and Keep-awake icon, #248 at 2585a2bc5a1ece6ab60dd7ae891c065c629e8d84.
2. Machine scenarios, #254 at b99f9bbfbbd0d447ebcae29910ea0e5143814cc8.
   The merge retains both contracts and catalogs, passes the verified epoch into
   the scenario panel, and preserves the Settings subpages and module switch.
3. Versioned SettingsCard, #253 at e0920cdbba5c75bc53508dfbbbc851bae900bc8d.
4. Scenario test compatibility, #254 at a830fec6431fd463e21d0ace257237089c21eca6.

Eight native geometry invariants passed. The walkthrough verified that changing a
scenario carries across destinations and that unavailable, stale, disabled,
loading, error and external control observations retain distinct meanings.
Browser checks additionally verify revocation and reset on reconnect and exclusion
from conformance. The captures use the solid WinUI Mica fallback.

- [Two graphics devices, English light](multi-gpu-graphics-en-light-960.png)
- [Missing monitor, French dark](monitor-loss-monitors-fr-dark-960.png)
- [Stale cooling reading, French dark at 480 px and 200% text](stale-cooling-fr-dark-480-200.png)
- [Native measurements](geometry-report.json)

The scenario facts are illustrative. Settings switches keep their own simulated
choice until the module settings and scenario availability are linked. Native
Narrator and Windows Contrast Themes remain unverified.

## Rebuild

Assemble the published inputs in the order above and keep both catalogs and
contracts. Use locked pnpm dependencies and POWERTAMER_BUILD_CHANNEL=local.
Build powertamer with cargo build --release --locked -p powertamer and the UI
with pnpm --dir apps/ui exec tauri build --no-bundle -- --locked. Stage the
two release executables together. Run Capture-MockWindow.ps1 -MockProfile
exploratory -GeometryTest apps/ui/scripts/exploration-scenarios.contract.playwright.js
and pass its output directory in the captures property of -GeometryOptions.

## Executable SHA-256

- powertamer.exe 66C16DF1FD49AC94D6B65E6EDC79A7A6658770D5D54ADAB1853395B8C3E2272B
- powertamer-ui.exe 5972D58F9AB9D7679DF5235E3DD53A521646D140D2FE01E175D6A075B5FCA6C0
