# Native process capture, pwrtmr client calls, and powertamer.exe --request IPC.
# Pure ASCII for Windows PowerShell 5.1 compatibility.

function Format-CommandArgument {
    param([AllowEmptyString()][string]$Arg)
    if ($Arg.Length -eq 0) {
        return '""'
    }
    if ($Arg -notmatch '[\s"]') {
        return $Arg
    }
    $sb = New-Object System.Text.StringBuilder
    $null = $sb.Append('"')
    $backslashes = 0
    foreach ($ch in $Arg.ToCharArray()) {
        if ($ch -eq '\') {
            $backslashes++
        } elseif ($ch -eq '"') {
            $null = $sb.Append('\', $backslashes * 2 + 1)
            $null = $sb.Append('"')
            $backslashes = 0
        } else {
            if ($backslashes -gt 0) {
                $null = $sb.Append('\', $backslashes)
                $backslashes = 0
            }
            $null = $sb.Append($ch)
        }
    }
    if ($backslashes -gt 0) {
        $null = $sb.Append('\', $backslashes * 2)
    }
    $null = $sb.Append('"')
    return $sb.ToString()
}

function Invoke-NativeCaptured {
    param(
        [Parameter(Mandatory)][string]$FilePath,
        [string[]]$Arguments = @(),
        [string]$WorkingDirectory = '',
        [byte[]]$StdinBytes = $null,
        [hashtable]$EnvOverrides = @{},
        [int]$TimeoutMs = 0
    )
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $quoted = @()
    foreach ($a in $Arguments) {
        $quoted += (Format-CommandArgument ([string]$a))
    }
    $psi.Arguments = ($quoted -join ' ')
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardInput = ($null -ne $StdinBytes)
    $psi.StandardOutputEncoding = New-Object System.Text.UTF8Encoding($false)
    $psi.StandardErrorEncoding = New-Object System.Text.UTF8Encoding($false)
    if (-not [string]::IsNullOrWhiteSpace($WorkingDirectory)) {
        $psi.WorkingDirectory = $WorkingDirectory
    }
    if ($null -ne $EnvOverrides) {
        foreach ($key in $EnvOverrides.Keys) {
            $val = $EnvOverrides[$key]
            if ($null -eq $val) {
                if ($psi.EnvironmentVariables.ContainsKey($key)) {
                    $psi.EnvironmentVariables.Remove($key)
                }
            } else {
                $psi.EnvironmentVariables[$key] = [string]$val
            }
        }
    }

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    try {
        $started = $proc.Start()
        if (-not $started) {
            return [pscustomobject]@{
                ExitCode = -1
                StdOut = ''
                StdErr = ''
                TimedOut = $false
                Blocked = $false
                StartError = 'start_failed'
                Win32Error = 0
            }
        }
    } catch {
        $base = $_.Exception.GetBaseException()
        $win32 = 0
        if ($base -is [ComponentModel.Win32Exception]) {
            $win32 = $base.NativeErrorCode
        }
        $blocked = Test-IsBlockedWin32Code -ErrorCode $win32
        return [pscustomobject]@{
            ExitCode = -1
            StdOut = ''
            StdErr = $base.Message
            TimedOut = $false
            Blocked = $blocked
            StartError = if ($blocked) { 'blocked' } else { 'start_failed' }
            Win32Error = $win32
        }
    }

    # Read full stdout and stderr asynchronously before checking ExitCode (PS 5.1 rule).
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $errTask = $proc.StandardError.ReadToEndAsync()

    if ($null -ne $StdinBytes) {
        try {
            $stream = $proc.StandardInput.BaseStream
            if ($StdinBytes.Length -gt 0) {
                $stream.Write($StdinBytes, 0, $StdinBytes.Length)
                $stream.Flush()
            }
            $stream.Close()
        } catch {
            # Process may exit early before reading stdin; exit code and output explain why.
        }
    }

    $timedOut = $false
    if ($TimeoutMs -gt 0) {
        if (-not $proc.WaitForExit($TimeoutMs)) {
            $timedOut = $true
            try { $proc.Kill() } catch {}
            $null = $proc.WaitForExit(5000)
        }
    } else {
        $proc.WaitForExit()
    }

    $stdout = ''
    $stderr = ''
    try {
        if ($outTask.Wait(5000)) { $stdout = $outTask.Result }
    } catch {}
    try {
        if ($errTask.Wait(5000)) { $stderr = $errTask.Result }
    } catch {}

    $exitCode = -1
    if (-not $timedOut) {
        $exitCode = $proc.ExitCode
    }
    $proc.Dispose()

    return [pscustomobject]@{
        ExitCode = $exitCode
        StdOut = $stdout
        StdErr = $stderr
        TimedOut = $timedOut
        Blocked = $false
        StartError = ''
        Win32Error = 0
    }
}

function Invoke-CoreRequest {
    param(
        [Parameter(Mandatory)][string]$CoreExe,
        [Parameter(Mandatory)][string]$Identity,
        [Parameter(Mandatory)][string]$Method,
        [hashtable]$Params = @{},
        [int]$TimeoutMs = 45000
    )
    $id = [guid]::NewGuid().ToString('N')
    $envelope = [ordered]@{
        envelope = 'request'
        id = $id
        correlation_id = $id
        method = $Method
        params = $Params
    }
    $json = ConvertTo-Json -InputObject $envelope -Depth 12 -Compress
    # Send UTF-8 bytes WITHOUT BOM and close stdin immediately.
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $bytes = $utf8NoBom.GetBytes($json)
    $res = Invoke-NativeCaptured -FilePath $CoreExe `
        -Arguments @('--request', '--client-build', $Identity) `
        -StdinBytes $bytes `
        -TimeoutMs $TimeoutMs

    if ($res.Blocked) {
        return [pscustomobject]@{
            ExitCode = 5
            Ok = $false
            Result = $null
            ErrorCode = 'blocked'
            Reason = 'blocked'
            Detail = [string]$res.Win32Error
            Raw = $res.StdErr
            TimedOut = $false
            Blocked = $true
        }
    }
    if ($res.TimedOut) {
        return [pscustomobject]@{
            ExitCode = 12
            Ok = $false
            Result = $null
            ErrorCode = 'timeout'
            Reason = 'timeout'
            Detail = ''
            Raw = $res.StdOut
            TimedOut = $true
            Blocked = $false
        }
    }
    $parsed = $null
    if (-not [string]::IsNullOrWhiteSpace($res.StdOut)) {
        try {
            $parsed = $res.StdOut | ConvertFrom-Json
        } catch {
            $parsed = $null
        }
    }
    if ($null -eq $parsed) {
        return [pscustomobject]@{
            ExitCode = $res.ExitCode
            Ok = $false
            Result = $null
            ErrorCode = 'invalid_frame'
            Reason = 'invalid_frame'
            Detail = ''
            Raw = $res.StdOut
            TimedOut = $false
            Blocked = $false
        }
    }
    if ($parsed.ok -eq $true) {
        return [pscustomobject]@{
            ExitCode = $res.ExitCode
            Ok = $true
            Result = $parsed.result
            ErrorCode = ''
            Reason = ''
            Detail = ''
            Raw = $res.StdOut
            TimedOut = $false
            Blocked = $false
        }
    }
    $errCode = [string]$parsed.error.error_code
    $reason = $errCode
    $detail = ''
    if ($null -ne $parsed.error.details) {
        if ($parsed.error.details.PSObject.Properties['unavailable_reason']) {
            $reason = [string]$parsed.error.details.unavailable_reason
        }
        if ($parsed.error.details.PSObject.Properties['detail']) {
            $detail = [string]$parsed.error.details.detail
        }
    }
    return [pscustomobject]@{
        ExitCode = $res.ExitCode
        Ok = $false
        Result = $null
        ErrorCode = $errCode
        Reason = $reason
        Detail = $detail
        Raw = $res.StdOut
        TimedOut = $false
        Blocked = $false
    }
}

function Invoke-Pwrtmr {
    param(
        [Parameter(Mandatory)][string]$ClientExe,
        [string[]]$Arguments = @(),
        [int]$TimeoutMs = 60000
    )
    $allArgs = @('--json') + $Arguments
    $res = Invoke-NativeCaptured -FilePath $ClientExe -Arguments $allArgs -TimeoutMs $TimeoutMs
    if ($res.Blocked) {
        return [pscustomobject]@{
            ExitCode = 5
            Status = 'error'
            Reason = 'blocked'
            Result = $null
            Details = $null
            Raw = $res.StdErr
            LostReply = $false
            TimedOut = $false
            Blocked = $true
        }
    }
    if ($res.TimedOut) {
        return [pscustomobject]@{
            ExitCode = 12
            Status = 'timeout'
            Reason = 'timeout'
            Result = $null
            Details = $null
            Raw = $res.StdOut
            LostReply = $true
            TimedOut = $true
            Blocked = $false
        }
    }
    $parsed = $null
    if (-not [string]::IsNullOrWhiteSpace($res.StdOut)) {
        try {
            $parsed = $res.StdOut | ConvertFrom-Json
        } catch {
            $parsed = $null
        }
    }
    if ($null -eq $parsed) {
        return [pscustomobject]@{
            ExitCode = $res.ExitCode
            Status = 'error'
            Reason = 'lost_reply'
            Result = $null
            Details = $null
            Raw = $res.StdOut
            LostReply = $true
            TimedOut = $false
            Blocked = $false
        }
    }
    $reason = ''
    if ($parsed.PSObject.Properties['reason'] -and $null -ne $parsed.reason) {
        $reason = [string]$parsed.reason
    }
    $lost = $false
    if ($res.ExitCode -eq 3 -and $parsed.status -eq 'degraded' -and
        $null -ne $parsed.details -and $parsed.details.write_outcome -eq 'uncertain') {
        $lost = $true
    }
    return [pscustomobject]@{
        ExitCode = $res.ExitCode
        Status = [string]$parsed.status
        Reason = $reason
        Result = $parsed.result
        Details = $parsed.details
        Raw = $res.StdOut
        LostReply = $lost
        TimedOut = $false
        Blocked = $false
    }
}

function Get-InstalledIdentity {
    param([Parameter(Mandatory)][string]$InstallDir)
    $clientExe = Join-Path $InstallDir 'cli\pwrtmr.exe'
    $verRes = Invoke-NativeCaptured -FilePath $clientExe -Arguments @('--version') -TimeoutMs 20000
    if ($verRes.ExitCode -ne 0 -or $verRes.TimedOut -or $verRes.Blocked) {
        return [pscustomobject]@{
            Ok = $false
            Reason = if ($verRes.Blocked) { 'blocked' } else { 'identity_failed' }
        }
    }
    $firstLine = ($verRes.StdOut -split "`r?`n" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -First 1)
    if (-not $firstLine -or $firstLine.Trim() -cnotmatch '^pwrtmr\s+(\S+)\s+\((.+),\s*([^,)]+)\)$') {
        return [pscustomobject]@{
            Ok = $false
            Reason = 'identity_failed'
        }
    }
    $semver = $Matches[1]
    $label = $Matches[2].Trim()
    $channel = $Matches[3].Trim()

    $statusRes = Invoke-Pwrtmr -ClientExe $clientExe -Arguments @('status') -TimeoutMs 25000
    if ($statusRes.ExitCode -ne 0 -or $null -eq $statusRes.Result) {
        return [pscustomobject]@{
            Ok = $false
            Reason = 'identity_failed'
        }
    }
    $commit = [string]$statusRes.Result.commit
    if (-not (Test-IsFullSha40 $commit)) {
        return [pscustomobject]@{
            Ok = $false
            Reason = 'identity_failed'
        }
    }
    $commit = $commit.ToLowerInvariant()
    $versionLine = "powertamer $semver ($label, $channel)"
    $identity = "$versionLine@$commit"
    return [pscustomobject]@{
        Ok = $true
        Version = $semver
        Label = $label
        Channel = $channel
        Commit = $commit
        Identity = $identity
        StatusSource = [string]$statusRes.Result.source
        Running = [bool]$statusRes.Result.running
    }
}

function Get-InstallContext {
    param(
        [string]$InstallDir = '',
        [string]$RegistryPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer'
    )
    if ([string]::IsNullOrWhiteSpace($InstallDir)) {
        $InstallDir = Get-InstalledLocation -RegistryPath $RegistryPath
    }
    if ([string]::IsNullOrWhiteSpace($InstallDir)) {
        throw 'not_installed'
    }
    $coreExe = Join-Path $InstallDir 'powertamer.exe'
    $clientExe = Join-Path $InstallDir 'cli\pwrtmr.exe'
    $id = Get-InstalledIdentity -InstallDir $InstallDir
    if (-not $id.Ok) {
        throw $id.Reason
    }
    $precheck = Invoke-CoreRequest -CoreExe $coreExe -Identity $id.Identity -Method 'updates.source_install_precheck' -Params @{}
    return [pscustomobject]@{
        InstallDir = $InstallDir
        CoreExe = $coreExe
        ClientExe = $clientExe
        InstalledVersion = $id.Version
        InstalledLabel = $id.Label
        InstalledChannel = $id.Channel
        InstalledCommit = $id.Commit
        Identity = $id.Identity
        Precheck = $precheck
        Source = $null
        Params = $null
        PackageDir = ''
        PackageDigest = ''
    }
}

function Test-PrecheckReadiness {
    param([Parameter(Mandatory)]$Precheck)
    if (-not $Precheck.Ok) {
        if ($Precheck.ErrorCode -eq 'unknown_method' -or $Precheck.ErrorCode -eq 'invalid_params' -or
            $Precheck.Reason -eq 'unknown_method' -or $Precheck.Reason -eq 'invalid_params') {
            return [pscustomobject]@{ Ok = $false; Code = 'older_build'; Reason = $Precheck.Reason; Folder = '' }
        }
        return [pscustomobject]@{ Ok = $false; Code = 'precheck_failed'; Reason = $Precheck.Reason; Folder = '' }
    }
    $r = $Precheck.Result
    if ($null -eq $r -or [int]$r.source_install_version -lt 1) {
        return [pscustomobject]@{ Ok = $false; Code = 'older_build'; Reason = 'unsupported_source_install'; Folder = '' }
    }
    if ($r.developer_mode -ne $true) {
        return [pscustomobject]@{ Ok = $false; Code = 'dev_mode_off'; Reason = 'developer_mode_off'; Folder = '' }
    }
    if ($null -ne $r.core -and $r.core.running -eq $true -and $r.core.from_install_folder -ne $true) {
        $folder = Format-DisplayPath ([string]$r.core.folder)
        return [pscustomobject]@{ Ok = $false; Code = 'foreign_core'; Reason = 'core_outside_install_folder'; Folder = $folder }
    }
    if ($r.other_session_active -eq $true) {
        return [pscustomobject]@{ Ok = $false; Code = 'other_session'; Reason = 'other_session_active'; Folder = '' }
    }
    if ($r.can_outlive_caller -ne $true) {
        return [pscustomobject]@{ Ok = $false; Code = 'job_no_breakaway'; Reason = 'job_no_breakaway'; Folder = '' }
    }
    return [pscustomobject]@{ Ok = $true; Code = 'ok'; Reason = ''; Folder = '' }
}

function Get-GeneralSnapshot {
    param([Parameter(Mandatory)][string]$ClientExe)
    $res = Invoke-Pwrtmr -ClientExe $ClientExe -Arguments @('get', 'general') -TimeoutMs 25000
    if ($res.ExitCode -ne 0 -or $null -eq $res.Result) {
        return $null
    }
    return $res.Result
}
