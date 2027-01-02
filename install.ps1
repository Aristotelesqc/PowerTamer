<#
.SYNOPSIS
  Installs PowerTamer from a merged source commit over an existing installation (ADR 0044, 0046).
.DESCRIPTION
  Runs checks, asks for one bound approval, builds via pt-build, and hands replacement to a
  detached helper using the clean stop path. Pure ASCII for Windows PowerShell 5.1.
#>
param(
    [switch]$FromSource,
    [string]$Commit = '',
    [string]$Language = '',
    [switch]$Approve,
    [string]$ExpectedCommit = '',
    [string]$ExpectedSourceDigest = '',
    [string]$ExpectedRecipeDigest = '',
    [string]$ExpectedInstalledVersion = '',
    [string]$ExpectedInstalledCommit = '',
    [switch]$Helper,
    [string]$StateFile = '',
    [string]$LogFile = ''
)

$ErrorActionPreference = 'Stop'

# Signal install-from-source.cmd that PowerShell started executing install.ps1.
if (-not [string]::IsNullOrWhiteSpace($env:PT_INSTALL_MARKER)) {
    try {
        [IO.File]::WriteAllText($env:PT_INSTALL_MARKER, 'started')
    } catch {}
}

$sourceInstallDir = Join-Path $PSScriptRoot 'scripts\source-install'
foreach ($part in 'terminal', 'client', 'build', 'helper') {
    . (Join-Path $sourceInstallDir "$part.ps1")
}

try {
    Initialize-SourceInstall -Language $Language -LogPath $LogFile -RootPath $PSScriptRoot
} catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 2
}

if ($Helper) {
    if ([string]::IsNullOrWhiteSpace($StateFile) -or -not [IO.File]::Exists($StateFile)) {
        Write-InstallLine 'helper-missing-state' -Color Red
        exit 1
    }
    $exitCode = 1
    $resultPath = "$StateFile.result"
    try {
        $payload = Get-Content -LiteralPath $StateFile -Raw -Encoding UTF8 | ConvertFrom-Json
        $ctx = [pscustomobject]@{
            InstallDir = [string]$payload.InstallDir
            CoreExe = [string]$payload.CoreExe
            ClientExe = [string]$payload.ClientExe
            InstalledVersion = [string]$payload.InstalledVersion
            InstalledLabel = [string]$payload.InstalledLabel
            InstalledChannel = [string]$payload.InstalledChannel
            InstalledCommit = [string]$payload.InstalledCommit
            Identity = [string]$payload.Identity
            Source = $payload.Source
            Params = [ordered]@{
                package_path = [string]$payload.Params.package_path
                expected_commit = [string]$payload.Params.expected_commit
                expected_source_digest = [string]$payload.Params.expected_source_digest
                expected_package_digest = [string]$payload.Params.expected_package_digest
                expected_installed_version = [string]$payload.Params.expected_installed_version
                expected_installed_commit = [string]$payload.Params.expected_installed_commit
            }
        }
        Invoke-InstallHelper -Ctx $ctx
        $exitCode = 0
    } catch {
        $errText = $_.Exception.Message
        if ($errText -eq 'concurrent_install') {
            $exitCode = 6
        } else {
            $exitCode = 1
        }
    } finally {
        try {
            $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
            [IO.File]::WriteAllText($resultPath, [string]$exitCode, $utf8NoBom)
        } catch {}
    }
    exit $exitCode
}

if (-not $FromSource) {
    Write-InstallLine 'no-signed-releases' -Color Yellow
    exit 1
}

# 1. Refuse administrator rights.
if (Test-IsAdministrator) {
    Write-InstallLine 'admin-refused' -Color Red
    exit 1
}

# 2. Fail-closed AppData virtualization probe (no skip switch, ADR 0046 s1).
$virt = Test-AppDataVirtualization
if (-not $virt.Ok) {
    if ($virt.Status -eq 'virtualized') {
        Write-InstallLine 'appdata-virtualized' @{ detail = $virt.Detail } -Color Red
    } else {
        Write-InstallLine 'appdata-indeterminate' @{ detail = $virt.Detail } -Color Red
    }
    exit 4
}

# 3. Checkout must be outside AppData, and execution policy must allow the helper.
if (-not (Test-CheckoutOutsideAppData -CheckoutRoot $PSScriptRoot)) {
    Write-InstallLine 'checkout-in-appdata' -Color Red
    exit 1
}
$policyCheck = Test-ExecutionPolicyAllowsHelper
if (-not $policyCheck.Ok) {
    Write-InstallLine 'policy-refused' @{ policy = $policyCheck.Policy } -Color Red
    exit 1
}

# 4. Require an existing installation (first install is slice 7).
$installDir = Get-InstalledLocation
if ([string]::IsNullOrWhiteSpace($installDir)) {
    Write-InstallLine 'first-install-pending' -Color Yellow
    exit 1
}

# 5. Read installed identity and ask installed core for readiness pre-check.
try {
    $ctx = Get-InstallContext -InstallDir $installDir
} catch {
    if ($_.Exception.Message -eq 'not_installed') {
        Write-InstallLine 'first-install-pending' -Color Yellow
    } else {
        Write-InstallLine 'identity-failed' -Color Red
    }
    exit 1
}
$ready = Test-PrecheckReadiness -Precheck $ctx.Precheck
if (-not $ready.Ok) {
    switch ($ready.Code) {
        'older_build' { Write-InstallLine 'older-build-install-ordinary' -Color Red }
        'dev_mode_off' { Write-InstallLine 'dev-mode-off' -Color Red }
        'foreign_core' { Write-InstallLine 'foreign-core-running' @{ folder = $ready.Folder } -Color Red }
        'other_session' { Write-InstallLine 'other-session-active' -Color Red }
        'job_no_breakaway' { Write-InstallLine 'job-no-breakaway' -Color Red }
        default { Write-InstallLine 'precheck-failed' @{ reason = $ready.Reason } -Color Red }
    }
    exit 1
}

# 6. Check all prerequisites at once (install none).
$missing = Find-MissingPrerequisites -RepoRoot $PSScriptRoot
if ($missing.Count -gt 0) {
    $list = Format-MissingPrerequisites -Missing $missing -RepoRoot $PSScriptRoot
    Write-InstallLine 'missing-prereqs' @{ tools = $list } -Color Red
    exit 1
}

# 7. Validate approval flags when -Approve is given.
$prepareTarget = $Commit
if ($Approve) {
    if ([string]::IsNullOrWhiteSpace($ExpectedCommit) -or
        [string]::IsNullOrWhiteSpace($ExpectedSourceDigest) -or
        [string]::IsNullOrWhiteSpace($ExpectedRecipeDigest) -or
        [string]::IsNullOrWhiteSpace($ExpectedInstalledVersion) -or
        [string]::IsNullOrWhiteSpace($ExpectedInstalledCommit)) {
        Write-InstallLine 'approval-missing-expected' -Color Red
        exit 2
    }
    if (-not (Test-IsFullSha40 $ExpectedCommit)) {
        Write-InstallLine 'invalid-commit-arg' @{ value = $ExpectedCommit } -Color Red
        exit 2
    }
    # When approved, always seal that exact commit; never look for a newer dev commit.
    $prepareTarget = $ExpectedCommit.ToLowerInvariant()
}

# 8. Build pt-build from this checkout and seal the target commit.
Write-InstallLine 'building-pt-build'
$buildTool = Build-PtBuild -RepoRoot $PSScriptRoot
if (-not $buildTool.Ok) {
    switch ($buildTool.Code) {
        'blocked' { Write-InstallLine 'pt-build-blocked' -Color Red; exit 5 }
        'missing_exe' { Write-InstallLine 'pt-build-missing' -Color Red; exit 1 }
        default { Write-InstallLine 'pt-build-build-failed' @{ code = $buildTool.ExitCode } -Color Red; exit 1 }
    }
}

Write-InstallLine 'preparing-commit'
$prep = Invoke-PtBuildPrepare -PtBuildExe $buildTool.ExePath -RepoRoot $PSScriptRoot `
    -CommitSpec $prepareTarget -InstalledCommit $ctx.InstalledCommit
if (-not $prep.Ok) {
    switch ($prep.Code) {
        'invalid_commit' { Write-InstallLine 'invalid-commit-arg' @{ value = $prep.Detail } -Color Red; exit 2 }
        'appdata' { Write-InstallLine 'pt-build-appdata' @{ detail = $prep.Detail } -Color Red; exit 4 }
        'blocked' { Write-InstallLine 'pt-build-blocked' -Color Red; exit 5 }
        default { Write-InstallLine 'pt-build-failed' @{ code = $prep.ExitCode; detail = $prep.Detail } -Color Red; exit 1 }
    }
}
$prepared = $prep.Data

# 9. Single approval bound to commit, source digest, recipe digest, installed version, and installed commit.
if ($Approve) {
    $expected = @{
        commit = $ExpectedCommit
        source_digest = $ExpectedSourceDigest
        recipe_digest = $ExpectedRecipeDigest
        installed_version = $ExpectedInstalledVersion
        installed_commit = $ExpectedInstalledCommit
    }
    $changedField = Test-ApprovalMatches -Prepared $prepared -Ctx $ctx -Expected $expected
    if ($null -ne $changedField) {
        Write-InstallLine 'approval-mismatch' @{ field = $changedField } -Color Red
        exit 1
    }
} else {
    Show-ApprovalSummary -Prepared $prepared -Ctx $ctx
    $word = Format-InstallMessage -Key 'confirm-word'
    Write-InstallLine 'approval-prompt' @{ word = $word } -Color Yellow
    $answer = Read-ApprovalResponse -ExpectedWord $word
    if ($answer -eq 'non_interactive') {
        $cmd = "install.ps1 -FromSource -Approve -ExpectedCommit $($prepared.commit) -ExpectedSourceDigest $($prepared.source_digest) -ExpectedRecipeDigest $($prepared.recipe_digest) -ExpectedInstalledVersion $($ctx.InstalledVersion) -ExpectedInstalledCommit $($ctx.InstalledCommit)"
        Write-InstallLine 'approval-non-interactive' -Color Yellow
        Write-InstallLine 'approval-approve-command' @{ command = $cmd }
        Write-InstallLine 'log-path' @{ path = (Get-InstallLogPath) }
        exit 20
    }
    if ($answer -ne 'approved') {
        Write-InstallLine 'approval-cancelled'
        Write-InstallLine 'log-path' @{ path = (Get-InstallLogPath) }
        exit 0
    }
}

# 10. Compile sealed source copy.
Write-InstallLine 'building-source'
$compiled = Invoke-PtBuildCompile -PtBuildExe $buildTool.ExePath -RepoRoot $PSScriptRoot `
    -Commit ([string]$prepared.commit) `
    -SourceDigest ([string]$prepared.source_digest) `
    -RecipeDigest ([string]$prepared.recipe_digest)
if (-not $compiled.Ok) {
    switch ($compiled.Code) {
        'appdata' { Write-InstallLine 'pt-build-appdata' @{ detail = $compiled.Detail } -Color Red; exit 4 }
        'blocked' { Write-InstallLine 'pt-build-blocked' -Color Red; exit 5 }
        default { Write-InstallLine 'compile-failed' @{ code = $compiled.ExitCode; detail = $compiled.Detail } -Color Red; exit 1 }
    }
}

$ctx.Source = $prepared
$ctx.PackageDir = [string]$compiled.Data.folder
$ctx.PackageDigest = [string]$compiled.Data.package_digest
$ctx.Params = New-InstallParams -Ctx $ctx -PackageDir $ctx.PackageDir -PackageDigest $ctx.PackageDigest

# 11. Hand off to detached helper process outside this window's job.
$stateDir = Join-Path $env:TEMP "pt-source-install-$PID-$([guid]::NewGuid().ToString('N'))"
$null = [IO.Directory]::CreateDirectory($stateDir)
$stateFile = Join-Path $stateDir 'state.json'
$resultFile = "$stateFile.result"
$logFile = Get-InstallLogPath
$statePayload = [ordered]@{
    InstallDir = $ctx.InstallDir
    CoreExe = $ctx.CoreExe
    ClientExe = $ctx.ClientExe
    InstalledVersion = $ctx.InstalledVersion
    InstalledLabel = $ctx.InstalledLabel
    InstalledChannel = $ctx.InstalledChannel
    InstalledCommit = $ctx.InstalledCommit
    Identity = $ctx.Identity
    Source = $ctx.Source
    Params = $ctx.Params
}
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText($stateFile, (ConvertTo-Json -InputObject $statePayload -Depth 12), $utf8NoBom)

$initialLogLen = 0
if ([IO.File]::Exists($logFile)) {
    $initialLogLen = ([IO.FileInfo]$logFile).Length
}

Write-InstallLine 'helper-starting'
$launch = Start-DetachedHelper -InstallScript $PSCommandPath -StateFile $stateFile -LogFile $logFile -Language (Get-InstallLanguage)
if (-not $launch.Ok) {
    Write-InstallLine 'helper-launch-failed' @{ reason = $launch.Reason } -Color Red
    Remove-Item -LiteralPath $stateDir -Recurse -Force -ErrorAction SilentlyContinue
    exit 1
}

# Tail log output while detached helper runs; closing this window only hides progress.
$offset = $initialLogLen
if ([IO.File]::Exists($logFile)) {
    $offset = ([IO.FileInfo]$logFile).Length
}
$helperExit = 1
while ($true) {
    if ([IO.File]::Exists($logFile)) {
        try {
            $fs = [IO.File]::Open($logFile, 'Open', 'Read', 'ReadWrite')
            if ($fs.Length -gt $offset) {
                $null = $fs.Seek($offset, 'Begin')
                $sr = New-Object IO.StreamReader($fs, [Text.Encoding]::UTF8)
                $chunk = $sr.ReadToEnd()
                $offset = $fs.Position
                $sr.Dispose()
                if ($chunk) {
                    Write-Host -NoNewline $chunk
                }
            }
            $fs.Dispose()
        } catch {}
    }
    if ([IO.File]::Exists($resultFile)) {
        $rawExit = (Get-Content -LiteralPath $resultFile -Raw -Encoding UTF8).Trim()
        if ($rawExit -match '^\d+$') {
            $helperExit = [int]$rawExit
        }
        break
    }
    $alive = Get-Process -Id $launch.Pid -ErrorAction SilentlyContinue
    if ($null -eq $alive) {
        if ([IO.File]::Exists($resultFile)) {
            $rawExit = (Get-Content -LiteralPath $resultFile -Raw -Encoding UTF8).Trim()
            if ($rawExit -match '^\d+$') {
                $helperExit = [int]$rawExit
            }
        }
        break
    }
    Start-Sleep -Milliseconds 250
}

Remove-Item -LiteralPath $stateDir -Recurse -Force -ErrorAction SilentlyContinue
Write-InstallLine 'log-path' @{ path = $logFile }
exit $helperExit
