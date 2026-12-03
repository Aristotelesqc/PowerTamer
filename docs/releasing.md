# Releasing v0.1.0

1. Confirm that the release workflow, monitor support, minimal tray and keep-awake are ready. Get
   the owner's approval for each pull request that must be merged into `main`, then merge it.
2. In the primary checkout, switch to `main` and fetch `origin` with `git fetch --tags origin`.
   Confirm the working tree is clean with `git status --short`. Record the intended commit with
   `$releaseCommit = git rev-parse origin/main` and inspect `git show "${releaseCommit}:Cargo.toml"`.
   The workspace version must be `0.1.0`.
3. Create the annotated tag with `git tag -a v0.1.0 $releaseCommit -m "PowerTamer v0.1.0"`.
   Push it with `git push origin refs/tags/v0.1.0` only after the owner explicitly approves pushing
   that tag for that commit.
4. Wait for the **Release** workflow to succeed. Review the draft GitHub release and verify its
   ZIP with the procedure below. Publish the draft with the owner's approval.
5. Once `v0.1.0` ships, follow the branch transition in [ADR 0009](adr/0009-releases-channels-updater.md#2-two-branch-release-model).
   Create `dev` from `main`, bump its workspace version to `0.2.0`, and update the PR targeting
   instructions in a dedicated non-release PR to `main`.

## Verify a downloaded ZIP

Download `powertamer-v0.1.0-windows-x64.zip` and `SHA256SUMS.txt` from the same GitHub release.
With GitHub CLI installed and authenticated, use PowerShell to check the download against the
checksum file before verifying provenance.

```powershell
$zip = 'powertamer-v0.1.0-windows-x64.zip'
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath SHA256SUMS.txt -Raw).TrimEnd() -cne "$hash  $zip") {
    throw 'The ZIP does not match SHA256SUMS.txt.'
}

gh attestation verify $zip --repo Aristotelesqc/PowerTamer `
  --signer-workflow Aristotelesqc/PowerTamer/.github/workflows/release.yml `
  --source-ref refs/tags/v0.1.0
if ($LASTEXITCODE -ne 0) { throw 'Build provenance verification failed.' }
```

After both checks succeed, extract the ZIP contents into `%LOCALAPPDATA%\PowerTamer\bin\`
and follow `README.txt`. Windows SmartScreen may warn on the first download or launch of an
unsigned `0.x` release.
