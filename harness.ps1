$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
$PSVersionTable.PSVersion.ToString()
$D = 'C:\essai-300'
$script:failed = 0
function Check([string]$what, $ok) {
    if ($ok) { "  PASS $what" } else { "  FAIL $what"; $script:failed++ }
}
$null = New-Item -ItemType Directory $D
icacls $D /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
Copy-Item essai-300\* $D
Get-Content $D\SHA256SUMS.txt | ForEach-Object {
    $hash, $name = $_ -split '\s+', 2
    Check "hash of $name" ((Get-FileHash "$D\$name").Hash -eq $hash)
}
$con = "$env:RUNNER_TEMP\window.exe"
Add-Type -Path window.cs -OutputAssembly $con -OutputType ConsoleApplication
$cmdFile = "$D\essai-double-clic.cmd"

function Get-Runs { @(Get-CimInstance Win32_Process -Filter "Name = 'powershell.exe'" | Where-Object { $_.CommandLine -like '*essai.ps1*' }) }
function Get-Main { Get-Runs | Where-Object { $_.CommandLine -notlike '*-Witness*' } | Select-Object -First 1 }
function Read-Window($id) {
    & $con read $id "$env:RUNNER_TEMP\screen.txt" | Out-Null
    if ($LASTEXITCODE -ne 0) { return "[no console: $LASTEXITCODE]" }
    [IO.File]::ReadAllText("$env:RUNNER_TEMP\screen.txt")
}
function Wait-Text($id, [string]$text, [int]$seconds) {
    $limit = (Get-Date).AddSeconds($seconds)
    do {
        $screen = Read-Window $id
        if ($screen.Contains($text)) { return $screen }
        Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $limit)
    Write-Host "  (never saw: $text)"
    return $screen
}
# Outside the runner's job, as a double-click would be.
function Start-Outside([string]$line) {
    $started = Invoke-CimMethod Win32_Process -MethodName Create -Arguments @{ CommandLine = $line }
    if ($started.ReturnValue -ne 0) { throw "WMI: $($started.ReturnValue)" }
}
function Wait-Main {
    for ($i = 0; $i -lt 60; $i++) {
        $main = Get-Main
        if ($main) { return $main }
        Start-Sleep -Milliseconds 500
    }
    throw 'essai.ps1 did not start'
}
# The X of the window. Windows Terminal is the default terminal of the runner, so its window is the
# one that a person closes; the older console has a window of its own.
function Close-Window($main) {
    $new = @(& $con terminals | Where-Object { $script:terminals -notcontains $_ })
    if ($new.Count -gt 0) {
        foreach ($handle in $new) { & $con x-terminal $handle; Write-Host "  [X of Windows Terminal $handle] answer $LASTEXITCODE" }
    } else {
        $said = & $con x $main.ParentProcessId
        Write-Host "  [X] $said, answer $LASTEXITCODE"
    }
    for ($i = 0; $i -lt 40; $i++) {
        if (-not (Get-Process -Id $main.ParentProcessId, $main.ProcessId -ErrorAction SilentlyContinue)) { return $true }
        Start-Sleep -Milliseconds 500
    }
    return $false
}
function Clear-Runs {
    foreach ($run in Get-Runs) { Stop-Process -Id $run.ProcessId -Force -ErrorAction SilentlyContinue }
    Get-Process cmd, WindowsTerminal -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -gt $script:begin } | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
    Remove-Item $D\resultat*.txt -ErrorAction SilentlyContinue
    $script:terminals = @(& $con terminals)
}
$script:begin = Get-Date
$script:terminals = @(& $con terminals)
function Show([string]$name) {
    $path = "$D\$name"
    if (Test-Path $path) { "---- $name"; [IO.File]::ReadAllText($path); '----' } else { "---- $name : absent" }
}
function Get-Text([string]$name) { if (Test-Path "$D\$name") { [IO.File]::ReadAllText("$D\$name") } else { '' } }
$basic = "runas.exe /trustlevel:0x20000 /machine:amd64 `"cmd.exe /c $cmdFile`""
$before = @(Get-ChildItem $env:APPDATA, $env:LOCALAPPDATA -Force | ForEach-Object Name)

'=== A. Refused with "non"'
Start-Outside "cmd.exe /c $cmdFile"
$main = Wait-Main
$screen = Wait-Text $main.ProcessId 'pour commencer' 30
$screen
Check 'accents on the screen' ($screen.Contains('fenêtre à double-cliquer') -and $screen.Contains('Entrée'))
& $con type $main.ProcessId non
$screen = Wait-Text $main.ParentProcessId "rien n'a été fait" 20
$screen
Check 'says that nothing was done' $screen.Contains("rien n'a été fait")
Check 'no result file' (-not (Test-Path $D\resultat*.txt))
Check 'the window closes' (Close-Window $main)

Clear-Runs
'=== B. Administrator: it must stop'
Start-Outside "cmd.exe /c $cmdFile"
$main = Wait-Main
$null = Wait-Text $main.ProcessId 'pour commencer' 30
& $con type $main.ProcessId oui
$null = Wait-Text $main.ParentProcessId 'ARRÊT' 30
Show resultat.txt
Check 'stops for an administrator' (Get-Text resultat.txt).Contains('ARRÊT')
Check 'nothing after the stop' (-not (Get-Text resultat.txt).Contains('1. '))
$null = Close-Window $main

$round = 0
foreach ($line in $basic, "runas.exe /trustlevel:0x20000 /machine:amd64 `"conhost.exe cmd.exe /c $cmdFile`"") {
$round++
Clear-Runs
"=== C$round. Without administrator rights: $line"
Start-Outside $line
$main = Wait-Main
$null = Wait-Text $main.ProcessId 'pour commencer' 30
& $con type $main.ProcessId oui
Wait-Text $main.ProcessId 'Dernière étape' 200
Show resultat.txt
$text = Get-Text resultat.txt
Check '1. both real folders' ($text.Contains('1. Roaming : OUI') -and $text.Contains('1. Local : OUI'))
Check 'probe files deleted' (@(Get-ChildItem $env:APPDATA, $env:LOCALAPPDATA -Filter 'powertamer-essai-300-*').Count -eq 0)
Check 'accents in the result' $text.Contains('Fenêtre ouverte par')
Check 'ends with the line of question 3' $text.TrimEnd().EndsWith('une minute après la fermeture')
Check 'witness runs' (@(Get-Runs | Where-Object { $_.CommandLine -like '*-Witness*' }).Count -eq 1)
Check 'the window closes with its X' (Close-Window $main)
Start-Sleep -Seconds 3
Check 'essai.ps1 is gone' (-not (Get-Main))

"=== D$round. A second start too soon"
$script:terminals = @(& $con terminals)
Start-Outside $line
$second = Wait-Main
$null = Wait-Text $second.ProcessId 'pour commencer' 30
& $con type $second.ProcessId oui
$screen = Wait-Text $second.ParentProcessId "n'est pas fini" 20
Check 'refuses a second start' $screen.Contains("n'est pas fini")
$null = Close-Window $second
Start-Sleep -Seconds 35
Show resultat-fenetre.txt
Check '3. OUI, after the window closed' (Get-Text resultat-fenetre.txt).Contains('3. OUI')
Check 'witness ended by itself' (@(Get-Runs).Count -eq 0)
}
Clear-Runs

'=== E. Inside a job that forbids it (the runner''s own job), and tools of the repository present'
cmd /c "rustup toolchain install 1.100.0 --profile minimal --no-self-update 2>&1" | Select-Object -Last 2
cmd /c "npm install -g pnpm@10.28.0 2>&1"
runas.exe /trustlevel:0x20000 /machine:amd64 "cmd.exe /c $cmdFile" | Out-Null
$main = Wait-Main
$null = Wait-Text $main.ProcessId 'pour commencer' 30
& $con type $main.ProcessId oui
$null = Wait-Text $main.ParentProcessId '3. ' 200
Show resultat.txt
$text = Get-Text resultat.txt
Check '3. NON in a job' $text.Contains('3. NON')
Check 'cargo and rustc 1.100.0' ($text.Contains('cargo 1.100.0') -and $text.Contains('rustc 1.100.0'))
Check 'pnpm 10.28.0' $text.Contains('pnpm : OUI, 10.28.0')
$null = Close-Window $main

Clear-Runs
'=== F. AppData moved to private storage (stand-in for a packaged app)'
$private = "$env:LOCALAPPDATA\Packages\Essai300\LocalCache\Roaming"
$null = New-Item -ItemType Directory $private -Force
Set-Content $D\prive.cmd "@set `"APPDATA=$private`"`r`n@call `"$cmdFile`"" -Encoding Ascii
Start-Outside "runas.exe /trustlevel:0x20000 /machine:amd64 `"cmd.exe /c $D\prive.cmd`""
$main = Wait-Main
$null = Wait-Text $main.ProcessId 'pour commencer' 30
& $con type $main.ProcessId oui
$null = Wait-Text $main.ProcessId 'Dernière étape' 200
$text = Get-Text resultat.txt
$text
Check '1. Roaming : NON' $text.Contains('1. Roaming : NON')
Check '1. Local : OUI' $text.Contains('1. Local : OUI')
Check 'probe deleted' (@(Get-ChildItem $private).Count -eq 0)
$null = Close-Window $main

'=== G. A file marked as downloaded: PowerShell refuses it and the window stays'
Clear-Runs
Set-Content $D\essai.ps1 -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3"
$started = Invoke-CimMethod Win32_Process -MethodName Create -Arguments @{ CommandLine = "cmd.exe /c $cmdFile" }
$screen = Wait-Text $started.ProcessId "avant la fin" 30
$screen
Check 'the .cmd reports it' $screen.Contains("avant la fin")
Stop-Process -Id $started.ProcessId -Force

'=== Left in AppData'
Get-ChildItem $env:APPDATA, $env:LOCALAPPDATA -Force | Where-Object { $before -notcontains $_.Name } | ForEach-Object Name
"FAILED: $script:failed"
exit [int]($script:failed -gt 0)
