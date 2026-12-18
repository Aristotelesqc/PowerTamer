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
  does not quit in time, which [ADR 0025 §4](0025-update-modes-pinning-downgrade.md#4-restart-of-the-core-after-any-install-result)
  already relies on.

Two ways to install an update fit this installer. (A) The core keeps ADR 0009's design: it
downloads the signed ZIP and swaps the files itself, with a known-good supervisor and `.prev`
rollback. (B) The core downloads the signed installer and runs it silently (`/UPDATE /S`),
leaving the copy to NSIS and giving up the `.prev` rollback and readiness check. The owner chose
(A) on 2026-12-18 (#57). What is left is to say which folder the swap targets, now that the
installer, not the ZIP, decides it.

## Decision

### 1. The install folder is the one the installer recorded

The install folder is the folder that the per-user installer recorded as `InstallLocation` in
`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PowerTamer`. By default it is
`%LOCALAPPDATA%\PowerTamer\`, not `%LOCALAPPDATA%\PowerTamer\bin\`.

- A running core is an installed build only when the folder of its own executable is that
  recorded folder, compared after full-path normalization and without regard to case. Otherwise
  the updater reports `not_installed`, as ADR 0009 §3 does for a build outside `bin\`. A ZIP
  extracted by hand is therefore not an installed build.
- Every rule that ADR 0009, ADR 0025, ADR 0027 and ADR 0029 §5 state for
  `%LOCALAPPDATA%\PowerTamer\bin\` applies to the install folder instead: the shared and
  exclusive `update.lock`, the other-session gate (`update_other_session_active`), the `files[]`
  set, the swap, `.prev` backup and rollback, and the `local` to signed transition.
- `update.lock`, `update-tx.json`, staged files, `.prev` backups and the known-good supervisor
  copy stay in `%LOCALAPPDATA%\PowerTamer\updates\`, as ADR 0009 §3 sets. The swap moves files
  between that folder and the install folder by rename, so the two must be on the same volume.
  When they are not, updates are unavailable with `install_location_unsupported`, and installing
  again with the installer stays possible.
- Folders that ADR 0018, ADR 0028 and ADR 0029 keep outside `bin\`, such as `build-cache\` and
  preview packages, may be subfolders of the default install folder. They stay outside the
  installed program: the swap never touches them (§2), and the installed program never loads
  code from them.
- `install.ps1` (#300) installs into the same folder and writes the same uninstall entry, or the
  builds it installs are not installed builds for the updater.

### 2. The swap touches only the program files

- The signed manifest's `files[]` names only files that the installer itself installs and removes,
  so that uninstalling after an update leaves nothing behind. Today these are `powertamer.exe`
  and `powertamer-ui.exe`. Adding a file to `files[]` means adding it to the installer first.
- The swap replaces, backs up and restores exactly the `files[]` set. It never moves, backs up or
  deletes any other entry of the install folder, including `uninstall.exe`, the `logs`,
  `journal`, `config` and `updates` folders and any file the user put there.
- A `files[]` path or archive entry that is not a plain file name directly in the install folder
  makes the package invalid (`update_archive_invalid`). That covers subfolders, `..`, rooted and
  drive paths, device names and alternate data streams, on top of ADR 0009 §3's archive checks.

### 3. The update package stays the ZIP

The update archive is the ZIP that ADR 0009 §2 publishes, with the `files[]` set at its root, as
`dev-build.yml` already lays it out. The updater never downloads or runs the installer. Reading
the ZIP's compressed entries follows ADR 0009 §3's rule on a minimal crate, justified in the pull
request that adds it.

### 4. Windows' installed-apps entry follows the installed version

After a swap reaches `committed`, the updater writes the new version to `DisplayVersion` in the
uninstall entry, so Windows' installed-apps list shows the running build. A rollback writes the
restored version back. The updater changes no other value of that entry.

## Rejected alternatives

- **Running the downloaded installer silently (B).** Simpler, and NSIS already handles in-use files
  and shortcuts, but it gives up the `.prev` rollback, the known-good supervisor and the readiness
  commit point of ADR 0009 §3, and it adds the signed installer to every published build. The
  owner chose the swap.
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
  hooks implement it with #56.
