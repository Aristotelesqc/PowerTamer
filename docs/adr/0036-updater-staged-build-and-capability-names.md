# ADR 0036: A staged build during checks and refused installs, and capability names

- Status: accepted
- Date: 2026-12-18
- Accepted: 2026-12-18
- Amends: [ADR 0009](0009-releases-channels-updater.md) §3 (update states while a build is
  staged, a refused install of a staged build, and the format of signed manifest `capabilities`)
- Builds on: [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0025](0025-update-modes-pinning-downgrade.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md)
- Issues: #57, #352, #353, #355

## Context

The offline base of the updater (#351, PR #362) implements the
[ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater) update states,
hard safety gates and signed manifest. Its review left three questions that ADR 0009 does not
answer. The owner settled them on 2026-12-18 (choices 1B, 2A and 3A in the #57 work).

1. ADR 0009 lists the `staged` state but does not say whether a check may run while a build is
   staged. If it may not, a newer build stays hidden until the staged one is installed or
   discarded, and installing the staged one first means two restarts in a row. On the `Dev`
   channel a staged build goes stale quickly.
2. ADR 0009 refuses an install while a hard safety gate holds, but does not say what happens to
   the staged build then. Turning the refusal into an `error` state discards the staged build,
   which must then be downloaded again.
3. [ADR 0027 §4](0027-developer-mode-gates-channel-switching.md#4-turning-it-off) added the
   signed `capabilities` array without a format for its identifiers. A typo in a published name
   would then pass verification and silently turn a capability off.

## Decision

### 1. A check may run while a build is staged

A check (background or `updates.check_now`) may start while a build is `available` or
`staged`. It is refused only while another check, download or verification is running
(`update_in_progress`).

- When the check finds a build newer than the staged one, the newer build replaces it, under
  the usual update mode (ADR 0025 §1): it is downloaded and verified like any other build.
- The older staged files are deleted only once the newer build is verified and staged. If the
  newer build cannot be checked, downloaded or verified, the error is reported and the older
  staged build stays staged and installable.
- When the check finds nothing newer than the staged build, the staged build stays as it is.
- Every ADR 0009 §3 verification, replay protection and fail-closed rule applies to the newer
  build unchanged.

### 2. A refused install keeps the build staged

When a hard safety gate of ADR 0009 §3 refuses the install of a staged build, whether the
install is automatic (Automatic mode) or started by the user, the build stays `staged`. Nothing
is discarded or downloaded again.

- The `general` section reports the gates that hold, in ADR 0009's order, beside the staged
  build (`blocked_by`), and a refused user action reports why it was refused.
- Automatic mode installs the staged build once no gate holds, as ADR 0009 §3 already requires.
- The other-session gate keeps its ADR 0009 code, `update_other_session_active`, for the
  refused action; the state stays `staged` rather than `error`.

### 3. Capability identifiers are strict

Each identifier in a signed manifest's `capabilities` array is one or more words of lowercase
ASCII letters and digits joined by single hyphens (`developer-mode`), and appears at most once
in the array. An absent field or an empty array declares no capabilities, as ADR 0027 §4 sets.

- A manifest that breaks this rule fails closed as a malformed manifest
  (`update_archive_invalid`), like any other invalid field of ADR 0009 §3.
- The publication workflow (#355) checks the capability names of every manifest it builds and
  refuses to sign one that breaks the rule, so the refusal never reaches an installed build.

## Rejected alternatives

- **No check while a build is staged.** It keeps the state machine smaller, but hides newer
  builds until the user acts and leads to two restarts in a row.
- **A refused install becomes an `error`.** It is more visible, but throws away a verified build
  that must then be downloaded again, while the reason is already shown in `blocked_by`.
- **Any unique non-empty name.** It is more permissive, but a typo in a published capability
  passes every check and silently disables the capability on installed builds.

## Consequences

- #352 adds the transitions of §1: a check from `available` and `staged`, and the replacement of
  the staged build only after the newer one is verified.
- #353 keeps a refused install `staged` and reports the gates and the refusal (§2).
- #355 adds the capability-name check to the publication workflow (§3). The offline base already
  rejects such manifests.
- The digest and ADR 0009 §3 carry this amendment.
