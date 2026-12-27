# ADR 0034: Updates replace files in the installer's folder

- Status: accepted
- Date: 2026-12-18
- Accepted: 2026-12-18
- Amends: [ADR 0009](0009-releases-channels-updater.md) §3 (the per-user install directory and
  packaging), [ADR 0029](0029-pr-mock-preview-launcher.md) §5 (the install directory of
  `install.ps1`) and how §§3–4 read `bin\`
- Builds on: [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0021](0021-dev-before-first-release.md),
  [ADR 0025](0025-update-modes-pinning-downgrade.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md)
- Issues: #57, #56, #300

## Context

[ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater) installs
`powertamer.exe` and `powertamer-ui.exe` as a portable ZIP layout in
`%LOCALAPPDATA%\PowerTamer\bin\`, and the updater swaps that folder's files with `.prev`
rollback. [ADR 0029 §5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
repeats that folder for `install.ps1`.

The builds that exist do not install there. Since #218, `.github/workflows/dev-build.yml` builds a
Tauri NSIS per-user installer (`installMode: currentUser`) beside the ZIP. That installer:

- copies `powertamer-ui.exe`, the core `powertamer.exe` (bundled as a resource) and
  `uninstall.exe` into `$LOCALAPPDATA\PowerTamer` by default, the same folder that holds the
  core's `logs`, `journal` and `config` folders, and lets the user pick another folder;
- records that folder as `InstallLocation`, and the version as `DisplayVersion`, under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer`;
- removes on uninstall only the files it installed, then the folder if it is empty, so the data
  folders survive;
- stops a running core first through `installer-hooks.nsh`, and exits with code 2 when the core
  does not quit in time (the case [ADR 0025 §4](0025-update-modes-pinning-downgrade.md#4-restart-of-the-core-after-any-install-result)
  names; under this ADR it concerns only installs the user starts).

Two ways to install an update fit this installer. (A) The core keeps ADR 0009's design: it
downloads the signed ZIP and swaps the files itself, with a known-good supervisor and `.prev`
rollback. (B) The core downloads the signed installer and runs it silently (`/UPDATE /S`),
leaving the copy to NSIS and giving up the `.prev` rollback and readiness check. The owner chose
(A) on 2026-12-18 (#57). What is left is to say which folder the swap targets, now that the
installer, not the ZIP, decides it.


*Amended by [ADR 0035](0035-command-line-client.md) (2026-12-19): the installer hook described in the Context stops a running core
through an ordered fallback (clean quit, plain quit, `WM_CLOSE`, then termination of the install
folder's processes in its own Windows session), after pre-checks that abort with code 2 having
stopped nothing; code 2 also covers the other cases ADR 0035 §§5 and 11 list. It starts again a
core it ended, except when an automatic update took the lock, and at uninstall runs
`pwrtmr restore-owned` before taking the exclusive lock (ADR 0035 §5, decision 5C, user setting
`install_stop`). §2's `files[]` may name exactly one subfolder entry, `cli\pwrtmr.exe`, with the
same archive checks, and §3's ZIP carries it at that relative path (decision 3D). Every other rule stands.*

*Amended by [ADR 0044](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)
(2026-12-24), for a source install only: in §§1–3, the core also accepts a second kind of package, a
folder of files built by `pt-build`, whose own manifest lists the files in place of the signed
`files[]`, with the same path rules. The core copies it into its own folder under `updates\` and
deletes it after any result. The install folder, its checks, `.prev`, `DisplayVersion` and the ZIP
of a signed update do not change.*

*Amended by [ADR 0047](0047-background-source-preparation.md#1-bundled-pt-buildexe-and-windows-safe-managed-internal-git-mirror) §1
(2026-12-27): §2's `files[]` may also name `tools\pt-build.exe`, on `local` and `dev` builds only,
with the same path, size and `SHA-256` checks as `cli\pwrtmr.exe`. `pr` and `stable` builds never
carry it, and CI checks it. An active build is ended before an update, a manual install or an
uninstall replaces or removes any file. Every other rule stands.*

## Decision

### 1. The install folder is the one the installer recorded

The install folder is the folder that the per-user installer recorded as `InstallLocation` in
`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer`. By default it is
`%LOCALAPPDATA%\PowerTamer\`, not `%LOCALAPPDATA%\PowerTamer\bin\`.

- A running core is an installed build only when the folder of its own executable is that
  recorded folder. The core strips the quotes the installer writes around the value, opens both
  folders and compares their final paths (`GetFinalPathNameByHandleW`), without regard to case.
  Otherwise
  the updater reports `not_installed`, as ADR 0009 §3 does for a build outside `bin\`. A ZIP
  extracted by hand is therefore not an installed build.
- The recorded value is user-writable and grants nothing: it only selects where the unelevated
  updater places signed `files[]`. An elevated role ([ADR 0007](0007-elevated-helper.md)) never
  treats it as its install folder, and a recorded folder the current user cannot write reports
  `install_location_unsupported`.
- Every rule that ADR 0009, ADR 0025, ADR 0027 and ADR 0029 §5 state for
  `%LOCALAPPDATA%\PowerTamer\bin\` as the program folder applies to the install folder instead: the shared and
  exclusive `update.lock`, the other-session gate (`update_other_session_active`), the `files[]`
  set, the swap, `.prev` backup and rollback, and the `local` to signed transition.
- `update.lock`, `update-tx.json`, staged files and the known-good supervisor copy stay in
  `%LOCALAPPDATA%\PowerTamer\updates\`, as ADR 0009 §3 sets, and the `.prev` backups go there
  too, so an uninstall never leaves them in the program folder. The swap moves files between that
  folder and the install folder by rename, so the two must be on the same volume. The check uses
  the install folder's final path, so a junction to another volume counts as another volume.
  When they are not, updates are unavailable with `install_location_unsupported`, and installing
  again with the installer stays possible.
- Whatever ADR 0009, ADR 0018, ADR 0028 and ADR 0029 keep outside `bin\` (configuration,
  journals and logs, `updates\` with the supervisor copy, `build-cache\` and preview packages) now
  stays outside the installed program, meaning the `files[]` set and `uninstall.exe`. It may be a
  subfolder of the default install folder: the swap never touches it (§2), and the installed
  program never loads code from it, except the supervisor copy that ADR 0009 §3 runs from
  `updates\`.
- `install.ps1` (#300) installs into the same folder with the same uninstall entry, either by
  running the per-user installer or by writing the entry itself. In the latter case it also
  installs a working `uninstall.exe` named by `UninstallString` that removes only the files the
  installer would, and writes the values the installer reads to find a previous install. Builds
  installed any other way are not installed builds for the updater.

### 2. The swap touches only the program files

- The signed manifest's `files[]` names only files that the installer itself installs and removes,
  so that uninstalling after an update leaves nothing behind. Today these are `powertamer.exe`
  and `powertamer-ui.exe`. Adding a file to `files[]` means adding it to the installer first.
- The swap replaces, backs up and restores exactly the `files[]` set. It never moves, backs up or
  deletes any other entry of the install folder, including `uninstall.exe`, the `logs`,
  `journal`, `config` and `updates` folders and any file the user put there.
- A `files[]` path or archive entry that is not a plain file name directly in the install folder
  makes the package invalid (`update_archive_invalid`). That covers subfolders, `..`, rooted and
  drive paths, device names, alternate data streams, names ending in a dot or space, and names
  that differ only by case, on top of ADR 0009 §3's archive checks. The publishing slice of #57
  checks in CI that `files[]` matches the installer's file list.

### 3. The update package stays the ZIP

The update archive is the ZIP that ADR 0009 §2 publishes, with the `files[]` set at its root, as
`dev-build.yml` already lays it out. The updater never downloads or runs the installer. Reading
the ZIP's compressed entries follows ADR 0009 §3's rule on a minimal crate, justified in the pull
request that adds it.

### 4. Windows' installed-apps entry follows the installed version

After a swap reaches `committed`, the updater writes the new version to `DisplayVersion` in the
uninstall entry, in the form the installer writes for that build, so Windows' installed-apps list
shows the running build. A `.prev` rollback happens before `committed` and leaves the value as it
was; a revert under ADR 0025 §3 is an install like any other and writes its own version. A failed
write is logged and never undoes a committed update; the next ordinary startup of an installed
build writes the value again when it differs. The updater changes no other value of that entry.

## Rejected alternatives

- **Running the downloaded installer silently (B).** Simpler, and NSIS already handles in-use files
  and shortcuts, but it gives up the `.prev` rollback, the known-good supervisor and the readiness
  commit point of ADR 0009 §3, and it makes the installer, signed with the update key, the update
  payload of every published build. The owner chose the swap.
- **Moving the installer's files into `bin\`.** The Tauri NSIS template sets the folder and lets
  the user change it; forcing `bin\` needs a custom template, and an install made in another
  folder would still have to be found.
- **Swapping every file in the install folder.** It would move the uninstaller and could touch
  the data folders and the user's files.

## Consequences

- The publishing slice of #57 drops `LICENSE` from the update archive, or adds it to the
  installer, before the archive is signed, because the installer does not install it today.
- `release.yml` publishes a ZIP that people extract by hand, and such a copy never updates itself.
  The first official release ships the per-user installer too, with the publishing slice of #57.
- Uninstalling leaves `%LOCALAPPDATA%\PowerTamer\updates\` behind, like the data folders. Cleaning
  it belongs to #56.
- ADR 0009 §3's requirement that installer launches honor `update.lock` stands; the installer
  hooks implement it with #56, before the owner enables the updater
  ([ADR 0021 §3](0021-dev-before-first-release.md#3-no-publication-until-the-owner-activates-it)).
- A copy extracted by hand from a ZIP runs but is not an installed build, so the guides for it
  ([releasing guide](../releasing.md), `crates/powertamer/README.md`) no longer suggest a folder
  inside the default install folder. The `README.txt` text that `release.yml` writes follows with
  the publishing slice of #57.
