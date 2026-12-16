# ADR 0021: Integration branch before the first official release

- Status: accepted
- Date: 2026-12-09
- Partially supersedes: [ADR 0009](0009-releases-channels-updater.md) §2 "Activation staging
  around `v0.1.0`" (items 1–3) and the §1 bump-sequence rules that tie the creation of `dev` and
  its first `MINOR` bump to the publication of `v0.1.0`
- Extends: [ADR 0009](0009-releases-channels-updater.md) §1 build-identity table (pre-publication
  builds) and §2 branch and release rules (pre-publication promotions)
- Builds on: [ADR 0009](0009-releases-channels-updater.md), [ADR 0018](0018-isolated-mock-instance.md)
- Issues: #191 (this ADR), #189, #190, #90, #57, #5

*Amended by [ADR 0029](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
(2026-12-16, narrow): §2's `local` build identity continues to keep automatic background updates
disabled, and once official signed channels are activated under §3, an installed `local` build may
perform a single explicit, user-confirmed transition onto `Stable` or `Dev` under all ADR 0009 §3
and ADR 0025 verification and safety gates.*

## Context

ADR 0009 creates the permanent `dev` integration branch only after `v0.1.0` ships from `main`, and
the `v0.1.0` milestone holds a predefined headless P0 scope that has organized development so far.
The owner has decided that this predefined headless scope no longer structures development.
PowerTamer is moving quickly from a prototype toward a coherent application, and the shared Svelte
interface should advance independently of the engine (#189, #190).

Official releases stay on the roadmap: versioning, packaging, signing, changelogs and the signed
updater keep their technical requirements. What changes is timing. The owner will choose when the
first official release happens, what it contains and which number it carries, once the product has
matured. The public source remains available for anyone to build and run as-is; that is not an
official release.

Development needs its integration branch now, while `main` keeps a trusted, usable dogfood
baseline.

Facts at the time of writing: the workspace version is `0.1.0`; no `v*` tag exists; the Release
workflow publishes only on stable `v*.*.*` tags and supports manual rehearsal; the build script
resolves only the `stable` (tagged) and `local` channels so far.

## Decision

### 1. Activate `dev` before the first official release

- Create `dev` from a `main` commit with green CI. No release, tag or version change is needed.
- `dev` becomes the repository's default branch and the default target of every routine pull
  request: features, fixes, documentation, ADRs and dependency updates.
- `main` stays the trusted integrated dogfood line. It changes only through:
  - **promotion pull requests** `dev -> main`, merged with a merge commit after owner approval,
    when a coherent set of verified changes is ready. A promotion needs no release, tag or version
    bump;
  - **hotfix pull requests** to `main` for a dogfood regression, merged back `main -> dev` through
    a reviewed merge-commit pull request.
- Both branches keep branch protection, required CI, no force-push, merge commits only, owner
  approval for merges into `main`, and the existing stack-preservation rules.
- Retargeting an open pull request from `main` to `dev` at cutover changes no diff, because `dev`
  starts equal to `main`. Open stacks are retargeted at their lowest pull request only; they do not
  need to finish first.

### 2. Versions and build identity before publication

- `[workspace.package].version` stays at its current value (`0.1.0`) on both branches. No `MINOR`
  bump on creating `dev` and no routine version increment. Cargo, Tauri and frontend versions stay
  synchronized as ADR 0009 §1 requires.
- The owner chooses the number of the first official release when it is prepared. The release
  pull request sets that version, which must stay in `0.x` unless the owner approves `1.0.0`.
- Channel comes from provenance, not from the branch name:

  | Build | Channel | SemVer |
  |---|---|---|
  | Stable `v*` tag | `stable` | `<version>` |
  | CI build of an untagged commit on `main` or `dev` | `dev` | `<version>-dev.<merges>+<sha7>` |
  | Pull request `<n>` | `pr` | `<version>-pr.<n>.<merges>+<sha7>` |
  | Local build | `local` | `<version>-local` |

  Every build records its commit SHA and dirty state as ADR 0009 §1 defines. An untagged build
  never reports `stable`, so it cannot pass for a release, and ADR 0018 §5 gates (mock support in
  `local`, `pr`, `dev`; compiled out of `stable`) apply unchanged.
- Pre-release identifiers sort below the eventual release version under SemVer precedence, so no
  pre-publication build ever outranks a future official release.

### 3. No publication until the owner activates it

- Ordinary merges to `dev` or `main` publish nothing: no GitHub Release, no tag, no `dev-channel`
  pre-release, no `stable.json` or `dev.json` manifest. CI workflow artifacts remain available for
  testing.
- Activating the rolling `dev-channel` publication or the updater is an explicit owner decision,
  recorded in the pull request that enables it. ADR 0009 §§2–3 govern how they work once enabled.
- The first official release is a promotion `dev -> main` that sets the chosen version, followed by
  the tag. From that release on, ADR 0009 §§1–2 apply in full, including bumping `dev` to the next
  `MINOR` after each promotion.
- Formal release notes and changelog publication start with the first official release. Until
  then, merge commits and pull request descriptions are the history.

### 4. Release-anchored wording in earlier decisions

- Where an accepted ADR uses `v0.1.0` as a point in time ("before `v0.1.0` ships", "after
  `v0.1.0`"), read it as the first official release, whatever its number.
- Where an ADR uses "v0.1" for the current or first-implemented behavior of a feature (for example
  the monitor model quirks table), that wording stays: it describes a technical baseline, not a
  release scope.
- Where an ADR measures against a `v0.1.0` build (ADR 0013 footprint), the baseline is a named,
  recorded `main` commit chosen by the owner until an official release exists.

### 5. Priorities and milestones

- `priority:p0` means safety, recovery or reliability work the trusted dogfood baseline needs. It
  no longer means "in scope of `v0.1.0`".
- No milestone represents a release scope until the owner opens one for a planned release. The
  existing `v0.1.0` milestone is re-triaged by the owner; no mass relabeling follows from this ADR.

## Rejected

- **Ship a reduced `v0.1.0` first to unlock `dev`.** It forces a release whose scope the owner no
  longer wants to commit to and delays the UI-first work.
- **Bump `dev` to `0.2.0` on creation.** With no release, the bump orders nothing and would imply a
  `0.1.0` that never shipped.
- **Keep working on `main` only.** Promotions give `main` a verified dogfood baseline while
  exploration and integration move fast on `dev`.
- **Publish a public rolling `dev-channel` now.** It would turn every merge into a distributed
  build before signing, updater and support expectations are ready.

## Consequences & Claims to verify

- Alignment in this pull request: [AGENTS.md](../../AGENTS.md) pull request, priority and
  milestone rules; dated note in [ADR 0009](0009-releases-channels-updater.md); index.
- Cutover, after acceptance and owner approval: create `dev`, set it as default branch, copy
  `main` protection and required checks to `dev`, then retarget the lowest open pull request of
  each stack. Confirm `ci.yml` runs on pushes and pull requests to `dev`, and that Dependabot
  targets `dev` (it follows the default branch unless `target-branch` is set).
- Implementation (#57 or a slice of it): resolve the `dev` and `pr` channels in the build script
  and CI, keep version sync checked, and show the identity of a `main`, `dev`, pull request and
  local build. Confirm that the Release workflow and tag protection still publish only on stable
  `v*` tags and that no ordinary merge creates a release or manifest.
- The exploratory and conformance mock profiles of #190 live on `dev` first; their boundary is
  decided separately and does not depend on this ADR beyond the channel semantics above.
