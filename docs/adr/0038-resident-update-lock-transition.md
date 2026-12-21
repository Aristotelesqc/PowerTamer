# ADR 0038: Two-phase resident update lock transition and UI participation

- Status: proposed
- Date: 2026-12-21
- Amends: [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater) §3 (resident-initiated swap lock transition, step 1/3 ordering, and non-blocking exception to lock order); [ADR 0035](0035-command-line-client.md#5-quit) §5 (the updater stops the core before it takes the exclusive `update.lock`, and which quit requests join an updater-owned stop); [ADR 0036](0036-updater-staged-build-and-capability-names.md#1-a-check-may-run-while-a-build-is-staged) §1 (a check is refused during an install's drain, swap or rollback, not only while the exclusive lock is held); [ADR 0025](0025-update-modes-pinning-downgrade.md#4-restart-of-the-core-after-any-install-result) §4 (one residual case in which the core can stay stopped, §3 below)
- Builds on: [ADR 0009](0009-releases-channels-updater.md), [ADR 0025](0025-update-modes-pinning-downgrade.md), [ADR 0028](0028-in-app-mock-launcher.md), [ADR 0029](0029-pr-mock-preview-launcher.md), [ADR 0034](0034-update-in-installer-folder.md), [ADR 0035](0035-command-line-client.md), [ADR 0036](0036-updater-staged-build-and-capability-names.md)
- Issues: #57, #353, #354, #449

## Context

On Windows, `updates\update.lock` uses `CreateFileW` share modes (`dwShareMode = 0` for exclusive vs `FILE_SHARE_READ | FILE_SHARE_WRITE` for shared) so an exclusive lease can be inherited gap-free across `CreateProcessW` into the known-good supervisor ([ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)). Neither `CreateFileW` nor `LockFileEx` supports atomic in-place promotion of an open handle from shared to exclusive.

Moreover, when a user confirms "Install and restart" in the Settings window, **both** `powertamer.exe` and `powertamer-ui.exe` execute from the registered install folder ([ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)) and therefore both must hold shared `update.lock` (ADR 0009 §3 already requires it of every `powertamer-ui` launch; today `powertamer-ui.exe` does not yet acquire it). Acquiring exclusive `update.lock` at ADR 0009 §3 step 1 before closing `powertamer-ui.exe` at step 3 is therefore physically impossible—mirroring why [ADR 0035 §5](0035-command-line-client.md#5-quit) stops the core before the NSIS hook acquires exclusive `update.lock`. PR #442 (open at the time of writing) introduces `updates\staging.lock` to serialize updater mutations across sessions.

Holding `update.lock` exclusively excludes every other participating launch; it does not prove that a process already running has exited. The outgoing core keeps running until quit step 5 below, so the supervisor still waits on its process handle (and on `powertamer-ui.exe`'s) before replacing any file, as ADR 0009 §3 step 4 sets.

## Decision

### 1. Two-lock separation

- **`updates\staging.lock`** (exclusive, non-blocking, inside `updates\` checked against reparse points) serializes cross-session updater mutations: staging, channel discard, and resident install drain/handoff.
- **`updates\update.lock`** retains its exact ADR 0009 / ADR 0034 role: shared means an install-folder binary is running; exclusive means no other participating launch can start or keep running from the install folder, inherited gap-free into the known-good supervisor.
- A check is refused with `update_in_progress` while an install drains, swaps or rolls back: locally while the core is `updating_draining`, and across sessions while `staging.lock` or the exclusive `update.lock` is held. This replaces ADR 0036 §1's "while an install holds the exclusive `update.lock`".

### 2. `powertamer-ui.exe` participation

- When executing from the registered install folder—determined using the same read-only `GetFinalPathNameByHandleW` comparison against HKCU `InstallLocation` as [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)—`powertamer-ui.exe` MUST acquire a shared `CreateFileW` lease on `updates\update.lock` before its singleton and hold it until process exit.
- It exits without opening the window when that lease cannot be taken: on `ERROR_SHARING_VIOLATION` (an install or installer holds the lock exclusively), on a reparse point at `updates\` or `updates\update.lock` below `data_dir`, and on any other error opening the lock. It never skips the lock in these cases.
- A missing, empty or unreadable `InstallLocation` value, or an executable outside that folder, means "not installed": the UI takes no `update.lock` (ADR 0034 §1).
- Portable, worktree, and Preview Manager copies ([ADR 0029](0029-pr-mock-preview-launcher.md)) running outside the registered install folder do **not** take `update.lock`.
- In-app mock cores and windows launched from the install folder ([ADR 0028 §4](0028-in-app-mock-launcher.md)) hold shared `update.lock` for their lifetime, with no gap from launch admission (#449).
- `pwrtmr.exe` continues to take no `update.lock` ([ADR 0035 §1](0035-command-line-client.md#1-roles-pwrtmrexe-interprets-powertamerexe-decides)); the `powertamer.exe` it launches does.

### 3. Two-phase resident install transition

- **Phase 1 (under exclusive `staging.lock` + resident core's shared `update.lock`):**
  1. Admit hard safety gates (requiring a clean `Active` baseline for `Automatic`).
  2. Verify `other_session_active == false` (failing closed if peer session state is unknown).
  3. Refuse with `update_mock_running`, before any drain, while an installed mock core or window that this core launched (ADR 0028 §4) is running or still starting. New mock launches are refused from this point until the install ends.
  4. Re-verify the staged payload (`verify_staged`).
  5. Enter `updating_draining`, refusing new writes, actions, leases, `core.open_ui`, tray toggles, mock launches and `core.quit` with `installer_stop: true` (`update_in_progress`), and fencing new DDC/CI jobs. Then re-evaluate the admission of step 1 with live state, using the rules of the install's own policy (`UserConfirmed` or `Automatic`, including the `Automatic` baseline), and refuse if it no longer holds.
  6. Run the [ADR 0035 §5](0035-command-line-client.md#5-quit) shared quit routine in-process (`QuitRequest::updater` with `Clean` or `SwapSafe` per `update_stop`, capturing `SupervisorKeepAwakeHook`). Closing and awaiting `powertamer-ui.exe` (5 s bound) releases the UI's shared `update.lock`.
  - **An explicit user quit wins.** A tray Quit, a `core.quit` without `installer_stop`, or an unclassified `WM_CLOSE` that arrives before Phase 2 starts joins the updater-owned stop: the install is abandoned, the staged build is kept ([ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged)) and the core exits as ADR 0035 §5 describes for a plain quit, keeping the lighting intent of the request that initiated the stop. The core checks for such a request on every refusal and once more immediately before Phase 2. A local stop never starts the updater's handoff itself. A quit that arrives after Phase 2 has started is answered once the core exits; a swap handed to the supervisor is never interrupted.
  - Any other refusal before Phase 2 leaves `updating_draining`, re-arms keep-awake, releases `staging.lock`, preserves the staged build ([ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged)), and **never releases the core's shared `update.lock`**.
- **Phase 2 (only after drain and UI exit succeed, before pipe/tray/lock teardown):**
  - While holding exclusive `staging.lock` and `updating_draining`, drop the core's own shared `update.lock` handle and immediately attempt a **non-blocking** `acquire_exclusive()` on `update.lock`, with bounded polling of up to 100 ms total solely to absorb asynchronous kernel handle closure after `powertamer-ui.exe` exits.
  - *On failure (`Held` or I/O error):* Fail closed immediately without writing `update-tx.json` or modifying any binary. Re-acquire shared `update.lock` without blocking, polling for up to **5 s**; the polling stops at once when the Windows session ends (`WM_ENDSESSION`) and should not stall the window's message loop.
    - If shared re-acquire succeeds, undo quit commit: leave `updating_draining`, re-arm keep-awake, release `staging.lock`, preserve the staged build per [ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged), and report `update_other_session_active` if a peer session is detected or `update_in_progress` otherwise.
    - If shared re-acquire still fails after 5 s, log `update_lock_lost` with the cause (`ERROR_SHARING_VIOLATION` or the other I/O error) and the process that holds `update.lock` when Windows can name it (for example through the Restart Manager), keep the staged build, finish quit step 5 and exit without spawning a supervisor. Nothing here proves that the holder will restart PowerTamer, so **this is the one case in which the core can stay stopped**; it amends [ADR 0025 §4](0025-update-modes-pinning-downgrade.md#4-restart-of-the-core-after-any-install-result) for this case only. The holder is never assumed to be an installer that owns the restart.
  - *On success:* Re-verify `other_session_active == false`, validate roots and the absence of `update-tx.json`, re-verify the staged payload including its `schema_ceilings` against the local config and journal schema versions (ADR 0009 §3 step 2), stage `updates\supervisor\powertamer.exe`, persist `update-tx.json` (`Staging`), spawn the known-good supervisor inheriting the exclusive `update.lock` handle with **zero unprotected gap**, and await supervisor readiness ACK.
    - On any prepare, spawn, or ACK failure, remove `update-tx.json` (if written), drop exclusive `update.lock`, and re-acquire shared `update.lock` with the same 5 s polling: on success abort cleanly back to running state; on failure exit as in the failure case above.
    - Once the supervisor ACKs, execute quit step 5 (flush pipe replies, close pipe listeners, remove tray icon, release `monitor.lock`, `monitors.lock`, singleton, `staging.lock`, and the core's own copy of the exclusive `update.lock` handle; the supervisor keeps the inherited one) and exit `0`.

### 4. Narrow non-blocking lock-order exception

Dropping and non-blockingly attempting to re-acquire `update.lock` during Phase 2 while `monitor.lock` and `monitors.lock` remain held cannot deadlock—every attempt is bounded polling without a blocking wait on a lock—and preserves monitor and configuration gates losslessly across any refusal. `staging.lock` is likewise always acquired non-blockingly. All other lock acquisitions keep [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)'s strict order (`update.lock` -> `monitor.lock` -> `monitors.lock` / singleton).

### 5. Unchanged invariants

Zero-gap supervisor handle inheritance, `other_session_active` fail-closed behavior (including unknown peer state), `updating_draining` fencing, [ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged) staged-build retention on refusal, [ADR 0035 §5](0035-command-line-client.md#5-quit) quit semantics and `update_stop` (no `WM_CLOSE` or termination by the updater), the manual installer hook's abort with code 2 on `update_in_progress`, [ADR 0032 §6](0032-openrgb-lighting-rules.md#6-lifecycle) maintenance lighting debt preservation, and [ADR 0009](0009-releases-channels-updater.md) / [ADR 0034](0034-update-in-installer-folder.md)'s `TRUSTED_KEYS` trust model are all unchanged. The 5 s and 100 ms bounds are safety bounds, not user settings.

## Rejected alternatives

- **`LockFileEx` byte-range locks:** Windows still forbids atomic shared-to-exclusive promotion, and they do not eliminate `powertamer-ui.exe`'s hold during an in-app install.
- **Dropping `monitor.lock` / `monitors.lock` before attempting exclusive `update.lock`:** Risks losing monitor ownership or configuration gates if Phase 2 refuses and the core must resume running.
- **Skipping `update.lock` in `powertamer-ui.exe`:** Allows swapping an in-use UI binary on disk or racing a standalone UI launch against a swap.
- **Exiting on one failed shared re-acquire, or treating a timeout as proof that an installer will restart the core:** a brief open of the file without sharing by another program would stop PowerTamer, and a sharing violation names no restart owner (owner decision 2026-12-21).
- **Refusing a user's Quit until the install finishes, or closing installed mocks automatically:** the first ignores an explicit quit (ADR 0005 §4); the second closes developer windows the person may be using. Closing mocks may become an opt-in advanced setting later (owner decision 2026-12-21).

## Consequences

- **On acceptance:** Add dated `Amended by` back-notes to [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater), [ADR 0035 §5](0035-command-line-client.md#5-quit), [ADR 0036 §1](0036-updater-staged-build-and-capability-names.md#1-a-check-may-run-while-a-build-is-staged) and [ADR 0025 §4](0025-update-modes-pinning-downgrade.md#4-restart-of-the-core-after-any-install-result); move ADR 0038 from `Under review` to the accepted table in [docs/adr/README.md](README.md); and promote ADR 0038 from `Proposed` to `Updates` in [docs/adr/DECISIONS.md](DECISIONS.md), with the `Later changes` cells of ADR 0009, 0025, 0035 and 0036.
- **Contract:** `update_mock_running` is a new language-neutral refusal reason of the `general` section ([ADR 0006](0006-contracts-protocol-mock.md)) with English and French catalog keys ([ADR 0003](0003-interface-language.md)); `update_lock_lost` is a log event.
- **Implementation and tests (`#442`, `#353`, `#354`, `#449`):** Implement install-folder shared `update.lock` acquisition in `powertamer-ui.exe` and installed mock cores (with reparse rejection and clean fail-closed exit), enforce non-blocking `updates\staging.lock` serialization, wire the two-phase Phase 1/Phase 2 transition and rollback paths in the resident core, and add tests covering: Phase 1 refusal; the live re-admission after the fence; the mock refusal; an explicit quit admitted before the updater's handoff, during a successful drain, and on refusal; Phase 2 `Held` with successful shared re-acquire; Phase 2 `Held` with failed shared re-acquire after the 5 s polling (logging `update_lock_lost`); prepare/spawn/ACK failure recovery; and zero-gap supervisor handle inheritance.
- **Non-blocking `100 ms` bound:** Absorbs asynchronous kernel handle closure after `powertamer-ui.exe` exits without waiting on an unrelated long-lived holder; any real peer or external holder still fails closed promptly.
