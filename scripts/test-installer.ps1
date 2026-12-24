<#
.SYNOPSIS
  Installs, replaces and removes PowerTamer with a built installer, and checks what is left each time.
.DESCRIPTION
  Used by .github/workflows/dev-build.yml. It installs for the current user, so it only runs on a
  GitHub Actions runner where PowerTamer is not installed.
.PARAMETER Installer
  The NSIS installer to test.
.PARAMETER Built
  The folder that holds the programs the installer was made from.
#>
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Built
)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'PowerTamer'
if ($env:GITHUB_ACTIONS -cne 'true') { throw 'This script replaces the installed PowerTamer. It only runs in GitHub Actions.' }
if (Test-Path -LiteralPath $app) { throw "$app already exists." }

$Installer = (Resolve-Path -LiteralPath $Installer).Path
$programs = [ordered]@{
    'powertamer.exe'    = 'powertamer.exe'
    'powertamer-ui.exe' = 'powertamer-ui.exe'
    'cli\pwrtmr.exe'    = 'pwrtmr.exe'
}
$core = Join-Path $app 'powertamer.exe'
$client = Join-Path $app 'cli\pwrtmr.exe'
$work = Join-Path $env:RUNNER_TEMP 'test-installer'
New-Item -ItemType Directory -Path $work | Out-Null

function Get-Sha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }

# Tauri writes the kind of package into the window it bundles, so the installed one differs there.
function Read-WithoutPackageKind([string]$Path) {
    [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($Path)) -creplace '__TAURI_BUNDLE_TYPE_VAR_...', ''
}

function Start-Program([string]$Path, [string[]]$Arguments) {
    $start = @{ FilePath = $Path; PassThru = $true }
    if ($Arguments) { $start.ArgumentList = $Arguments }
    $process = Start-Process @start
    $null = $process.Handle # Without it, ExitCode stays empty once the process has ended.
    $process
}

function Wait-Until([string]$What, [scriptblock]$Condition, [int]$Seconds = 60) {
    $end = [DateTime]::UtcNow.AddSeconds($Seconds)
    while (-not (& $Condition)) {
        if ([DateTime]::UtcNow -gt $end) { throw "Not reached in $Seconds s: $What." }
        Start-Sleep -Milliseconds 250
    }
}

function Install([int]$Expected) {
    $process = Start-Program $Installer @('/S')
    if (-not $process.WaitForExit(180000)) { throw 'The installer did not end.' }
    if ($process.ExitCode -ne $Expected) { throw "The installer ended with $($process.ExitCode), not $Expected." }
}

function Assert-Installed {
    foreach ($name in $programs.Keys) {
        $path = Join-Path $app $name
        if (-not (Test-Path -LiteralPath $path)) { throw "$name is not installed." }
        $source = Join-Path $Built $programs[$name]
        if (-not [string]::Equals((Read-WithoutPackageKind $path), (Read-WithoutPackageKind $source))) {
            throw "The installed $name is not the built one."
        }
    }
}

function Get-Core {
    Get-Process -Name powertamer -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $core }
}

function Test-CoreAnswers {
    & $client status *> $null
    $LASTEXITCODE -eq 0
}

# Stands in for a pwrtmr command that runs for a chosen number of seconds, then ends with code 7.
$standIn = Join-Path $work 'stand-in.exe'
$code = 'public static class P { public static int Main(string[] a) { System.Threading.Thread.Sleep(int.Parse(a[0]) * 1000); return 7; } }'
powershell.exe -NoProfile -Command "Add-Type -OutputType ConsoleApplication -OutputAssembly '$standIn' -TypeDefinition '$code'"
if ($LASTEXITCODE -ne 0) { throw 'Could not build the stand-in for pwrtmr.' }

Write-Host '1. A new install holds the three programs, and pwrtmr finds the core beside its folder.'
$product = 'HKCU:\Software\powertamer\PowerTamer'
Remove-ItemProperty -LiteralPath $product -Name 'Installer Language' -ErrorAction SilentlyContinue
Install 0
Assert-Installed
# A silent install shows no page, so only the hook of installer-hooks.nsh saves its language, by number.
$saved = Get-ItemProperty -LiteralPath $product -ErrorAction SilentlyContinue
if ($saved.'Installer Language' -notmatch '^\d+$') { throw 'The language of the install is not saved for the uninstaller.' }
$version = (& $client --version | Out-String).TrimEnd()
if ($LASTEXITCODE -ne 0 -or -not $version.StartsWith('pwrtmr ')) { throw "Unexpected version: $version" }
$answer = (& $client quit | Out-String).TrimEnd()
if ($LASTEXITCODE -ne 0 -or $answer -cne 'status=not_running') { throw "Unexpected answer to quit: $answer" }

Write-Host '2. An install waits for a short command to end by itself.'
$running = Start-Program $core
Wait-Until 'the installed core answers' { Test-CoreAnswers }
Copy-Item -LiteralPath $standIn -Destination $client -Force
$short = Start-Program $client @('4')
Install 0
if (-not $short.HasExited -or $short.ExitCode -ne 7) { throw 'The installer did not wait for the short command.' }
# The installer stops the core just before it waits for pwrtmr.
if (-not $running.HasExited -or ($short.ExitTime - $running.ExitTime).TotalSeconds -lt 1) {
    throw 'The short command ended before the installer waited for it.'
}
Assert-Installed

Write-Host '3. An install ends a long command of the installed pwrtmr, and no other pwrtmr.'
Copy-Item -LiteralPath $standIn -Destination $client -Force
$elsewhere = Join-Path $work 'pwrtmr.exe'
Copy-Item -LiteralPath $standIn -Destination $elsewhere
$other = Start-Program $elsewhere @('600')
$long = Start-Program $client @('600')
Install 0
if (-not $long.HasExited -or $long.ExitCode -ne 1) { throw 'The installer did not end the long command.' }
if ($other.HasExited) { throw 'The installer ended a pwrtmr of another folder.' }
Assert-Installed

Write-Host '4. An install leaves the installed pwrtmr of another Windows session running, and refuses.'
Copy-Item -LiteralPath $standIn -Destination $client -Force
$before = Get-Sha256 $client
$session = (Get-Process -Id $PID).SessionId
if ($session -eq 0) { throw 'This step needs a runner outside session 0, where services run.' }
$task = 'PowerTamer installer test'
$null = Register-ScheduledTask -TaskName $task `
    -Action (New-ScheduledTaskAction -Execute $client -Argument '600') `
    -Principal (New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest)
Start-ScheduledTask -TaskName $task
Wait-Until 'the command runs in session 0' {
    $script:service = Get-Process -Name pwrtmr -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $client -and $_.SessionId -eq 0 }
    $service
}
$null = $service.Handle
$mine = Start-Program $client @('600')
Install 2
if (-not $mine.HasExited -or $mine.ExitCode -ne 1) { throw 'The installer did not end the command of its own session.' }
if ($service.HasExited) { throw 'The installer ended a pwrtmr of another session.' }
if ((Get-Sha256 $client) -cne $before) { throw 'The refused install replaced pwrtmr.' }
$service.Kill()
$service.WaitForExit()
Unregister-ScheduledTask -TaskName $task -Confirm:$false
Install 0
Assert-Installed

Write-Host '5. An install that cannot replace pwrtmr changes nothing and leaves PowerTamer running.'
# An extra byte at the end marks each installed program, which ignores it.
$installed = $programs.Keys | ForEach-Object { Join-Path $app $_ }
foreach ($path in $installed) {
    $marked = [IO.File]::Open($path, 'Append')
    $marked.WriteByte(0)
    $marked.Close()
}
$before = ($installed | ForEach-Object { Get-Sha256 $_ }) -join ','
$first = Start-Program $core
Wait-Until 'the installed core answers' { Test-CoreAnswers }
$held = [IO.File]::Open($client, 'Open', 'Read', 'Read')
try {
    Install 2
} finally {
    $held.Close()
}
$after = ($installed | ForEach-Object { Get-Sha256 $_ }) -join ','
if ($after -cne $before) { throw 'The refused install replaced a program.' }
if (-not $first.HasExited) { throw 'The first core still runs.' }
Wait-Until 'PowerTamer runs again' { (Get-Core) -and (Test-CoreAnswers) }

Write-Host '6. An install stops the running core and replaces everything.'
Install 0
if (Get-Core) { throw 'The core still runs.' }
Assert-Installed

Write-Host '7. An install that meets a file in use during the copy fails, and the next one repairs it.'
foreach ($path in $installed) {
    $marked = [IO.File]::Open($path, 'Append')
    $marked.WriteByte(0)
    $marked.Close()
}
$window = Join-Path $app 'powertamer-ui.exe'
$before = Get-Sha256 $window
# With no core to stop, the installer does not look at this file before the copy.
$held = [IO.File]::Open($core, 'Open', 'Read', 'Read')
try {
    Install 2
} finally {
    $held.Close()
}
# The window is copied first, so a new one shows that the copy had started.
if ((Get-Sha256 $window) -ceq $before) { throw 'The install failed before the copy.' }
Install 0
Assert-Installed

Write-Host '8. The uninstaller ends a long command and removes the three programs.'
Copy-Item -LiteralPath $standIn -Destination $client -Force
$long = Start-Program $client @('600')
$null = Start-Program (Join-Path $app 'uninstall.exe') @('/S')
# The uninstaller continues from a copy, so its first process ends at once.
Wait-Until 'the programs are removed' {
    -not (Test-Path -LiteralPath (Join-Path $app 'uninstall.exe')) -and
    -not (Test-Path -LiteralPath (Join-Path $app 'cli')) -and
    -not (Test-Path -LiteralPath $core) -and
    -not (Test-Path -LiteralPath (Join-Path $app 'powertamer-ui.exe'))
}
if (-not $long.HasExited -or $long.ExitCode -ne 1) { throw 'The uninstaller did not end the long command.' }
if ($other.HasExited) { throw 'The uninstaller ended a pwrtmr of another folder.' }

$other.Kill()
Write-Host 'The installer passed.'
