# Exploratory Settings review in Windows WebView2

The local review build 4fe5634d0c05a5d3428451266af649284e41e0c4 uses the pushed heads below with dev at 3b4cbae. The paired mock uses the exploratory profile throughout. All machine data and update operations are simulated.

- #248 at 4523f9c
- #253 at 3a56400
- #254 at 52a8d64
- #255 at 37ea6da
- #256 at ffe2e36
- #257 at 9e6883f
- #260 at 88892e5

## Composition and checks

The integration branch is local. To reconstruct the composition from the published inputs, use a disposable checkout of dev at 3b4cbae and merge the heads for #253, #248, #254, #260, #255, #256 and #257 in order. Keep the v1 card selection and semantic locators, epoch-scoped Settings parent, one selector, per-scenario monitor lifecycle, dedicated hardware routes and shared memory translation. Preserve all mock exclusions. Use the repository toolchain with POWERTAMER_BUILD_CHANNEL=local and separate short target directories for core and UI.

```powershell
pnpm --dir apps/ui install --frozen-lockfile
cargo build --locked --release -p powertamer
pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked
pnpm --dir apps/ui run test:geometry --only exploration
# Put the two binaries in $stage. Use each folder name below as $test.
$out = Join-Path $stage "evidence/$test"
& ./apps/ui/scripts/Capture-MockWindow.ps1 -BinaryDirectory $stage -OutputDirectory $out -MockProfile exploratory -GeometryTest "apps/ui/scripts/$test.contract.playwright.js" -GeometryOptions (@{captures=$out} | ConvertTo-Json -Compress)
```

The composed frontend suite passed 98 tests. Chrome passed 117 checks in 54 scenarios. The comparison covers the selected v1 application only. Narrator, Windows Contrast Themes, hardware qualification and owner acceptance remain open.

## #248 at 4523f9c

[54 native checks](exploratory-settings/results.json)

- [settings-updates-downgrade-en-dark-960-100](exploratory-settings/settings-updates-downgrade-en-dark-960-100.png)
- [settings-updates-en-dark-960-100](exploratory-settings/settings-updates-en-dark-960-100.png)
- [settings-updates-en-light-960-100](exploratory-settings/settings-updates-en-light-960-100.png)
- [settings-updates-fr-dark-480-200](exploratory-settings/settings-updates-fr-dark-480-200.png)
- [settings-updates-fr-dark-960-100](exploratory-settings/settings-updates-fr-dark-960-100.png)
- [settings-updates-fr-light-960-100](exploratory-settings/settings-updates-fr-light-960-100.png)
- [settings-updates-verification-rejected-en-dark-960-100](exploratory-settings/settings-updates-verification-rejected-en-dark-960-100.png)

## #255 at 37ea6da

[12 native checks](hardware-spaces/results.json)

- [hybrid-cooling-en-light-960](hardware-spaces/hybrid-cooling-en-light-960.png)
- [hybrid-processor-en-light-960](hardware-spaces/hybrid-processor-en-light-960.png)
- [multi-gpu-graphics-en-light-960](hardware-spaces/multi-gpu-graphics-en-light-960.png)
- [multi-gpu-graphics-fr-dark-480-200](hardware-spaces/multi-gpu-graphics-fr-dark-480-200.png)
- [sensor-gaps-cooling-fr-dark-480-200](hardware-spaces/sensor-gaps-cooling-fr-dark-480-200.png)
- [simple-processor-fr-dark-480-200](hardware-spaces/simple-processor-fr-dark-480-200.png)

## #256 at ffe2e36

[21 native checks](exploratory-dashboard/results.json)

- [catalogue-en-light-1200](exploratory-dashboard/catalogue-en-light-1200.png)
- [customized-en-light-1200](exploratory-dashboard/customized-en-light-1200.png)
- [customized-fr-dark-1200](exploratory-dashboard/customized-fr-dark-1200.png)
- [customized-fr-dark-480-200](exploratory-dashboard/customized-fr-dark-480-200.png)
- [default-en-light-1200](exploratory-dashboard/default-en-light-1200.png)

## #257 at 9e6883f

[4 native checks](exploratory-observation/results.json)

- [activity-observing-en-light](exploratory-observation/activity-observing-en-light.png)
- [activity-unresolved-fr-dark-480-200](exploratory-observation/activity-unresolved-fr-dark-480-200.png)

## #260 at 88892e5

[12 native checks](profiles-monitors/results.json)

- [monitors-connected-en-light](profiles-monitors/monitors-connected-en-light.png)
- [monitors-missing-fr-dark-480-200](profiles-monitors/monitors-missing-fr-dark-480-200.png)
- [profiles-blocked-fr-dark-480-200](profiles-monitors/profiles-blocked-fr-dark-480-200.png)
- [profiles-optional-en-light](profiles-monitors/profiles-optional-en-light.png)
