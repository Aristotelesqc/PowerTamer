# Resident and mock section pipe

Launch `powertamer.exe` normally for real settings and observations. The resident core listens on
the v1 session pipe `\\.\pipe\PowerTamer.Core.v1.s<session>`. `powertamer.exe --mock` uses the same
peer checks, framing and RPCs on its own pipe, `\\.\pipe\PowerTamer.Mock.v1.s<session>.<tag>` ([ADR
0018 §1](adr/0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace)), so a mock can
run beside the resident core. `--mock-pipe=<tag>` picks the tag (1 to 32 ASCII letters, digits, `_`
or `-`, case-insensitive; default `default`), and `powertamer-ui --mock-pipe=<tag>` connects to that
mock. The first listener owns each name. If the resident core cannot claim its pipe, it logs
`section_pipe_failed` and continues its existing background duties. `welcome.mode` identifies the
connected backend.

## Resident data and settings

| Section | Configuration and observations |
| --- | --- |
| General | `locale` is the saved language preference in `general.json` and defaults to `system`. The contract reports `observed_context.locale_scope: "all_surfaces"`. At startup and immediately after a patch, the persisted preference applies across the settings window, tray menu/tooltip, and Keep-awake request reason (`system` follows the supported Windows UI language). `theme` (`system`, `light` or `dark`, default `system`) forces the settings window theme, native title bar and Mica included; `system` follows the Windows app mode. The tray menu does not follow it yet. The tray visibility value defaults to `true`, and legacy visibility overrides are ignored. `update_mode` and `observed_context.updates` are described in [Updater contract](#updater-contract). |
| Keep-awake | `enabled` is the saved preference in the existing `keep-awake.json`. A pipe patch, setter action or tray toggle saves the preference and applies it live on the resident window thread. `observed_context.active` reflects whether the resident runtime holds its system-required request, including a request that may still be held after failed cleanup. `apply_error` reports a power-request operation failure and `reason_error` reports a reason refresh failure. Each is `null` when clear. |
| Keep-awake detections | `competing_keep_awake` is `null` before the sampler publishes. Each entry carries a tool ID, observed detection source, process presence and any readable saved settings, with source, confidence, freshness and observation time. An entry's `active` is `null` because process presence and saved settings cannot attribute a live Windows request. Reads that include this section request a one-shot refresh on the existing sampler. |
| Status and Tiers observations | `presence`, `display_state` and `power_source` come from the core's Windows notifications and are `unknown` before evidence arrives. Session lock, console connection, remote connection, logon and suspend are nullable observations. `input_origin` is `unknown_origin`. `energy_saver`, `active_scheme`, `away_inhibitors`, `external_owners` and `cpu_metrics` are `null`. `pdh_sampler_state` is `unavailable` and `sampling_suspended` is `true`. |
| Tiers settings and control | `tiers.json` holds the enable preference and the user settings validated by the mock. Every resident snapshot projects the saved preference as `tiers_enabled`. When the projected value changes, Status and the other sections advance their revisions and emit `section.changed` alongside Tiers. The effective tier and control mode are both `unavailable`, with cause `tier_engine_unimplemented`. The slice has no tier overrides, stream leases or verified applied settings. |
| Monitors | Two settings in `monitors-view.json` (kept apart from `monitors.json`, the opt-in file, and locked by its own `monitors-view.lock`). `layout_scale`: `physical` (default) draws the layout at the monitors' real size, `windows` in desktop pixels as Windows Settings does. `layout_anchor`: `start` (default), `center` or `end`, the edge of neighbouring monitors kept aligned when the layout is converted to real size and Windows shows no exact alignment (start is the top, or the left for monitors stacked vertically; end is the bottom, or the right). Both are set by the `monitors.set_layout_scale` and `monitors.set_layout_anchor` actions (argument `layout_scale` or `layout_anchor`). The monitor actions report `module_unimplemented`. `observed_context` publishes the monitor worker's latest discovery: `discovery` is `pending` before the first enumeration, `observed` after a successful one and `failed` with the Win32 code in `discovery_error` otherwise. `monitors` lists the unambiguous monitors (`resource_id`, `display_name`, `edid_model_id`, `physical_monitor_count`, and the display-only `monitor_name` from the EDID, `adapter_name` and `desktop_mode` with the virtual-desktop position `x` and `y`, `width`, `height`, `refresh_hz` and `rotation`, the degrees the monitor is turned clockwise from its native orientation (0, 90, 180 or 270; Windows turns the image counter-clockwise by the same angle), and `physical_size_mm` (`width`, `height`, in the panel's native orientation), each `null` when Windows does not report it, and also until a separate presentation worker has read them: the basic observation is published first and the details follow in a later Monitors revision, so they never delay recovery). `facts` holds what Windows knows about each monitor, described in [Monitor facts](#monitor-facts). `ambiguous_displays` lists the outputs whose physical mapping cannot be proven (`display_name`, `physical_monitor_count`, `reason`). Both lists are `null` until a discovery succeeds. Discovery runs at startup and on display changes in the core that holds the monitor gate. The monitor actions report `module_unimplemented`, and the monitor and recovery paths continue to run independently of this pipe. |
| CPU, GPU and Profiles | The reserved sections return `module_unimplemented`. |

The resident backend accepts baseline patches and the setter actions for locale, keep-awake and
tiers. It resolves inherited and released fields to defaults. A patch containing
`tray_icon_enabled` is refused in full, and the `general.set_tray_enabled` action is unavailable.
Both return `action_unavailable` with `unavailable_reason: "tray_visibility_unimplemented"`.
Hiding the tray requires a reliable way to open Settings while the icon is hidden.
Unavailable runtime actions report `action_unavailable` with a reason. If the config
lease is missing or a settings file cannot be read, the affected section yields writes and
reports unavailable intent. The pipe does not repair or replace an unreadable settings file.

Keep-awake reads the existing version 1 preference and preserves unfamiliar top-level members
verbatim when it saves. Legacy files can omit the `inherited` marker. A newer schema requires
a compatible writer. General and Tiers continue to validate their own document format.

The resident pipe binds after the hidden window and apply handoff are ready. The pipe runs on
its own current-thread executor. Reads use published in-memory snapshots.
The pipe writes and local tray toggle share one config lane through persistence, live apply and
publication. A competing pipe write receives `queue_full`. A competing tray toggle reports a
config lock failure. An edit rechecks the file under the live lock and atomically replaces it.
The file stores an account-wide preference. Each resident core starts from one read of that
preference and controls its own session request. If another session changed the file, a
revision-checked edit publishes the refreshed preference and returns `revision_conflict`.
`observed_context.session_enabled` reports the local intent that drives the tray check mark.
It can differ from the saved setting. An external edit updates the saved setting in the
snapshot on reconciliation. A local tray click sets the inverse of its displayed session
intent, saves that choice, then applies it in the current session.

A successful Keep-awake write returns its updated snapshot after live apply. A failed reason
refresh can coexist with successful live apply. Both backends return the following values in
`error.details.write_outcome` when applicable.

| Value | Meaning |
| --- | --- |
| `not_persisted` | The mutation was rejected before committing. Examples include revision conflicts, lock or read failures, and failure while staging a replacement. On a config error the response is `degraded`, with a config reason and `preference_saved: false`. The connection can still serve requests. |
| `persisted_apply_failed` | The preference was saved and live application either failed or was definitively cancelled before dispatch. The response is `degraded` and carries `preference_saved: true`, `active`, `reason`, and `os_error`. The pipe also publishes the saved preference and observed request. |
| `uncertain` | Replacement returned an error after reaching the replacement call, or a started live apply missed its deadline or lost its completion. A known save still carries `preference_saved: true`. An uncertain replacement omits that field and the core attempts to read the file back under the live config lock. Read fresh section state before asking the user to retry. |

A queued native apply is cancelled at its deadline. A started apply remains fenced against
conflicting Keep-awake writes until the window publishes its outcome. General and Tiers writes
can proceed once the deadline response releases the shared config lane. While the outcome
remains unknown, `observed_context.apply_pending` is `true` and `active` is `null`. Late completion
publishes the resulting observation. The tray distinguishes a failed save from a failed live
apply. Observation events also advance section revisions.
Competitor refreshes that only update observation timestamps, or move evidence between
`observed` and `stale` while a refresh runs, leave the revision unchanged.

A dispatched write can still commit after its connection closes, and remaining subscribers
receive the result. Shutdown closes admission and disconnects clients. A dispatched pipe write
checks for shutdown before replacing the settings file. If replacement already started, the
worker retains its config lease until it returns. Ordinary quit allows up to 1,500 ms for the
pipe worker to drain in parallel with window teardown. Windows end-session skips that wait.
An interrupted staging file is ignored on read and overwritten by the next save. The bridge
uses its existing uncertain-write and resync flow after a connection timeout.

### Monitor facts

`observed_context.monitors[].facts` holds what Windows already knows about a monitor, read without
DDC/CI ([ADR 0031 §2](adr/0031-monitor-facts-and-vcp-probes.md#2-monitor-facts-come-from-what-windows-already-exposes)).
It is `null` until the presentation worker has read the monitor. Every fact is
`{ "value", "status", "source" }`. None authorizes a write or says that a monitor supports DDC/CI.

| `status` | Meaning |
| --- | --- |
| `reported` | Windows or the monitor states the value. |
| `default` | Windows filled a gap with a standard value: the EDID is missing, invalid or stale, the output is in a clone set, or the EDID states no usable luminance in an extension that it declares and whose checksums are right. It says nothing about the monitor, and the Monitors page does not show it. |
| `estimated` | Derived, or from a source that does not answer the exact question. |
| `absent` | Not available, or not attributable to one monitor. `value` and `source` are `null`. |

`source` is `edid`, `wmi`, `dxgi` or `ccd`.

| Fact | Value |
| --- | --- |
| `name` | Text. It also stands in for `monitor_name` when the live connection gives none. |
| `manufacture_date` | `year`, `week` (1 to 53 or `null`) and `model_year`, `true` when the year is the model's. |
| `physical_size_mm` | `width` and `height`, also published as the monitor's `physical_size_mm`. `estimated` when it comes from WMI, in whole centimetres. |
| `color_primaries` | `red`, `green`, `blue` and `white`, each `[x, y]` in CIE 1931. |
| `connection` | `vga`, `dvi`, `hdmi`, `displayport`, `internal`, `miracast`, `indirect_wired` (a USB display adapter or similar), `virtual` or `other`. It is the connection Windows sees: an adapter or a dock can hide the monitor's own input. |
| `listed_modes` | `preferred` and `modes` (at most 64, largest and fastest first, interlaced ones left out), each with `width`, `height` and `refresh_hz` in the native orientation. The monitor lists them; the graphics adapter or the cable may not reach them. |
| `bits_per_color` | Bits per channel sent to the monitor now. |
| `color_space` | `srgb`, `hdr10` or `other`. `srgb` covers every SDR mode. |
| `luminance_nits` | `min`, `max` (peak) and `max_full_frame`. |
| `color_mode` | `sdr`, `wide_color` (SDR with automatic colour management) or `hdr`. |
| `hdr_supported` | Boolean. Before Windows 11 24H2, Windows reports only "advanced colour": the value is then `estimated` when that is supported and off, and `absent` when it is on for wide colour. |

A monitor gets facts only when one active connection leads to it, on the desktop output found by
discovery, and nothing changed while they were read. WMI rows match by device instance ID and
model. The fast sources are published first, then WMI, which is given up after 5 seconds or as soon
as a newer discovery replaces this one. While the topology is unchanged, what WMI said before stays
until WMI answers in full or gives a new value. The facts that a display change can alter
(`bits_per_color`, `color_space`, `luminance_nits`, `color_mode`, `hdr_supported`) are `absent`
until they are read again. Displays that Windows duplicates usually appear in `ambiguous_displays`,
without facts; the simulated clone covers the case where discovery still separates them. Serial
numbers, EDID bytes and hashes are never published. WMI is never asked for the serial number.

### Updater contract

The General section carries the updater's settings, state and actions ([ADR 0009
§3](adr/0009-releases-channels-updater.md), [ADR 0025](adr/0025-update-modes-pinning-downgrade.md)
and [ADR 0027](adr/0027-developer-mode-gates-channel-switching.md)). The resident service can check and stage
with a configured trust list. The list remains empty pending #355, so no production network
request or installation is enabled. The isolated mock never contacts a release server.

- `update_mode` is a desired setting: `automatic`, `ask` (default) or `manual` (ADR 0025 §1).
  When mode changes are unavailable, a `section.patch` containing `update_mode` is refused with
  `action_unavailable`, `updates.set_mode` is unavailable, and the resolved value carries the
  updater's reason in `conflict_or_skip_reason`.
- `observed_context.updates.unavailable_reason` explains why the updater cannot act on this build:
  `non_release_build` for `local` and `pr` builds, which never update themselves, and
  `module_unimplemented` for the isolated mock on release builds. The resident reports
  `update_unconfigured` when no signing key is compiled in. The service adds
  `not_installed` for a copy that runs outside its installed folder (ADR 0009 §3, ADR 0034), and
  `install_location_unsupported` for an installed folder on another volume than PowerTamer's data,
  or one that the user cannot write to (ADR 0034 §1). It is `null` once the updater can act.
- `observed_context.updates.installed` is the running build: `version` (SemVer), `label` and
  `channel`. `previous` has the same shape for the build kept for a revert, and is `null` when
  there is none.
- `phase` is one of the ADR 0009 §3 update states:
  - `idle`: no check has run since the core started, or the last result was cleared.
  - `checking`: a manifest check is running.
  - `up_to_date`: the last check found no newer build on the channel.
  - `available`: a newer build exists and nothing is downloaded yet (Manual mode, or a pending
    download in the other modes).
  - `downloading` and `verifying`: the archive is being fetched, then its signature and hashes
    are checked.
  - `staged`: the build is verified and staged, and waits for the user in every mode. Automatic
    does not install by itself yet (#514). Installing it restarts the core.
  - `error`: the last step failed, with the reason in `error_code`.

  `target` describes the build being offered or staged (same shape as `installed`), `progress`
  is `{received_bytes, total_bytes}` while downloading, and `error_code` is one of the ADR 0009
  §3 updater errors in the `error` phase. Each is `null` when it does not apply.
- `last_checked_at_utc` is the time of the last completed check (RFC 3339). `blocked_by` lists
  the ADR 0009 §3 hard safety gates that currently hold, in that ADR's order: `lease`, `ddc_job`,
  `passive_yielded`, `journal` and `other_session_active`.

- `refusal_code` says why the last install was refused while its build stays `staged`, with one of
  the updater codes, such as `update_mock_running` while an installed mock is open (ADR 0036 §2,
  ADR 0038 §3). It is `null` before an install, once another check or install starts, and when
  Automatic is refused for a reason other than an open mock.

  The names of `target`, `progress`, `refusal_code` and `blocked_by` and its values are not fixed by
  an ADR. They are provisional until the service slice of #57 emits them.
- `can_leave_dev` and `leave_dev_reason` are the ADR 0027 §5 return check and its reason
  (`checking`, `offline`, `no_stable` or `stable_lacks_developer_mode`). They stay `null` until
  the Dev channel and developer mode reach the contract.

The section lists the seven signed-updater actions (`updates.check_now`, `updates.install_and_restart`,
`updates.set_mode`, `updates.set_channel`, `updates.revert_previous`, `updates.list_builds` and
`updates.install_build`) plus the caller-agnostic source-install action `updates.install_source`.
Use the reason on each action. A section-wide reason such as a
missing config lease takes precedence. Check takes an empty object. Set mode takes
`{ "update_mode": "manual" }` or another mode above. Install requires the current revision
and `{ "target": { "version": "...", "label": "...", "channel": "..." } }` matching the
confirmed offer. It remains unavailable until the resident can hand off its lock safely.
`updates.install_source` ([ADR 0044](adr/0044-source-install-through-core.md) §§1–3,
[ADR 0046](adr/0046-source-install-gates.md) §1,
[ADR 0047](adr/0047-background-source-preparation.md) §§1–2, 5) waives `non_release_build`, empty
`TRUSTED_KEYS` and the version-newer check, while keeping `not_installed`,
`install_location_unsupported`, `developer_mode_off` and all hard safety gates (including an open
installed mock). Before staging, copying or stopping the core, it resolves Known Folders
(`FOLDERID_RoamingAppData` and `FOLDERID_LocalAppData`), confirms `data_dir` matches
`<LOCALAPPDATA>\PowerTamer`, runs a fail-closed MSIX `LocalCache` virtualization self-probe and
refuses with `appdata_virtualized` or `virtualization_probe_failed` (no bypass flag, no raw paths
in logs or state). When the probe is indeterminate, `detail` carries one of the fixed path-free
codes `folder_unknown`, `root_mismatch`, `write_failed`, `scan_failed`, or `cleanup_failed`. It
requires `expected_revision` and
`{ "package_path", "expected_commit", "expected_source_digest", "expected_package_digest", "expected_installed_version", "expected_installed_commit" }`
with full lowercase hex `SHA-40` commits and canonical `SHA-256` source and package digests. It
refuses with `expected_package_digest_mismatch` in both Phase 1 and Phase 2 when the verified
package's `manifest.json` `SHA-256` disagrees (no raw paths in logs or state), and with
`installed_build_mismatch` when the running executable version or commit differs. `stable` and
`pr` builds never ship `tools\pt-build.exe`, while any running build accepts optional
`tools\pt-build.exe` in a verified `local` source package (same regular-file, no-reparse-point,
size and `SHA-256` checks as `cli\pwrtmr.exe`) and backs up, restores on rollback, or removes an
old `tools\pt-build.exe` (and empty `tools\`) when replaced by a signed build; signed
`updates\staged\` manifests remain unchanged. It copies the verified package to
`updates\source\<package_digest>\` (separate from
signed `updates\staged\`), cleans up only that internal copy on completion, refusal or failure, and
never deletes or modifies the caller's `package_path`. A `package_path` that is `updates\source\` or
lies inside it is refused with the reason `invalid_package_path`, and nothing in it is deleted. The
most recent outcome is exposed in `observed_context.updates.last_source_install` (`null` until a
source install runs, otherwise
`{ outcome, version, commit, source_digest, package_digest, error_code, reason, quit_outcome, completed_at_utc }`,
where `version` and `package_digest` are `null` when an early refusal happened before package
verification and `reason` is an optional structured snake_case token).

A core that gives the install back once it has asked for the stop says why. Each write is best effort.

| `reason` | What happened | The core | `last_source_install` |
|---|---|---|---|
| `restoration_not_clean` | The stop was not clean. `quit_outcome` holds `{ restoration, unresolved_records, workers_in_flight, ui_exited }`, as in a quit reply. It is `null` with every other reason. | keeps running | written before the answer |
| `user_quit` | Another quit request joined, from a person or a client. It wins over every other reason, except those of the last row. | ends, unless that quit asked for a clean stop and did not get one | written before the answer |
| `drain_refused` | The core could not begin this stop, for example because another quit was already running. | may be ending | written, unless the core ends first |
| `hard_gate_blocked` | A hard gate came back after the first check. `blocked_by` names it. | keeps running | written |
| `update_lock_lost`, `session_end`, `supervisor_unresolved`, `journal_unreconciled` | The core cannot tell who owns the install. Its log names the cause under `update_lock_lost`. | ends | left as it was |

Any other refusal at that point, such as `checksum_mismatch` or `phase2_refused`, leaves the core
running and is written. `user_quit` and `drain_refused` can mean that someone quit PowerTamer, so a
caller does not start it again by itself. A caller that loses the core without an answer reads the
record, and treats one that did not change as unknown.

Failed source first-starts are tracked by package digest, never by version, leaving signed channel
high-water marks and `failed_auto_version` untouched.

For `install.ps1 -FromSource` and recovery after a forced stop ([ADR
0044 §4](adr/0044-source-install-through-core.md#4-when-the-clean-stop-fails-the-steps-of-decision-5c),
[ADR 0035 §3](adr/0035-command-line-client.md#3-the-internal-channel-powertamerexe---request)),
the installed `powertamer.exe --request --client-build <identity>` channel parses and validates the
bounded JSON request and `--client-build` identity first. For `updates.source_install_precheck` and
`updates.source_install_swap` only, it runs the fail-closed MSIX `LocalCache` virtualization
self-probe against the resolved `data_dir` before creating any directory or acquiring
`update.lock` / `staging.lock` (returning `appdata_virtualized` or `virtualization_probe_failed`
with path-free `detail`, exit 5, without touching locks or `updates\`). It then acquires locks per
method:

- `core.close_window` takes a non-blocking shared `update.lock` lease and requires empty parameters
  (`invalid_params`, exit 11, otherwise). It looks up only the real `PowerTamerCoreWindow` (a mock
  window never counts) without contacting the pipe, verifies same-session, same-user ownership and
  basename `powertamer.exe`, and requires the executable to reside in this build's registered
  install folder. It returns `{ "closed": false }` when no core runs, refuses a core from elsewhere
  with `core_outside_install_folder` (exit 5), and fails closed with `core_window_unknown` (exit 5)
  on ambiguous or mismatched windows. For a matching core it posts `WM_CLOSE` asynchronously and
  waits up to 30 seconds, returning `{ "closed": true }` on exit or `timeout` with
  `stage: "exiting"` (exit 12).
- `updates.source_install_precheck` takes a non-blocking shared `update.lock` lease (same as
  `core.status`, `core.close_window`, `section.get`, and `section.action`). With `{}` (readiness
  mode, no package required), it never contacts the pipe, checks the installed folder without
  writing a probe file, inspects only `PowerTamerCoreWindow` (a mock window never counts), checks
  `other_session_active`, and probes `can_outlive_caller` with a suspended child created with
  `CREATE_BREAKAWAY_FROM_JOB` and inspected via `IsProcessInJob` (running no application code and
  terminating the probe immediately). It returns
  `{ source_install_version, installed_version, installed_commit, developer_mode, core: { running, from_install_folder, folder, pid }, other_session_active, can_outlive_caller }`.
  With a `SourceInstallParams` object, it stops nothing and copies nothing. In either mode it
  writes nothing except the lock file, when it is missing, and the probe's short-lived files in
  `%APPDATA%` and `%LOCALAPPDATA%`. In package mode it checks installed
  location (without writing a probe file), running executable version/commit, the fail-closed MSIX
  `LocalCache` self-probe, developer mode, `package_path` outside `updates\source\`, read-only
  package verification and bound commit/source/package digests, and live on-disk schema versions
  against `schema_ceilings`. On success it returns
  `{ source_install_version, developer_mode, installed_version, installed_commit, package: { version, commit, source_digest, package_digest, commit_date, commit_subject } }`;
  on refusal it returns `action_unavailable` (exit 5) with `unavailable_reason` (such as
  `not_installed`, `install_location_unsupported`, `installed_build_mismatch`,
  `appdata_virtualized`, `virtualization_probe_failed` with path-free `detail`,
  `developer_mode_off`, `invalid_package_path`, `identity_mismatch`,
  `expected_package_digest_mismatch`, `unsupported_source_install`, `newer_data_on_disk`, or
  `disk_schemas_unreadable`), or `invalid_params` (exit 11).
- `updates.source_install_swap` takes `staging.lock`, then `update.lock` exclusively without
  waiting and without ever taking a shared lease first (returning `staging_locked` or
  `update_in_progress`, exit 5, if either is held; a running installed core holds `update.lock`, so
  it gives `update_in_progress`). It refuses with `core_still_running` when a core that does not
  hold that lock runs in this session, for example from a build folder, then repeats the
  fail-closed virtualization check before any
  install-folder probe, transaction cleanup, recovery, or `updates\state.json` write. It inspects
  `update-tx.json`: cleaning `Staging` (recording `interrupted_before_swap` for `local`
  transactions) and `Committed`, or spawning recovery as at an ordinary start and refusing
  (`interrupted_swap_recovery_started` / `interrupted_swap_recovery_failed`) on `BackingUp`,
  `Swapping`, `Verifying`, or `RollingBack` (recovery handoff only starts the supervisor, which
  waits for the parent process to exit; the caller must verify completion separately), and failing
  closed with `tx_unreadable`. It repeats the full pre-check plus `other_session_active` under the
  exclusive lock, copies into `updates\source\<package_digest>\`, writes `update-tx.json` and the
  known-good supervisor copy, and spawns the supervisor with the inherited exclusive `update.lock`
  handle. It never starts that supervisor inside the immediate job of its caller, which could end
  both between two file moves: when that job forbids leaving it, the answer is `job_no_breakaway`.
  An outer job that forbids it goes unseen here, so a caller checks that before it stops anything.
  Once acknowledged, it returns
  `{ status: "handed_off", tx_id, package_digest, version, commit }`. When no supervisor
  runs (`supervisor_spawn_failed` or `job_no_breakaway`), no program file has moved, and
  it removes the transaction and internal copy without touching the caller's package or signed
  `updates\staged\`. On an unresolved supervisor it drops the parent's `update.lock` handle and
  polls non-blocking exclusive reacquisition under the same bounded budget as ADR 0038 §3 while
  keeping the supervisor and `staging.lock` alive:
  - if Windows is ending the session, it preserves `update-tx.json` and the internal copy, leaves
    `updates\state.json` untouched, and returns `session_end`;
  - if another holder still holds `update.lock` when the budget expires, it preserves both, leaves
    `updates\state.json` untouched, and returns `supervisor_unresolved`;
  - if exclusive `update.lock` is reacquired and `update-tx.json` is absent or still `Staging`
    (and cleanup succeeds), it cleans up the transaction and internal copy, records
    `supervisor_spawn_failed` in `updates\state.json`, and returns `supervisor_spawn_failed`;
  - if exclusive `update.lock` is reacquired and `update-tx.json` is past `Staging`,
    corrupt/unreadable, or cannot be cleaned, it preserves both and returns `journal_unreconciled`
    for reconciliation at next startup.
  A build that is not the installed one answers `not_installed` and leaves `updates\state.json`
  alone. Other refusals recorded before handing off update its `last_source_install` without
  touching `failed_auto_version` or signed high-water marks.
A configured resident checks at startup in Ask and Automatic. Manual schedules no check. The UI never decides eligibility itself (ADR 0006): it shows
these actions and their reasons as the core reports them. The `update_channel` and
`developer_mode` settings arrive with the ADR 0027 slice.

## Mock backend

The Windows core's `--mock` mode serves the first-page section contracts from memory on its mock
pipe. It starts before the normal core initializes its power, monitor, configuration or journal
code. Stop a terminal-launched mock from its terminal; a `--tray` mock also quits from its tray
menu, and a mock opened from the real tray ([ADR 0028](adr/0028-in-app-mock-launcher.md)) ends with
the core that launched it. A second mock with the same tag fails to start while the name is held.
The mode, and the window's `--mock-pipe`, are compiled only into `local`, `pr` and `dev` builds;
`stable` builds leave it out ([ADR 0018
§5](adr/0018-isolated-mock-instance.md#5-build-channel-gate)). `--help` does not list it, and it
cannot be combined with any other action or directory option.

```powershell
cargo run --offline --locked -p powertamer -- --mock
cargo run --offline --locked -p powertamer -- --mock --mock-state=tiers=conflict --mock-state=status=unknown
```

`--mock-state=<section>=<state>` may be repeated for distinct sections. States are `normal`,
`degraded`, `unsupported`, `conflict`, and `unknown`. The mock keeps section revisions and
overrides until process exit. The simulated normal tier and keep-awake switches start off, and
the tray visibility value is true.
Status and the other sections are independent scenarios in this slice. Capability and observed
state carry `simulated: true`. The verified applied settings array remains empty. The mock issues
no device or OS claims that would require read-back.

## Settings window bridge

Pass a `params` object to the Tauri commands from the main window.

| Command | Parameters | Result |
| --- | --- | --- |
| `section_list` | Optional `sections` and `include_reserved` | `{ sections: SectionSnapshot[] }` |
| `section_get` | `section` | `SectionSnapshot` |
| `section_patch` | `section`, `patches`, `expected_revision`, `connection_epoch`, optional `profile_id` | Updated `SectionSnapshot` |

A read opens the pipe, negotiates the version, subscribes to `section.changed`, and reads a fresh
section list before dispatching the read. Register listeners before the first read. The main
window receives `sections-resynced` with the fresh list and `section-changed` with the core event
envelope. The bridge suppresses changes already covered by the fresh list.

The bridge adds `connection_epoch` to every snapshot it delivers, including event snapshots.
Send that epoch and the snapshot's `revision` as `expected_revision` when the user confirms a
patch. The bridge checks both against its current section evidence before sending the patch.
The epoch belongs to the Tauri bridge. The core wire format and its atomic revision check stay
as specified by ADR 0006.

On disconnect, the bridge emits `sections-resynced` with `null`. An interrupted patch returns
`degraded` with `details.write_outcome` of `not_dispatched` for a queued or old-epoch write, or
`uncertain` once sending started and no definitive response arrived. An uncertain write may have
committed. The window clears its editable snapshots, re-reads to establish a new connection, and
requires the user to reconfirm against fresh state. A restarted core can reuse the same numeric
revision. The bridge never replays a patch.

Launch `powertamer-ui.exe` and `powertamer.exe` from the same directory. For local builds, a
shared `CARGO_TARGET_DIR` and build profile put the two executables together. Build both against
the shared contracts that include the `unavailable` tier and control codes.

## Shared protocol and mock behavior

- The default list has ADR 0006's five active names. The three reserved names return
  unsupported snapshots with `module_unimplemented`. Monitors saves only its layout scale in both backends;
  in the mock's normal scenario it reports two simulated monitors, one with HDR on, and one ambiguous
  display; `conflict` reports an internal panel, a monitor without EDID and one in a clone set;
  `unknown` has not discovered yet and `degraded` reports a failed enumeration. Explicit list selection takes
  precedence over `include_reserved` and preserves the caller's order.
- Status is read-only. Only the baseline profile is writable. A revision starts at 1 and advances
  once per successful patch. In the mock, inherit and release remove an override in memory and expose the
  conservative default. Resolved values identify their source profile, revision and policy layer.
  The `conflict` scenario yields writes to an external owner. A stale write revision is tested
  independently on a writable section.
- The tier settings use the user-setting bounds and exit/enter gaps in
  [ADR 0004](adr/0004-tier-state-machine.md). Derived sampler settings remain out of scope.
  `general.locale` accepts `system` and common BCP 47 language, optional script, and optional
  region forms. The mock stores the locale as intent.
- The mock accepts the same tier, keep-awake and locale setter actions in memory. Both backends
  refuse tray visibility patches and actions with `tray_visibility_unimplemented`.
  Runtime actions such as tier overrides, lease release, monitor recovery and core quit report
  unavailable. The Tauri bridge exposes the requested read and patch commands.
- Control requests use nonempty identifiers of up to 128 bytes. Duplicate JSON keys are rejected
  as an invalid wire payload. Known section lists with duplicate entries are invalid parameters.
- A connection has one replaceable event subscription. The mock emits section changes with
  `{ section, revision, snapshot }` and marks snapshots coalesced under pressure. Telemetry
  subscription options have no effect on section notifications. Welcome advertises lease and
  telemetry support as false. The telemetry-only RPC aliases are deferred with telemetry.
- The pipe server normally rearms the same eight handles. A terminal error frame can drain on a
  worker up to the write deadline. A failed slot gets up to three paced replacement attempts
  while other slots keep their connections and retain the pipe name. An exhausted slot is
  dropped. Startup fails if the first listener cannot claim the name. The service stops if it
  loses its final listener.

## Peer checks and threat boundary

The pipe DACL restricts access to the current user SID. Both sides verify the connected peer's
session and inspect its process image. The core accepts same-session CLI and host executable
names. It relies on the DACL for the account check if Windows denies access to the peer token.
The bridge requires a readable matching SID and compares the server image with the resolved path
of `powertamer.exe` beside the UI executable. The UI derives this path from its own executable
location.

The account and session checks protect against other users and sessions. A basename alone
cannot authenticate a server. When the genuine listener is absent, same-user code running as
`powertamer.exe` can impersonate it to a client that checks only the basename. The location check
rejects a same-name executable at a different location. Arbitrary same-user code can still
tamper with a user-writable portable installation or its processes. Never reuse these peer
checks for the elevated helper (#47).

## Conformance

The JSON fixture file under `crates/powertamer/tests/fixtures/` describes pipe sessions, frame
exchange and assertions. Run `cargo test --offline --workspace` on Windows. The harness runs
the same server and codec on isolated pipe names. Shared scenarios run against both backends,
with a temporary config directory and a fake clock for the real backend. Mock scenario and
simulated-provenance checks run against the mock. Resident checks inject observations, exercise
config persistence, live keep-awake apply and failures with a fake power adapter, tray and pipe
ordering, tier preference events, and shutdown with an in-flight write. A slow write leaves other
clients' reads and events live. Additional tests exercise the client
limit, the user-SID-only DACL, name retention, bounded terminal writes, slot failure and recovery,
request queue overflow and cancellation, and non-telemetry coalescing. In-process checks cover
mismatched sessions, different SIDs and a same-name executable at a different location. The
bridge's framed reconnect fixture starts each connection at the same revision and verifies
that queued and uncertain writes never reach the new connection.

Category 4 needs lease RPCs and display-policy actions. The telemetry drop counters in category
10 need a telemetry producer. Live Tauri window exercise, resident footprint measurements (#37)
and cross-account, elevated and packaged-peer checks remain open.
