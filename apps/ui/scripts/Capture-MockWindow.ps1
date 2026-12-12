param(
    [Parameter(Mandatory)][string]$BinaryDirectory,
    [Parameter(Mandatory)][string]$OutputDirectory,
    # Optional geometry host test (#205), for example scripts/settings-geometry.playwright.js.
    # When set, it runs against the same verified mock window instead of the screenshot review.
    [string]$GeometryTest,
    [string]$GeometryOptions = '{}',
    # Mock profile of the paired window and core (ADR 0022). The default keeps the conformance profile.
    [ValidateSet('conformance', 'exploratory')][string]$MockProfile = 'conformance',
    # Attach the geometry overlay (#205) to the verified mock window and leave the window
    # open for manual use; -GeometryOptions then holds overlay options, e.g. '{"grid":8}'.
    # Close the window to finish. The mock WebView2 instance keeps its remote debugging
    # port open on 127.0.0.1 until then, so any local process can attach to it; use it only
    # on a machine you trust.
    [switch]$Overlay
)
$ErrorActionPreference = 'Stop'
$tag = 'phase3-evidence'
$binaries = (Resolve-Path -LiteralPath $BinaryDirectory).ProviderPath
$null = New-Item -ItemType Directory -Path $OutputDirectory -Force
$output = (Resolve-Path -LiteralPath $OutputDirectory).ProviderPath
$corePath = (Resolve-Path -LiteralPath (Join-Path $binaries 'powertamer.exe')).ProviderPath
$uiPath = (Resolve-Path -LiteralPath (Join-Path $binaries 'powertamer-ui.exe')).ProviderPath
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
$profile = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "io.powertamer.ui\webview-mock\s$session\tag-$tag\profile-$MockProfile"
$cliSession = "powertamer-review-$PID"

function Start-OwnedProcess([string]$path, [string]$arguments, [int]$port = 0) {
    $start = [Diagnostics.ProcessStartInfo]::new($path, $arguments)
    $start.WorkingDirectory = $binaries
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $port -eq 0
    if ($port) {
        foreach ($key in @('WEBVIEW2_BROWSER_EXECUTABLE_FOLDER', 'WEBVIEW2_RELEASE_CHANNEL_PREFERENCE',
            'WEBVIEW2_CHANNEL_SEARCH_KIND', 'WEBVIEW2_RELEASE_CHANNELS', 'WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER')) {
            $start.EnvironmentVariables.Remove($key)
        }
        $start.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $profile
        $start.EnvironmentVariables['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$port"
    }
    $process = [Diagnostics.Process]::Start($start)
    $null = $process.Handle
    return $process
}

function Close-OwnedProcess($process, [string]$path, [bool]$window = $false) {
    if (!$process) { return }
    try {
        if (!$process.HasExited -and $process.MainModule.FileName -ieq $path) {
            if ($window) { $null = $process.CloseMainWindow() }
            if (!$window -or !$process.WaitForExit(2000)) {
                $process.Kill()
                $process.WaitForExit()
            }
        }
    } finally { $process.Dispose() }
}

# Explicit only for the exploratory profile; omitting it is the verified conformance launch.
$profileArgument = if ($MockProfile -eq 'exploratory') { ' --mock-profile=exploratory' } else { '' }

function Invoke-WebViewReview([string]$testCode, [bool]$keepOpen = $false) {
    $lease = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $lease.Start()
    $port = $lease.LocalEndpoint.Port
    $lease.Stop()
    $window = Start-OwnedProcess $uiPath "--mock-pipe=$tag$profileArgument" $port
    $attached = $false
    $fixture = Join-Path $output 'review-window.mjs'
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(20)
        $expected = $null
        do {
            if ($window.HasExited) { throw "The mock window exited before WebView2 was ready." }
            $listeners = @(Get-NetTCPConnection -LocalAddress '127.0.0.1' -LocalPort $port -State Listen -ErrorAction SilentlyContinue)
            if ($listeners.Count) {
                $expected = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($window.Id)" |
                    Where-Object { $_.ProcessId -in $listeners.OwningProcess -and
                        $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine.Contains($profile) } |
                    Select-Object -First 1
            }
            if (!$expected) { Start-Sleep -Milliseconds 200 }
        } while (!$expected -and [DateTime]::UtcNow -lt $deadline)
        if (!$expected) { throw 'Could not verify the mock WebView2 debugging endpoint.' }

        npx.cmd -y --package @playwright/cli playwright-cli "-s=$cliSession" attach --cdp "http://127.0.0.1:$port" | Out-Host
        if ($LASTEXITCODE -ne 0) { throw 'Playwright could not attach to the mock window.' }
        $attached = $true
        [IO.File]::WriteAllText($fixture, $testCode.TrimEnd() + "`n")
        $lines = @(npx.cmd -y --package @playwright/cli playwright-cli --raw "-s=$cliSession" run-code "--filename=$fixture")
        if ($LASTEXITCODE -ne 0) { throw ($lines -join "`n") }
        $result = ($lines -join "`n") | ConvertFrom-Json
        if ($keepOpen) {
            npx.cmd -y --package @playwright/cli playwright-cli "-s=$cliSession" detach | Out-Host
            $attached = $false
            Write-Host 'Overlay attached: hold Alt and move the pointer to select an element. Close the window to finish.'
            $window.WaitForExit()
        }
        return $result
    } finally {
        try {
            if ($attached) { npx.cmd -y --package @playwright/cli playwright-cli "-s=$cliSession" detach | Out-Host }
        } finally { Close-OwnedProcess $window $uiPath $true }
    }
}

$mutex = [Threading.Mutex]::new($false, "Local\PowerTamer.Preview.$tag")
$owned = $false
$core = $null
try {
    try { $owned = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $owned = $true }
    if (!$owned) { throw 'A native review is already running in this Windows session.' }
    $coldTest = @'
async (page) => {
  const main = page.getByRole('main');
  await main.getByText(/^(Simulated data|Données simulées)$/).waitFor();
  await main.getByText(/paired mock|aperçu isolé/).waitFor();
  if (!/\((Simul|Explor)/.test(await page.title()) || await main.getByRole('switch').count() !== 0) {
    throw new Error('Cold mock must be identifiable and read-only until the verified baseline arrives.');
  }
  return true;
}
'@
    $cold = Invoke-WebViewReview $coldTest
    if (!$cold) { throw 'Cold-disconnected mock verification did not pass.' }
    $core = Start-OwnedProcess $corePath "--mock --mock-pipe=$tag$profileArgument"
    if ($core.WaitForExit(500)) { throw "The isolated evidence mock exited with code $($core.ExitCode)." }
    if ($Overlay -and $GeometryTest) { throw 'Pass either -Overlay or -GeometryTest, not both.' }
    if ($Overlay) {
        $optionsFile = Join-Path $output 'overlay-options.json'
        [IO.File]::WriteAllText($optionsFile, (@{ overlay = ($GeometryOptions | ConvertFrom-Json) } | ConvertTo-Json -Compress -Depth 10))
        $composed = Join-Path $output 'overlay-run.js'
        node (Join-Path $PSScriptRoot 'geometry/compose.mjs') (Join-Path $PSScriptRoot 'overlay-attach.playwright.js') `
            --options-file $optionsFile --out $composed
        if ($LASTEXITCODE -ne 0) { throw 'Could not compose the overlay.' }
        $described = Invoke-WebViewReview ([IO.File]::ReadAllText($composed)) $true
        $described | ConvertTo-Json -Depth 10 | Out-Host
        return
    }
    if ($GeometryTest) {
        $hostTest = (Resolve-Path -LiteralPath $GeometryTest).ProviderPath
        $options = $GeometryOptions | ConvertFrom-Json
        $options | Add-Member -Force -NotePropertyName 'revision' -NotePropertyValue ((git rev-parse HEAD).Trim())
        $options | Add-Member -Force -NotePropertyName 'command' -NotePropertyValue `
            "Capture-MockWindow.ps1 -GeometryTest $GeometryTest -GeometryOptions '$GeometryOptions'"
        # A file avoids Windows PowerShell's quoting of JSON in native arguments.
        $optionsFile = Join-Path $output 'geometry-options.json'
        [IO.File]::WriteAllText($optionsFile, ($options | ConvertTo-Json -Compress -Depth 10))
        $composed = Join-Path $output 'geometry-run.js'
        node (Join-Path $PSScriptRoot 'geometry/compose.mjs') $hostTest --options-file $optionsFile --out $composed
        if ($LASTEXITCODE -ne 0) { throw 'Could not compose the geometry test.' }
        $geometry = Invoke-WebViewReview ([IO.File]::ReadAllText($composed))
        $geometry | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath (Join-Path $output 'geometry-report.json') -Encoding utf8
        $geometry.summary | Out-Host
        if ($geometry.status -ne 'pass') { throw "Geometry test status: $($geometry.status). See geometry-report.json." }
        return
    }
    $test = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'live-window.playwright.js')).Trim()
    $argument = @{ out = $output.Replace('\', '/'); scenario = 'default'; extras = $true } | ConvertTo-Json -Compress
    $report = Invoke-WebViewReview "async (page) => ($test)(page, $argument)"
    $report | Add-Member -NotePropertyName 'coldDisconnectedMock' -NotePropertyValue $cold
    $report | Add-Member -NotePropertyName 'assemblyCommit' -NotePropertyValue ((git rev-parse HEAD).Trim())
    $report | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $output 'default-report.json') -Encoding utf8
    Write-Output "$($report.passed.Count) checks passed, $($report.failed.Count) failed, $($report.screenshots.Count) captures."
    if ($report.failed.Count -or $report.consoleErrors.Count) {
        $report.failed | ConvertTo-Json -Depth 10 | Out-Host
        $report.consoleErrors | ConvertTo-Json -Depth 10 | Out-Host
        throw 'Native review has failed checks. Keep the previous verified preview.'
    }
} finally {
    try { Close-OwnedProcess $core $corePath }
    finally {
        if ($owned) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
}
