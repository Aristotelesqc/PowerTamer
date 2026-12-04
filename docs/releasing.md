# Releasing v0.1.0

## Set up the repository

The owner must create the `release` environment in GitHub repository settings and configure
required reviewers for the publish job. The owner must also activate a tag ruleset targeting `v*`
that restricts tag creation, updates and deletion, with bypass limited to the owner. Both controls
are configured in the repository settings. The workflow builds and packages with read-only
repository access. The publish job waits for environment approval before it can attest the ZIP
and create the draft release.

## Cut the release

1. Get the owner's approval for each pull request that must be merged into `main`. Tag only the
   integrated commit after #96, #98, #99, #101 and #103 are merged and tested.
2. In the primary checkout, switch to `main` and fetch `origin` with `git fetch --tags origin`.
   Confirm the working tree is clean with `git status --short`. Record the intended commit with
   `$releaseCommit = git rev-parse origin/main` and inspect `git show "${releaseCommit}:Cargo.toml"`.
   The workspace version must be `0.1.0`.
3. In GitHub Actions, open **Release**, choose **Run workflow**, and select the integrated `main`
   branch. Wait for the build to pass and confirm the run checked out `$releaseCommit`. The
   rehearsal runs formatting, Clippy, tests, the x64 release build and the packaged README's CLI
   and tray-key guard. It uploads `powertamer-v0.1.0-local-windows-x64.zip` and `SHA256SUMS.txt`
   in the `release-package` workflow artifact. Compare the packaged README with the integrated
   CLI and tray. Repeat the rehearsal if the intended commit changes. Attestation and draft
   creation run only on an eligible tag push.
4. Create the annotated tag with `git tag -a v0.1.0 $releaseCommit -m "PowerTamer v0.1.0"`.
   Push it with `git push origin refs/tags/v0.1.0` only after the owner explicitly approves pushing
   that tag for that commit.
5. Wait for the build to succeed and a required reviewer to approve the publish job. After the
   **Release** workflow succeeds, inspect the draft assets and verify the ZIP using the procedure
   below. Complete the portable ZIP smoke test before publishing the draft with the owner's
   approval. If the publish job fails, check for an existing draft for the tag. Review any draft
   and its assets with the owner before retrying draft creation.
6. Once `v0.1.0` ships, follow the branch transition in [ADR 0009](adr/0009-releases-channels-updater.md#2-two-branch-release-model).
   Create `dev` from `main`, bump its workspace version to `0.2.0`, and update the PR targeting
   instructions in a dedicated non-release PR to `main`.

## Check the portable ZIP

On a clean standard-user Windows 11 account, confirm that the verified ZIP contains
`powertamer.exe`, `LICENSE` and `README.txt`, and that `--version` reports
`powertamer 0.1.0 (v0.1.0, stable)`. Check the tray Quit action and keep-awake toggle. Confirm
keep-awake and Start with Windows are off by default. Enable Start with Windows without elevation
and verify launch at logon, restart after a failure and single-instance behaviour. Move the files
after quitting and check that running `--autostart on` from the new location repairs the task path.
Check that uninstall refuses while the core is running. After quitting, verify that uninstall
restores owned state, removes the task and prints the remaining paths.

For upgrades, verify the new ZIP, choose Quit from the tray, replace the three files listed above,
and start PowerTamer again.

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

The checksum verifies the downloaded bytes, and the attestation verifies their build provenance.
Windows Authenticode is a separate form of signing. The `0.x` executable is unsigned, so Windows
SmartScreen may warn on the first download or launch. The ZIP is not bit-reproducible. The build
uses locked dependencies and a pinned toolchain, and the archive records file timestamps that can
vary between runs.

After both checks succeed, extract the ZIP contents into `%LOCALAPPDATA%\PowerTamer\bin\`
and follow `README.txt`.

## Build identity in local checkouts

The build script uses Git 2.45 or newer for `--no-lazy-fetch`. If Git metadata is unavailable in a
checkout, Cargo warns and local builds fall back to `-local`. Tagged release builds require full
Git metadata. The build script stops watching a missing tracked file after it detects the deletion.
If that file is restored without a Git index update, the dirty marker can stay stale until the next
build-script rerun. Run `cargo clean -p powertamer` before rebuilding to refresh the marker
immediately.
