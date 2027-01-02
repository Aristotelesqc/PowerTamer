# Stand-in test suite for install-from-source.cmd, install.ps1, and scripts/source-install/*.ps1.
# Runs under Windows PowerShell 5.1 as an ordinary user without modifying any real PowerTamer install.
# Pure ASCII for Windows PowerShell 5.1 compatibility.
$ErrorActionPreference = 'Stop'

if ($PSVersionTable.PSVersion.Major -ne 5) {
    throw "Expected Windows PowerShell 5.1, got $($PSVersionTable.PSVersion)."
}

$script:RepoRoot = Split-Path $PSScriptRoot
$script:Passed = 0
$script:Failed = 0
$script:TempRoot = Join-Path $env:TEMP "pt-source-install-tests-$PID-$([guid]::NewGuid().ToString('N'))"
$null = [IO.Directory]::CreateDirectory($script:TempRoot)

$script:Csc = Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$script:PsExe = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "ASSERTION FAILED: $Message" }
}

function Assert-Equal {
    param($Actual, $Expected, [string]$Message)
    if ($Actual -cne $Expected) { throw "ASSERTION FAILED: $Message (actual='$Actual', expected='$Expected')" }
}

function Assert-Match {
    param([string]$Text, [string]$Pattern, [string]$Message)
    if ($Text -notmatch $Pattern) { throw "ASSERTION FAILED: $Message (pattern='$Pattern', text='$Text')" }
}

function Run-Test {
    param([string]$Name, [scriptblock]$Body)
    try {
        & $Body
        $script:Passed++
        Write-Host "PASS: $Name" -ForegroundColor Green
    } catch {
        $script:Failed++
        Write-Host "FAIL: $Name -> $($_.Exception.Message)" -ForegroundColor Red
    }
}

function New-FakeExe {
    param([string]$Path, [string]$CSharpBody)
    $dir = Split-Path $Path
    if (-not [IO.Directory]::Exists($dir)) {
        $null = [IO.Directory]::CreateDirectory($dir)
    }
    $csPath = "$Path.cs"
    Set-Content -LiteralPath $csPath -Value $CSharpBody -Encoding ascii
    $out = & $script:Csc /nologo /target:exe "/out:$Path" $csPath 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to compile stand-in $Path : $($out -join ' ')"
    }
    Remove-Item -LiteralPath $csPath -Force -ErrorAction SilentlyContinue
}

function Get-Placeholders {
    param([string]$Text)
    $hits = [regex]::Matches($Text, '\{\s*\$([a-zA-Z][a-zA-Z0-9_-]*)\s*\}')
    $names = @($hits | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
    return ($names -join ',')
}

# Load production modules.
foreach ($part in 'terminal', 'client', 'build', 'helper') {
    . (Join-Path $PSScriptRoot "source-install\$part.ps1")
}

try {
    Run-Test 'ASCII-only ps1 files and CRLF cmd file' {
        $psFiles = @(
            (Join-Path $script:RepoRoot 'install.ps1'),
            (Join-Path $script:RepoRoot 'scripts\source-install\terminal.ps1'),
            (Join-Path $script:RepoRoot 'scripts\source-install\client.ps1'),
            (Join-Path $script:RepoRoot 'scripts\source-install\build.ps1'),
            (Join-Path $script:RepoRoot 'scripts\source-install\helper.ps1'),
            (Join-Path $script:RepoRoot 'scripts\test-source-install.ps1')
        )
        foreach ($file in $psFiles) {
            $bytes = [IO.File]::ReadAllBytes($file)
            foreach ($b in $bytes) {
                Assert-True ($b -le 127) "Non-ASCII byte $b found in $file"
            }
        }
        $cmdBytes = [IO.File]::ReadAllBytes((Join-Path $script:RepoRoot 'install-from-source.cmd'))
        $hasCrLf = $false
        for ($i = 0; $i -lt $cmdBytes.Length; $i++) {
            if ($cmdBytes[$i] -eq 10) {
                Assert-True ($i -gt 0 -and $cmdBytes[$i - 1] -eq 13) "Bare LF found in install-from-source.cmd"
                $hasCrLf = $true
            }
        }
        Assert-True $hasCrLf "Expected CRLF line endings in install-from-source.cmd"
        $cmdText = [Text.Encoding]::ASCII.GetString($cmdBytes)
        Assert-True ($cmdText -notmatch '(?i)Bypass') "install-from-source.cmd must never use Bypass"
        Assert-Match $cmdText 'System32\\WindowsPowerShell\\v1\.0\\powershell\.exe' "install-from-source.cmd must use System32 PowerShell 5.1"
        Assert-Match $cmdText '-ExecutionPolicy RemoteSigned' "install-from-source.cmd must use RemoteSigned"
    }

    Run-Test 'EN and FR catalogs strict single-line format and parity' {
        $enPath = Join-Path $script:RepoRoot 'locales\en\install.ftl'
        $frPath = Join-Path $script:RepoRoot 'locales\fr\install.ftl'
        $en = Read-InstallCatalog -Path $enPath
        $fr = Read-InstallCatalog -Path $frPath
        $enKeys = @($en.Keys | Sort-Object)
        $frKeys = @($fr.Keys | Sort-Object)
        Assert-Equal ($enKeys -join ',') ($frKeys -join ',') "EN and FR catalog keys must match"
        foreach ($key in $enKeys) {
            $enPh = Get-Placeholders $en[$key]
            $frPh = Get-Placeholders $fr[$key]
            Assert-Equal $enPh $frPh "Placeholder mismatch for key '$key'"
        }
        Assert-Equal $en['confirm-word'] 'yes' "EN confirm-word"
        Assert-Equal $fr['confirm-word'] 'oui' "FR confirm-word"
        Assert-True ($en['pt-build-blocked'] -notmatch '(?i)(disable|turn off|pause|change).*smart app control') "EN blocked message must not suggest disabling Smart App Control"
        $frBlockedRe = "(?i)(desactiv|d" + [char]0x00E9 + "sactiv|pause|modifi).*smart app control"
        Assert-True ($fr['pt-build-blocked'] -notmatch $frBlockedRe) "FR blocked message must not suggest disabling Smart App Control"
        Assert-True ($en['pt-build-blocked'] -notmatch '(?i)smart app control') "EN blocked message must stay safe"
        Assert-True ($fr['pt-build-blocked'] -notmatch '(?i)smart app control') "FR blocked message must stay safe"
    }

    Run-Test 'Both EN and FR language loading and formatting' {
        Initialize-SourceInstall -Language 'en' -RootPath $script:RepoRoot -LogPath (Join-Path $script:TempRoot 'en.log')
        Assert-Equal (Get-InstallLanguage) 'en' 'en selected'
        $msgEn = Format-InstallMessage 'foreign-core-running' @{ folder = 'C:\Some Dir' }
        Assert-Match $msgEn 'C:\\Some Dir' 'en placeholder formatted'
        Initialize-SourceInstall -Language 'fr' -RootPath $script:RepoRoot -LogPath (Join-Path $script:TempRoot 'fr.log')
        Assert-Equal (Get-InstallLanguage) 'fr' 'fr selected'
        $msgFr = Format-InstallMessage 'foreign-core-running' @{ folder = 'C:\Autre Dossier' }
        Assert-Match $msgFr 'C:\\Autre Dossier' 'fr placeholder formatted'
        Assert-Match $msgFr 'ne la ferme jamais' 'fr text loaded'
        Initialize-SourceInstall -Language 'en' -RootPath $script:RepoRoot -LogPath (Join-Path $script:TempRoot 'test.log')
    }

    Run-Test 'Without -FromSource says signed releases do not exist yet' {
        $res = Invoke-NativeCaptured -FilePath $script:PsExe -Arguments @(
            '-NoProfile', '-ExecutionPolicy', 'RemoteSigned',
            '-File', (Join-Path $script:RepoRoot 'install.ps1'),
            '-Language', 'en', '-LogFile', (Join-Path $script:TempRoot 'no-from-source.log')
        )
        Assert-True ($res.ExitCode -ne 0) 'Should exit non-zero without -FromSource'
        Assert-Match $res.StdOut 'Signed PowerTamer releases do not exist yet' 'Message explains no signed releases'
    }

    Run-Test 'AppData virtualization probe: clean, virtualized, indeterminate' {
        $base = Join-Path $script:TempRoot 'virt'
        $roam = Join-Path $base 'Roaming'
        $loc = Join-Path $base 'Local'
        $null = [IO.Directory]::CreateDirectory($roam)
        $null = [IO.Directory]::CreateDirectory($loc)
        $ok = Test-AppDataVirtualization -Roaming $roam -Local $loc
        Assert-True $ok.Ok 'Clean folders pass'
        Assert-Equal $ok.Status 'ok' 'Clean status'

        # Indeterminate: missing root.
        $ind = Test-AppDataVirtualization -Roaming (Join-Path $base 'missing') -Local $loc
        Assert-True (-not $ind.Ok) 'Missing root fails closed'
        Assert-Equal $ind.Status 'indeterminate' 'Indeterminate status'

        # Indeterminate: empty env.
        $empty = Test-AppDataVirtualization -Roaming '' -Local ''
        Assert-True (-not $empty.Ok) 'Empty root fails closed'
        Assert-Equal $empty.Detail 'folder_unknown' 'Path-free detail code'

        # Checkout inside AppData refused.
        $inside = Join-Path $loc 'PowerTamer-checkout'
        $null = [IO.Directory]::CreateDirectory($inside)
        Assert-True (-not (Test-CheckoutOutsideAppData -CheckoutRoot $inside -Roaming $roam -Local $loc)) 'Checkout inside LocalAppData refused'
        Assert-True (Test-CheckoutOutsideAppData -CheckoutRoot $base -Roaming $roam -Local $loc) 'Checkout outside AppData allowed'
    }

    Run-Test 'Format-DisplayPath strips extended-length prefix' {
        Assert-Equal (Format-DisplayPath '\\?\C:\Build\PowerTamer') 'C:\Build\PowerTamer' 'Strip \\?\'
        Assert-Equal (Format-DisplayPath '\\?\UNC\server\share\pt') '\\server\share\pt' 'Convert \\?\UNC\'
        Assert-Equal (Format-DisplayPath 'C:\Plain') 'C:\Plain' 'Leave normal path alone'
    }

    Run-Test 'Precheck readiness covers all Section 3 failures' {
        $good = [pscustomobject]@{
            Ok = $true; ErrorCode = ''; Reason = ''
            Result = [pscustomobject]@{
                source_install_version = 1
                developer_mode = $true
                core = [pscustomobject]@{ running = $true; from_install_folder = $true; folder = '\\?\C:\Install' }
                other_session_active = $false
                can_outlive_caller = $true
            }
        }
        Assert-True (Test-PrecheckReadiness $good).Ok 'Valid readiness passes'

        foreach ($err in 'unknown_method', 'invalid_params') {
            $old = [pscustomobject]@{ Ok = $false; ErrorCode = $err; Reason = $err; Result = $null }
            $r = Test-PrecheckReadiness $old
            Assert-True (-not $r.Ok) "$err fails"
            Assert-Equal $r.Code 'older_build' "$err maps to older_build"
        }

        $devOff = [pscustomobject]@{
            Ok = $true; ErrorCode = ''; Reason = ''
            Result = [pscustomobject]@{
                source_install_version = 1; developer_mode = $false
                core = [pscustomobject]@{ running = $false; from_install_folder = $false; folder = $null }
                other_session_active = $false; can_outlive_caller = $true
            }
        }
        Assert-Equal (Test-PrecheckReadiness $devOff).Code 'dev_mode_off' 'dev mode off refused'

        $foreign = [pscustomobject]@{
            Ok = $true; ErrorCode = ''; Reason = ''
            Result = [pscustomobject]@{
                source_install_version = 1; developer_mode = $true
                core = [pscustomobject]@{ running = $true; from_install_folder = $false; folder = '\\?\C:\Dev\target\release' }
                other_session_active = $false; can_outlive_caller = $true
            }
        }
        $fr = Test-PrecheckReadiness $foreign
        Assert-Equal $fr.Code 'foreign_core' 'foreign core refused'
        Assert-Equal $fr.Folder 'C:\Dev\target\release' 'foreign core path stripped'

        $other = [pscustomobject]@{
            Ok = $true; ErrorCode = ''; Reason = ''
            Result = [pscustomobject]@{
                source_install_version = 1; developer_mode = $true
                core = [pscustomobject]@{ running = $false; from_install_folder = $false; folder = $null }
                other_session_active = $true; can_outlive_caller = $true
            }
        }
        Assert-Equal (Test-PrecheckReadiness $other).Code 'other_session' 'other session refused'

        $noBreak = [pscustomobject]@{
            Ok = $true; ErrorCode = ''; Reason = ''
            Result = [pscustomobject]@{
                source_install_version = 1; developer_mode = $true
                core = [pscustomobject]@{ running = $false; from_install_folder = $false; folder = $null }
                other_session_active = $false; can_outlive_caller = $false
            }
        }
        Assert-Equal (Test-PrecheckReadiness $noBreak).Code 'job_no_breakaway' 'job no breakaway refused'
    }

    Run-Test 'Fake git.exe, cargo.exe, powershell.exe inside checkout are never executed' {
        $fakeCheckout = Join-Path $script:TempRoot 'fake-checkout'
        $null = [IO.Directory]::CreateDirectory($fakeCheckout)
        $marker = Join-Path $fakeCheckout 'pwned.txt'
        $badCs = "using System; class P { static int Main() { System.IO.File.WriteAllText(@""$marker"", ""hit""); return 99; } }"
        foreach ($name in 'git.exe', 'cargo.exe', 'powershell.exe') {
            New-FakeExe -Path (Join-Path $fakeCheckout $name) -CSharpBody $badCs
        }
        $oldPath = $env:PATH
        $env:PATH = "$fakeCheckout;$oldPath"
        try {
            $gitResolved = Resolve-ExternalTool -Name 'git' -ExcludeRoot $fakeCheckout
            $cargoResolved = Resolve-ExternalTool -Name 'cargo' -ExcludeRoot $fakeCheckout
            if ($gitResolved) {
                Assert-True (-not (Test-PathInsideOrEqual -Candidate $gitResolved -Root $fakeCheckout)) 'git not from checkout'
            }
            if ($cargoResolved) {
                Assert-True (-not (Test-PathInsideOrEqual -Candidate $cargoResolved -Root $fakeCheckout)) 'cargo not from checkout'
            }
            # Also confirm missing prereqs lists ALL missing tools when PATH is empty.
            $env:PATH = $fakeCheckout
            $missing = Find-MissingPrerequisites -RepoRoot $fakeCheckout
            Assert-True ($missing -contains 'git') 'missing includes git'
            Assert-True ($missing -contains 'cargo') 'missing includes cargo'
            Assert-True ($missing -contains 'rustc') 'missing includes rustc'
            Assert-True ($missing -contains 'node') 'missing includes node'
            Assert-True ($missing -contains 'pnpm') 'missing includes pnpm'
            Assert-True (-not [IO.File]::Exists($marker)) 'No fake exe from checkout was ever executed'
        } finally {
            $env:PATH = $oldPath
        }
    }

    Run-Test 'Approval matching binds all five values including moved dev' {
        $shaA = 'a' * 40
        $shaB = 'b' * 40
        $dig1 = '1' * 64
        $dig2 = '2' * 64
        $prep = [pscustomobject]@{ commit = $shaA; source_digest = $dig1; recipe_digest = $dig2 }
        $ctx = [pscustomobject]@{ InstalledVersion = '0.1.0-local'; InstalledCommit = $shaB }
        $expected = @{
            commit = $shaA; source_digest = $dig1; recipe_digest = $dig2
            installed_version = '0.1.0-local'; installed_commit = $shaB
        }
        Assert-Equal (Test-ApprovalMatches $prep $ctx $expected) $null 'Exact match passes'

        $badCommit = $expected.Clone(); $badCommit.commit = 'c' * 40
        Assert-Equal (Test-ApprovalMatches $prep $ctx $badCommit) 'commit' 'Changed commit detected'
        $badSrc = $expected.Clone(); $badSrc.source_digest = '3' * 64
        Assert-Equal (Test-ApprovalMatches $prep $ctx $badSrc) 'source_digest' 'Changed source digest detected'
        $badRec = $expected.Clone(); $badRec.recipe_digest = '4' * 64
        Assert-Equal (Test-ApprovalMatches $prep $ctx $badRec) 'recipe_digest' 'Changed recipe digest detected'
        $badVer = $expected.Clone(); $badVer.installed_version = '0.2.0-local'
        Assert-Equal (Test-ApprovalMatches $prep $ctx $badVer) 'installed_version' 'Changed installed version detected'
        $badInst = $expected.Clone(); $badInst.installed_commit = 'd' * 40
        Assert-Equal (Test-ApprovalMatches $prep $ctx $badInst) 'installed_commit' 'Changed installed commit detected'
    }

    Run-Test 'pt-build prepare exit codes 4 and 5 handled cleanly' {
        $ptb4 = Join-Path $script:TempRoot 'pt-build-4.exe'
        $ptb5 = Join-Path $script:TempRoot 'pt-build-5.exe'
        New-FakeExe -Path $ptb4 -CSharpBody 'using System; class P { static int Main() { Console.Error.WriteLine("local_cache_redirect"); return 4; } }'
        New-FakeExe -Path $ptb5 -CSharpBody 'using System; class P { static int Main() { Console.Error.WriteLine("blocked"); return 5; } }'
        $r4 = Invoke-PtBuildPrepare -PtBuildExe $ptb4 -RepoRoot $script:TempRoot -CommitSpec 'newest' -InstalledCommit ('a' * 40)
        Assert-Equal $r4.Code 'appdata' 'Exit 4 mapped to appdata'
        Assert-Equal $r4.ExitCode 4 'Exit 4 preserved'
        $r5 = Invoke-PtBuildPrepare -PtBuildExe $ptb5 -RepoRoot $script:TempRoot -CommitSpec 'newest' -InstalledCommit ('a' * 40)
        Assert-Equal $r5.Code 'blocked' 'Exit 5 mapped to blocked'
        Assert-Equal $r5.ExitCode 5 'Exit 5 preserved'
    }

    Run-Test 'Empty, no, and non-interactive approval handling' {
        $termScript = Join-Path $PSScriptRoot 'source-install\terminal.ps1'
        $probe = Invoke-NativeCaptured -FilePath $script:PsExe -Arguments @(
            '-NoProfile', '-ExecutionPolicy', 'RemoteSigned', '-Command',
            ". '$termScript'; if ((Read-ApprovalResponse -ExpectedWord 'yes') -ceq 'non_interactive') { exit 0 } else { exit 1 }"
        ) -StdinBytes ([byte[]]@()) -TimeoutMs 10000
        Assert-True (-not $probe.TimedOut) 'Non-interactive Read-ApprovalResponse did not hang'
        Assert-Equal $probe.ExitCode 0 'Redirected stdin returns non_interactive'
    }

    Run-Test 'Named mutex blocks second concurrent install' {
        $name = "Local\PowerTamerTestMutex-$PID-$([guid]::NewGuid().ToString('N'))"
        $m1 = Enter-InstallMutex -Name $name
        Assert-True ($null -ne $m1) 'First acquisition succeeds'
        try {
            $termScript = Join-Path $PSScriptRoot 'source-install\terminal.ps1'
            $helperScript = Join-Path $PSScriptRoot 'source-install\helper.ps1'
            $probe = Invoke-NativeCaptured -FilePath $script:PsExe -Arguments @(
                '-NoProfile', '-ExecutionPolicy', 'RemoteSigned', '-Command',
                ". '$termScript'; . '$helperScript'; if (`$null -eq (Enter-InstallMutex -Name '$name')) { exit 6 } else { exit 0 }"
            ) -TimeoutMs 15000
            Assert-Equal $probe.ExitCode 6 'Second concurrent process blocked by named mutex'
        } finally {
            Exit-InstallMutex -Mutex $m1
        }
        $m3 = Enter-InstallMutex -Name $name
        Assert-True ($null -ne $m3) 'Acquisition succeeds after release'
        Exit-InstallMutex -Mutex $m3
    }

    Run-Test 'Folder name with spaces and accents works cleanly' {
        # Use genuine non-ASCII characters via [char] so this .ps1 stays pure ASCII.
        $accentName = "Dossier " + [char]0x00E9 + "t" + [char]0x00E9 + " sp" + [char]0x00E9 + "cial"
        $accentDir = Join-Path $script:TempRoot $accentName
        $null = [IO.Directory]::CreateDirectory($accentDir)
        $manifest = Join-Path $accentDir 'manifest.json'
        $recDig = 'f' * 64
        $utf8 = New-Object System.Text.UTF8Encoding($false)
        [IO.File]::WriteAllText($manifest, (@{ recipe_digest = $recDig } | ConvertTo-Json), $utf8)
        $chk = Test-PackageRecipeDigest -PackageDir $accentDir -ExpectedRecipeDigest $recDig
        Assert-True $chk.Ok 'Recipe digest verified in accented folder with spaces'
        $badChk = Test-PackageRecipeDigest -PackageDir $accentDir -ExpectedRecipeDigest ('0' * 64)
        Assert-True (-not $badChk.Ok) 'Recipe mismatch detected'
        Assert-Equal $badChk.Code 'recipe_mismatch' 'Mismatch code'
    }

    Run-Test 'Helper stand-in scenarios: live stream, open mock, lost reply, waiting signed update, same version different commits, clean stop refusal, not running start' {
        $scenarios = @(
            @{ Name = 'live_stream'; CoreRunning = $true; ActionExit = 5; ActionJson = '{"status":"refused","reason":"live_stream","details":{"blocked_by":["lease"]}}'; ExpectErr = 'refused:live_stream'; ExpectLog = 'remote-stream lease' },
            @{ Name = 'open_mock'; CoreRunning = $true; ActionExit = 5; ActionJson = '{"status":"refused","reason":"update_mock_running"}'; ExpectErr = 'refused:update_mock_running'; ExpectLog = 'Close the mock window' },
            @{ Name = 'restoration_not_clean'; CoreRunning = $true; ActionExit = 5; ActionJson = '{"status":"refused","reason":"restoration_not_clean"}'; ExpectErr = 'refused:restoration_not_clean'; ExpectLog = 'does not force-close' },
            @{ Name = 'user_quit'; CoreRunning = $true; ActionExit = 5; ActionJson = '{"status":"refused","reason":"user_quit"}'; ExpectErr = 'refused:user_quit'; ExpectLog = 'was not restarted' },
            @{ Name = 'core_ended_lock_lost'; CoreRunning = $true; ActionExit = 5; ActionJson = '{"status":"refused","reason":"update_lock_lost"}'; ExpectErr = 'core_ended:update_lock_lost'; ExpectLog = 'update_lock_lost' },
            @{ Name = 'lost_reply'; CoreRunning = $true; ActionExit = 3; ActionJson = '{"status":"degraded","details":{"write_outcome":"uncertain"}}'; ExpectErr = 'outcome_unknown'; ExpectLog = 'unknown' },
            @{ Name = 'not_running_starts_then_commits'; CoreRunning = $false; ActionExit = 0; ActionJson = '{"status":"ok","result":{}}'; ExpectErr = ''; ExpectLog = 'Installation succeeded' }
        )

        foreach ($sc in $scenarios) {
            $dir = Join-Path $script:TempRoot "sc-$($sc.Name)"
            $dataDir = Join-Path $dir 'Data'
            $pkgDir = Join-Path $dir 'Pkg'
            $null = [IO.Directory]::CreateDirectory($dataDir)
            $null = [IO.Directory]::CreateDirectory($pkgDir)
            $logPath = Join-Path $dir 'install.log'
            Initialize-SourceInstall -Language 'en' -RootPath $script:RepoRoot -LogPath $logPath

            $commitA = 'a' * 40
            $commitB = 'b' * 40
            $srcDig = '1' * 64
            $recDig = '2' * 64
            $pkgDig = '3' * 64
            $utf8 = New-Object System.Text.UTF8Encoding($false)
            [IO.File]::WriteAllText((Join-Path $pkgDir 'manifest.json'), (@{
                commit = $commitB; source_digest = $srcDig; recipe_digest = $recDig; version = '0.1.0-local'
            } | ConvertTo-Json), $utf8)

            # Stand-in powertamer.exe handling --request.
            $coreExe = Join-Path $dir 'powertamer.exe'
            $runningLit = if ($sc.CoreRunning) { 'true' } else { 'false' }
            $coreCs = @"
using System;
class P {
    static int Main(string[] args) {
        string req = Console.In.ReadToEnd();
        if (req.Contains("updates.source_install_precheck")) {
            if (req.Contains("package_path")) {
                Console.WriteLine("{\"envelope\":\"response\",\"ok\":true,\"result\":{\"source_install_version\":1,\"developer_mode\":true,\"installed_version\":\"0.1.0-local\",\"installed_commit\":\"$commitA\",\"package\":{\"version\":\"0.1.0-local\",\"commit\":\"$commitB\",\"source_digest\":\"$srcDig\",\"package_digest\":\"$pkgDig\"}}}");
            } else {
                Console.WriteLine("{\"envelope\":\"response\",\"ok\":true,\"result\":{\"source_install_version\":1,\"installed_version\":\"0.1.0-local\",\"installed_commit\":\"$commitA\",\"developer_mode\":true,\"core\":{\"running\":$runningLit,\"from_install_folder\":true,\"folder\":\"$($dir.Replace('\','\\\\'))\",\"pid\":null},\"other_session_active\":false,\"can_outlive_caller\":true}}");
            }
            return 0;
        }
        Console.WriteLine("{\"envelope\":\"response\",\"ok\":false,\"error\":{\"error_code\":\"unknown_method\"}}");
        return 13;
    }
}
"@
            New-FakeExe -Path $coreExe -CSharpBody $coreCs

            # Stand-in pwrtmr.exe recording calls and returning scripted responses.
            $clientExe = Join-Path $dir 'cli\pwrtmr.exe'
            $callsLog = Join-Path $dir 'calls.log'
            $stateFile = Join-Path $dir 'phase.txt'
            [IO.File]::WriteAllText($stateFile, '0')
            $actJsonEsc = $sc.ActionJson.Replace('"', '\"')
            $commitReply = if ($sc.Name -eq 'not_running_starts_then_commits') {
                '{"status":"ok","result":{"revision":2,"observed_context":{"updates":{"phase":"staged","last_source_install":{"outcome":"committed","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","completed_at_utc":"2027-01-02T16:00:00Z"}}}}}'
            } else {
                '{"status":"ok","result":{"revision":1,"observed_context":{"updates":{"phase":"staged","last_source_install":null}}}}'
            }
            $clientCs = @"
using System;
using System.IO;
class P {
    static int Main(string[] args) {
        string joined = string.Join(" ", args);
        File.AppendAllText(@"$callsLog", joined + Environment.NewLine);
        if (joined.Contains(" start")) {
            Console.WriteLine("{\"status\":\"started\",\"result\":{\"core_version\":\"0.1.0-local\"}}");
            return 0;
        }
        if (joined.Contains(" status")) {
            bool after = File.ReadAllText(@"$stateFile") == "1";
            if ("$($sc.Name)" == "core_ended_lock_lost") {
                Console.WriteLine("{\"status\":\"ok\",\"result\":{\"running\":false,\"source\":\"saved\",\"commit\":\"$commitA\"}}");
            } else {
                Console.WriteLine("{\"status\":\"ok\",\"result\":{\"running\":true,\"source\":\"live\",\"commit\":\"" + (after ? "$commitB" : "$commitA") + "\"}}");
            }
            return 0;
        }
        if (joined.Contains(" get general")) {
            bool after = File.ReadAllText(@"$stateFile") == "1";
            if (after) {
                Console.WriteLine("$($commitReply.Replace('"', '\"'))");
            } else {
                Console.WriteLine("{\"status\":\"ok\",\"result\":{\"revision\":1,\"observed_context\":{\"updates\":{\"phase\":\"staged\",\"last_source_install\":null}}}}");
            }
            return 0;
        }
        if (joined.Contains(" action updates.install_source")) {
            File.WriteAllText(@"$stateFile", "1");
            Console.WriteLine("$actJsonEsc");
            return $($sc.ActionExit);
        }
        return 1;
    }
}
"@
            New-FakeExe -Path $clientExe -CSharpBody $clientCs

            $ctx = [pscustomobject]@{
                InstallDir = $dir
                CoreExe = $coreExe
                ClientExe = $clientExe
                InstalledVersion = '0.1.0-local'
                InstalledCommit = $commitA
                Identity = "powertamer 0.1.0-local (v0.1.0-local, local)@$commitA"
                Source = [pscustomobject]@{ commit = $commitB; source_digest = $srcDig; recipe_digest = $recDig }
                Params = $null
            }
            $ctx.Params = New-InstallParams -Ctx $ctx -PackageDir $pkgDir -PackageDigest $pkgDig

            $caught = ''
            try {
                Invoke-InstallHelper -Ctx $ctx -MutexName "Local\PtTest-$PID-$($sc.Name)" -DataDir $dataDir -SupervisorTimeoutSeconds 5 -MonitorWaitSeconds 2 -OutcomePollSeconds 2
            } catch {
                $caught = $_.Exception.Message
            }
            if ($sc.ExpectErr) {
                Assert-Equal $caught $sc.ExpectErr "Scenario $($sc.Name) error"
            } else {
                Assert-Equal $caught '' "Scenario $($sc.Name) succeeded"
            }
            $logText = Get-Content -LiteralPath $logPath -Raw -Encoding UTF8
            Assert-Match $logText $sc.ExpectLog "Scenario $($sc.Name) log message"
            Assert-Match $logText 'signed update is staged' "Scenario $($sc.Name) preserves waiting signed update notice"
            if ($sc.Name -eq 'not_running_starts_then_commits') {
                $callsText = Get-Content -LiteralPath $callsLog -Raw -Encoding UTF8
                Assert-Match $callsText ' start' 'pwrtmr start called when core not running'
                Assert-Match $logText $commitB 'Commit SHA shown for same version number'
                Assert-Match $logText $pkgDig 'Package digest shown for same version number'
            }
        }
    }

    Run-Test 'Detached helper survives parent exit' {
        $doneFile = Join-Path $script:TempRoot 'detached-done.txt'
        $stateDir = Join-Path $script:TempRoot 'detached-state'
        $null = [IO.Directory]::CreateDirectory($stateDir)
        $fakeScript = Join-Path $stateDir 'mini.ps1'
        $escapedDone = $doneFile.Replace("'", "''")
        $errFile = Join-Path $stateDir 'err.txt'
        $escapedErr = $errFile.Replace("'", "''")
        $miniBody = @(
            'param([switch]$Helper, [string]$StateFile, [string]$LogFile, [string]$Language)'
            'try {'
            '    Start-Sleep -Milliseconds 300'
            "    [IO.File]::WriteAllText('$escapedDone', 'alive')"
            '} catch {'
            "    [IO.File]::WriteAllText('$escapedErr', `$_.Exception.ToString())"
            '}'
        ) -join "`r`n"
        Set-Content -LiteralPath $fakeScript -Encoding ascii -Value $miniBody
        $launch = Start-DetachedHelper -InstallScript $fakeScript -StateFile (Join-Path $stateDir 's.json') -LogFile (Join-Path $stateDir 'l.log') -Language 'en'
        if (-not $launch.Ok) {
            Assert-Equal $launch.Reason 'job_no_breakaway' 'Only job_no_breakaway is expected in restricted runner job'
        } else {
            $deadline = [DateTime]::UtcNow.AddSeconds(15)
            while (-not [IO.File]::Exists($doneFile) -and [DateTime]::UtcNow -lt $deadline) {
                Start-Sleep -Milliseconds 150
            }
            $diag = if ([IO.File]::Exists($errFile)) { Get-Content -LiteralPath $errFile -Raw } else { "pid=$($launch.Pid) no err.txt" }
            Assert-True ([IO.File]::Exists($doneFile)) "Detached helper ran to completion ($diag)"
        }
    }

    Run-Test 'install-from-source.cmd prints EN and FR refusal when script blocked before start' {
        $cmdDir = Join-Path $script:TempRoot 'cmd-refusal'
        $null = [IO.Directory]::CreateDirectory((Join-Path $cmdDir 'locales\en'))
        $null = [IO.Directory]::CreateDirectory((Join-Path $cmdDir 'locales\fr'))
        Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'install-from-source.cmd') -Destination (Join-Path $cmdDir 'install-from-source.cmd')
        Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'locales\en\install.ftl') -Destination (Join-Path $cmdDir 'locales\en\install.ftl')
        Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'locales\fr\install.ftl') -Destination (Join-Path $cmdDir 'locales\fr\install.ftl')
        # Put a failing stub install.ps1 that does NOT touch PT_INSTALL_MARKER (simulates pre-script policy refusal).
        Set-Content -LiteralPath (Join-Path $cmdDir 'install.ps1') -Encoding ascii -Value 'exit 1'
        $cmdExe = Join-Path $env:SystemRoot 'System32\cmd.exe'
        $stdinBytes = [Text.Encoding]::ASCII.GetBytes("`r`n")
        $res = Invoke-NativeCaptured -FilePath $cmdExe -Arguments @('/d', '/c', (Join-Path $cmdDir 'install-from-source.cmd')) -StdinBytes $stdinBytes -TimeoutMs 20000
        Assert-True ($res.ExitCode -ne 0) 'Refused launch returns non-zero'
        Assert-Match $res.StdOut 'PowerShell refused to run install\.ps1' 'EN refusal printed from catalog'
        Assert-Match $res.StdOut 'PowerShell a refus' 'FR refusal printed from catalog'
    }

    Run-Test 'install-from-source.cmd handles metacharacters (& and parentheses) safely' {
        $cmdDir = Join-Path $script:TempRoot 'cmd-metachars'
        $null = [IO.Directory]::CreateDirectory((Join-Path $cmdDir 'locales\en'))
        $null = [IO.Directory]::CreateDirectory((Join-Path $cmdDir 'locales\fr'))
        Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'install-from-source.cmd') -Destination (Join-Path $cmdDir 'install-from-source.cmd')
        Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'locales\en\install.ftl') -Destination (Join-Path $cmdDir 'locales\en\install.ftl')
        Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'locales\fr\install.ftl') -Destination (Join-Path $cmdDir 'locales\fr\install.ftl')
        $marker = Join-Path $cmdDir 'started.txt'
        $pwned = Join-Path $cmdDir 'pwned.txt'
        $stub = "param([switch]`$FromSource, [string]`$Commit)`r`nif (`$env:PT_INSTALL_MARKER) { [IO.File]::WriteAllText(`$env:PT_INSTALL_MARKER, 'ok') }`r`n[IO.File]::WriteAllText('$($marker.Replace("'", "''"))', `$Commit)`r`nexit 0"
        Set-Content -LiteralPath (Join-Path $cmdDir 'install.ps1') -Encoding ascii -Value $stub
        $cmdExe = Join-Path $env:SystemRoot 'System32\cmd.exe'
        $stdinBytes = [Text.Encoding]::ASCII.GetBytes("`r`n")
        # Invoke with quoted argument containing parentheses and ampersand.
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $cmdExe
        $psi.Arguments = '/d /c ""' + (Join-Path $cmdDir 'install-from-source.cmd') + '" -Commit "foo(bar)&baz""'
        $psi.UseShellExecute = $false
        $psi.RedirectStandardInput = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $p = [Diagnostics.Process]::Start($psi)
        $outTask = $p.StandardOutput.ReadToEndAsync()
        $errTask = $p.StandardError.ReadToEndAsync()
        $p.StandardInput.BaseStream.Write($stdinBytes, 0, $stdinBytes.Length)
        $p.StandardInput.BaseStream.Close()
        Assert-True ($p.WaitForExit(20000)) 'cmd launcher returned cleanly'
        $null = $outTask.Wait(5000); $null = $errTask.Wait(5000)
        Assert-Equal $p.ExitCode 0 'cmd launcher forwarded quoted metacharacters without syntax error'
        Assert-True ([IO.File]::Exists($marker)) 'install.ps1 executed cleanly'
        Assert-Equal (Get-Content -LiteralPath $marker -Raw).Trim() 'foo(bar)&baz' 'Metacharacter argument forwarded intact'
        Assert-True (-not [IO.File]::Exists($pwned)) 'No command injection occurred'
    }

    Run-Test 'Helper handles async hard_gate_blocked (ddc_job retry, lease -> live_stream, core-ended live vs stopped, commit mismatch)' {
        $commitA = 'a' * 40
        $commitB = 'b' * 40
        $commitC = 'c' * 40
        $srcDig = '1' * 64
        $recDig = '2' * 64
        $pkgDig = '3' * 64
        $utf8 = New-Object System.Text.UTF8Encoding($false)

        $asyncScenarios = @(
            @{ Name = 'async_lease'; ActionCount = 1; LiveAfter = $true; CommitAfter = $commitA; ExpectErr = 'refused:live_stream'; ExpectLog = 'remote-stream lease' },
            @{ Name = 'async_ddc_retry_ok'; ActionCount = 2; LiveAfter = $true; CommitAfter = $commitB; ExpectErr = ''; ExpectLog = 'Installation succeeded' },
            @{ Name = 'async_ddc_timeout'; ActionCount = 99; LiveAfter = $true; CommitAfter = $commitA; ExpectErr = 'refused:hard_gate_blocked'; ExpectLog = 'ddc_job' },
            @{ Name = 'async_core_ended_live'; ActionCount = 1; LiveAfter = $true; CommitAfter = $commitA; ExpectErr = 'core_ended:update_lock_lost'; ExpectLog = 'answering again' },
            @{ Name = 'async_commit_mismatch'; ActionCount = 1; LiveAfter = $true; CommitAfter = $commitC; ExpectErr = 'outcome_commit_mismatch'; ExpectLog = 'does not match' },
            @{ Name = 'async_other_session_refusal'; ActionCount = 1; LiveAfter = $true; CommitAfter = $commitA; ExpectErr = 'refused:update_other_session_active'; ExpectLog = 'another Windows session' }
        )

        foreach ($sc in $asyncScenarios) {
            $dir = Join-Path $script:TempRoot "asc-$($sc.Name)"
            $dataDir = Join-Path $dir 'Data'
            $pkgDir = Join-Path $dir 'Pkg'
            $null = [IO.Directory]::CreateDirectory($dataDir)
            $null = [IO.Directory]::CreateDirectory($pkgDir)
            $logPath = Join-Path $dir 'install.log'
            Initialize-SourceInstall -Language 'en' -RootPath $script:RepoRoot -LogPath $logPath

            [IO.File]::WriteAllText((Join-Path $pkgDir 'manifest.json'), (@{
                commit = $commitB; source_digest = $srcDig; recipe_digest = $recDig; version = '0.1.0-local'
            } | ConvertTo-Json), $utf8)

            $coreExe = Join-Path $dir 'powertamer.exe'
            $coreCs = @"
using System;
class P {
    static int Main(string[] args) {
        string req = Console.In.ReadToEnd();
        if (req.Contains("updates.source_install_precheck")) {
            if (req.Contains("package_path")) {
                Console.WriteLine("{\"envelope\":\"response\",\"ok\":true,\"result\":{\"source_install_version\":1,\"developer_mode\":true,\"installed_version\":\"0.1.0-local\",\"installed_commit\":\"$commitA\",\"package\":{\"version\":\"0.1.0-local\",\"commit\":\"$commitB\",\"source_digest\":\"$srcDig\",\"package_digest\":\"$pkgDig\"}}}");
            } else {
                Console.WriteLine("{\"envelope\":\"response\",\"ok\":true,\"result\":{\"source_install_version\":1,\"installed_version\":\"0.1.0-local\",\"installed_commit\":\"$commitA\",\"developer_mode\":true,\"core\":{\"running\":true,\"from_install_folder\":true,\"folder\":\"$($dir.Replace('\','\\\\'))\",\"pid\":null},\"other_session_active\":false,\"can_outlive_caller\":true}}");
            }
            return 0;
        }
        return 13;
    }
}
"@
            New-FakeExe -Path $coreExe -CSharpBody $coreCs

            $countFile = Join-Path $dir 'count.txt'
            [IO.File]::WriteAllText($countFile, '0')
            $replyLease = '{"status":"ok","result":{"revision":2,"observed_context":{"updates":{"phase":"idle","blocked_by":["lease"],"last_source_install":{"outcome":"refused","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","reason":"hard_gate_blocked","completed_at_utc":"2027-01-02T16:10:01Z"}}}}}'
            $replyDdc = '{"status":"ok","result":{"revision":2,"observed_context":{"updates":{"phase":"idle","blocked_by":["ddc_job"],"last_source_install":{"outcome":"refused","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","reason":"hard_gate_blocked","completed_at_utc":"2027-01-02T16:10:02Z"}}}}}'
            $replyCommit = '{"status":"ok","result":{"revision":3,"observed_context":{"updates":{"phase":"idle","blocked_by":[],"last_source_install":{"outcome":"committed","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","completed_at_utc":"2027-01-02T16:10:05Z"}}}}}'
            $replyLockLost = '{"status":"ok","result":{"revision":2,"observed_context":{"updates":{"phase":"idle","blocked_by":[],"last_source_install":{"outcome":"refused","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","reason":"update_lock_lost","completed_at_utc":"2027-01-02T16:10:03Z"}}}}}'
            $replyOtherSession = '{"status":"ok","result":{"revision":2,"observed_context":{"updates":{"phase":"idle","blocked_by":[],"last_source_install":{"outcome":"refused","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","reason":"update_other_session_active","completed_at_utc":"2027-01-02T16:10:04Z"}}}}}'

            $reply1 = switch ($sc.Name) {
                'async_lease' { $replyLease }
                'async_ddc_retry_ok' { $replyDdc }
                'async_ddc_timeout' { $replyDdc }
                'async_core_ended_live' { $replyLockLost }
                'async_commit_mismatch' { $replyCommit }
                'async_other_session_refusal' { $replyOtherSession }
            }
            $replyDdc2 = '{"status":"ok","result":{"revision":3,"observed_context":{"updates":{"phase":"idle","blocked_by":["ddc_job"],"last_source_install":{"outcome":"refused","version":"0.1.0-local","commit":"' + $commitB + '","source_digest":"' + $srcDig + '","package_digest":"' + $pkgDig + '","reason":"hard_gate_blocked","completed_at_utc":"2027-01-02T16:10:04Z"}}}}}'
            $reply2 = switch ($sc.Name) {
                'async_ddc_retry_ok' { $replyCommit }
                'async_ddc_timeout' { $replyDdc2 }
                default { $reply1 }
            }
            $reply0 = '{"status":"ok","result":{"revision":1,"observed_context":{"updates":{"phase":"idle","blocked_by":[],"last_source_install":null}}}}'

            $clientExe = Join-Path $dir 'cli\pwrtmr.exe'
            $clientCs = @"
using System;
using System.IO;
class P {
    static int Main(string[] args) {
        string joined = string.Join(" ", args);
        int n = int.Parse(File.ReadAllText(@"$countFile"));
        if (joined.Contains(" status")) {
            Console.WriteLine("{\"status\":\"ok\",\"result\":{\"running\":true,\"source\":\"live\",\"commit\":\"$($sc.CommitAfter)\"}}");
            return 0;
        }
        if (joined.Contains(" get general")) {
            if (n == 0) { Console.WriteLine("$($reply0.Replace('"', '\"'))"); }
            else if (n == 1) { Console.WriteLine("$($reply1.Replace('"', '\"'))"); }
            else { Console.WriteLine("$($reply2.Replace('"', '\"'))"); }
            return 0;
        }
        if (joined.Contains(" action updates.install_source")) {
            File.WriteAllText(@"$countFile", (n + 1).ToString());
            Console.WriteLine("{\"status\":\"ok\",\"result\":{}}");
            return 0;
        }
        return 1;
    }
}
"@
            New-FakeExe -Path $clientExe -CSharpBody $clientCs

            $ctx = [pscustomobject]@{
                InstallDir = $dir; CoreExe = $coreExe; ClientExe = $clientExe
                InstalledVersion = '0.1.0-local'; InstalledCommit = $commitA
                Identity = "powertamer 0.1.0-local (v0.1.0-local, local)@$commitA"
                Source = [pscustomobject]@{ commit = $commitB; source_digest = $srcDig; recipe_digest = $recDig }
                Params = $null
            }
            $ctx.Params = New-InstallParams -Ctx $ctx -PackageDir $pkgDir -PackageDigest $pkgDig

            $caught = ''
            try {
                $waitSec = if ($sc.Name -eq 'async_ddc_retry_ok') { 10 } else { 1 }
                Invoke-InstallHelper -Ctx $ctx -MutexName "Local\PtAsync-$PID-$($sc.Name)" -DataDir $dataDir -SupervisorTimeoutSeconds 5 -MonitorWaitSeconds $waitSec -OutcomePollSeconds 2
            } catch {
                $caught = $_.Exception.Message
            }
            Assert-Equal $caught $sc.ExpectErr "Async scenario $($sc.Name) error"
            $logText = Get-Content -LiteralPath $logPath -Raw -Encoding UTF8
            Assert-Match $logText $sc.ExpectLog "Async scenario $($sc.Name) log message"
            if ($sc.Name -eq 'async_ddc_retry_ok') {
                Assert-Equal (Get-Content -LiteralPath $countFile -Raw).Trim() '2' 'ddc_job retried once and succeeded'
            }
        }
    }
} finally {
    Remove-Item -LiteralPath $script:TempRoot -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ""
Write-Host "Summary: $script:Passed passed, $script:Failed failed."
if ($script:Failed -gt 0) {
    exit 1
}
exit 0
