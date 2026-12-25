# PowerTamer, issue #300: one short trial of a window that the owner opens with a double-click.
# It answers three questions and writes them beside this file. It installs nothing, changes no
# setting, and neither reads, starts nor stops PowerTamer.
param([switch]$Witness, [int]$ScriptId, [int]$WindowId)

$ErrorActionPreference = 'Stop'
$utf8 = New-Object System.Text.UTF8Encoding $true
$result = Join-Path $PSScriptRoot 'resultat.txt'
$afterResult = Join-Path $PSScriptRoot 'resultat-fenetre.txt'

function Add-Line([string]$path, [string]$line) {
    # Another program, such as an antivirus, can hold the file for a moment.
    for ($n = 1; ; $n++) {
        try { [IO.File]::AppendAllText($path, $line + "`r`n", $utf8); return }
        catch { if ($n -ge 20) { throw }; Start-Sleep -Milliseconds 250 }
    }
}

# ---- The harmless program of question 3. It waits for the window to go, then says it is alive. ----
if ($Witness) {
    $only = New-Object Threading.Mutex $true, 'Local\PowerTamerEssai300' # Held until the end.
    $watched = @()
    foreach ($id in $ScriptId, $WindowId) {
        try {
            $process = [Diagnostics.Process]::GetProcessById($id)
            $null = $process.Handle # Keeps the number from being given to another program.
            $watched += $process
        } catch [ArgumentException] { } # Already gone.
    }
    Add-Line $afterResult 'Programme de test : démarré'
    $limit = [DateTime]::UtcNow.AddMinutes(10)
    while (@($watched | Where-Object { -not $_.HasExited }).Count -gt 0) {
        if ([DateTime]::UtcNow -gt $limit) {
            Add-Line $afterResult '3. INCONNU : la fenêtre est restée ouverte 10 minutes'
            exit 0
        }
        Start-Sleep -Seconds 1
    }
    Add-Line $afterResult 'Fenêtre : fermée'
    foreach ($seconds in 10, 20, 30) {
        Start-Sleep -Seconds 10
        Add-Line $afterResult "Programme de test : encore ouvert $seconds secondes après"
    }
    $terminals = @(Get-Process -Name WindowsTerminal -ErrorAction SilentlyContinue).Count
    Add-Line $afterResult "Windows Terminal encore ouvert : $terminals"
    Add-Line $afterResult '3. OUI : le programme est resté ouvert après la fermeture de la fenêtre'
    exit 0
}

function Write-Result([string]$line) {
    Write-Host $line
    Add-Line $result $line
}

# Runs a tool that is already installed and returns the first line of its answer, or the failure.
function Get-Answer([string]$file, [string]$arguments) {
    try {
        $start = New-Object Diagnostics.ProcessStartInfo $file, $arguments
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.WorkingDirectory = [Environment]::SystemDirectory
        $start.RedirectStandardInput = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $process = [Diagnostics.Process]::Start($start)
        $process.StandardInput.Close()
        $output = $process.StandardOutput.ReadToEndAsync()
        $null = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(30000)) {
            $process.Kill()
            return @{ Ok = $false; Text = 'pas de réponse en 30 secondes' }
        }
        if ($process.ExitCode -ne 0) {
            return @{ Ok = $false; Text = "erreur $($process.ExitCode)" }
        }
        if (-not $output.Wait(5000)) { return @{ Ok = $false; Text = 'réponse incomplète' } }
        return @{ Ok = $true; Text = ($output.Result.Trim() -split "`r?`n")[0] }
    } catch {
        return @{ Ok = $false; Text = 'ne démarre pas' }
    }
}

Write-Host ''
Write-Host 'PowerTamer : essai de la fenêtre à double-cliquer' -ForegroundColor Cyan
Write-Host ''
Write-Host "Cet essai n'installe rien, ne change aucun réglage et ne touche pas à PowerTamer."
Write-Host 'Il dure environ une minute. À la fin, il te demande de fermer cette fenêtre.'
Write-Host ''
if ((Read-Host 'Tape oui, puis Entrée, pour commencer').Trim() -ne 'oui') {
    Write-Host "D'accord, rien n'a été fait."
    exit 0
}
Write-Host ''

$other = $null
if ([Threading.Mutex]::TryOpenExisting('Local\PowerTamerEssai300', [ref]$other)) {
    Write-Host "L'essai précédent n'est pas fini. Ferme cette fenêtre, attends une minute et recommence."
    exit 0
}
foreach ($old in $result, $afterResult) {
    if ([IO.File]::Exists($old)) { [IO.File]::Delete($old) }
}
Add-Line $result "PowerTamer, essai du double-clic (#300), $([DateTime]::UtcNow.ToString('yyyy-MM-dd HH:mm')) UTC"

$user = New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())
if ($user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Result "ARRÊT : la fenêtre a les droits d'administrateur. Double-clique le fichier normalement."
    exit 0
}

# Same call as `pwrtmr start` (crates/pwrtmr/src/launch.rs): no inherited handle, outside the job.
# One difference: CREATE_NO_WINDOW instead of DETACHED_PROCESS, because PowerShell needs a console.
Add-Type -IgnoreWarnings -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class Essai300
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct StartupInfo
    {
        public int Size;
        public string Reserved, Desktop, Title;
        public int X, Y, Width, Height, Columns, Rows, Fill, Flags;
        public short ShowWindow, Reserved2Size;
        public IntPtr Reserved2, Input, Output, Error;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct ProcessInfo
    {
        public IntPtr Process, Thread;
        public int ProcessId, ThreadId;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    private static extern bool CreateProcessW(string application, StringBuilder command,
        IntPtr processAttributes, IntPtr threadAttributes, bool inherit, uint flags,
        IntPtr environment, string folder, ref StartupInfo startup, out ProcessInfo process);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    [DllImport("kernel32.dll")]
    private static extern IntPtr GetCurrentProcess();

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool IsProcessInJob(IntPtr process, IntPtr job, out bool inJob);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int GetCurrentPackageFullName(ref int length, StringBuilder name);

    public static bool ChildInJob;

    // 0 when the program started, otherwise the Windows error.
    public static int Start(string application, string arguments, string folder)
    {
        const uint BreakawayFromJob = 0x01000000, NoWindow = 0x08000000;
        const int ForceOffFeedback = 0x80;
        var startup = new StartupInfo();
        startup.Size = Marshal.SizeOf(typeof(StartupInfo));
        startup.Flags = ForceOffFeedback;
        ProcessInfo process;
        var command = new StringBuilder("\"" + application + "\" " + arguments);
        if (!CreateProcessW(application, command, IntPtr.Zero, IntPtr.Zero, false,
                BreakawayFromJob | NoWindow, IntPtr.Zero, folder, ref startup, out process))
            return Marshal.GetLastWin32Error();
        bool inJob;
        ChildInJob = !IsProcessInJob(process.Process, IntPtr.Zero, out inJob) || inJob;
        CloseHandle(process.Thread);
        CloseHandle(process.Process);
        return 0;
    }

    public static bool InJob()
    {
        bool inJob;
        return IsProcessInJob(GetCurrentProcess(), IntPtr.Zero, out inJob) && inJob;
    }

    // 15700 is APPMODEL_ERROR_NO_PACKAGE.
    public static bool Packaged()
    {
        int length = 0;
        return GetCurrentPackageFullName(ref length, null) != 15700;
    }
}
'@

# Who opened this window: only the names of the programs.
$names = @()
$parents = @()
$id = $PID
for ($i = 0; $i -lt 3; $i++) {
    $process = Get-CimInstance Win32_Process -Filter "ProcessId = $id"
    if ($null -eq $process) { break }
    $names += $process.Name
    $id = $process.ParentProcessId
    $parents += $id
}
Write-Result "Fenêtre ouverte par : $($names -join ' < ')"
Write-Result "Dans un paquet : $(if ([Essai300]::Packaged()) { 'oui' } else { 'non' }). Dans un job : $(if ([Essai300]::InJob()) { 'oui' } else { 'non' })."

# ---- 1. The real folders? The probe of AGENTS.md, in both folders. ----
Write-Result ''
$probe = "powertamer-essai-300-$([guid]::NewGuid().ToString('N')).txt"
foreach ($kind in 'Roaming', 'Local') {
    $root = if ($kind -eq 'Roaming') { $env:APPDATA } else { $env:LOCALAPPDATA }
    $file = Join-Path $root $probe
    try {
        [IO.File]::WriteAllText($file, 'PowerTamer trial, safe to delete')
        $private = @([IO.Directory]::GetDirectories((Join-Path $env:LOCALAPPDATA 'Packages')) |
            Where-Object { [IO.File]::Exists("$_\LocalCache\$kind\$probe") })
        if ($private.Count -gt 0) {
            Write-Result "1. $kind : NON, le fichier est parti dans un dossier privé"
        } elseif ([IO.File]::Exists($file)) {
            Write-Result "1. $kind : OUI, le vrai dossier"
        } else {
            Write-Result "1. $kind : INCONNU, le fichier a disparu"
        }
    } catch {
        Write-Result "1. $kind : INCONNU, $($_.Exception.GetBaseException().GetType().Name)"
    } finally {
        try { [IO.File]::Delete($file) } catch { }
        if ([IO.File]::Exists($file)) { Write-Result "   À supprimer à la main : $probe" }
    }
}

# ---- 2. The build tools? For this window only, they are told to download nothing. ----
Write-Result ''
$env:COREPACK_ENABLE_NETWORK = '0'
$env:COREPACK_ENABLE_PROJECT_SPEC = '0'
$env:npm_config_manage_package_manager_versions = 'false'
$env:RUSTUP_AUTO_INSTALL = '0'
# pt-build uses the version of rust-toolchain.toml. It is looked for first, so that an old rustup
# never downloads it.
$rust = '1.100.0'
$env:RUSTUP_TOOLCHAIN = $rust
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
$hasRust = [IO.File]::Exists("$rustup\toolchains\$rust-x86_64-pc-windows-msvc\bin\rustc.exe")
foreach ($name in 'git', 'cargo', 'rustc', 'node', 'pnpm') {
    if ('cargo', 'rustc' -contains $name -and -not $hasRust) {
        Write-Result "2. $name : NON, Rust $rust absent"
        continue
    }
    $tool = Get-Command $name -CommandType Application -All -ErrorAction SilentlyContinue |
        Where-Object { '.exe', '.cmd' -contains $_.Extension } | Select-Object -First 1
    if ($null -eq $tool) {
        Write-Result "2. $name : NON, introuvable"
        continue
    }
    $answer = Get-Answer $tool.Path '--version'
    Write-Result "2. $name : $(if ($answer.Ok) { 'OUI' } else { 'NON' }), $($answer.Text)"
}
$programs = ${env:ProgramFiles(x86)}
$finder = Join-Path $programs 'Microsoft Visual Studio\Installer\vswhere.exe'
$compiler = Get-Answer $finder '-latest -products * -utf8 -property installationVersion -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64'
Write-Result "2. Visual Studio C++ : $(if ($compiler.Ok -and $compiler.Text) { "OUI, $($compiler.Text)" } else { 'NON, introuvable' })"
$kits = Join-Path $programs 'Windows Kits\10\Lib'
$kit = Get-ChildItem $kits -Directory -ErrorAction SilentlyContinue |
    Where-Object { [IO.File]::Exists("$($_.FullName)\um\x64\kernel32.lib") } |
    Sort-Object Name | Select-Object -Last 1
Write-Result "2. Windows SDK : $(if ($kit) { "OUI, $($kit.Name)" } else { 'NON, introuvable' })"

# ---- 3. Does a program stay when the window is closed? ----
Write-Result ''
$shell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$arguments = "-NoLogo -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File `"$PSCommandPath`" -Witness -ScriptId $PID -WindowId $($parents[0])"
$problem = [Essai300]::Start($shell, $arguments, $PSScriptRoot)
if ($problem -eq 5 -and [Essai300]::InJob()) {
    Write-Result '3. NON : Windows interdit à un programme de quitter cette fenêtre (job_no_breakaway)'
    exit 0
}
if ($problem -ne 0) {
    Write-Result "3. INCONNU : le programme de test n'a pas démarré (erreur $problem)"
    exit 0
}
Write-Result "Programme de test encore dans un job : $(if ([Essai300]::ChildInJob) { 'oui' } else { 'non' })"
$limit = [DateTime]::UtcNow.AddSeconds(30)
while (-not [IO.File]::Exists($afterResult)) {
    if ([DateTime]::UtcNow -gt $limit) {
        Write-Result "3. INCONNU : le programme de test n'a pas répondu"
        exit 0
    }
    Start-Sleep -Milliseconds 200
}
Write-Result '3. Réponse dans resultat-fenetre.txt, une minute après la fermeture'
Write-Host ''
Write-Host 'Dernière étape : ferme cette fenêtre avec le X, en haut à droite.' -ForegroundColor Yellow
Write-Host "Si elle est dans un onglet, ferme l'onglet. Puis attends une minute et dis-le à l'agent."
Start-Sleep -Seconds 630
Write-Host "Trop tard : la fenêtre est restée ouverte 10 minutes. Double-clique le fichier pour recommencer."
exit 0
