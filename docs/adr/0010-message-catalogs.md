# ADR 0010: Message catalog format

- Status: proposed
- Date: 2026-12-03
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md)
- Issues: #33, #29 (coordinates with #14 and #12)

## Context

ADR 0003 left the catalog format and library open. Both runtimes need to read one format with
checkable keys and placeholders, plural support, and a small runtime. The window also needs
reactive language switching under the CSP and Trusted Types rules in ADR 0001.

The #29 prototype built the same Fluent catalogs into its Rust and Svelte 5 sides. The Rust
tests passed English/French key and placeholder parity and plural selection. The JavaScript
bundle built successfully. The language toggle still needs a live WebView2 check.
[PR #89](https://github.com/Aristotelesqc/PowerTamer/pull/89),
[prototype results](../../prototypes/ui-stack-check/README.md#verification-matrix-issue-29)

Section 3 of ADR 0006 already calls for Fluent `tray.*` keys. The core needs catalogs for the
minimal tray menu (#14) and the localized keep-awake reason (#12), which both ship in `v0.1.0`.
[ADR 0009](0009-releases-channels-updater.md)

## Decision

- **Format.** Use Project Fluent (`.ftl`), Mozilla's localization system. It is unrelated to
  Microsoft's Fluent Design. [Project Fluent](https://projectfluent.org/)
- **Libraries.** The Rust core uses `fluent-bundle` to parse and resolve Fluent messages and
  `unic-langid` to parse and normalize locale tags for matching and supply the bundle's language
  identifiers. The settings window uses `@fluent/bundle` to resolve the same format. The prototype
  verified the `0.16` Rust and `0.19` JavaScript library lines.
- **Layout.** Both builds read from the same `locales/` directory at the repository root. Use
  `locales/<locale>/<section>.ftl`, for example `locales/en/tray.ftl` and `locales/fr/tray.ftl`.
  English is the source and French is the first translation. Update both in the same pull request.
- **Keys.** Map ADR 0003's logical `section.key` to `section-key`. IDs start with a lowercase
  letter and use lowercase letters, digits and hyphens, for example `tray-open-settings` and
  `keep-awake-reason`. Reserve Fluent attributes (the dotted syntax) for sub-parts of a message,
  such as its accessible label. [Fluent attributes](https://projectfluent.org/fluent/guide/attributes.html)
- **Build-time checks.** A test in CI fails on Fluent syntax errors, missing or extra keys in
  any locale relative to English, or different placeholder sets. Check placeholders in message
  values and attributes and enforce the argument types required by ADR 0003. Fail on unknown
  keys and unused catalog keys where code references can be resolved statically. ADR 0003 also
  requires the check for user-facing literals outside the catalogs.
- **Core.** Embed catalogs at build time so the core can run without catalog files on disk. Match
  the explicit language setting when set, otherwise the Windows user UI language. Match by BCP 47
  with English as the final fallback (`fr-CA` → `fr` → `en`). A missing or broken message falls
  back to the English message, then to the key. Apply explicit language changes to the tray and
  active keep-awake request without restarting. IPC carries codes and data as specified by
  ADR 0006, section 1.
- **Win32 text.** Set `use_isolating` to `false` for the tray tooltip, menu items and power-request
  reason. This keeps Fluent from inserting FSI/PDI around interpolated values and avoids relying
  on those renderers to treat the marks as invisible. ADR 0003 defers right-to-left locales until
  one is requested. The window sets `lang` and `dir` on `<html>` from the active locale.
  [Rust Fluent isolation setting](https://docs.rs/fluent-bundle/0.16.0/fluent_bundle/bundle/struct.FluentBundle.html#method.set_use_isolating)
- **Window.** Keep keys and arguments in state and resolve messages as text at render time. A
  locale change updates Svelte 5 views without reloading. Bundle the catalogs locally and resolve
  them without `eval`, `new Function`, `innerHTML` or `{@html}`, under ADR 0001's CSP and Trusted
  Types policy. [DESIGN.md content rules](../../DESIGN.md#content-and-localization)
- **Plurals and formatting.** Use Fluent plural selectors within a single message key. In the
  window, use Fluent's `Intl`-backed number and date formatting or `Intl` directly for values
  outside messages. In the core, use the bundle's locale-aware formatters where supported and a
  CLDR-based formatter where needed. [Fluent formatting functions](https://projectfluent.org/fluent/guide/functions.html)

## Rejected

- **ICU MessageFormat in JSON** would require a matching Rust evaluator with the same coverage
  as the JavaScript side, or a restricted syntax shared by both.
- **gettext `.po`** adds a catalog compilation step in the usual gettext workflow, with separate
  conventions needed for named interpolation and general selectors.
- **Hand-rolled key-value format** puts interpolation, plural rules and syntax validation in
  PowerTamer code.
- **Separate catalogs per executable** duplicate shared messages and let translations drift.

## Consequences

- #33 can implement the catalog checks. #14 and #12 can use `tray-*` and `keep-awake-*` keys.
- The prototype catalogs stay under `prototypes/ui-stack-check/` for prototype use.

## Claims to verify

- On Windows 11, compare tooltip and menu rendering with isolation on and off, including
  mixed-direction placeholder text. Confirm that the shipped strings contain no Fluent-added
  FSI/PDI and that `powercfg /requests` displays the localized keep-awake reason correctly.
- Confirm the catalog test runs in the Windows workspace test job and rejects each failure above
  with a diagnostic that identifies the affected file and key where applicable.
- Launch the prototype in WebView2 and switch between English and French under the strict CSP.
  Confirm that visible messages, accessible names and the window title update without a reload.

## Open questions

None.
