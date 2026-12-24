# Releasing

No official release exists yet. The owner chooses the timing, content and number of the first one
([ADR 0021](adr/0021-dev-before-first-release.md)), and ordinary merges publish nothing. This
procedure applies once the owner schedules a release. Below, `<version>` is the number the owner
chose, for example `0.1.0`, and `<tag>` is `v<version>`. Commands and file names that still say
`v0.1.0` come from the current workflow and should be read with `<version>`.

## Set up the repository

The owner must create the `release` environment in GitHub repository settings and configure
required reviewers for the publish job. The owner must also activate a tag ruleset targeting `v*`
that restricts tag creation, updates and deletion, with bypass limited to the owner. Both controls
are configured in the repository settings. The workflow builds and packages with read-only
repository access. The publish job waits for environment approval before it can attest the ZIP
and create the draft release.

## Cut the release

1. Prepare the release through a `dev -> main` promotion pull request that sets the workspace
   version to `<version>`, with the owner's approval. Tag only the integrated commit on `main`
   after the promoted changes are merged and tested.
2. In the primary checkout, switch to `main` and fetch `origin` with `git fetch --tags origin`.
   Confirm the working tree is clean with `git status --short`. Record the intended commit with
   `$releaseCommit = git rev-parse origin/main` and inspect `git show "${releaseCommit}:Cargo.toml"`.
   The workspace version must be `<version>`.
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
6. After the first official release ships, follow [ADR 0009](adr/0009-releases-channels-updater.md#2-two-branch-release-model)
   in full, as ADR 0021 §3 states. `dev` already exists, so bump its workspace version to the next
   `MINOR` after each promotion through a dedicated pull request to `dev`.

## Check the portable ZIP

On a clean standard-user Windows 11 account, confirm that the verified ZIP contains
`powertamer.exe`, `LICENSE` and `README.txt`, and that `--version` reports
`powertamer 0.1.0 (v0.1.0, stable)`. Check the tray Quit action and keep-awake toggle. Confirm
keep-awake and Start with Windows are off by default. Enable Start with Windows without elevation
and verify launch at logon, restart after a failure and single-instance behaviour. Move the files
after quitting and check that running `--autostart on` from the new location repairs the task path.
Check that uninstall refuses while the core is running. After quitting, verify that uninstall
restores owned state, removes the task and prints the remaining paths. With a
`session-unknown.json` that is not valid JSON in a separate folder passed as `--journal-dir`, check
that uninstall prints `journal_set_aside count=1` and exits with `4`, and that `--forget all` with the
same folder clears it.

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

After both checks succeed, extract the ZIP contents into a user-writable folder of your choice,
outside `%LOCALAPPDATA%\PowerTamer\`, and follow `README.txt`. A copy extracted by hand never
updates itself ([ADR 0034](adr/0034-update-in-installer-folder.md)).

## Build identity in local checkouts

The build script uses Git 2.45 or newer for `--no-lazy-fetch`. If Git metadata is unavailable in a
checkout, Cargo warns and local builds fall back to `-local`. Tagged release builds require full
Git metadata. The build script stops watching a missing tracked file after it detects the deletion.
If that file is restored without a Git index update, the dirty marker can stay stale until the next
build-script rerun. Run `cargo clean -p powertamer` before rebuilding to refresh the marker
immediately.

A sealed copy made by [`tools/pt-build`](../tools/pt-build/README.md) has no `.git`. It passes the commit,
its date and its first-parent count in `POWERTAMER_SOURCE_COMMIT`, `POWERTAMER_SOURCE_EPOCH` and
`POWERTAMER_SOURCE_MERGES`. A partial identity, a checkout that has `.git`, or a channel other than
`local` fails the build.
