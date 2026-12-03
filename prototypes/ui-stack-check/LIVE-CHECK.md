# Packaged UI check

From the repository root in PowerShell, run the release executable built with
`tauri build --no-bundle`. For example, with `CARGO_TARGET_DIR` set to
`$env:TEMP\ptl` during the build:

```powershell
$exe = Join-Path $env:TEMP 'ptl\release\powertamer-ui-stack-check.exe'
$report = Join-Path $env:TEMP 'ui-live-report.json'
$run = Start-Process -FilePath $exe -ArgumentList "--self-check `"$report`"" -Wait -PassThru
$run.ExitCode
Get-Content -LiteralPath $report -Raw
```

Exit code 0 means all automated checks passed. Exit code 1 means a check failed, the run
ended early, or the report could not be written. The 20-second deadline preserves the
evidence received so far. A `needs_human` result means the automated part passed and the visual
check below remains. Points 7–9 have build-time evidence in [README.md](README.md).
Keep reports outside version control.

## Visual checks (five minutes)

Launch the same executable without arguments. Restore any Windows settings changed during the
check.

- **White flash** — Close and relaunch the executable. The first visible frame shows the app with no white flash.
- **Mica** — With Windows transparency effects on, look at the window background and title bar. The Mica tint is visible behind the content and the native title bar is present.
- **Live accent** — With the app open, change the accent in Windows Settings → Personalization → Colors. The swatches and chart update without reopening the window.
- **Text size** — Set Windows Settings → Accessibility → Text size to 150% and relaunch. Text is visibly larger and the controls stay readable.
- **High contrast** — Apply a contrast theme in Windows Settings → Accessibility → Contrast themes. Text, controls, keyboard focus, and the telemetry chart or its table remain legible.
