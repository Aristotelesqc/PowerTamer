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

Exit code 0 means all automated checks passed. Visual acceptance requires completing the
checks below. Exit code 1 means a check failed, the run ended early, or the report could not
be written. At the 20-second deadline the watchdog writes the evidence received so far.
Points 7–9 have build-time evidence in [README.md](README.md). Keep reports outside version control.

A `needs_human` result records a successful automated observation and calls for a visual check.
The Mica and window row records API success, the decoration setting, and visibility and timing
from the self-check window creation path. The text scale row records the meta tag and computed
root font size. The forced colors row records the media query state. Use the normal launch
path below to check the rendered result.

## Visual checks (five minutes)

Launch the same executable without arguments. Restore any Windows settings changed during the
check.

Record the Windows version and OS build from `winver` alongside the exit code and each visual
result. For the WebView2 runtime version, use `evidence.current` from the check with ID `webview2`
in the JSON report. Mark each visual check as pass, fail, or untested and include any observations.

- **White flash** — Close and relaunch the executable. The first visible frame shows the app with no white flash.
- **Mica** — With Windows transparency effects on, look at the window background and title bar. The Mica tint is visible behind the content and the native title bar is present.
- **Live accent** — With the app open, change the accent in Windows Settings → Personalization → Colors. The swatches and chart update without reopening the window.
- **Text size** — Set Windows Settings → Accessibility → Text size to 150% and relaunch. Text is visibly larger and the controls stay readable.
- **High contrast** — Apply a contrast theme in Windows Settings → Accessibility → Contrast themes. Text, controls, keyboard focus, and the telemetry chart or its table remain legible.
