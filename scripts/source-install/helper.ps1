# Detached helper process and clean-stop installation execution (no forced steps in PR 4).
# Pure ASCII for Windows PowerShell 5.1 compatibility.

$script:InstallMutexName = 'Local\PowerTamerSourceInstall'

function New-InstallParams {
    param(
        [Parameter(Mandatory)]$Ctx,
        [Parameter(Mandatory)][string]$PackageDir,
        [Parameter(Mandatory)][string]$PackageDigest
    )
    return [ordered]@{
        package_path = $PackageDir
        expected_commit = ([string]$Ctx.Source.commit).ToLowerInvariant()
        expected_source_digest = ([string]$Ctx.Source.source_digest).ToLowerInvariant()
        expected_package_digest = $PackageDigest.ToLowerInvariant()
        expected_installed_version = [string]$Ctx.InstalledVersion
        expected_installed_commit = ([string]$Ctx.InstalledCommit).ToLowerInvariant()
    }
}

function Enter-InstallMutex {
    param([string]$Name = $script:InstallMutexName)
    $createdNew = $false
    $mutex = New-Object System.Threading.Mutex($false, $Name, [ref]$createdNew)
    $acquired = $false
    try {
        $acquired = $mutex.WaitOne(0)
    } catch [System.Threading.AbandonedMutexException] {
        $acquired = $true
    }
    if (-not $acquired) {
        $mutex.Dispose()
        return $null
    }
    return $mutex
}

function Exit-InstallMutex {
    param($Mutex)
    if ($null -eq $Mutex) { return }
    try { $Mutex.ReleaseMutex() } catch {}
    try { $Mutex.Dispose() } catch {}
}

function Test-PackageRecipeDigest {
    param(
        [Parameter(Mandatory)][string]$PackageDir,
        [Parameter(Mandatory)][string]$ExpectedRecipeDigest
    )
    $manifestPath = Join-Path $PackageDir 'manifest.json'
    if (-not [IO.File]::Exists($manifestPath)) {
        return [pscustomobject]@{ Ok = $false; Code = 'manifest_missing' }
    }
    try {
        $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    } catch {
        return [pscustomobject]@{ Ok = $false; Code = 'manifest_missing' }
    }
    $actual = [string]$manifest.recipe_digest
    if (-not [string]::Equals($actual, $ExpectedRecipeDigest, [StringComparison]::OrdinalIgnoreCase)) {
        return [pscustomobject]@{ Ok = $false; Code = 'recipe_mismatch' }
    }
    return [pscustomobject]@{ Ok = $true; Code = 'ok'; Manifest = $manifest }
}

function Wait-ForProcessExitById {
    param(
        [int]$TargetPid,
        [int]$TimeoutSeconds = 30
    )
    if ($TargetPid -le 0) {
        return $true
    }
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        $proc = Get-Process -Id $TargetPid -ErrorAction SilentlyContinue
        if ($null -eq $proc) {
            return $true
        }
        Start-Sleep -Milliseconds 250
    }
    return ($null -eq (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue))
}

function Wait-ForSupervisor {
    param(
        [Parameter(Mandatory)][string]$DataDir,
        [int]$TimeoutSeconds = 90
    )
    $updatesDir = Join-Path $DataDir 'updates'
    $txPath = Join-Path $updatesDir 'update-tx.json'
    $lockPath = Join-Path $updatesDir 'update.lock'
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (-not [IO.File]::Exists($txPath)) {
            return $true
        }
        try {
            $fs = [IO.File]::Open($lockPath, 'Open', 'ReadWrite', 'None')
            $fs.Close()
            return $true
        } catch [IO.IOException] {
            Start-Sleep -Milliseconds 250
        } catch {
            return $true
        }
    }
    return (-not [IO.File]::Exists($txPath))
}

function Write-InstallRefusal {
    param(
        [Parameter(Mandatory)][string]$Reason,
        [string]$BlockedBy = ''
    )
    switch -Regex ($Reason) {
        '^(live_stream|lease|remote_stream_lease)$' {
            Write-InstallLine 'refusal-live-stream' -Color Red
        }
        '^(update_mock_running|mock_running|open_mock)$' {
            Write-InstallLine 'refusal-open-mock' -Color Red
        }
        '^(other_session_active|update_other_session_active)$' {
            Write-InstallLine 'refusal-other-session' -Color Red
        }
        '^(update_in_progress|staging_locked)$' {
            Write-InstallLine 'refusal-update-in-progress' -Color Red
        }
        '^newer_data_on_disk$' {
            Write-InstallLine 'refusal-newer-data' -Color Red
        }
        '^restoration_not_clean$' {
            Write-InstallLine 'refusal-restoration-not-clean' -Color Red
        }
        '^user_quit$' {
            Write-InstallLine 'refusal-user-quit' -Color Yellow
        }
        '^drain_refused$' {
            Write-InstallLine 'refusal-drain-refused' @{ reason = $Reason } -Color Yellow
        }
        '^hard_gate_blocked$' {
            Write-InstallLine 'refusal-hard-gate' @{ blocked_by = $BlockedBy } -Color Red
        }
        default {
            Write-InstallLine 'refusal-generic' @{ reason = $Reason } -Color Red
        }
    }
}

function Test-IsCoreEndedReason {
    param([string]$Reason)
    return (@('update_lock_lost', 'supervisor_unresolved', 'journal_unreconciled', 'session_end') -contains $Reason)
}

function Get-SourceInstallKey {
    param($Record)
    if ($null -eq $Record) {
        return ''
    }
    return (@(
        [string]$Record.outcome,
        [string]$Record.version,
        [string]$Record.commit,
        [string]$Record.source_digest,
        [string]$Record.package_digest,
        [string]$Record.error_code,
        [string]$Record.reason,
        [string]$Record.completed_at_utc
    ) -join '|')
}

function Invoke-InstallHelper {
    param(
        [Parameter(Mandatory)]$Ctx,
        [string]$MutexName = $script:InstallMutexName,
        [string]$DataDir = '',
        [int]$SupervisorTimeoutSeconds = 90,
        [int]$MonitorWaitSeconds = 30,
        [int]$OutcomePollSeconds = 30
    )
    if ([string]::IsNullOrWhiteSpace($DataDir)) {
        $DataDir = Join-Path $env:LOCALAPPDATA 'PowerTamer'
    }
    $mutex = Enter-InstallMutex -Name $MutexName
    if ($null -eq $mutex) {
        Write-InstallLine 'helper-mutex-held' -Color Red
        throw 'concurrent_install'
    }
    try {
        # 1. Verify recipe_digest in the built package manifest matches approved recipe_digest (ADR 0046 s1).
        $expectedRecipe = [string]$Ctx.Source.recipe_digest
        $pkgDir = [string]$Ctx.Params.package_path
        $recipeCheck = Test-PackageRecipeDigest -PackageDir $pkgDir -ExpectedRecipeDigest $expectedRecipe
        if (-not $recipeCheck.Ok) {
            if ($recipeCheck.Code -eq 'manifest_missing') {
                Write-InstallLine 'package-manifest-missing' -Color Red
            } else {
                Write-InstallLine 'recipe-digest-mismatch' -Color Red
            }
            throw $recipeCheck.Code
        }

        # 2. Re-run readiness pre-check and full package pre-check before touching PowerTamer.
        $readinessRes = Invoke-CoreRequest -CoreExe $Ctx.CoreExe -Identity $Ctx.Identity -Method 'updates.source_install_precheck' -Params @{}
        $ready = Test-PrecheckReadiness -Precheck $readinessRes
        if (-not $ready.Ok) {
            switch ($ready.Code) {
                'older_build' { Write-InstallLine 'older-build-install-ordinary' -Color Red }
                'dev_mode_off' { Write-InstallLine 'dev-mode-off' -Color Red }
                'foreign_core' { Write-InstallLine 'foreign-core-running' @{ folder = $ready.Folder } -Color Red }
                'other_session' { Write-InstallLine 'other-session-active' -Color Red }
                'job_no_breakaway' { Write-InstallLine 'job-no-breakaway' -Color Red }
                default { Write-InstallLine 'precheck-failed' @{ reason = $ready.Reason } -Color Red }
            }
            throw $ready.Code
        }

        $pkgPrecheck = Invoke-CoreRequest -CoreExe $Ctx.CoreExe -Identity $Ctx.Identity -Method 'updates.source_install_precheck' -Params $Ctx.Params
        if (-not $pkgPrecheck.Ok) {
            Write-InstallLine 'package-precheck-failed' @{ reason = $pkgPrecheck.Reason } -Color Red
            throw "package_precheck_failed:$($pkgPrecheck.Reason)"
        }

        # 3. Start PowerTamer with pwrtmr start if it is not running (clean stop only in PR 4).
        $coreRunning = ($null -ne $readinessRes.Result.core -and $readinessRes.Result.core.running -eq $true)
        $oldPid = 0
        if ($coreRunning -and $null -ne $readinessRes.Result.core.pid) {
            $oldPid = [int]$readinessRes.Result.core.pid
        }
        if (-not $coreRunning) {
            Write-InstallLine 'starting-core'
            $startRes = Invoke-Pwrtmr -ClientExe $Ctx.ClientExe -Arguments @('start') -TimeoutMs 40000
            if ($startRes.TimedOut -or $startRes.Reason -eq 'timeout') {
                Write-InstallLine 'start-core-timeout' -Color Red
                throw 'start_core_timeout'
            }
            if ($startRes.ExitCode -ne 0) {
                $why = if ($startRes.Reason) { $startRes.Reason } else { "exit $($startRes.ExitCode)" }
                Write-InstallLine 'start-core-failed' @{ reason = $why } -Color Red
                throw "start_core_failed:$why"
            }
            $freshReady = Invoke-CoreRequest -CoreExe $Ctx.CoreExe -Identity $Ctx.Identity -Method 'updates.source_install_precheck' -Params @{}
            if ($freshReady.Ok -and $null -ne $freshReady.Result.core -and $null -ne $freshReady.Result.core.pid) {
                $oldPid = [int]$freshReady.Result.core.pid
            }
        }

        # 4. Read general section to capture revision, any staged signed update notice, and previous outcome key.
        $general = Get-GeneralSnapshot -ClientExe $Ctx.ClientExe
        if ($null -eq $general) {
            Write-InstallLine 'outcome-unknown' -Color Yellow
            throw 'lost_reply'
        }
        $updatesCtx = $general.observed_context.updates
        if ($null -ne $updatesCtx -and [string]$updatesCtx.phase -eq 'staged') {
            Write-InstallLine 'signed-update-waiting' -Color Yellow
        }
        $prevKey = Get-SourceInstallKey -Record $updatesCtx.last_source_install
        $revision = [string]$general.revision

        # 5-7. Invoke updates.install_source, handling both sync and async gate refusals.
        # An in-flight monitor command (ddc_job) is waited for up to MonitorWaitSeconds and retried.
        $installArgs = @(
            'action', 'updates.install_source',
            '--expect-revision', $revision,
            "package_path=$($Ctx.Params.package_path)",
            "expected_commit=$($Ctx.Params.expected_commit)",
            "expected_source_digest=$($Ctx.Params.expected_source_digest)",
            "expected_package_digest=$($Ctx.Params.expected_package_digest)",
            "expected_installed_version=$($Ctx.Params.expected_installed_version)",
            "expected_installed_commit=$($Ctx.Params.expected_installed_commit)"
        )
        $monitorDeadline = [DateTime]::UtcNow.AddSeconds($MonitorWaitSeconds)
        $actionRes = $null
        $waitedMonitor = $false
        $finalRecord = $null
        $finalBlockedBy = @()
        $statusAfter = $null
        while ($true) {
            Write-InstallLine 'requesting-install'
            $actionRes = Invoke-Pwrtmr -ClientExe $Ctx.ClientExe -Arguments $installArgs -TimeoutMs 60000
            if ($actionRes.ExitCode -ne 0 -and -not $actionRes.LostReply) {
                $isDdc = ($actionRes.Reason -eq 'ddc_job' -or $actionRes.Reason -eq 'monitor_command_in_flight')
                if (-not $isDdc -and $null -ne $actionRes.Details -and $actionRes.Details.PSObject.Properties['blocked_by']) {
                    $bb = @($actionRes.Details.blocked_by)
                    if ($bb.Count -eq 1 -and $bb[0] -eq 'ddc_job') {
                        $isDdc = $true
                    }
                }
                if ($isDdc -and [DateTime]::UtcNow -lt $monitorDeadline) {
                    if (-not $waitedMonitor) {
                        Write-InstallLine 'waiting-monitor-command' @{ seconds = $MonitorWaitSeconds }
                        $waitedMonitor = $true
                    }
                    Start-Sleep -Seconds 2
                    $freshGen = Get-GeneralSnapshot -ClientExe $Ctx.ClientExe
                    if ($null -ne $freshGen) {
                        $installArgs[3] = [string]$freshGen.revision
                    }
                    continue
                }

                $reason = $actionRes.Reason
                $blockedBy = ''
                if ($null -ne $actionRes.Details -and $actionRes.Details.PSObject.Properties['blocked_by']) {
                    $bbList = @($actionRes.Details.blocked_by)
                    $blockedBy = ($bbList -join ', ')
                    if ($bbList.Count -eq 1 -and $bbList[0] -eq 'lease') { $reason = 'live_stream' }
                }
                if (Test-IsCoreEndedReason -Reason $reason) {
                    Write-InstallLine 'core-ended-other' @{ reason = $reason } -Color Yellow
                    $null = Wait-ForSupervisor -DataDir $DataDir -TimeoutSeconds $SupervisorTimeoutSeconds
                    $check = Invoke-Pwrtmr -ClientExe $Ctx.ClientExe -Arguments @('status') -TimeoutMs 15000
                    if ($check.ExitCode -eq 0 -and $null -ne $check.Result -and $check.Result.running -eq $true -and $check.Result.source -ne 'saved') {
                        Write-InstallLine 'core-running-after-other' @{ reason = $reason } -Color Yellow
                    } else {
                        Write-InstallLine 'core-stopped-after-other' @{ reason = $reason } -Color Red
                    }
                    throw "core_ended:$reason"
                }
                Write-InstallRefusal -Reason $reason -BlockedBy $blockedBy
                throw "refused:$reason"
            }

            # 6. Wait for the old core to exit or publish a new async outcome (never start pwrtmr during update-tx.json).
            $finalRecord = $null
            $finalBlockedBy = @()
            $statusAfter = $null
            if (-not $actionRes.LostReply) {
                Write-InstallLine 'waiting-core-exit'
                $txPath = Join-Path (Join-Path $DataDir 'updates') 'update-tx.json'
                $waitDeadline = [DateTime]::UtcNow.AddSeconds(45)
                while ([DateTime]::UtcNow -lt $waitDeadline) {
                    if ($oldPid -gt 0 -and $null -eq (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) {
                        break
                    }
                    if ([IO.File]::Exists($txPath)) {
                        break
                    }
                    $genNow = Get-GeneralSnapshot -ClientExe $Ctx.ClientExe
                    if ($null -ne $genNow -and $null -ne $genNow.observed_context.updates) {
                        $updatesNow = $genNow.observed_context.updates
                        $recNow = $updatesNow.last_source_install
                        $keyNow = Get-SourceInstallKey -Record $recNow
                        if ($keyNow -and $keyNow -ne $prevKey) {
                            $finalRecord = $recNow
                            if ($updatesNow.PSObject.Properties['blocked_by'] -and $null -ne $updatesNow.blocked_by) {
                                $finalBlockedBy = @($updatesNow.blocked_by)
                            }
                            break
                        }
                    }
                    Start-Sleep -Milliseconds 300
                }
            }

            # 7. Poll running PowerTamer for its commit and a new last_source_install outcome.
            if ($null -eq $finalRecord) {
                Write-InstallLine 'waiting-supervisor' @{ seconds = $SupervisorTimeoutSeconds }
                $supDone = Wait-ForSupervisor -DataDir $DataDir -TimeoutSeconds $SupervisorTimeoutSeconds
                if (-not $supDone) {
                    Write-InstallLine 'supervisor-timeout' @{ seconds = $SupervisorTimeoutSeconds } -Color Yellow
                    throw 'supervisor_timeout'
                }

                $pollDeadline = [DateTime]::UtcNow.AddSeconds($OutcomePollSeconds)
                while ([DateTime]::UtcNow -lt $pollDeadline) {
                    $statusAfter = Invoke-Pwrtmr -ClientExe $Ctx.ClientExe -Arguments @('status') -TimeoutMs 15000
                    if ($statusAfter.ExitCode -eq 0 -and $null -ne $statusAfter.Result -and
                        $statusAfter.Result.running -eq $true -and $statusAfter.Result.source -ne 'saved') {
                        $genAfter = Get-GeneralSnapshot -ClientExe $Ctx.ClientExe
                        if ($null -ne $genAfter -and $null -ne $genAfter.observed_context.updates) {
                            $updatesAfter = $genAfter.observed_context.updates
                            $rec = $updatesAfter.last_source_install
                            $newKey = Get-SourceInstallKey -Record $rec
                            if ($newKey -and $newKey -ne $prevKey) {
                                $finalRecord = $rec
                                if ($updatesAfter.PSObject.Properties['blocked_by'] -and $null -ne $updatesAfter.blocked_by) {
                                    $finalBlockedBy = @($updatesAfter.blocked_by)
                                }
                                break
                            }
                        }
                    }
                    Start-Sleep -Milliseconds 500
                }
            }

            # Retry async hard_gate_blocked when only ddc_job is in flight and MonitorWaitSeconds remains.
            if ($null -ne $finalRecord -and
                [string]$finalRecord.outcome -eq 'refused' -and
                [string]$finalRecord.reason -eq 'hard_gate_blocked' -and
                $finalBlockedBy.Count -eq 1 -and
                [string]$finalBlockedBy[0] -eq 'ddc_job' -and
                [DateTime]::UtcNow -lt $monitorDeadline) {
                if (-not $waitedMonitor) {
                    Write-InstallLine 'waiting-monitor-command' @{ seconds = $MonitorWaitSeconds }
                    $waitedMonitor = $true
                }
                Start-Sleep -Seconds 2
                $freshGen = Get-GeneralSnapshot -ClientExe $Ctx.ClientExe
                if ($null -ne $freshGen) {
                    $installArgs[3] = [string]$freshGen.revision
                    if ($null -ne $freshGen.observed_context.updates) {
                        $prevKey = Get-SourceInstallKey -Record $freshGen.observed_context.updates.last_source_install
                    }
                } else {
                    $prevKey = Get-SourceInstallKey -Record $finalRecord
                }
                continue
            }

            break
        }

        if ($null -eq $finalRecord) {
            Write-InstallLine 'outcome-unknown' -Color Yellow
            throw 'outcome_unknown'
        }

        $outcome = [string]$finalRecord.outcome
        $finalReason = if ($finalRecord.reason) { [string]$finalRecord.reason } elseif ($finalRecord.error_code) { [string]$finalRecord.error_code } else { $outcome }
        switch ($outcome) {
            'committed' {
                if ($null -eq $statusAfter) {
                    $statusAfter = Invoke-Pwrtmr -ClientExe $Ctx.ClientExe -Arguments @('status') -TimeoutMs 15000
                }
                if ($null -ne $statusAfter -and $statusAfter.ExitCode -eq 0 -and $null -ne $statusAfter.Result -and
                    $statusAfter.Result.running -eq $true -and $statusAfter.Result.source -ne 'saved') {
                    $liveCommit = [string]$statusAfter.Result.commit
                    if ($liveCommit -and -not [string]::Equals($liveCommit, [string]$finalRecord.commit, [StringComparison]::OrdinalIgnoreCase)) {
                        Write-InstallLine 'outcome-commit-mismatch' @{
                            running_commit = $liveCommit
                            recorded_commit = [string]$finalRecord.commit
                        } -Color Red
                        throw 'outcome_commit_mismatch'
                    }
                }
                Write-InstallLine 'outcome-committed' @{
                    version = [string]$finalRecord.version
                    commit = [string]$finalRecord.commit
                    package_digest = [string]$finalRecord.package_digest
                } -Color Green
            }
            'rolled_back' {
                Write-InstallLine 'outcome-rolled-back' @{ reason = $finalReason } -Color Yellow
                throw "rolled_back:$finalReason"
            }
            'refused' {
                if (Test-IsCoreEndedReason -Reason $finalReason) {
                    $check = if ($null -ne $statusAfter) { $statusAfter } else { Invoke-Pwrtmr -ClientExe $Ctx.ClientExe -Arguments @('status') -TimeoutMs 15000 }
                    if ($null -ne $check -and $check.ExitCode -eq 0 -and $null -ne $check.Result -and $check.Result.running -eq $true -and $check.Result.source -ne 'saved') {
                        Write-InstallLine 'core-running-after-other' @{ reason = $finalReason } -Color Yellow
                    } else {
                        Write-InstallLine 'core-stopped-after-other' @{ reason = $finalReason } -Color Red
                    }
                    throw "core_ended:$finalReason"
                }
                $refusalReason = $finalReason
                $blockedByText = ($finalBlockedBy -join ', ')
                if ($refusalReason -eq 'hard_gate_blocked' -and $finalBlockedBy.Count -eq 1 -and [string]$finalBlockedBy[0] -eq 'lease') {
                    $refusalReason = 'live_stream'
                }
                Write-InstallRefusal -Reason $refusalReason -BlockedBy $blockedByText
                throw "refused:$refusalReason"
            }
            default {
                Write-InstallLine 'outcome-failed' @{ reason = $finalReason } -Color Red
                throw "failed:$finalReason"
            }
        }
    } finally {
        Exit-InstallMutex -Mutex $mutex
    }
}

$script:DetachedLauncherCompiled = $false

function Initialize-DetachedLauncher {
    if ($script:DetachedLauncherCompiled) {
        return
    }
    $source = @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class PtDetachedLauncher
{
    private const uint CREATE_BREAKAWAY_FROM_JOB = 0x01000000;
    private const uint CREATE_NO_WINDOW = 0x08000000;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct STARTUPINFO
    {
        public int cb;
        public string lpReserved;
        public string lpDesktop;
        public string lpTitle;
        public int dwX;
        public int dwY;
        public int dwXSize;
        public int dwYSize;
        public int dwXCountChars;
        public int dwYCountChars;
        public int dwFillAttribute;
        public int dwFlags;
        public short wShowWindow;
        public short cbReserved2;
        public IntPtr lpReserved2;
        public IntPtr hStdInput;
        public IntPtr hStdOutput;
        public IntPtr hStdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PROCESS_INFORMATION
    {
        public IntPtr hProcess;
        public IntPtr hThread;
        public int dwProcessId;
        public int dwThreadId;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CreateProcessW(
        string lpApplicationName,
        StringBuilder lpCommandLine,
        IntPtr lpProcessAttributes,
        IntPtr lpThreadAttributes,
        bool bInheritHandles,
        uint dwCreationFlags,
        IntPtr lpEnvironment,
        string lpCurrentDirectory,
        ref STARTUPINFO lpStartupInfo,
        out PROCESS_INFORMATION lpProcessInformation);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr hObject);

    public static int StartDetached(string application, string commandLine, string workingDirectory, out int pid)
    {
        pid = 0;
        STARTUPINFO si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        PROCESS_INFORMATION pi;
        StringBuilder cmd = new StringBuilder(commandLine);
        uint flags = CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW;
        if (!CreateProcessW(application, cmd, IntPtr.Zero, IntPtr.Zero, false, flags, IntPtr.Zero, workingDirectory, ref si, out pi))
        {
            return Marshal.GetLastWin32Error();
        }
        pid = pi.dwProcessId;
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        return 0;
    }
}
'@
    Add-Type -TypeDefinition $source -Language CSharp | Out-Null
    $script:DetachedLauncherCompiled = $true
}

function Start-DetachedHelper {
    param(
        [Parameter(Mandatory)][string]$InstallScript,
        [Parameter(Mandatory)][string]$StateFile,
        [Parameter(Mandatory)][string]$LogFile,
        [Parameter(Mandatory)][string]$Language
    )
    Initialize-DetachedLauncher
    $psExe = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $psArgs = @(
        '-NoProfile',
        '-NonInteractive',
        '-ExecutionPolicy', 'RemoteSigned',
        '-File', $InstallScript,
        '-Helper',
        '-StateFile', $StateFile,
        '-LogFile', $LogFile,
        '-Language', $Language
    )
    $quoted = @((Format-CommandArgument $psExe))
    foreach ($a in $psArgs) {
        $quoted += (Format-CommandArgument ([string]$a))
    }
    $cmdLine = $quoted -join ' '
    $workDir = Split-Path $InstallScript
    $childPid = 0
    $err = [PtDetachedLauncher]::StartDetached($psExe, $cmdLine, $workDir, [ref]$childPid)
    if ($err -ne 0) {
        return [pscustomobject]@{
            Ok = $false
            Pid = 0
            Win32Error = $err
            Reason = if ($err -eq 5) { 'job_no_breakaway' } else { "win32_$err" }
        }
    }
    return [pscustomobject]@{
        Ok = $true
        Pid = $childPid
        Win32Error = 0
        Reason = ''
    }
}
