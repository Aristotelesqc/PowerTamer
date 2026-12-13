<#
.SYNOPSIS
  Creates the Minisign key pair for PowerTamer signed updates (ADR 0009 section 3).
.DESCRIPTION
  Run once by the owner on a trusted PC. Needs minisign (winget install jedisct1.minisign)
  and, to upload the secret, the GitHub CLI signed in with admin rights on the repository.
  The private key never goes in the repository. Keep the offline copy in encrypted storage.
#>
param([string]$OutDir = (Join-Path $env:USERPROFILE 'powertamer-update-key'))
$ErrorActionPreference = 'Stop'
if (-not (Get-Command minisign -ErrorAction SilentlyContinue)) { throw 'Install minisign first: winget install jedisct1.minisign' }
if (Test-Path $OutDir) { throw "$OutDir already exists. Refusing to overwrite a key." }
New-Item -ItemType Directory -Path $OutDir | Out-Null
$secret = Join-Path $OutDir 'powertamer-update.key'
$public = Join-Path $OutDir 'powertamer-update.pub'
# minisign asks for a password: choose a strong one and keep it in your password manager.
$kept = $false
try {
    minisign -G -p $public -s $secret
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $secret)) {
        throw 'minisign failed or was cancelled. Nothing was kept; run the script again.'
    }
    $kept = $true
} finally {
    # Also runs on Ctrl+C at the password prompt, which stops the script before the next line.
    if (-not $kept) { Remove-Item -LiteralPath $OutDir -Recurse -Force -ErrorAction SilentlyContinue }
}
Write-Host "`nPublic key (safe to share, compiled into powertamer):"
Get-Content $public
Write-Host @"

Next steps (do not paste the key or password in a chat or an issue):
  1. Back up $OutDir to encrypted offline storage.
  2. Get-Content -Raw -LiteralPath "$secret" | gh secret set POWERTAMER_UPDATE_SIGNING_KEY --repo Aristotelesqc/PowerTamer
  3. gh secret set POWERTAMER_UPDATE_SIGNING_KEY_PASSWORD --repo Aristotelesqc/PowerTamer
  4. Send only the public key line above to the project.
"@
