# ADR 0038: Two-phase resident update lock transition and UI participation

- Status: proposed
- Date: 2026-12-21
- Amends: [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater) §3 (resident-initiated swap lock transition, step 1/3 ordering, and non-blocking exception to lock order)
- Builds on: [ADR 0009](0009-releases-channels-updater.md), [ADR 0025](0025-update-modes-pinning-downgrade.md), [ADR 0028](0028-in-app-mock-launcher.md), [ADR 0029](0029-pr-mock-preview-launcher.md), [ADR 0034](0034-update-in-installer-folder.md), [ADR 0035](0035-command-line-client.md), [ADR 0036](0036-updater-staged-build-and-capability-names.md)
- Issues: #57, #353, #354

## Context

On Windows, `updates\update.lock` uses `CreateFileW` share modes (`dwShareMode = 0` for exclusive vs `FILE_SHARE_READ | FILE_SHARE_WRITE` for shared) so an exclusive lease can be inherited gap-free across `CreateProcessW` into the known-good supervisor ([ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)). Neither `CreateFileW` nor `LockFileEx` supports atomic in-place promotion of an open handle from shared to exclusive.

Moreover, when a user confirms "Install and restart" in the Settings window, **both** `powertamer.exe` and `powertamer-ui.exe` execute from the registered install folder ([ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)) and therefore both must hold shared `update.lock` (today `powertamer-ui.exe` does not yet acquire it). Acquiring exclusive `update.lock` at ADR 0009 §3 step 1 before closing `powertamer-ui.exe` at step 3 is therefore physically impossible—mirroring why [ADR 0035 §5](0035-command-line-client.md#5-quit) stops the core before the NSIS hook acquires exclusive `update.lock`. PR #442 (open at the time of writing) introduces `updates\staging.lock` to serialize updater mutations across sessions.

## Decision

### 1. Two-lock separation

- **`updates\staging.lock`** (exclusive, non-blocking, inside `updates\` checked against reparse points) serializes cross-session updater mutations: staging, channel discard, and resident install drain/handoff.
- **`updates\update.lock`** retains its exact ADR 0009 / ADR 0034 role: shared means an install-folder binary is running; exclusive means zero install-folder binaries are running, inherited gap-free into the known-good supervisor.

### 2. `powertamer-ui.exe` participation

- When executing from the registered install folder—determined using the same read-only `GetFinalPathNameByHandleW` comparison against HKCU `InstallLocation` as [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded), rejecting reparse points below `data_dir`—`powertamer-ui.exe` MUST acquire a shared `CreateFileW` lease on `updates\update.lock` at startup and hold it until process exit, failing closed cleanly without opening the window on `ERROR_SHARING_VIOLATION`.
- Portable, worktree, and Preview Manager copies ([ADR 0029](0029-pr-mock-preview-launcher.md)) running outside the registered install folder do **not** take `update.lock`.
- In-app mocks launched from the install folder ([ADR 0028](0028-in-app-mock-launcher.md)) continue to hold shared `update.lock` for their lifetime.
- `pwrtmr.exe` continues to take no `update.lock` ([ADR 0035 §1](0035-command-line-client.md#1-roles-pwrtmrexe-interprets-powertamerexe-decides)); the `powertamer.exe` it launches does.

### 3. Two-phase resident install transition

- **Phase 1 (under exclusive `staging.lock` + resident core's shared `update.lock`):**
  1. Admit hard safety gates (requiring a clean `Active` baseline for `Automatic`).
  2. Verify `other_session_active == false` (failing closed if peer session state is unknown).
  3. Re-verify the staged payload (`verify_staged`).
  4. Enter `updating_draining`, refusing new writes, actions, leases, `core.open_ui`, tray toggles, and `core.quit` with `update_in_progress`, and fencing new DDC/CI jobs.
  5. Run the [ADR 0035 §5](0035-command-line-client.md#5-quit) shared quit routine in-process (`QuitRequest::updater` with `Clean` or `SwapSafe` per `update_stop`, capturing `SupervisorKeepAwakeHook`). Closing and awaiting `powertamer-ui.exe` (5 s bound) releases the UI's shared `update.lock`.
  - Any refusal before Phase 2 leaves `updating_draining`, re-arms keep-awake, releases `staging.lock`, preserves the staged build ([ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged)), and **never releases the core's shared `update.lock`**.
- **Phase 2 (only after drain and UI exit succeed, before pipe/tray/lock teardown):**
  - While holding exclusive `staging.lock` and `updating_draining`, drop the core's own shared `update.lock` handle and immediately attempt a **non-blocking** `acquire_exclusive()` on `update.lock`, with a bounded short retry of up to 100 ms total solely to absorb asynchronous kernel handle closure after `powertamer-ui.exe` exits.
  - *On failure (`Held` or I/O error):* Fail closed immediately without writing `update-tx.json` or modifying any binary. Immediately re-acquire shared `update.lock`.
    - If shared re-acquire succeeds, undo quit commit: leave `updating_draining`, re-arm keep-awake, release `staging.lock`, preserve the staged build per [ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged), and report `update_other_session_active` if a peer session is detected or `update_in_progress` otherwise.
    - If shared re-acquire also fails (an external exclusive holder such as a manual installer acquired `update.lock`), proceed directly to clean process exit without spawning a supervisor.
  - *On success:* Re-verify `other_session_active == false`, validate roots and the absence of `update-tx.json`, stage `updates\supervisor\powertamer.exe`, persist `update-tx.json` (`Staging`), spawn the known-good supervisor inheriting the exclusive `update.lock` handle with **zero unprotected gap**, and await supervisor readiness ACK.
    - On any prepare, spawn, or ACK failure, remove `update-tx.json` (if written), drop exclusive `update.lock`, re-acquire shared `update.lock`, and abort cleanly back to running state (or clean exit if shared re-acquire fails).
    - Once the supervisor ACKs, execute quit step 5 (flush pipe replies, close pipe listeners, remove tray icon, release `monitor.lock`, `monitors.lock`, singleton, `staging.lock`, and the core's duplicate `update.lock` handle) and exit `0`.

### 4. Narrow non-blocking lock-order exception

Dropping and non-blockingly attempting to re-acquire `update.lock` once during Phase 2 while `monitor.lock` and `monitors.lock` remain held cannot deadlock—there is no blocking wait while holding lower locks—and preserves monitor and configuration gates losslessly across any refusal. `staging.lock` is likewise always acquired non-blockingly. All other lock acquisitions keep [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)'s strict order (`update.lock` -> `monitor.lock` -> `monitors.lock` / singleton).

### 5. Unchanged invariants

Zero-gap supervisor handle inheritance, `other_session_active` fail-closed behavior (including unknown peer state), `updating_draining` fencing, [ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged) staged-build retention on refusal, [ADR 0035 §5](0035-command-line-client.md#5-quit) quit semantics and `update_stop` (no `WM_CLOSE` or termination by the updater), [ADR 0032 §6](0032-openrgb-lighting-rules.md#6-lifecycle) maintenance lighting debt preservation, and [ADR 0009](0009-releases-channels-updater.md) / [ADR 0034](0034-update-in-installer-folder.md)'s `TRUSTED_KEYS` trust model are all unchanged.

## Rejected alternatives

- **`LockFileEx` byte-range locks:** Windows still forbids atomic shared-to-exclusive promotion, and they do not eliminate `powertamer-ui.exe`'s hold during an in-app install.
- **Dropping `monitor.lock` / `monitors.lock` before attempting exclusive `update.lock`:** Risks losing monitor ownership or configuration gates if Phase 2 refuses and the core must resume running.
- **Skipping `update.lock` in `powertamer-ui.exe`:** Allows swapping an in-use UI binary on disk or racing a standalone UI launch against a swap.

## Consequences

- **On acceptance:** Add a dated `Amended by` back-note to [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater), move ADR 0038 from `Under review` to the accepted table in [docs/adr/README.md](README.md), and promote ADR 0038 from `Proposed` to `Updates` (and ADR 0009's `Later changes` cell) in [docs/adr/DECISIONS.md](DECISIONS.md).
- **Implementation and tests (`#442`, `#353`, `#354`):** Implement install-folder shared `update.lock` acquisition in `powertamer-ui.exe` (with reparse rejection and clean fail-closed exit on `ERROR_SHARING_VIOLATION`), enforce non-blocking `updates\staging.lock` serialization, wire the two-phase Phase 1/Phase 2 transition and rollback paths in the resident core, and add tests covering Phase 1 refusal, Phase 2 `Held` with successful shared re-acquire, Phase 2 `Held` with failed shared re-acquire (external exclusive holder), prepare/spawn/ACK failure recovery, and zero-gap supervisor handle inheritance.
- **Non-blocking `100 ms` retry bound:** Absorbs asynchronous kernel handle closure after `powertamer-ui.exe` exits without waiting on an unrelated long-lived holder; any real peer or external holder still fails closed promptly.
