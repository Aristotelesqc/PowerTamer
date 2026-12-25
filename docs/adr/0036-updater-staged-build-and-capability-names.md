# ADR 0036: A staged build during checks and refused installs, and capability names

- Status: accepted
- Date: 2026-12-18
- Accepted: 2026-12-18
- Amends: [ADR 0009](0009-releases-channels-updater.md) §3 (update states while a build is
  staged, a refused install of a staged build, the format of signed manifest `capabilities`, two
  error codes for local file failures, and the role of `SHA256SUMS.txt`)
- Builds on: [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0025](0025-update-modes-pinning-downgrade.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md)
- Issues: #57, #352, #353, #355, #366

*Amended by [ADR 0038](0038-resident-update-lock-transition.md#1-two-lock-separation)
(2026-12-22) for §1 only: a check is refused with `update_in_progress` while an install drains,
swaps or rolls back (locally while the core is `updating_draining`, across sessions while
`staging.lock` or the exclusive `update.lock` is held), not only while the exclusive lock is held.*

*Amended by [ADR 0044](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)
(2026-12-24): a source package is never the staged build of §1. It never replaces, hides or discards
a staged signed build and moves no high-water mark, and §2's rule that a refused install stays
staged does not apply to it: it is deleted after success, refusal or failure.*

## Context

The offline base of the updater (#351, PR #362) implements the
[ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater) update states,
hard safety gates and signed manifest. Its review left three questions that ADR 0009 does not
answer. The owner settled them on 2026-12-18 (choices 1B, 2A and 3A in the #57 work), and asked
the same day that each behaviour a person may want otherwise be a setting, with the decision
fixing only its default.

1. ADR 0009 lists the `staged` state but does not say whether a check may run while a build is
   staged. If it may not, a newer build stays hidden until the staged one is installed or
   discarded, and installing the staged one first means two restarts in a row. On the `Dev`
   channel a staged build goes stale quickly.
2. ADR 0009 refuses an install while a hard safety gate holds, but does not say what happens to
   the staged build then. Turning the refusal into an `error` state discards the staged build,
   which must then be downloaded again.
3. [ADR 0027 §4](0027-developer-mode-gates-channel-switching.md#4-turning-it-off) added the
   signed `capabilities` array without a format for its identifiers. A name in the wrong form
   (another case, an underscore, a space) would then pass verification and silently turn a
   capability off.

## Decision

### 1. A check may run while a build is staged

This section is the default behaviour. An advanced setting (#366), on by default and changed
outside the settings window, lets the person turn the replacement off: the staged build is then
never replaced, a check while a build is staged only reports that a newer build exists, and that
build is downloaded once the staged one is installed or discarded. A discard action in the
Updates section lets the person drop the staged build. The rules on locks, high-water marks,
channels and verification below hold in both cases.

A check may start while a build is `available` or `staged`: a manual check
(`updates.check_now`) in every mode, and a background check only in the modes that run them
(ADR 0025 §1; Manual runs none). A check is refused with `update_in_progress` while another
check, a download or a verification runs, and while an install holds the exclusive
`update.lock` (draining, swap or rollback).

- When the check finds a build newer than the staged one, the newer build replaces it under the
  usual update mode (ADR 0025 §1): in Manual, only once the user starts its download. While the
  newer build downloads and verifies, the section shows that build, and the staged one cannot be
  installed.
- The older staged files are deleted only once the newer build is verified and staged. If the
  newer build cannot be downloaded or verified, the error is reported, and once it is cleared
  the older staged build is offered again, still staged and installable. A failed check changes
  nothing.
- The per-channel high-water marks (`highest_accepted_version`, `highest_published_at_utc`)
  rise only when a build is verified and staged, not when its manifest is read. An older staged
  build therefore never sits below the marks, and installing it is never a downgrade in the
  sense of ADR 0025 §3.
- When the check finds nothing newer than the staged build, the staged build stays as it is.
- Every ADR 0009 §3 verification, replay protection and fail-closed rule applies to the newer
  build unchanged.
- A staged build belongs to its channel. When the selected channel changes, a build staged from
  the other channel is discarded, as ADR 0027 §4 already does for pending `Dev` updates.

### 2. A refused install keeps the build staged

This is not a setting: discarding a verified build on a refusal gives the person nothing but a
second download. A person who wants the staged build gone uses the discard action of #366.

When a hard safety gate of ADR 0009 §3 refuses the install of a staged build, whether the
install is automatic (Automatic mode) or started by the user, the build stays `staged`. Nothing
is discarded or downloaded again. The same holds when the install stops before the swap for
another reason that leaves the running build intact, such as a clean shutdown that cannot
complete in time.

- The `general` section reports the gates that hold, in ADR 0009's order, beside the staged
  build (`blocked_by`), and a refused user action reports why it was refused.
- Automatic mode may install the staged build once no gate holds and every other ADR 0009 §3
  condition for an automatic install is met; this ADR adds no new permission.
- The other-session gate keeps its ADR 0009 code, `update_other_session_active`, for the
  refused action; the state stays `staged` rather than `error`.

### 3. Capability identifiers are strict

This is not a setting: it is a rule of the signed manifest format, checked before signing and on
every installed build, not a behaviour a person chooses.

Each identifier in a signed manifest's `capabilities` array is one or more words of lowercase
ASCII letters and digits joined by single hyphens (`developer-mode`), and appears at most once
in the array. An absent field or an empty array declares no capabilities, as ADR 0027 §4 sets.

- A manifest that breaks this rule fails closed as a malformed manifest
  (`update_archive_invalid`), like any other invalid field of ADR 0009 §3.
- The publication workflow (#355) checks the capability names of every manifest it builds and
  refuses to sign one that breaks the rule, so the refusal never reaches an installed build.

### 4. Local file errors name their cause, and the published checksum file

Neither is a setting: the first is part of the error contract the window and `pwrtmr` read, the
second is how the updater establishes trust. The owner settled both on 2026-12-19 in the review
of #388, asking that error messages say which error happened.

- Two error codes join the ADR 0009 §3 list, for local file failures while downloading,
  extracting or staging a build:
  - `update_disk_full`: the disk holding `%LOCALAPPDATA%\PowerTamer\updates\` has no room left
    (Windows `ERROR_DISK_FULL` or `ERROR_HANDLE_DISK_FULL`), or the person's disk quota is used up
    (`ERROR_DISK_QUOTA_EXCEEDED`). The message tells the person to free space and check again.
  - `update_file_error`: any other local file failure, such as access denied, a file another
    process holds open, or a folder rename Windows refuses. The message names those causes.
  Neither is ever used for a network failure, which stays `update_network_error`, and both leave
  installed binaries and configuration untouched, like every other §3 error.
- A failure after the marks of §1 are saved, such as a folder rename that Windows refuses,
  deletes every staged build, so none sits below the marks. The marks are saved once the build
  is verified and before its folder is renamed into place. This narrows §1: in that case the
  older staged build is not offered again, and the next check offers the same version again
  under the usual update mode (ADR 0025 §1). It is not a setting either, since keeping the older
  build would break the §1 rule that a staged build never sits below the marks.
- The updater does not read `SHA256SUMS.txt`. The signed manifest already binds the archive's
  size and SHA-256 and every file in it, while `SHA256SUMS.txt` is unsigned and adds no trust. It
  is published for people who download a release by hand. ADR 0009 §3's "and `SHA256SUMS.txt`
  when present" is read accordingly.

## Rejected alternatives

- **No check while a build is staged.** It keeps the state machine smaller, but hides newer
  builds until the user acts and leads to two restarts in a row.
- **A refused install becomes an `error`.** It is more visible, but throws away a verified build
  that must then be downloaded again, while the reason is already shown in `blocked_by`.
- **Any unique non-empty name.** It is more permissive, but a name in the wrong form (another
  case, an underscore, a space) passes every check and silently disables the capability on
  installed builds. Neither option catches a misspelling in the right form, such as
  `developer-mdoe`; only the publication check against the known names can.

- **Local file failures reported as `update_network_error`.** It keeps the contract at eight
  codes, but that code's message says the update server could not be reached, which sends a
  person with a full disk to check their connection.
- **One code for every local file failure.** It is smaller, but a full disk, the common case the
  person can fix, would get the same message as a file held open by another program.
- **Cross-checking the archive against `SHA256SUMS.txt`.** It costs one more request and can only
  fail closed on a file nobody signed, so it adds failures without adding trust.

## Consequences

- #366 adds the §1 setting, its default and the discard action.
- #352 adds the transitions of §1: a check from `available` and `staged`, and the replacement of
  the staged build only after the newer one is verified.
- #353 keeps a refused install `staged` and reports the gates and the refusal (§2).
- #355 adds the capability-name check to the publication workflow (§3). The offline base already
  rejects badly formed names.
- `docs/core-pipe-mock.md` changes with #352: during a replacement, `available`, `downloading`
  and `verifying` describe the newer build while an older staged build is kept on disk, and a
  failed replacement returns to `staged` once its error is cleared.
- #352 (PR #388) reports local file failures as `update_disk_full` or `update_file_error`, the
  Updates section shows their messages in English and French, and the updater does not fetch
  `SHA256SUMS.txt` (§4).
- The digest and ADR 0009 §3 carry this amendment.
