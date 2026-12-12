# Exploratory Settings preview

Published source commit ceb1c0d5ebc431e455601cc83ddb407d15917bdb (#248).
Built with the local channel from the clean PR head. The dev base was
feedc7ff4f743cd1a098177daebd60129638ebb4. No other feature branch is included.

The preview runs a paired exploratory mock. Application contains integrated preferences,
served through the isolated mock pipe. Experimental module switches and updates are held
in connection-scoped memory. Elevated enrollment and file operations are shown as
unavailable. This build demonstrates Settings, including the update confirmation, and
uses the existing exploratory navigation elsewhere.

## Native verification

50 invariants passed in Windows Tauri/WebView2. The cold-disconnected identity check
passed. The workflow checked the exact target build and UTC publication time,
an incompatible retained build, and the switch to Manual after downgrade.

- [Application, French and dark](settings-application-fr-dark-960-100.png)
- [Modules, English and light](settings-modules-en-light-960-100.png)
- [Updates, French at 480 px and 200% text](settings-updates-fr-dark-480-200.png)
- [Exact downgrade confirmation](settings-updates-downgrade-en-dark-960-100.png)
- [Geometry report and all 31 captures](geometry-report.json)

Light and dark are emulated in the native WebView2 window. The captures use the
solid WinUI Mica fallback. Windows Contrast Themes and Narrator remain unverified.

## Rebuild

Check out ceb1c0d5ebc431e455601cc83ddb407d15917bdb. Install locked frontend dependencies.
Set POWERTAMER_BUILD_CHANNEL to local and use a short CARGO_TARGET_DIR. Build
with cargo build --release --locked -p powertamer and
pnpm --dir apps/ui exec tauri build --no-bundle -- --locked. Put the two executables
in a staging directory. Invoke apps/ui/scripts/Capture-MockWindow.ps1 with
-MockProfile exploratory, -GeometryTest apps/ui/scripts/exploratory-settings.contract.playwright.js,
and -GeometryOptions containing the absolute output directory as the captures property.

## Binary SHA-256

- powertamer.exe 9F7AE216D87CB7204417280C9C000DF74F2EDB8A94394FCE84DE0FE2B7B912FE
- powertamer-ui.exe E1051826BE23F70E1BAE880A8CA20384B6B464E3EE3FA447A1EEFEB9012BF8D1
