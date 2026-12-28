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
.PARAMETER OutsideJob
  Set by the script itself, when it has left the job of the runner.
#>
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Built,
    [switch]$OutsideJob
)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'PowerTamer'
if ($env:GITHUB_ACTIONS -cne 'true') { throw 'This script replaces the installed PowerTamer. It only runs in GitHub Actions.' }
if (Test-Path -LiteralPath $app) { throw "$app already exists." }

$Installer = (Resolve-Path -LiteralPath $Installer).Path
$Built = (Resolve-Path -LiteralPath $Built).Path

# The runner keeps its programs in a job that does not let a core outlive it, so pwrtmr would rightly
# refuse to start one there. Task Scheduler does the same. A program that WMI starts is in no such job, as
# on a user's PC, but it has neither this output nor these variables.
if (-not $OutsideJob) {
    $script = Join-Path $env:RUNNER_TEMP 'test-installer.cmd'
    $output = Join-Path $env:RUNNER_TEMP 'test-installer.log'
    $code = Join-Path $env:RUNNER_TEMP 'test-installer.code'
    Set-Content -LiteralPath $script -Value '@echo off',
        "set GITHUB_ACTIONS=$env:GITHUB_ACTIONS",
        "set RUNNER_TEMP=$env:RUNNER_TEMP",
        "`"$((Get-Process -Id $PID).Path)`" -NoProfile -File `"$PSCommandPath`" -Installer `"$Installer`" -Built `"$Built`" -OutsideJob > `"$output`" 2>&1",
        ">`"$code`" echo %errorlevel%"
    Remove-Item -LiteralPath $output, $code -ErrorAction SilentlyContinue
    $started = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "cmd.exe /d /c `"$script`"" }
    if ($started.ReturnValue -ne 0) { throw "WMI could not start the test: $($started.ReturnValue)" }
    $shown = 0
    do {
        Start-Sleep -Seconds 1
        $runs = Get-Process -Id $started.ProcessId -ErrorAction SilentlyContinue
        $ended = Get-Content -LiteralPath $code -ErrorAction SilentlyContinue
        $lines = @(Get-Content -LiteralPath $output -ErrorAction SilentlyContinue)
        # The last line may not be complete yet.
        $count = if ($runs) { $lines.Count - 1 } else { $lines.Count }
        if ($count -gt $shown) {
            $lines[$shown..($count - 1)] | Out-Host
            $shown = $count
        }
    } while ($runs)
    if (-not $ended) { throw 'The test ended without a result.' }
    exit [int]$ended
}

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

function Install([int]$Expected, [string]$Mode = '/S') {
    $log = Join-Path $app 'logs\installer.log'
    $old = @(Get-Content -LiteralPath $log -ErrorAction SilentlyContinue).Count
    $process = Start-Program $Installer @($Mode)
    if (-not $process.WaitForExit(180000)) { throw 'The installer did not end.' }
    if ($process.ExitCode -ne $Expected) {
        $new = @(Get-Content -LiteralPath $log -ErrorAction SilentlyContinue | Select-Object -Skip $old)
        throw "The installer ended with $($process.ExitCode), not $Expected, and logged: $($new -join ' | ')"
    }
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
    # While no core answers, pwrtmr succeeds too, but adds source=saved.
    (& $client status 2>$null | Out-String).Trim() -cmatch '^status=ok running=true( commit=[0-9a-f]{40})?$'
}

function Set-Marks {
    # An extra byte at the end marks each installed program, which ignores it.
    foreach ($name in $programs.Keys) {
        $marked = [IO.File]::Open((Join-Path $app $name), 'Append')
        $marked.WriteByte(0)
        $marked.Close()
    }
}

function Get-Marks { ($programs.Keys | ForEach-Object { Get-Sha256 (Join-Path $app $_) }) -join ',' }

function Start-Core {
    $process = Start-Program $core @('--background')
    Wait-Until 'the installed core answers' { Test-CoreAnswers }
    $process
}

# The installer starts a core it stopped again, so a new one must answer.
function Assert-Restarted($Previous) {
    if (-not $Previous.HasExited) { throw 'The previous core still runs.' }
    Wait-Until 'PowerTamer runs again' { (Get-Core) -and (Test-CoreAnswers) }
}

function Stop-Core {
    & $client quit | Out-Host
    Wait-Until 'the core has ended' { -not (Get-Core) }
}

# Puts the built pwrtmr back in place of the stand-in, and gives back the calls that this one got.
function Restore-Client {
    Wait-Until 'the stand-in has ended' {
        -not (Get-Process -Name pwrtmr -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $client })
    }
    Get-Calls
    Copy-Item -LiteralPath (Join-Path $Built 'pwrtmr.exe') -Destination $client -Force
}

# Runs one command of the installed pwrtmr, and compares its exit code and its first line.
function Assert-Answer([string[]]$Arguments, [int]$Code, [string]$Line) {
    $answer = @(& $client @Arguments)
    if ($LASTEXITCODE -ne $Code -or $answer[0] -cnotlike $Line) {
        throw "pwrtmr $Arguments answered $LASTEXITCODE, not ${Code}: $($answer -join ' | ')"
    }
    $answer
}

function Get-Log { @(Get-Content -LiteralPath (Join-Path $app 'logs\installer.log')) }

function Assert-Log([string]$Expected) {
    $line = Get-Log | Where-Object { $_ -clike '*core stopped by*' } | Select-Object -Last 1
    if ($line -cnotlike "*core stopped by: $Expected (*") { throw "Unexpected end of the core: $line" }
}

function Assert-Refused([string]$Reason) {
    $line = @(Get-Log | Where-Object { $_ -notlike '*core started again*' })[-1]
    if ($line -cnotlike "*Z refused: $Reason") { throw "Not the expected refusal: $line" }
}

function Assert-RefusedFile([string]$File, [int]$ErrorCode, [string]$Holder = '') {
    $line = @(Get-Log | Where-Object { $_ -notlike '*core started again*' })[-1]
    if ($line -cnotlike "*Z refused: before copy: $File is in use (error $ErrorCode*") {
        throw "Not the expected file-in-use refusal for ${File}: $line"
    }
    if ($Holder) {
        if ($line -cnotmatch ', held by: ([^)]+)\)$') {
            throw "Expected holding program name for ${File}: $line"
        }
        $holders = $Matches[1]
        if ($holders.Contains('\') -or $holders.Contains(':') -or $holders -cnotlike "*$Holder*") {
            throw "Unexpected holder list '$holders' for ${File}: $line"
        }
    }
}

$myExe = [IO.Path]::GetFileName((Get-Process -Id $PID).Path)

# Puts the stand-in in place of pwrtmr, with the answers it gives, one for each call. For the answer
# "real", it calls a true pwrtmr beside the core, where pwrtmr also works.
function Set-Answers([string[]]$Answers) {
    $folder = Split-Path $client
    Copy-Item -LiteralPath (Join-Path $Built 'pwrtmr.exe') -Destination $app -Force
    Copy-Item -LiteralPath $standIn -Destination $client -Force
    Remove-Item -LiteralPath (Join-Path $folder 'stand-in.log') -ErrorAction SilentlyContinue
    Set-Content -LiteralPath (Join-Path $folder 'stand-in.txt') -Value $Answers
}

# Gives back the calls that pwrtmr got, and removes what the stand-in left.
function Get-Calls {
    $folder = Split-Path $client
    Get-Content -LiteralPath (Join-Path $folder 'stand-in.log') -ErrorAction SilentlyContinue
    Remove-Item -Path (Join-Path $folder 'stand-in.*'), (Join-Path $app 'pwrtmr.exe')
}

# Runs a program of the install folder as a service would, in session 0.
$task = 'PowerTamer installer test'
if ((Get-Process -Id $PID).SessionId -eq 0) { throw 'This test needs a runner outside session 0, where services run.' }
function Start-Elsewhere([string]$Path) {
    $name = [IO.Path]::GetFileNameWithoutExtension($Path)
    $null = Register-ScheduledTask -TaskName $task -Force `
        -Action (New-ScheduledTaskAction -Execute $Path -Argument '600') `
        -Principal (New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest)
    Start-ScheduledTask -TaskName $task
    $find = {
        Get-Process -Name $name -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -eq $Path -and $_.SessionId -eq 0 }
    }
    Wait-Until 'the program runs in session 0' { & $find }
    $process = & $find
    # The installer has the same rights as this script. Without access to the program, it would leave it
    # running whatever its session, and the step would prove nothing.
    if ($null -eq $process.Handle) { throw 'This test needs the right to end a program of session 0.' }
    $process
}

function Stop-Elsewhere($Process) {
    $Process.Kill()
    $Process.WaitForExit()
    Unregister-ScheduledTask -TaskName $task -Confirm:$false
}

# The uninstaller continues from a copy, so its first process ends at once.
function Uninstall {
    $null = Start-Program (Join-Path $app 'uninstall.exe') @('/S')
    Wait-Until 'the programs are removed' {
        -not (Test-Path -LiteralPath (Join-Path $app 'uninstall.exe')) -and
        -not ($programs.Keys | Where-Object { Test-Path -LiteralPath (Join-Path $app $_) })
    }
    # It holds the lock until it is done, and an installer that starts before that refuses.
    Wait-Until 'the uninstaller is done' {
        try {
            [IO.File]::Open((Join-Path $app 'updates\update.lock'), 'Open', 'ReadWrite', 'None').Close()
            $true
        } catch [IO.IOException] {
            $false
        }
    }
}

$standIn = Join-Path $work 'stand-in.exe'
$compiler = Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $compiler /nologo "/out:$standIn" (Join-Path $PSScriptRoot 'test-installer-stand-in.cs')
if ($LASTEXITCODE -ne 0) { throw 'Could not build the stand-in for the programs.' }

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

# With no core, pwrtmr reads the saved settings and does not run an action. Then it starts one. A
# running core can raise the revision by itself, so any number is right.
$ok = 'status=ok section=general revision='
$null = Assert-Answer 'get', 'general', 'theme' 0 "${ok}1 source=saved"
$null = Assert-Answer 'action', 'general.set_theme', 'theme=dark' 10 'status=refused reason=requires_core'
$null = Assert-Answer 'start' 0 "status=started core_version=$(($version -split ' ')[1])"
$null = Assert-Answer 'start' 0 'status=already_running'
if (@(Get-Core).Count -ne 1) { throw 'Expected exactly one core.' }
$null = Assert-Answer 'action', 'general.set_theme', 'theme=dark' 0 "${ok}*"
$answer = Assert-Answer 'get', 'general', 'theme' 0 "${ok}*"
if ($answer[1] -cne 'field=theme value=dark') { throw "The setting did not change: $($answer[1])" }
$null = Assert-Answer 'action', 'general.set_theme', 'theme=blue' 11 'status=rejected reason=out_of_bounds field=theme*'
$null = Assert-Answer 'action', 'general.set_theme', 'theme=system', '--expect-revision', '0' 5 `
    'status=refused reason=revision_conflict*'
$null = Assert-Answer 'action', 'general.set_theme', 'theme=system' 0 "${ok}*"
Stop-Core

Write-Host '2. An install waits for a short command to end by itself.'
$running = Start-Core
Set-Answers 'real'
$short = Start-Program $client @('4')
Install 0
$null = Get-Calls
if (-not $short.HasExited -or $short.ExitCode -ne 7) { throw 'The installer did not wait for the short command.' }
# The installer stops the core just before it waits for pwrtmr.
if (-not $running.HasExited -or ($short.ExitTime - $running.ExitTime).TotalSeconds -lt 1) {
    throw 'The short command ended before the installer waited for it.'
}
Assert-Installed
Assert-Restarted $running
Assert-Log 'clean quit'
Stop-Core

Write-Host '3. An install ends a long command of the installed pwrtmr, and no other pwrtmr.'
Set-Answers 'real'
$elsewhere = Join-Path $work 'pwrtmr.exe'
Copy-Item -LiteralPath $standIn -Destination $elsewhere
$other = Start-Program $elsewhere @('600')
$long = Start-Program $client @('600')
Install 0
$null = Get-Calls
if (-not $long.HasExited -or $long.ExitCode -ne 1) { throw 'The installer did not end the long command.' }
if ($other.HasExited) { throw 'The installer ended a pwrtmr of another folder.' }
if (Get-Core) { throw 'The installer started a core that did not run before.' }
Assert-Installed

Write-Host '4. An install leaves the installed pwrtmr of another Windows session running, and refuses.'
Set-Answers 'real'
$before = Get-Marks
$service = Start-Elsewhere $client
$mine = Start-Program $client @('600')
Install 2
$null = Get-Calls
if (-not $mine.HasExited -or $mine.ExitCode -ne 1) { throw 'The installer did not end the command of its own session.' }
Assert-Refused 'before copy: cli\pwrtmr.exe is in use (error 32*'
if ($service.HasExited) { throw 'The installer ended a pwrtmr of another session.' }
if ((Get-Marks) -cne $before) { throw 'The refused install replaced a program.' }
Stop-Elsewhere $service
Install 0
Assert-Installed

Write-Host '5. An install that cannot replace pwrtmr changes nothing and leaves PowerTamer running.'
Set-Marks
$before = Get-Marks
$first = Start-Core
$held = [IO.File]::Open($client, 'Open', 'Read', 'Read')
try {
    Install 2
} finally {
    $held.Close()
}
Assert-RefusedFile 'cli\pwrtmr.exe' 32 $myExe
if ((Get-Marks) -cne $before) { throw 'The refused install replaced a program.' }
Assert-Restarted $first
$first = Get-Core

Write-Host '6. An install that cannot replace the core changes nothing either.'
$held = [IO.File]::Open($core, 'Open', 'Read', 'Read')
try {
    Install 2
} finally {
    $held.Close()
}
Assert-RefusedFile 'powertamer.exe' 32 $myExe
if ((Get-Marks) -cne $before) { throw 'The refused install replaced a program.' }
Assert-Restarted $first
$first = Get-Core

Write-Host '6b. An install waits for powertamer-ui.exe, succeeds when released in time, and refuses otherwise.'
$window = Join-Path $app 'powertamer-ui.exe'
$ready = Join-Path $work 'ui-held.ready'
$released = Join-Path $work 'ui-held.released'
Remove-Item -LiteralPath $ready, $released -ErrorAction SilentlyContinue
$windowEsc = $window.Replace("'", "''")
$coreEsc = $core.Replace("'", "''")
$readyEsc = $ready.Replace("'", "''")
$releasedEsc = $released.Replace("'", "''")
$holderCmd = "`$h = [IO.File]::Open('$windowEsc', 'Open', 'Read', 'Read'); " +
    "try { " +
    "[IO.File]::WriteAllText('$readyEsc', 'held'); " +
    "`$deadline = [DateTime]::UtcNow.AddSeconds(20); " +
    "while (Get-Process -Name powertamer -ErrorAction SilentlyContinue | Where-Object { `$_.Path -eq '$coreEsc' }) { " +
    "if ([DateTime]::UtcNow -gt `$deadline) { throw 'Core did not exit within 20 s.' } " +
    "Start-Sleep -Milliseconds 100 } " +
    "Start-Sleep -Seconds 2; " +
    "[IO.File]::WriteAllText('$releasedEsc', [DateTime]::UtcNow.ToString('o')) " +
    "} finally { `$h.Close() }"
$holder = Start-Program (Get-Process -Id $PID).Path @('-NoProfile', '-Command', $holderCmd)
Wait-Until 'the test process holds powertamer-ui.exe' { Test-Path -LiteralPath $ready }
Install 0
$installDone = [DateTime]::UtcNow
Wait-Until 'the short UI holder has ended' { $holder.HasExited }
if ($holder.ExitCode -ne 0) { throw "The short UI holder ended with $($holder.ExitCode)." }
if (-not (Test-Path -LiteralPath $released)) { throw 'The installer finished before powertamer-ui.exe was released.' }
$releasedAt = [DateTime]::Parse((Get-Content -LiteralPath $released -Raw).Trim(), [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::RoundtripKind)
if ($installDone -lt $releasedAt) {
    throw "The installer finished ($($installDone.ToString('o'))) before powertamer-ui.exe was released ($($releasedAt.ToString('o')))."
}
Assert-Installed
Assert-Restarted $first
Stop-Core
Set-Marks
$before = Get-Marks
$first = Start-Core
$held = [IO.File]::Open($window, 'Open', 'Read', 'Read')
try {
    Install 2
} finally {
    $held.Close()
}
Assert-RefusedFile 'powertamer-ui.exe' 32 $myExe
if ((Get-Marks) -cne $before) { throw 'The refused install replaced a program.' }
Assert-Restarted $first
$first = Get-Core

Write-Host '7. An install that fails during the copy starts PowerTamer again, and the next one repairs it.'
# Remove powertamer-ui.exe so PtPrepare passes, then deny adding files (WD) to the install folder so
# Tauri fails while copying it without blocking existing files or logs\, updates\ and cli\.
Remove-Item -LiteralPath $window -Force
icacls $app /deny '*S-1-1-0:(WD)' | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Could not block creating files in the install folder.' }
try {
    Install 2
} finally {
    icacls $app /remove:d '*S-1-1-0' | Out-Null
}
$last = (Get-Log)[-3..-1]
if ($last[0] -cnotlike '*core stopped by: clean quit (*' -or
    $last[1] -cnotlike '*failed after checks (no file changed; stage uncertain; post-failure probe: powertamer-ui.exe (error 5))' -or
    $last[2] -cnotlike '*core started again (result 0)') {
    throw "The install did not fail after checks as expected: $($last -join ' | ')"
}
Assert-Restarted $first
$first = Get-Core
# A read-only file does not count as one in use.
Set-ItemProperty -LiteralPath $core -Name IsReadOnly -Value $true
Install 0
Assert-Installed
Assert-Restarted $first
Stop-Core

Write-Host '8. An install refuses before it stops anything while an update holds the lock.'
Set-Answers 'real'
$before = Get-Marks
$lock = [IO.File]::Open((Join-Path $app 'updates\update.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
try {
    Install 2
} finally {
    $lock.Close()
}
Assert-Refused 'an update or another installer holds update.lock'
if ((Get-Marks) -cne $before) { throw 'The refused install replaced a program.' }
if (Test-Path -LiteralPath (Join-Path (Split-Path $client) 'stand-in.log')) { throw 'The installer called pwrtmr first.' }

Write-Host '9. An install refuses before it stops anything while PowerTamer runs in another session.'
Install 0
$null = Get-Calls
Copy-Item -LiteralPath $standIn -Destination $window -Force
$service = Start-Elsewhere $window
$first = Start-Core
Install 2
Assert-Refused 'PowerTamer runs in another session'
if ($service.HasExited) { throw 'The installer ended a program of another session.' }
if ($first.HasExited) { throw 'The refused install stopped the core.' }
Stop-Elsewhere $service

Write-Host '10. When the stop is not clean, the installer asks for a plain quit.'
Set-Answers '5 status=refused reason=restoration_not_clean restoration=incomplete', 'real'
Install 0
$calls = @(Get-Calls)
if ($calls.Count -ne 2 -or $calls[0] -cne '--kv quit --installer-stop --require-clean --timeout 30' -or
    ($calls[1] -replace ' +', ' ') -cne '--kv quit --installer-stop --timeout 30') {
    throw "Unexpected calls: $($calls -join ' | ')"
}
Assert-Installed
Assert-Restarted $first
Assert-Log 'plain quit'

Write-Host '11. Any other refusal of the core stops the install, and the core stays.'
$first = Get-Core
Set-Answers '5 status=refused reason=update_in_progress'
Install 2
Assert-Refused 'status=refused reason=update_in_progress'
if (@(Get-Calls).Count -ne 1) { throw 'The installer asked again.' }
if ($first.HasExited) { throw 'The refused install stopped the core.' }

Write-Host '12. When pwrtmr is missing or gives no useful answer, the installer closes the window of the core.'
foreach ($answer in '1 status=error reason=os_error', '12 status=timeout reason=timeout',
    '12 status=timeout stage=connecting', '') {
    if ($answer) { Set-Answers $answer } else { Remove-Item -LiteralPath (Split-Path $client) -Recurse }
    Install 0
    if ($answer) { $null = Get-Calls }
    Assert-Installed
    Assert-Restarted $first
    Assert-Log 'WM_CLOSE'
    $first = Get-Core
}
Stop-Core
# The same for a core that is starting and gets its window later.
Copy-Item -LiteralPath $standIn -Destination $core -Force
$late = Start-Program $core @('late')
Start-Sleep -Seconds 2
Set-Answers '1 status=error reason=os_error'
Install 0
$null = Get-Calls
if (-not $late.HasExited -or $late.ExitCode -ne 0) { throw 'The installer did not let the starting core close.' }
Assert-Installed
Assert-Restarted $late
Assert-Log 'WM_CLOSE'
Stop-Core
# A core that runs from another folder is still the core of this session (ADR 0035 section 5).
$otherCore = Join-Path $work 'powertamer.exe'
Copy-Item -LiteralPath $standIn -Destination $otherCore
$late = Start-Program $otherCore @('late')
Start-Sleep -Seconds 2
Set-Answers '13 status=unsupported reason=peer_check_failed'
Install 0
$null = Get-Calls
if (-not $late.HasExited -or $late.ExitCode -ne 0) { throw 'The installer did not close the core of another folder.' }
Assert-Installed
Assert-Restarted $late
Assert-Log 'WM_CLOSE'
Stop-Core

Write-Host '13. A core that is stuck is ended last, and the new one runs.'
# The last one has no window yet.
foreach ($case in @('core', 'restoring'), @('core', 'connecting'), @('hidden', 'connecting')) {
    Copy-Item -LiteralPath $standIn -Destination $core -Force
    $stuck = Start-Program $core @($case[0])
    Start-Sleep -Seconds 2
    Set-Answers "12 status=timeout stage=$($case[1])"
    Install 0
    $null = Get-Calls
    if (-not $stuck.HasExited -or $stuck.ExitCode -ne 1) { throw 'The installer did not end the stuck core.' }
    Assert-Installed
    Assert-Restarted $stuck
    Assert-Log 'forced end'
    Stop-Core
}

Write-Host '14. A program that keeps the lock without a core is ended, and no core is started.'
Copy-Item -LiteralPath $standIn -Destination $window -Force
$left = Start-Program $window @('lock')
Start-Sleep -Seconds 2
Install 0
if (-not $left.HasExited -or $left.ExitCode -ne 1) { throw 'The installer did not end the program that kept the lock.' }
if (Get-Core) { throw 'The installer started a core that did not run before.' }
Assert-Installed
# The same for a powertamer.exe that pwrtmr started to ask its question, and that is stuck.
Copy-Item -LiteralPath $standIn -Destination $core -Force
$left = Start-Program $core @('lock')
Start-Sleep -Seconds 2
Set-Answers '12 status=timeout stage=connecting'
Install 0
$null = Get-Calls
if (-not $left.HasExited -or $left.ExitCode -ne 1) { throw 'The installer did not end the stuck question.' }
if ((Get-Log)[-1] -cnotlike '*no core runs, programs ended: 1 (*') { throw "Not the expected end: $((Get-Log)[-1])" }
if (Get-Core) { throw 'The installer started a core that did not run before.' }
Assert-Installed

Write-Host '15. The uninstaller never ends a core by force, because no other core would come after it.'
Copy-Item -LiteralPath $standIn -Destination $core -Force
$stuck = Start-Program $core @('core')
Start-Sleep -Seconds 2
Set-Answers '12 status=timeout stage=restoring'
$before = Get-Marks
# With the second option it runs in place, so its exit code can be read.
$process = Start-Program (Join-Path $app 'uninstall.exe') @('/S', "_?=$app")
if (-not $process.WaitForExit(120000)) { throw 'The uninstaller did not end.' }
if ($process.ExitCode -ne 2) { throw "The uninstaller ended with $($process.ExitCode), not 2." }
Assert-Refused 'the core did not stop'
if ((Get-Marks) -cne $before) { throw 'The refused uninstall changed a program.' }
$null = Get-Calls
if ($stuck.HasExited) { throw 'The uninstaller ended the core.' }
$stuck.Kill()
$stuck.WaitForExit()
Install 0
Assert-Installed

Write-Host '16. The uninstaller stops the core, ends a long command and a stuck window, and removes the programs.'
Copy-Item -LiteralPath $standIn -Destination $window -Force
$first = Start-Core
Set-Answers 'real'
$long = Start-Program $client @('600')
$left = Start-Program $window @('lock')
Uninstall
$null = Get-Calls
if (-not $first.HasExited -or (Get-Core)) { throw 'The uninstaller left a core running.' }
if (-not $long.HasExited -or $long.ExitCode -ne 1) { throw 'The uninstaller did not end the long command.' }
if (-not $left.HasExited -or $left.ExitCode -ne 1) { throw 'The uninstaller did not end the stuck window.' }
if ($other.HasExited) { throw 'The uninstaller ended a pwrtmr of another folder.' }
$other.Kill()

Write-Host '17. An install with a progress window does the same without a question.'
Install 0
$first = Start-Core
Install 0 '/P'
Assert-Installed
Assert-Restarted $first
Stop-Core

Write-Host '18. Without administrator rights, pwrtmr starts PowerTamer again. When it cannot, the installer does.'
function Start-Basic([string]$Path, [string]$Arguments, [string]$Machine = 'amd64') {
    runas.exe /trustlevel:0x20000 "/machine:$Machine" "`"$Path`" $Arguments" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Could not start $Path without administrator rights ($LASTEXITCODE)." }
}
# Only administrators can read the folders of the runner.
$copy = Join-Path $env:LOCALAPPDATA 'Temp\test-installer-setup.exe'
Copy-Item -LiteralPath $Installer -Destination $copy
Start-Basic $core '--background'
Wait-Until 'the core answers' { Test-CoreAnswers }
# The stand-in gives the two refusals: the first is for a job that a core cannot leave, and the second is
# the answer of an older pwrtmr, which does not know the command.
foreach ($answer in 'real', '5 status=refused reason=job_no_breakaway', '2 status=error reason=unknown_arg') {
    $first = Get-Core
    $lines = @(Get-Log).Count
    Set-Answers 'real', $answer
    $held = [IO.File]::Open($core, 'Open', 'Read', 'Read')
    try {
        Start-Basic $copy '/S' 'x86' # As NSIS makes them.
        Wait-Until 'the installer starts PowerTamer again' { (Get-Log)[-1] -clike '*core started again*' -and @(Get-Log).Count -gt $lines }
    } finally {
        $held.Close()
    }
    $end = @(Get-Log)[-2..-1]
    if ($end[1] -cnotlike '*core started again (result 0)') { throw "Unexpected end: $((Get-Log)[-5..-1] -join ' | ')" }
    $expected = if ($answer -ceq 'real') { '*refused: before copy: powertamer.exe is in use (error 32*' } else { "*pwrtmr did not start the core (result $($answer[0]))" }
    if ($end[0] -cnotlike $expected) { throw "Not the expected way to start the core: $($end[0])" }
    Wait-Until 'PowerTamer runs again' { Get-Core }
    $calls = @(Restore-Client)
    if ($calls.Count -ne 2 -or $calls[1] -cne 'start --no-wait') { throw "Unexpected calls: $($calls -join ' | ')" }
    Assert-Restarted $first
}
Stop-Core

Write-Host '19. With nothing running, the uninstaller also removes the folder of pwrtmr.'
Uninstall
if (Test-Path -LiteralPath (Split-Path $client)) { throw 'The uninstaller left the folder of pwrtmr.' }
Get-Log
Write-Host 'The installer passed.'
