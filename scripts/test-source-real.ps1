# Only the disposable Dev build VM. The installer suite has just removed its installation.
# Run outside the runner job (as in test-installer.ps1), then drop administrator rights.
param([string]$Installer, [string]$Package, [switch]$Standard)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted') {
    throw 'This test requires a GitHub-hosted runner.'
}
$script:Root = Split-Path $PSScriptRoot
$work = 'C:\t\pt-source'
$ps = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$app = Join-Path $env:LOCALAPPDATA 'PowerTamer'
if (Test-Path -LiteralPath "$app\powertamer.exe") { throw 'Unexpected existing installation.' }
if (!$Standard) {
    $null = New-Item -ItemType Directory -Path $work
    # Run the unprivileged test from outside the runner's admin-only checkout.
    foreach ($item in 'install.ps1','install-from-source.cmd','scripts/source-install',
            'scripts/test-source-real.ps1','scripts/test-source-install.ps1','locales/en/install.ftl',
            'locales/fr/install.ftl') {
        $dest = Join-Path $work $item
        $null = New-Item -ItemType Directory -Force -Path (Split-Path $dest)
        Copy-Item -Recurse -LiteralPath (Join-Path $Root $item) -Destination $dest
    }
    Copy-Item -LiteralPath $Installer -Destination "$work\setup.exe"
    Copy-Item -LiteralPath $Package -Destination "$work\package" -Recurse
    $body = @"
@echo off
cd /d $work
set GITHUB_ACTIONS=true
set RUNNER_ENVIRONMENT=github-hosted
"$ps" -NoProfile -ExecutionPolicy RemoteSigned -File "$work\scripts\test-source-real.ps1" -Standard < NUL > "$work\result.log" 2>&1
>"$work\exit.txt" echo %errorlevel%
"@
    Set-Content -LiteralPath "$work\basic.cmd" -Value $body -Encoding ascii
    $command = "$env:SystemRoot\System32\runas.exe /trustlevel:0x20000 /machine:amd64 ""$env:SystemRoot\System32\cmd.exe /d /c $work\basic.cmd"""
    $launch = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{CommandLine=$command; CurrentDirectory=$work}
    if ($launch.ReturnValue -ne 0) { throw "Could not launch test ($($launch.ReturnValue))." }
    $deadline = [DateTime]::UtcNow.AddMinutes(12)
    do {
        Start-Sleep -Seconds 2
        $code = Get-Content -LiteralPath "$work\exit.txt" -ErrorAction SilentlyContinue
    } until ($code -or [DateTime]::UtcNow -ge $deadline)
    Get-Content -LiteralPath "$work\result.log" -ErrorAction SilentlyContinue
    if ($code -ne '0') { throw "Source installation test failed or timed out ($code)." }
    exit 0
}
$principal = New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Expected standard token.' }
if ($PSVersionTable.PSVersion.Major -ne 5) { throw 'Expected Windows PowerShell.' }
Write-Host 'Running stand-in tests...'
& $ps -NoProfile -ExecutionPolicy RemoteSigned -File "$PSScriptRoot\test-source-install.ps1"
if ($LASTEXITCODE -ne 0) { throw 'Source installer stand-ins failed.' }
Write-Host 'Installing initial NSIS package...'
$setup = Start-Process -FilePath "$work\setup.exe" -ArgumentList '/S' -PassThru
$null = $setup.Handle
if (!$setup.WaitForExit(180000) -or $setup.ExitCode -ne 0) { throw 'Initial NSIS install failed.' }
$client = "$app\cli\pwrtmr.exe"
$before = (& $client --version | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $before -notmatch ', (pr|dev)\)$') { throw "Unexpected initial channel: $before" }

foreach ($part in 'terminal','client','build','helper') {
    . "$PSScriptRoot\source-install\$part.ps1"
}
Initialize-SourceInstall 'en'
$package = Join-Path $work 'package'
$manifest = Join-Path $package 'manifest.json'
$digest = (Get-FileHash -LiteralPath $manifest -Algorithm SHA256).Hash.ToLowerInvariant()
$ctx = Get-InstallContext
$ctx.Source = Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json
$ctx.Params = New-InstallParams $ctx $package $digest
Write-Host 'Running Invoke-InstallHelper...'
Invoke-InstallHelper $ctx

function Assert-SourceInstalled {
    $version = (& $client --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $version -notmatch ', local\)$') { throw "Unexpected final channel: $version" }
    foreach ($file in 'powertamer.exe','powertamer-ui.exe','cli\pwrtmr.exe') {
        $expected = (Get-FileHash -LiteralPath (Join-Path $package $file)).Hash
        if ((Get-FileHash -LiteralPath (Join-Path $app $file)).Hash -ne $expected) { throw "Wrong $file" }
    }
    $record = (Get-Content -LiteralPath "$app\updates\state.json" -Encoding UTF8 -Raw | ConvertFrom-Json).last_source_install
    if ($record.outcome -cne 'committed' -or $record.package_digest -cne $digest) { throw 'Wrong commit record.' }
    $reply = (& $client --kv status | Out-String)
    if ($LASTEXITCODE -ne 0 -or $reply -notmatch 'running=true' -or $reply -match 'source=saved') { throw 'No live reply.' }
    Write-Host 'Source installation verified: local channel, three binaries, committed digest and live core.'
}
Assert-SourceInstalled
