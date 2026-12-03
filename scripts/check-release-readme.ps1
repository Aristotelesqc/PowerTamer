# Check the single-action PowerShell examples used in the portable README.
param(
    [Parameter(Mandatory)] [string] $Executable,
    [Parameter(Mandatory)] [string] $Readme
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$exe = (Resolve-Path -LiteralPath $Executable).ProviderPath
$content = Get-Content -LiteralPath $Readme -Raw
$flagPattern = '--[A-Za-z][A-Za-z0-9-]*'
$commandPattern = '^& \$exe (' + $flagPattern + ')((?: [a-z]+| ''<resource_id>'')*) \| Out-Host$'
$problems = [System.Collections.Generic.List[string]]::new()
$checkedFlags = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)

foreach ($line in ($content -split '\r?\n')) {
    $command = $line.Trim()
    if (-not $command.StartsWith('& $exe ', [StringComparison]::Ordinal)) {
        continue
    }
    $example = [regex]::Match($command, $commandPattern)
    if (-not $example.Success) {
        $problems.Add("Unsupported PowerShell example: $command")
        continue
    }
    $flag = $example.Groups[1].Value
    $arguments = @(
        $example.Groups[2].Value.Trim() -split ' ' | Where-Object { $_ } |
            ForEach-Object { $_.Trim("'") }
    )
    [void] $checkedFlags.Add($flag)

    # The parser rejects two actions before dispatch, so no CLI action is executed.
    $output = (& $exe --version $flag @arguments 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 2 -or $output -cne 'powertamer: conflicting_args') {
        $usage = $flag + $example.Groups[2].Value
        $problems.Add("$usage (exit $LASTEXITCODE, output: $output)")
    }
}

foreach ($flag in ([regex]::Matches($content, $flagPattern).Value | Sort-Object -Unique -CaseSensitive)) {
    if (-not $checkedFlags.Contains($flag)) {
        $problems.Add("$flag (add a single-action PowerShell example)")
    }
}

# The linked Fluent keys are a static check for the tray entries used by the README.
$binary = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe))
$trayKeys = 'tray-keep-awake', 'tray-autostart', 'tray-quit'
$missingKeys = $trayKeys | Where-Object { -not $binary.Contains($_) }
if ($missingKeys) {
    $problems.Add("tray (missing menu keys: $($missingKeys -join ', '))")
}

if ($problems.Count) {
    throw ("Release README check failed:`n  " + ($problems -join "`n  "))
}

Write-Host 'Release README CLI examples and tray keys verified.'
