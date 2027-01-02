# Prerequisite checks, pt-build invocation, approval formatting, and binding checks.
# Pure ASCII for Windows PowerShell 5.1 compatibility.

function Resolve-ExternalTool {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][string]$ExcludeRoot
    )
    $cmds = @(Get-Command $Name -CommandType Application -All -ErrorAction SilentlyContinue)
    foreach ($cmd in $cmds) {
        $ext = [IO.Path]::GetExtension($cmd.Path).ToLowerInvariant()
        if ($ext -ne '.exe' -and $ext -ne '.cmd') {
            continue
        }
        if (Test-PathInsideOrEqual -Candidate $cmd.Path -Root $ExcludeRoot) {
            continue
        }
        return $cmd.Path
    }
    return $null
}

function Get-PinnedRustVersion {
    param([Parameter(Mandatory)][string]$RepoRoot)
    $toolchainFile = Join-Path $RepoRoot 'rust-toolchain.toml'
    if (-not [IO.File]::Exists($toolchainFile)) {
        return ''
    }
    $text = Get-Content -LiteralPath $toolchainFile -Raw -Encoding UTF8
    if ($text -match '(?m)^\s*channel\s*=\s*"([^"]+)"') {
        return $Matches[1].Trim()
    }
    return ''
}

function Find-MissingPrerequisites {
    param([Parameter(Mandatory)][string]$RepoRoot)
    $missing = @()
    $probeEnv = @{
        COREPACK_ENABLE_NETWORK = '0'
        COREPACK_ENABLE_PROJECT_SPEC = '0'
        npm_config_manage_package_manager_versions = 'false'
        RUSTUP_AUTO_INSTALL = '0'
    }
    $pinnedRust = Get-PinnedRustVersion -RepoRoot $RepoRoot
    if ($pinnedRust) {
        $probeEnv['RUSTUP_TOOLCHAIN'] = $pinnedRust
    }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
    $hasPinnedToolchain = $false
    if ($pinnedRust) {
        $candidate = Join-Path $rustupHome "toolchains\$pinnedRust-x86_64-pc-windows-msvc\bin\rustc.exe"
        if ([IO.File]::Exists($candidate)) {
            $hasPinnedToolchain = $true
        }
    }

    foreach ($toolName in 'git', 'cargo', 'rustc', 'node', 'pnpm') {
        $toolPath = Resolve-ExternalTool -Name $toolName -ExcludeRoot $RepoRoot
        if (-not $toolPath) {
            $missing += $toolName
            continue
        }
        if ($toolName -eq 'rustc' -and $pinnedRust -and -not $hasPinnedToolchain) {
            $ver = Invoke-NativeCaptured -FilePath $toolPath -Arguments @('--version') -EnvOverrides $probeEnv -TimeoutMs 15000
            if ($ver.ExitCode -ne 0 -or $ver.StdOut -notmatch [regex]::Escape($pinnedRust)) {
                $missing += $toolName
                continue
            }
        }
    }

    $pf86 = ${env:ProgramFiles(x86)}
    $hasMsvc = $false
    if ($pf86) {
        $vswhere = Join-Path $pf86 'Microsoft Visual Studio\Installer\vswhere.exe'
        if ([IO.File]::Exists($vswhere) -and -not (Test-PathInsideOrEqual -Candidate $vswhere -Root $RepoRoot)) {
            $vsRes = Invoke-NativeCaptured -FilePath $vswhere `
                -Arguments @('-latest', '-products', '*', '-utf8', '-property', 'installationVersion', '-requires', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64') `
                -TimeoutMs 15000
            if ($vsRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($vsRes.StdOut)) {
                $hasMsvc = $true
            }
        }
    }
    if (-not $hasMsvc) {
        $missing += 'msvc'
    }

    $hasSdk = $false
    if ($pf86) {
        $kitsDir = Join-Path $pf86 'Windows Kits\10\Lib'
        if ([IO.Directory]::Exists($kitsDir)) {
            $kits = @(Get-ChildItem -LiteralPath $kitsDir -Directory -ErrorAction SilentlyContinue |
                Where-Object { [IO.File]::Exists((Join-Path $_.FullName 'um\x64\kernel32.lib')) })
            if ($kits.Count -gt 0) {
                $hasSdk = $true
            }
        }
    }
    if (-not $hasSdk) {
        $missing += 'windows-sdk'
    }

    return ,$missing
}

function Format-MissingPrerequisites {
    param(
        [Parameter(Mandatory)][string[]]$Missing,
        [Parameter(Mandatory)][string]$RepoRoot
    )
    $pinnedRust = Get-PinnedRustVersion -RepoRoot $RepoRoot
    $names = @()
    foreach ($item in $Missing) {
        $key = "prereq-$item"
        $names += (Format-InstallMessage -Key $key -Values @{ version = $pinnedRust })
    }
    return ($names -join ', ')
}

function Build-PtBuild {
    param([Parameter(Mandatory)][string]$RepoRoot)
    $cargo = Resolve-ExternalTool -Name 'cargo' -ExcludeRoot $RepoRoot
    if (-not $cargo) {
        return [pscustomobject]@{ Ok = $false; Code = 'missing_cargo'; ExitCode = 1; ExePath = ''; Detail = 'cargo' }
    }
    $targetDir = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
        $env:CARGO_TARGET_DIR
    } else {
        Join-Path $RepoRoot 'target'
    }
    $res = Invoke-NativeCaptured -FilePath $cargo `
        -Arguments @('build', '--locked', '--release', '-p', 'pt-build') `
        -WorkingDirectory $RepoRoot
    if ($res.Blocked) {
        return [pscustomobject]@{ Ok = $false; Code = 'blocked'; ExitCode = 5; ExePath = ''; Detail = [string]$res.Win32Error }
    }
    if ($res.ExitCode -ne 0) {
        return [pscustomobject]@{ Ok = $false; Code = 'build_failed'; ExitCode = $res.ExitCode; ExePath = ''; Detail = $res.StdErr.Trim() }
    }
    $exePath = Join-Path $targetDir 'release\pt-build.exe'
    if (-not [IO.File]::Exists($exePath)) {
        return [pscustomobject]@{ Ok = $false; Code = 'missing_exe'; ExitCode = 1; ExePath = ''; Detail = $exePath }
    }
    return [pscustomobject]@{ Ok = $true; Code = 'ok'; ExitCode = 0; ExePath = $exePath; Detail = '' }
}

function Resolve-PrepareCommitArgs {
    param([string]$CommitSpec)
    if ([string]::IsNullOrWhiteSpace($CommitSpec) -or $CommitSpec -ieq 'newest' -or $CommitSpec -ieq 'dev') {
        return @('prepare', '--newest', 'dev')
    }
    if ($CommitSpec -ieq 'checkout') {
        return @('prepare', '--commit', 'checkout')
    }
    if (Test-IsFullSha40 $CommitSpec) {
        return @('prepare', '--commit', $CommitSpec.ToLowerInvariant())
    }
    return $null
}

function Invoke-PtBuildPrepare {
    param(
        [Parameter(Mandatory)][string]$PtBuildExe,
        [Parameter(Mandatory)][string]$RepoRoot,
        [string]$CommitSpec = '',
        [string]$InstalledCommit = ''
    )
    $prepArgs = Resolve-PrepareCommitArgs -CommitSpec $CommitSpec
    if ($null -eq $prepArgs) {
        return [pscustomobject]@{ Ok = $false; Code = 'invalid_commit'; ExitCode = 2; Data = $null; Detail = $CommitSpec }
    }
    if (Test-IsFullSha40 $InstalledCommit) {
        $prepArgs += @('--installed', $InstalledCommit.ToLowerInvariant())
    }
    $res = Invoke-NativeCaptured -FilePath $PtBuildExe -Arguments $prepArgs -WorkingDirectory $RepoRoot
    if ($res.Blocked -or $res.ExitCode -eq 5) {
        return [pscustomobject]@{ Ok = $false; Code = 'blocked'; ExitCode = 5; Data = $null; Detail = '' }
    }
    if ($res.ExitCode -eq 4) {
        return [pscustomobject]@{ Ok = $false; Code = 'appdata'; ExitCode = 4; Data = $null; Detail = $res.StdErr.Trim() }
    }
    if ($res.ExitCode -ne 0) {
        return [pscustomobject]@{ Ok = $false; Code = 'failed'; ExitCode = $res.ExitCode; Data = $null; Detail = $res.StdErr.Trim() }
    }
    try {
        $data = $res.StdOut | ConvertFrom-Json
    } catch {
        return [pscustomobject]@{ Ok = $false; Code = 'invalid_json'; ExitCode = 1; Data = $null; Detail = $res.StdOut.Trim() }
    }
    return [pscustomobject]@{ Ok = $true; Code = 'ok'; ExitCode = 0; Data = $data; Detail = '' }
}

function Invoke-PtBuildCompile {
    param(
        [Parameter(Mandatory)][string]$PtBuildExe,
        [Parameter(Mandatory)][string]$RepoRoot,
        [Parameter(Mandatory)][string]$Commit,
        [Parameter(Mandatory)][string]$SourceDigest,
        [Parameter(Mandatory)][string]$RecipeDigest
    )
    $compArgs = @(
        'compile',
        '--commit', $Commit.ToLowerInvariant(),
        '--source-digest', $SourceDigest.ToLowerInvariant(),
        '--recipe-digest', $RecipeDigest.ToLowerInvariant()
    )
    $res = Invoke-NativeCaptured -FilePath $PtBuildExe -Arguments $compArgs -WorkingDirectory $RepoRoot
    if ($res.Blocked -or $res.ExitCode -eq 5) {
        return [pscustomobject]@{ Ok = $false; Code = 'blocked'; ExitCode = 5; Data = $null; Detail = '' }
    }
    if ($res.ExitCode -eq 4) {
        return [pscustomobject]@{ Ok = $false; Code = 'appdata'; ExitCode = 4; Data = $null; Detail = $res.StdErr.Trim() }
    }
    if ($res.ExitCode -ne 0) {
        return [pscustomobject]@{ Ok = $false; Code = 'failed'; ExitCode = $res.ExitCode; Data = $null; Detail = $res.StdErr.Trim() }
    }
    try {
        $data = $res.StdOut | ConvertFrom-Json
    } catch {
        return [pscustomobject]@{ Ok = $false; Code = 'invalid_json'; ExitCode = 1; Data = $null; Detail = $res.StdOut.Trim() }
    }
    return [pscustomobject]@{ Ok = $true; Code = 'ok'; ExitCode = 0; Data = $data; Detail = '' }
}

function Show-ApprovalSummary {
    param(
        [Parameter(Mandatory)]$Prepared,
        [Parameter(Mandatory)]$Ctx
    )
    Write-InstallLine 'approval-header' -Color Yellow
    Write-InstallLine 'approval-commit' @{ commit = [string]$Prepared.commit }
    if ($null -ne $Prepared.commit_info) {
        Write-InstallLine 'approval-date' @{ date = [string]$Prepared.commit_info.date }
        Write-InstallLine 'approval-title' @{ title = [string]$Prepared.commit_info.title }
    }
    Write-InstallLine 'approval-source-digest' @{ source_digest = [string]$Prepared.source_digest }
    Write-InstallLine 'approval-recipe-digest' @{ recipe_digest = [string]$Prepared.recipe_digest }
    Write-InstallLine 'approval-installed' @{
        version = [string]$Ctx.InstalledVersion
        commit = [string]$Ctx.InstalledCommit
    }
    if ($null -ne $Prepared.recipe) {
        Write-InstallLine 'approval-tools-header'
        foreach ($prop in @('rustc', 'cargo', 'node', 'pnpm', 'msvc', 'windows_sdk')) {
            if ($Prepared.recipe.PSObject.Properties[$prop] -and $null -ne $Prepared.recipe.$prop) {
                $firstLine = ([string]$Prepared.recipe.$prop -split "`r?`n" | Select-Object -First 1)
                Write-InstallLine 'approval-tool-line' @{ name = $prop; version = $firstLine }
            }
        }
    }
    if ($Prepared.PSObject.Properties['relation_to_installed']) {
        $rel = [string]$Prepared.relation_to_installed
        if ($rel -eq 'older') {
            Write-InstallLine 'approval-warning-older' -Color Yellow
        } elseif ($rel -eq 'diverged') {
            Write-InstallLine 'approval-warning-diverged' -Color Yellow
        } elseif ($rel -eq 'unknown') {
            Write-InstallLine 'approval-warning-unknown' -Color Yellow
        }
    }
    if ($Prepared.PSObject.Properties['tool_behind_dev'] -and $Prepared.tool_behind_dev -eq $true) {
        Write-InstallLine 'approval-warning-tool-behind' @{ dev_commit = [string]$Prepared.dev_commit } -Color Yellow
    }
}

function Test-ApprovalMatches {
    param(
        [Parameter(Mandatory)]$Prepared,
        [Parameter(Mandatory)]$Ctx,
        [Parameter(Mandatory)][hashtable]$Expected
    )
    $checks = @(
        @{ Field = 'commit'; Actual = [string]$Prepared.commit; Want = [string]$Expected.commit },
        @{ Field = 'source_digest'; Actual = [string]$Prepared.source_digest; Want = [string]$Expected.source_digest },
        @{ Field = 'recipe_digest'; Actual = [string]$Prepared.recipe_digest; Want = [string]$Expected.recipe_digest },
        @{ Field = 'installed_version'; Actual = [string]$Ctx.InstalledVersion; Want = [string]$Expected.installed_version },
        @{ Field = 'installed_commit'; Actual = [string]$Ctx.InstalledCommit; Want = [string]$Expected.installed_commit }
    )
    foreach ($c in $checks) {
        if (-not [string]::Equals($c.Actual, $c.Want, [StringComparison]::OrdinalIgnoreCase)) {
            return $c.Field
        }
    }
    return $null
}
