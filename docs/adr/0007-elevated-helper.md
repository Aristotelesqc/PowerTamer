# ADR 0007: Privilege boundary and elevated helper

- Status: accepted
- Date: 2026-12-05
- Supersedes: the separate `powertamer-elevated` executable in
  [docs/spec.md](../spec.md#architecture), the Context of
  [ADR 0006](0006-contracts-protocol-mock.md#context) (and scopes its section 4 sole-journal
  statement to v0.1 monitors), and the Context and section 3 helper packaging of
  [ADR 0009](0009-releases-channels-updater.md)
- Builds on: [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md), [ADR 0015](0015-fans.md)
- Issues: #47 (this ADR), #24 (implementation), #78 (journal extension)

## Context

PowerTamer's core, settings window and read-only collection run as the user. Some fan, GPU,
CPU or process controls may need elevation. #47 records the owner's choice to reuse
`powertamer.exe` for a dedicated helper role. The review of #47 and the reviews of #111 and
#128 identify two separate requirements. The helper must withstand untrusted local callers,
and a qualified fan mode must be able to hand back control when its writer dies or stalls.

## Decision

### 1. Roles and lifetime

Use the same `powertamer.exe` for the unelevated core and the elevated roles. An elevated process
enters only the fixed role selected at launch or exits. It starts no tray, visible window, UI
settings server or updater. The core and UI never run elevated. Read-only inventory and telemetry
never start a helper or change Windows group membership, provider permissions or privileges. Show
unavailable data when a source cannot be read with ordinary access.

With explicit administrator consent for the first enabled elevated module, install the protected
copy and register on-demand Task Scheduler tasks for the writer and, when qualified, automatic
fan recovery. Each has a fixed role, absolute executable path and protected working directory.
Enrollment covers a single interactive split-token administrator account, chosen explicitly at
activation; the tasks run under that identity's interactive token with highest privileges.
Other accounts keep ordinary, unelevated use and see elevated modules as unavailable.
Standard-user and multi-user privileged enrollment need a separate decision.
The enrolled account gets start-only access: it cannot change, stop or preempt a running task
or supply arguments. Queue or retry a recovery start if an earlier instance is exiting. The
core requests the writer only when an enabled module needs it. No sign-in trigger or resident
service is required. Task start grants no write authority. Limit startup and connection time.
Keep the writer alive only for active work or an owned setting that needs supervision or restore.

On disable, quit, logoff, suspend or loss of authority, fence new work and run bounded, authorized
cleanup off the event loop. On resume or restart, reconcile owned records before new conflicting
writes. When the last elevated module is disabled, revoke new writes, finish the bounded cleanup
and, once no manual fan handback remains unresolved, remove both tasks through the administrator
maintenance path. Retain and report unresolved records if cleanup fails. Keep the helper binary
and the fan recovery task until verified automatic fan handback completes; other privileged
recovery then requires explicit administrator maintenance. Uninstall follows the same drain,
fence and fan-handback hold before removing tasks and binaries. It reports verified, unverified
or incomplete recovery and preserves unresolved evidence even if other binary removal proceeds.
Surface pending task removal if administrator maintenance is deferred.

### 2. Protected deployment and release verification

Register tasks only against a verified copy in an administrator-writable subtree of Program
Files. Protect the task and its folder, executable and DLLs, all relevant parent directories,
working directory, staging and backups, privileged configuration, and the durable recovery
store and its lock. Restrict ownership and write, stop or delete rights to `SYSTEM` and
`BUILTIN\Administrators`, never the enrolled user's individual SID, which the unelevated
split token shares. Validate effective permissions, inherited rights and path redirection.
Elevated code takes no authority or load paths from user settings, environment,
registry or current directory. Qualify static imports, explicit loads and transitive DLLs. Use
Windows system locations or explicitly approved protected paths for vendor DLLs.

The root of trust for updates is the protected installed copy and its pinned ADR 0009 Minisign
keys, never a program in a user-writable location. The elevated maintenance step first copies the
release files into a protected staging directory, then verifies the manifest signature and every
staged hash there, then activates them. Nothing it verifies stays modifiable by unelevated code
between verification and use. Bind build, channel, architecture, file identity and protocol to
the approved release. Preserve protected version floors and channel high-water marks. A checksum
supplied with an unverified payload grants no authority. Local and PR artifacts are ineligible
for deployed helper roles. The unelevated core may check a release before asking for UAC to
avoid a useless prompt; that check has no security value.

The first activation is an explicit administrator procedure: the owner of the machine starts the
elevated installation knowingly, through UAC. The 0.x releases in ADR 0009 lack Authenticode, so
that first step rests on trust in the downloaded release (trust on first use); the ADR records
this as a residual risk, and the activation screen says it plainly. The elevated installer
verifies its own staged files as above before registering any task. Authenticode signing is a
later improvement, not a prerequisite for 0.x.

A user-writable portable copy remains unelevated and offers only available reads for features
that require the helper. Other portable features keep their ordinary behavior. Privileged writes
require the protected deployment of section 2 and the peer checks of section 4.

### 3. Closed command surface

Use a private, versioned, typed protocol. The proposed first command list is handshake, lease
and progress, operation status, `fan.set` and `fan.release` for a qualified device and control
mode, and `process.apply` and `process.release` for a protected, approved rule and verified
process instance. A fan set carries a bounded numeric target and a unit from a closed enum. Process
apply carries a rule ID and instance reference. The helper obtains the setting and permitted value
from the approved rule. A release asks the writer to reconcile its own record. Each family stays
unavailable until its module and #78 define the payload, ranges, authority and restore contract.
Add any GPU or plan verbs through a reviewed protocol revision. The recovery task has no client
write protocol. No role accepts an executable, arbitrary command, path, registry key, raw vendor
call, recovery value or caller-supplied proof of ownership.

Bound frame size, decoding, concurrent connections, queues, request rates, I/O and execution
deadlines per command. Reject unsupported versions, unknown fields or commands, and invalid
values. Bind requests to the verified connection epoch, ordered request sequence, operation ID
and helper-issued resource generation. Reject duplicates, replays and stale generations, even
on reconnect. Query outcome by operation ID after uncertain completion. A timeout or disconnect
fences queued work and leaves in-flight work subject to outcome reconciliation. Never replay a
write automatically.

For every apply or restore, the helper resolves the target again, checks live capabilities and
ranges, and checks its protected approval, session authority, ownership and generation immediately
before the native call. User settings and profile choices can narrow approved scope. Only an
administrator-approved change can broaden it. A match by name, index or caller-provided PID
alone cannot select a privileged target. Keep native calls and journal I/O off the settings loop.

### 4. Threat model and peer checks

The security boundary is the set of operations the helper accepts, not the trustworthiness of
the core. Code running as the enrolled user can already reach the core through the ADR 0006
session pipe, as the UI and CLI do, and request bounded product actions. Treat every request
reaching the helper as untrusted, whoever sends it. Code running as the same user can obtain at
most what the user could do in the UI: operations bounded by the protected, administrator-approved
policy of section 3. The helper prevents any escalation beyond that policy and rejects other
users, other sessions and remote callers. It verifies each operation itself and never relies on
a decision taken by the core. A user setting, profile, CLI argument or file in a user-writable
location can narrow the protected policy; only an administrator-approved change can broaden it.

Peer checks are routing and defense in depth, not authentication of same-user code. The writer's
pipe is local, created first with explicit least-rights security descriptors that admit only the
enrolled user's linked unelevated logon session, rejects remote clients and grants no impersonation
beyond identification. The writer checks the kernel-reported client against that linked unelevated
logon session, the enrolled user, the active interactive session and an unelevated token, and grants
read-only `TOKEN_QUERY` on its own token to that logon SID. The core checks the kernel-reported
server's protected file identity, session and elevated token, and verifies the role in the
handshake. An image path, basename, SID, PID or claimed build is insufficient by itself, and the
ordinary session-pipe check of ADR 0006 is never reused for this channel. Refuse missing or
unverifiable identity. The fixed recovery task has its own launch authorization and accepts only
protected recovery state and live evidence, even if any enrolled same-user process can request the
task start. Loss of peer verification blocks new writes and preserves authorized cleanup.

### 5. Recovery-only fan role

For a supervised mode under [ADR 0015](0015-fans.md), the writer monitors core liveness and progress
independently of native calls and starts handback within the mode's deadline when the core stops.
The surviving core watches writer exit and progress and can start a fresh recovery process on death
or stall. That role can only return recorded, still-owned devices to their qualified automatic mode.
It cannot set manual duty, apply profiles or accept targets from the caller. It independently
establishes writer loss, a protected progress deadline expiry or an authorized lifecycle handback
before acting. Resolve the exact device and approved backend again and verify actual automatic mode
by read-back. Test recovery without the former writer's memory or cooperation.

Maintain one writer across accounts, sessions and roles for each affected physical resource or
coupled set. On takeover, revoke the old generation, fence its queued work, and establish that
the stalled writer cannot resume and that submitted native work cannot land after handback.
Require positive exclusion before opening the device for recovery. Candidate mechanisms include
a protected interprocess gate held through native completion and a verified process or job
handle for terminating a stalled writer. A timeout, cancellation request or unconfirmed kill
request alone does not establish that a driver has drained pending work: require confirmed
kernel process and handle rundown, then verified automatic-mode read-back across the mode's
settle window. If fencing cannot be established in time, report unresolved recovery and do not
admit writes for that mode.

Qualify the whole deadline from loss or stall detection through fencing, launch, restore and
verified automatic mode against the thermal margin under the worst admitted load. Include the
detection interval in that margin. Prefer autonomous handback where available. Disclose the
qualified scope and residual risk per device, backend and mode. Supervised restore offers no
guarantee if both processes fail or Windows stops. Test suspend and possible warm-reboot retention.
If the mode cannot qualify under ADR 0015, expose the available reads only.

### 6. Journal, audit and status

The privileged writer owns protected durable records. The recovery role can update only the
intent and outcome of authorized handback under the same single-writer gate. Record lineage,
live resource identity, ownership and scope, generation, exact prior state or qualified automatic
target, last verified owned state and outcome. Persist intent before dispatch, recheck authority,
verify semantically, then persist the outcome. Preserve prior evidence across changes and record
late completions. Unknown or corrupt state, failed persistence or uncertain ownership blocks new
conflicting writes. Keep uncertain outcomes visible for reconciliation. The core's transaction ID
is correlation data. A per-user journal, profile or diagnostic cannot authorize privileged replay.

Publish a redacted, versioned snapshot with read-only access for the enrolled account so the core
can show recovery state while the helper is stopped. Include correlation IDs, freshness and
language-neutral states for the ADR 0006 UI, with unavailable status if the snapshot cannot be
verified or read. The snapshot grants no authority and contains no restore values or secrets.
Keep a protected audit of starts, denials, operations and outcomes. Export only redacted codes and
data. A UI or CLI forget action cannot erase protected recovery authority or evidence.

## Rejected

- **Separate, smaller helper executable.** A smaller binary may ease audit. Use one build and
  keep elevated entry points and reachable code small, with separate launch and protocol roles.
- **Elevating the portable core or reusing the ordinary session-pipe check.** Neither supplies
  the protected deployment, policy and peer checks required for unattended privileged operation.
- **A resident Windows service or task that accepts command-line arguments.** On-demand fixed
  roles keep lifetime and authority tied to approved modules and protected recovery.
- **A helper-launched, isolated unelevated core with a private channel.** Same-user code reaches
  the same bounded actions through the ordinary session pipe, so the isolation would add cost and
  fragility (every user-writable input of the core reopens it) without changing what an attacker
  can obtain. The operation boundary of section 4 is the protection.
- **A restart journal as the fan watchdog.** Durable intent survives a crash. Time-sensitive
  handback also requires a surviving process, positive fencing and a qualified deadline.

## Consequences

This ADR authorizes no elevated code or hardware writes by itself. #24 must qualify the
boundary. #78 must be accepted before non-monitor persistent mutation code lands. Each module
must qualify its commands and control modes separately. Pure engines, read-only collection and
mock UI can proceed independently.

### Alignment with other ADRs and the spec

- **Spec, ADR 0006 context and ADR 0009 packaging.** Supersede the separate `powertamer-elevated`
  executable descriptions. There is one `powertamer.exe` build with protected and per-user
  deployment as applicable, plus `powertamer-ui.exe`. Update the spec and align the affected
  wording before dependent implementation lands.
- **[ADR 0006](0006-contracts-protocol-mock.md), sections 2 and 4.** Keep the ordinary session pipe
  trust model and no-passthrough rule. Scope its sole journal authority claim to v0.1 monitors.
  #46 and #78 add read-only privileged operation and recovery projections to real and mock
  contracts without changing the monitor schema or making diagnostics authoritative.
- **[ADR 0009](0009-releases-channels-updater.md), section 3.** Preserve the per-user safe swap and
  `.prev` rules. The unelevated updater has no write access to the protected copy, registration or
  journal. Require exact verified build and `elevated_helper_protocol_version` agreement for new
  elevated work. Report `elevation_helper_version_mismatch` or `helper_update_required` as
  applicable. Ordinary startup and update readiness can succeed with elevated actions unavailable
  once safety gates pass. Before either swap, drain privileged work. Require verified handback
  or a #78-compatible handoff with no live or uncertain in-flight calls. A time-sensitive manual
  fan claim requires verified automatic handback. On failure defer the swap and preserve evidence.
  Keep a compatible authorized recovery path for unresolved records. `.prev` never rolls back
  protected code or recovery evidence. #57 must cover schema compatibility and fail-closed
  mismatches in both paths.
- **[ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md) and
  [ADR 0012](0012-connector-scoped-monitor-recovery.md).** Keep bounded cleanup, policy ownership,
  durable intent and late outcome reconciliation. ADR 0012's connector exception remains specific
  to unelevated monitor On. #78 defines privileged record schemas, resource-specific restore and
  arbitration, grouped transactions and UI states, including offline recovery and uninstall
  reporting.
- **[ADR 0008](0008-process-rules.md), [ADR 0013](0013-collection-layer.md),
  [ADR 0014](0014-profiles.md) and [ADR 0015](0015-fans.md).** Qualify process observation
  unelevated and use exact instance and per-setting recovery for approved process rules. Profiles
  can request only already approved writes. Keep fan safety independent of collection and UI
  cadence. Qualify native fan handback per mode without changing the delegated Fan Control
  boundary.

## Claims to verify

- **Task Scheduler (#24, #56).** Verify fixed executable, role, principal and working directory,
  task and folder ACLs and start-only rights, including argument rejection, concurrent starts,
  split tokens, logon and session transitions, bounded stop, disable and uninstall. Confirm that
  an unelevated process of the enrolled account cannot update, stop or delete a task, and that
  a recovery start requested while an instance is exiting is not lost. Confirm that supported
  launches need no recurring UAC prompt and cannot start the normal core elevated.
- **Files and ACL inheritance (#24, #56, #57).** Verify effective ownership, inherited DACLs,
  replacement and deletion rights through every parent, reparse-point redirection, temporary
  files, backups, journal locks and read-only status access. Exercise failed and interrupted
  install, update and removal from unelevated same-user and other-account contexts.
- **DLL loading (#24, #57 and the backend issue, including #125).** Qualify startup imports,
  `SetDefaultDllDirectories` and `LoadLibraryExW` search flags as applicable, vendor paths and
  dependencies. Verify actual loaded images even with user-controlled environment, working
  directory and registry data. Fail closed if dependency provenance cannot be established.
- **Signature and update checks (#24, #56, #57).** Verify the pinned Minisign signature and
  staged hashes inside the protected staging directory at activation, and that unelevated code
  cannot modify staged files between verification and use. Test wrong key, source changes
  during copy, replay, downgrade, interrupted swap, mismatched builds and protocols, and journal
  compatibility. Check recovery availability after both per-user and protected update failures.
- **Private pipe and peers (#24, #15).** Qualify `CreateNamedPipeW` security descriptors,
  first-instance and remote-reject flags, logon SID and individual rights, client impersonation
  level and `GetNamedPipeClientProcessId` / `GetNamedPipeServerProcessId`, with token, image and
  session queries. Confirm that the elevated and unelevated tokens of a split-token account
  have distinct, linked logon sessions, and that the core can query the writer's token only
  through the `TOKEN_QUERY` grant. Test PID reuse, inaccessible peers, squatting, other users
  and sessions, and that a same-user caller cannot obtain an operation outside the protected
  policy. Exercise
  malformed frames, stale epochs, replay, lost replies and saturation alongside a healthy
  settings client.
- **Durability and fencing (#24, #78, #125).** Qualify protected locks and write-through replace
  under crash and interrupted persistence, and protected process or job handles and native I/O
  completion under writer death or stall. Test tampered journals, cross-session contention,
  stale identities, late completion and recovery without the writer's memory. Measure the whole
  deadline and independent automatic-mode verification on qualified modes, including sensor
  loss, suspend, logoff and warm reboot. #123 and #124 qualify their own backend limits.
- **Ordinary access (#40, #48, #68, #112 and backend issues).** Verify actual ETW/WMI, process
  and sensor read coverage and teardown as a stock standard user. Verify live target identity
  and range checks on the Windows settings and device APIs before accepting any module command.

## Owner decisions

- 2026-12-04, #47. Use the same executable in a dedicated elevated role, with a closed command
  list, a verified protected copy and optional Task Scheduler launch.
- 2026-12-05, #128. Allow supervised fan handback within a validated deadline for qualified modes.
- 2026-12-05, #130. The security boundary is the set of operations the helper accepts: same-user
  code can obtain at most the administrator-approved, bounded actions; no helper-launched isolated
  core. Updates are verified inside the protected staging directory against the pinned keys; the
  0.x first activation is an explicit administrator procedure resting on trust in the download,
  documented as a residual risk; Authenticode is a later improvement.
- 2026-12-05, #130. Enrollment scope: a single explicitly enrolled interactive split-token
  administrator account, with highest-privileges tasks under that identity. Standard-user and
  multi-user privileged enrollment are deferred to a separate design; ordinary use stays
  available to every account.
