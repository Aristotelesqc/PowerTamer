<#
.SYNOPSIS
Syncs the pinned read-only WinUI 3 XAML, MenuFlyout C++ sources and Windows
design documentation subset into docs/references/winui3/.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$DestRoot = Join-Path $RepoRoot "docs/references/winui3"

$WinUiXamlUrl = "https://github.com/microsoft/microsoft-ui-xaml.git"
$WinUiXamlSha = "1ebb3b1bdf3b2e72b86b2b0fde9ab332fe4ac36e"

$ToolkitUrl = "https://github.com/CommunityToolkit/Windows.git"
$ToolkitSha = "a43f66a811a798f1294c1a36a8fff60c6cd7dc2d"

$WinDocsUrl = "https://github.com/MicrosoftDocs/windows-dev-docs.git"
$WinDocsSha = "a3812316d9d6678be4e526ffb4b1c4f3958d956d"

# MenuFlyout behaviour that the XAML templates leave to code, such as when the
# check and icon columns are reserved. Read by the native tray menu.
$MenuSourceDir = "dxaml/xcp/dxaml/lib"
$MenuSourceFiles = @(
    "MenuFlyout_Partial.cpp",
    "MenuFlyout_Partial.h",
    "MenuFlyoutPresenter_Partial.cpp",
    "MenuFlyoutPresenter_Partial.h",
    "MenuFlyoutItem_Partial.cpp",
    "MenuFlyoutItem_Partial.h",
    "ToggleMenuFlyoutItem_Partial.cpp",
    "ToggleMenuFlyoutItem_Partial.h",
    "MenuFlyoutItemAutomationPeer_Partial.cpp",
    "MenuFlyoutItemAutomationPeer_Partial.h",
    "ToggleMenuFlyoutItemAutomationPeer_Partial.cpp",
    "ToggleMenuFlyoutItemAutomationPeer_Partial.h"
)

# Control guidance pages outside hub/apps/design, copied under windows-design-docs/controls/.
$ControlDocs = @(
    "hub/apps/develop/ui/controls/menus-and-context-menus.md"
)

function Invoke-Git {
    param(
        [Parameter(Mandatory)][string]$WorkDir,
        [Parameter(Mandatory)][string[]]$Args
    )
    & git -C $WorkDir @Args
    if ($LASTEXITCODE -ne 0) {
        throw "git $($Args -join ' ') failed in $WorkDir with exit code $LASTEXITCODE"
    }
}

function Fetch-SparseCommit {
    param(
        [Parameter(Mandatory)][string]$TempDir,
        [Parameter(Mandatory)][string]$RepoUrl,
        [Parameter(Mandatory)][string]$Sha,
        [Parameter(Mandatory)][string[]]$SparsePaths
    )
    New-Item -ItemType Directory -Path $TempDir -Force | Out-Null
    Invoke-Git -WorkDir $TempDir -Args @("init", "-q")
    Invoke-Git -WorkDir $TempDir -Args @("remote", "add", "origin", $RepoUrl)
    Invoke-Git -WorkDir $TempDir -Args @("fetch", "--depth", "1", "--filter=blob:none", "origin", $Sha)
    Invoke-Git -WorkDir $TempDir -Args @("sparse-checkout", "init", "--no-cone")
    Invoke-Git -WorkDir $TempDir -Args (@("sparse-checkout", "set") + $SparsePaths)
    Invoke-Git -WorkDir $TempDir -Args @("checkout", "-q", "FETCH_HEAD")
}

function Copy-FileLf {
    param(
        [Parameter(Mandatory)][string]$SourcePath,
        [Parameter(Mandatory)][string]$TargetPath
    )
    $parent = Split-Path -Parent $TargetPath
    if (-not (Test-Path $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $text = [System.IO.File]::ReadAllText($SourcePath, [System.Text.Encoding]::UTF8)
    $normalized = $text -replace "`r`n", "`n"
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($TargetPath, $normalized, $utf8NoBom)
}

$TempBase = Join-Path ([System.IO.Path]::GetTempPath()) ("pt-winui-sync-" + [guid]::NewGuid().ToString("N"))

try {
    New-Item -ItemType Directory -Path $DestRoot -Force | Out-Null

    foreach ($sub in @("microsoft-ui-xaml", "community-toolkit", "windows-design-docs")) {
        $targetSub = Join-Path $DestRoot $sub
        if (Test-Path $targetSub) {
            Remove-Item -Path $targetSub -Recurse -Force
        }
    }

    # 1. microsoft/microsoft-ui-xaml
    $muxDir = Join-Path $TempBase "mux"
    Fetch-SparseCommit -TempDir $muxDir -RepoUrl $WinUiXamlUrl -Sha $WinUiXamlSha -SparsePaths (@(
        "/LICENSE",
        "/controls/dev/**/*_themeresources*.xaml"
    ) + ($MenuSourceFiles | ForEach-Object { "/$MenuSourceDir/$_" }))
    Copy-FileLf -SourcePath (Join-Path $muxDir "LICENSE") -TargetPath (Join-Path $DestRoot "LICENSE-MIT-microsoft-ui-xaml.txt")

    $muxSrcRoot = Join-Path $muxDir "controls/dev"
    $muxDestRoot = Join-Path $DestRoot "microsoft-ui-xaml"
    $muxFiles = Get-ChildItem -Path $muxSrcRoot -Recurse -File | Where-Object {
        $rel = $_.FullName.Substring($muxSrcRoot.Length + 1) -replace "\\", "/"
        ($rel -imatch "_themeresources(_any)?\.xaml$") -and ($rel -inotmatch "TestUI|_perf|_v1\.xaml$")
    }
    $muxBytes = 0L
    foreach ($f in $muxFiles) {
        $rel = $f.FullName.Substring($muxSrcRoot.Length + 1)
        $dest = Join-Path $muxDestRoot $rel
        Copy-FileLf -SourcePath $f.FullName -TargetPath $dest
        $muxBytes += (Get-Item $dest).Length
    }
    foreach ($name in $MenuSourceFiles) {
        $source = Join-Path $muxDir "$MenuSourceDir/$name"
        if (-not (Test-Path $source)) {
            throw "Missing $MenuSourceDir/$name at $WinUiXamlSha"
        }
        $dest = Join-Path $muxDestRoot "$MenuSourceDir/$name"
        Copy-FileLf -SourcePath $source -TargetPath $dest
        $muxBytes += (Get-Item $dest).Length
    }

    # 2. CommunityToolkit/Windows
    $ctDir = Join-Path $TempBase "ct"
    Fetch-SparseCommit -TempDir $ctDir -RepoUrl $ToolkitUrl -Sha $ToolkitSha -SparsePaths @(
        "/License.md",
        "/components/SettingsControls/src/**/*.xaml"
    )
    Copy-FileLf -SourcePath (Join-Path $ctDir "License.md") -TargetPath (Join-Path $DestRoot "LICENSE-MIT-community-toolkit.md")

    $ctSrcRoot = Join-Path $ctDir "components/SettingsControls/src"
    $ctDestRoot = Join-Path $DestRoot "community-toolkit"
    $ctFiles = Get-ChildItem -Path $ctSrcRoot -Recurse -File -Filter "*.xaml"
    $ctBytes = 0L
    foreach ($f in $ctFiles) {
        $rel = $f.FullName.Substring($ctSrcRoot.Length + 1)
        $dest = Join-Path $ctDestRoot $rel
        Copy-FileLf -SourcePath $f.FullName -TargetPath $dest
        $ctBytes += (Get-Item $dest).Length
    }

    # 3. MicrosoftDocs/windows-dev-docs
    $wdDir = Join-Path $TempBase "wd"
    Fetch-SparseCommit -TempDir $wdDir -RepoUrl $WinDocsUrl -Sha $WinDocsSha -SparsePaths (@(
        "/LICENSE",
        "/hub/apps/design/design-principles.md",
        "/hub/apps/design/guidelines-overview.md",
        "/hub/apps/design/motion/**/*.md",
        "/hub/apps/design/signature-experiences/**/*.md",
        "/hub/apps/design/style/**/*.md",
        "/hub/apps/design/layout/**/*.md",
        "/hub/apps/design/accessibility/**/*.md",
        "/hub/apps/design/app-settings/**/*.md",
        "/hub/apps/design/iconography/**/*.md"
    ) + ($ControlDocs | ForEach-Object { "/$_" }))
    Copy-FileLf -SourcePath (Join-Path $wdDir "LICENSE") -TargetPath (Join-Path $DestRoot "LICENSE-CC-BY-4.0-windows-dev-docs.txt")

    $wdSrcRoot = Join-Path $wdDir "hub/apps/design"
    $wdDestRoot = Join-Path $DestRoot "windows-design-docs"
    $wdFiles = Get-ChildItem -Path $wdSrcRoot -Recurse -File -Filter "*.md"
    $wdBytes = 0L
    foreach ($f in $wdFiles) {
        $rel = $f.FullName.Substring($wdSrcRoot.Length + 1)
        $dest = Join-Path $wdDestRoot $rel
        Copy-FileLf -SourcePath $f.FullName -TargetPath $dest
        $wdBytes += (Get-Item $dest).Length
    }
    foreach ($page in $ControlDocs) {
        $source = Join-Path $wdDir $page
        if (-not (Test-Path $source)) {
            throw "Missing $page at $WinDocsSha"
        }
        $dest = Join-Path $wdDestRoot ("controls/" + (Split-Path -Leaf $page))
        Copy-FileLf -SourcePath $source -TargetPath $dest
        $wdBytes += (Get-Item $dest).Length
    }

    Write-Output "Synced microsoft-ui-xaml: $($muxFiles.Count + $MenuSourceFiles.Count) files ($muxBytes bytes)"
    Write-Output "Synced community-toolkit: $($ctFiles.Count) files ($ctBytes bytes)"
    Write-Output "Synced windows-design-docs: $($wdFiles.Count + $ControlDocs.Count) files ($wdBytes bytes)"
}
finally {
    if (Test-Path $TempBase) {
        Remove-Item -Path $TempBase -Recurse -Force -ErrorAction SilentlyContinue
    }
}
