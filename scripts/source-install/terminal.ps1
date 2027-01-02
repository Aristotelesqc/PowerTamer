# Terminal checks, Fluent catalog loader, logging, and console input helpers.
# Pure ASCII for Windows PowerShell 5.1 compatibility.

$script:InstallRoot = Split-Path (Split-Path $PSScriptRoot)
$script:InstallLanguage = 'en'
$script:InstallLogPath = ''
$script:EnCatalog = @{}
$script:ActiveCatalog = @{}

function Read-InstallCatalog {
    param([Parameter(Mandatory)][string]$Path)
    if (-not [IO.File]::Exists($Path)) {
        throw "Missing install message catalog: $Path"
    }
    $lines = Get-Content -LiteralPath $Path -Encoding UTF8
    $map = @{}
    $lineNumber = 0
    foreach ($line in $lines) {
        $lineNumber++
        if ($line -match '^\s*$' -or $line -match '^\s*#') {
            continue
        }
        if ($line -cnotmatch '^([a-z][a-z0-9-]*)\s*=\s*(.+)$') {
            throw "Malformed single-line catalog entry at ${Path}:${lineNumber}: $line"
        }
        $key = $Matches[1]
        $val = $Matches[2]
        if ($map.ContainsKey($key)) {
            throw "Duplicate catalog key '$key' at ${Path}:${lineNumber}"
        }
        # Reject unsupported Fluent syntax; only { $name } placeholders are permitted.
        $stripped = [regex]::Replace($val, '\{\s*\$[a-zA-Z][a-zA-Z0-9_-]*\s*\}', '')
        if ($stripped.Contains('{') -or $stripped.Contains('}')) {
            throw "Unsupported Fluent syntax at ${Path}:${lineNumber} for key '$key'"
        }
        $map[$key] = $val
    }
    return $map
}

function Resolve-InstallLanguage {
    param([string]$Requested)
    if (-not [string]::IsNullOrWhiteSpace($Requested)) {
        $norm = $Requested.Trim().ToLowerInvariant()
        if ($norm -eq 'en' -or $norm -eq 'fr') {
            return $norm
        }
        throw "Invalid language: $Requested"
    }
    $ui = [Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName
    if ($ui -eq 'fr') {
        return 'fr'
    }
    return 'en'
}

function Initialize-SourceInstall {
    param(
        [string]$Language = '',
        [string]$LogPath = '',
        [string]$RootPath = ''
    )
    if (-not [string]::IsNullOrWhiteSpace($RootPath)) {
        $script:InstallRoot = [IO.Path]::GetFullPath($RootPath)
    } else {
        $script:InstallRoot = Split-Path (Split-Path $PSScriptRoot)
    }
    $script:InstallLanguage = Resolve-InstallLanguage $Language
    $enPath = Join-Path $script:InstallRoot 'locales\en\install.ftl'
    $script:EnCatalog = Read-InstallCatalog -Path $enPath
    if ($script:InstallLanguage -eq 'en') {
        $script:ActiveCatalog = $script:EnCatalog
    } else {
        $langPath = Join-Path $script:InstallRoot "locales\$($script:InstallLanguage)\install.ftl"
        $script:ActiveCatalog = Read-InstallCatalog -Path $langPath
    }
    if (-not [string]::IsNullOrWhiteSpace($LogPath)) {
        $script:InstallLogPath = $LogPath
    } else {
        $script:InstallLogPath = Join-Path $script:InstallRoot 'install-from-source.log'
    }
}

function Get-InstallRoot {
    return $script:InstallRoot
}

function Get-InstallLanguage {
    return $script:InstallLanguage
}

function Get-InstallLogPath {
    return $script:InstallLogPath
}

function Format-InstallMessage {
    param(
        [Parameter(Mandatory)][string]$Key,
        [hashtable]$Values = @{}
    )
    $template = $null
    if ($script:ActiveCatalog.ContainsKey($Key)) {
        $template = $script:ActiveCatalog[$Key]
    } elseif ($script:EnCatalog.ContainsKey($Key)) {
        $template = $script:EnCatalog[$Key]
    } else {
        return $Key
    }
    return [regex]::Replace($template, '\{\s*\$([a-zA-Z][a-zA-Z0-9_-]*)\s*\}', {
        param($m)
        $name = $m.Groups[1].Value
        if ($null -ne $Values -and $Values.ContainsKey($name)) {
            return [string]$Values[$name]
        }
        return $m.Value
    })
}

function Write-InstallLog {
    param([string]$Text)
    if ([string]::IsNullOrWhiteSpace($script:InstallLogPath)) {
        return
    }
    try {
        $dir = Split-Path $script:InstallLogPath
        if ($dir -and -not [IO.Directory]::Exists($dir)) {
            $null = [IO.Directory]::CreateDirectory($dir)
        }
        $stamp = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
        $utf8 = New-Object System.Text.UTF8Encoding($false)
        [IO.File]::AppendAllText($script:InstallLogPath, "[$stamp] $Text`r`n", $utf8)
    } catch {
        # Best-effort logging must never hide the primary outcome.
    }
}

function Write-InstallRaw {
    param(
        [string]$Text,
        [string]$Color = ''
    )
    if ($Color) {
        Write-Host $Text -ForegroundColor $Color
    } else {
        Write-Host $Text
    }
    Write-InstallLog $Text
}

function Write-InstallLine {
    param(
        [Parameter(Mandatory)][string]$Key,
        [hashtable]$Values = @{},
        [string]$Color = ''
    )
    $text = Format-InstallMessage -Key $Key -Values $Values
    Write-InstallRaw -Text $text -Color $Color
}

function Test-IsAdministrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Test-PathInsideOrEqual {
    param(
        [Parameter(Mandatory)][string]$Candidate,
        [Parameter(Mandatory)][string]$Root
    )
    $normCand = [IO.Path]::GetFullPath($Candidate).TrimEnd('\', '/').ToLowerInvariant()
    $normRoot = [IO.Path]::GetFullPath($Root).TrimEnd('\', '/').ToLowerInvariant()
    if ($normCand -eq $normRoot) {
        return $true
    }
    if ($normCand.StartsWith($normRoot + '\')) {
        return $true
    }
    return $false
}

function Test-AppDataVirtualization {
    param(
        [string]$Roaming = $env:APPDATA,
        [string]$Local = $env:LOCALAPPDATA
    )
    if ([string]::IsNullOrWhiteSpace($Roaming) -or [string]::IsNullOrWhiteSpace($Local)) {
        return [pscustomobject]@{ Ok = $false; Status = 'indeterminate'; Detail = 'folder_unknown' }
    }
    try {
        if (-not [IO.Path]::IsPathRooted($Roaming) -or -not [IO.Path]::IsPathRooted($Local)) {
            return [pscustomobject]@{ Ok = $false; Status = 'indeterminate'; Detail = 'folder_unknown' }
        }
        $roamingFull = [IO.Path]::GetFullPath($Roaming).TrimEnd('\', '/')
        $localFull = [IO.Path]::GetFullPath($Local).TrimEnd('\', '/')
    } catch {
        return [pscustomobject]@{ Ok = $false; Status = 'indeterminate'; Detail = 'folder_unknown' }
    }
    if (-not [IO.Directory]::Exists($roamingFull) -or -not [IO.Directory]::Exists($localFull)) {
        return [pscustomobject]@{ Ok = $false; Status = 'indeterminate'; Detail = 'folder_unknown' }
    }

    $probeName = "pt-probe-$PID-$([guid]::NewGuid().ToString('N')).tmp"
    $roamingFile = Join-Path $roamingFull $probeName
    $localFile = Join-Path $localFull $probeName
    $createdRoaming = $false
    $createdLocal = $false
    $cleanupFailed = $false
    $status = 'ok'
    $detail = 'none'

    try {
        try {
            [IO.File]::WriteAllText($roamingFile, 'probe')
            $createdRoaming = $true
            [IO.File]::WriteAllText($localFile, 'probe')
            $createdLocal = $true
        } catch {
            $status = 'indeterminate'
            $detail = 'write_failed'
            return [pscustomobject]@{ Ok = $false; Status = $status; Detail = $detail }
        }

        $packagesDir = Join-Path $localFull 'Packages'
        if ([IO.Directory]::Exists($packagesDir)) {
            try {
                $packages = [IO.Directory]::GetDirectories($packagesDir)
                foreach ($pkg in $packages) {
                    $rHit = Join-Path $pkg "LocalCache\Roaming\$probeName"
                    $lHit = Join-Path $pkg "LocalCache\Local\$probeName"
                    if ([IO.File]::Exists($rHit) -or [IO.File]::Exists($lHit)) {
                        $status = 'virtualized'
                        $detail = 'local_cache_redirect'
                        return [pscustomobject]@{ Ok = $false; Status = $status; Detail = $detail }
                    }
                }
            } catch {
                $status = 'indeterminate'
                $detail = 'scan_failed'
                return [pscustomobject]@{ Ok = $false; Status = $status; Detail = $detail }
            }
        }

        if (-not [IO.File]::Exists($roamingFile) -or -not [IO.File]::Exists($localFile)) {
            $status = 'indeterminate'
            $detail = 'write_failed'
            return [pscustomobject]@{ Ok = $false; Status = $status; Detail = $detail }
        }
    } finally {
        if ($createdRoaming) {
            try {
                if ([IO.File]::Exists($roamingFile)) { [IO.File]::Delete($roamingFile) }
            } catch {
                $cleanupFailed = $true
            }
        }
        if ($createdLocal) {
            try {
                if ([IO.File]::Exists($localFile)) { [IO.File]::Delete($localFile) }
            } catch {
                $cleanupFailed = $true
            }
        }
    }

    if ($cleanupFailed) {
        return [pscustomobject]@{ Ok = $false; Status = 'indeterminate'; Detail = 'cleanup_failed' }
    }
    return [pscustomobject]@{ Ok = $true; Status = 'ok'; Detail = 'none' }
}

function Test-CheckoutOutsideAppData {
    param(
        [Parameter(Mandatory)][string]$CheckoutRoot,
        [string]$Roaming = $env:APPDATA,
        [string]$Local = $env:LOCALAPPDATA
    )
    if (-not [string]::IsNullOrWhiteSpace($Roaming)) {
        if (Test-PathInsideOrEqual -Candidate $CheckoutRoot -Root $Roaming) {
            return $false
        }
    }
    if (-not [string]::IsNullOrWhiteSpace($Local)) {
        if (Test-PathInsideOrEqual -Candidate $CheckoutRoot -Root $Local) {
            return $false
        }
    }
    return $true
}

function Test-ExecutionPolicyAllowsHelper {
    $policy = [string](Get-ExecutionPolicy)
    $allowed = @('RemoteSigned', 'Unrestricted', 'Bypass', 'Undefined')
    return [pscustomobject]@{
        Ok = ($allowed -contains $policy)
        Policy = $policy
    }
}

function Format-DisplayPath {
    param([string]$Path)
    if ([string]::IsNullOrEmpty($Path)) {
        return ''
    }
    if ($Path.StartsWith('\\?\UNC\', [StringComparison]::OrdinalIgnoreCase)) {
        return '\\' + $Path.Substring(8)
    }
    if ($Path.StartsWith('\\?\', [StringComparison]::OrdinalIgnoreCase)) {
        return $Path.Substring(4)
    }
    return $Path
}

function Get-InstalledLocation {
    param([string]$RegistryPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer')
    if (-not (Test-Path -LiteralPath $RegistryPath)) {
        return $null
    }
    try {
        $entry = Get-ItemProperty -LiteralPath $RegistryPath -ErrorAction Stop
    } catch {
        return $null
    }
    $raw = $entry.InstallLocation
    if ([string]::IsNullOrWhiteSpace($raw)) {
        return $null
    }
    $trimmed = $raw.Trim()
    if ($trimmed.Length -ge 2 -and $trimmed.StartsWith('"') -and $trimmed.EndsWith('"')) {
        $trimmed = $trimmed.Substring(1, $trimmed.Length - 2).Trim()
    }
    if ([string]::IsNullOrWhiteSpace($trimmed)) {
        return $null
    }
    $coreExe = Join-Path $trimmed 'powertamer.exe'
    $clientExe = Join-Path $trimmed 'cli\pwrtmr.exe'
    if (-not [IO.File]::Exists($coreExe) -or -not [IO.File]::Exists($clientExe)) {
        return $null
    }
    return [IO.Path]::GetFullPath($trimmed).TrimEnd('\')
}

function Test-ConsoleInteractive {
    try {
        return (-not [Console]::IsInputRedirected)
    } catch {
        return $false
    }
}

function Clear-ConsoleInputBuffer {
    if (-not (Test-ConsoleInteractive)) {
        return
    }
    try {
        while ([Console]::KeyAvailable) {
            $null = [Console]::ReadKey($true)
        }
    } catch {
        # Some pseudo-consoles throw on KeyAvailable; handled at ReadLine.
    }
}

function Read-ApprovalResponse {
    param([Parameter(Mandatory)][string]$ExpectedWord)
    if (-not (Test-ConsoleInteractive)) {
        return 'non_interactive'
    }
    Clear-ConsoleInputBuffer
    $line = [Console]::ReadLine()
    if ($null -eq $line) {
        return 'cancelled'
    }
    $trimmed = $line.Trim()
    if ([string]::Equals($trimmed, $ExpectedWord, [StringComparison]::OrdinalIgnoreCase)) {
        return 'approved'
    }
    return 'cancelled'
}

function Test-IsBlockedWin32Code {
    param([int]$ErrorCode)
    $blocked = @(225, 226, 577, 786, 1260, 4551)
    return ($blocked -contains $ErrorCode)
}

function Test-IsFullSha40 {
    param([string]$Value)
    if ([string]::IsNullOrEmpty($Value)) { return $false }
    return ($Value -cmatch '^[0-9a-fA-F]{40}$')
}

function Test-IsFullSha256 {
    param([string]$Value)
    if ([string]::IsNullOrEmpty($Value)) { return $false }
    return ($Value -cmatch '^[0-9a-fA-F]{64}$')
}
