$ErrorActionPreference = 'Stop'
$tag = 'phase3'
$corePath = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot 'powertamer.exe')).ProviderPath
$uiPath = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot 'powertamer-ui.exe')).ProviderPath
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
$profile = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "io.powertamer.ui\webview-mock\s$session\tag-$tag"

function Start-PreviewProcess([string]$path, [string]$arguments, [bool]$window) {
    $info = [Diagnostics.ProcessStartInfo]::new($path, $arguments)
    $info.WorkingDirectory = $PSScriptRoot
    $info.UseShellExecute = $false
    $info.CreateNoWindow = !$window
    if ($window) {
        foreach ($key in @(
            'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS', 'WEBVIEW2_BROWSER_EXECUTABLE_FOLDER',
            'WEBVIEW2_RELEASE_CHANNEL_PREFERENCE', 'WEBVIEW2_CHANNEL_SEARCH_KIND',
            'WEBVIEW2_RELEASE_CHANNELS', 'WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER'
        )) {
            $info.EnvironmentVariables.Remove($key)
        }
        $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $profile
    }
    $process = [Diagnostics.Process]::Start($info)
    if ($null -eq $process) { throw "Unable to launch $path." }
    # Hold a handle to the process this script launched, even if Windows later reuses its PID.
    $null = $process.Handle
    return $process
}

function Close-OwnedProcess($process, [string]$path, [bool]$window) {
    if ($null -eq $process) { return }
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

$mutex = [Threading.Mutex]::new($false, "Local\PowerTamer.Preview.$tag")
$ownsMutex = $false
$core = $null
$ui = $null
try {
    try {
        $ownsMutex = $mutex.WaitOne(0)
    } catch [Threading.AbandonedMutexException] {
        $ownsMutex = $true
    }
    if (!$ownsMutex) { throw 'The Phase 3 preview is already running in this Windows session.' }

    $core = Start-PreviewProcess $corePath "--mock --mock-pipe=$tag" $false
    if ($core.WaitForExit(500)) {
        throw "The isolated mock failed to start (exit $($core.ExitCode)). The tag may already be in use."
    }

    $ui = Start-PreviewProcess $uiPath "--mock-pipe=$tag" $true
    $ui.WaitForExit()
    if ($ui.ExitCode -ne 0) { throw "The mock settings window exited with code $($ui.ExitCode)." }
} finally {
    try {
        try { Close-OwnedProcess $ui $uiPath $true }
        finally { Close-OwnedProcess $core $corePath $false }
    } finally {
        if ($ownsMutex) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
}
