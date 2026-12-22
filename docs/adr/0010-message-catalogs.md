# ADR 0010: Message catalog format

- Status: accepted
- Date: 2026-12-03
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md)
- Issues: #33, #29 (coordinates with #14, #12 and #37)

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

*Partially superseded by [ADR 0043](0043-any-script-and-lagging-translations.md#decision)
(2026-12-22): in Build-time checks, a key missing from a language other than English and French is
reported and no longer rejected; in Win32 text, isolation is turned on for right-to-left languages on
each surface proven to keep the marks invisible. Right-to-left languages are no longer deferred.
English and French keep both rules. Catalog and formatting locales is extended with script-aware
matching. Every other rule of this section stands.*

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
- **Message signatures (#33).** The English catalog plus explicit type metadata defines each
  message's signature: whether it has a value, its attributes, and each value or attribute's
  argument names and types. #33 chooses the metadata representation. Validate every locale
  against this contract. Inspect selectors, function calls and nested placeables, following
  message and term references. Plural categories may differ by locale. Prefer typed or generated
  message-call wrappers where practical.
- **Build-time checks.** In CI, reject syntax errors, missing or extra keys and signature
  mismatches. Reject duplicate IDs across a locale's section files and distinct logical keys
  that map to the same ID. Check unknown and unused keys where code references can be resolved
  statically. ADR 0003 also requires checking for user-facing literals outside catalogs.
- **Resolution fallback.** In both runtimes, a missing message, value or attribute or a nonempty
  resolution-error list fails the attempt. Try the same value or attribute in the English bundle,
  then show the stable key if that fails. Use language-neutral diagnostic codes. Translation
  failures must never panic in Rust or throw in the window. The #89 prototype returns formatted
  output even on resolution errors. Production must apply the full fallback.
- **Catalog and formatting locales.** Start with the explicit language setting, otherwise the
  Windows user UI language. BCP 47 matching selects the catalog (`fr-CA` → `fr` → `en`). Keep
  the requested regional locale for dates, numbers, units and durations, even when text falls
  back to English. The catalog used for each attempt supplies the plural rules.
- **Shared Fluent subset.** Use text, attributes, string interpolation, message and term references,
  and string or numeric selectors, including plural categories and exact numbers. Pass raw numbers
  to selectors and use locale-aware adapters for display (`Intl` in the window, CLDR-based in Rust).
  Use adapter-formatted arguments in shared messages. The shared subset excludes `NUMBER` and
  `DATETIME` because support differs between runtimes. [Rust Fluent built-ins](https://docs.rs/fluent-bundle/0.16.0/src/fluent_bundle/bundle.rs.html#599)
- **Core.** Embed catalogs at build time. Apply language changes to the tray without restarting.
  IPC carries codes and data as specified by ADR 0006, section 1.
- **Keep-awake (#12).** On a language change, create and set the new request before closing the old one. Keep the old request if creation or activation fails. Localization only supplies the reason.
- **Win32 text.** Set `use_isolating` to `false` for the tray tooltip, menu items and power-request
  reason. This keeps Fluent from inserting FSI/PDI around interpolated values and avoids relying
  on those renderers to treat the marks as invisible. Bidi safety for arbitrary system or user
  text depends on how each surface handles that text. ADR 0003 defers right-to-left locales
  until one is requested.
  [Rust Fluent isolation setting](https://docs.rs/fluent-bundle/0.16.0/fluent_bundle/bundle/struct.FluentBundle.html#method.set_use_isolating)
- **Window.** Keep keys and arguments in state and resolve messages as text at render time. A
  locale change updates Svelte 5 views without reloading. Set `lang` and `dir` on `<html>` from the
  active catalog language. Bundle the catalogs locally and resolve messages without `eval`,
  `new Function`, `innerHTML` or `{@html}`, under ADR 0001's CSP and Trusted Types policy.
  [DESIGN.md content rules](../../DESIGN.md#content-and-localization)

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
- The catalogs under `prototypes/ui-stack-check/` stay prototype-only. #29 stays open for the live
  language switch in the packaged WebView2 app.
- Fluent adds the core's first direct dependencies beyond `windows-sys`. Consider lazy
  initialization if the #37 measurements warrant it.

## Claims to verify

- **Catalog validation (#33).** Run the checks in the Windows workspace test job. Include fixtures
  for missing, extra and wrong-type arguments, unknown references, duplicate keys, and attribute
  and attribute-argument parity. Diagnostics identify the file and key where applicable.
- **Runtime fallback (#33).** In both runtimes, cover missing messages, values and attributes, a
  missing argument, a broken reference and failure in both locales. Check the English result or
  the stable key as appropriate.
- **Shared semantics (#33).** Test English and French plurals (including zero), exact numeric
  selectors, accents and `fr-CA` formatting, including fallback to English text. Compare selector
  outcomes and regional formatting semantics across runtimes, allowing byte-level differences.
- **Native text (#14, #33).** Compare Win32 tooltip and menu rendering with isolation on and off,
  including mixed-direction text. Verify menu mnemonics (literal `&` and intentional access keys)
  and embedded NUL handling. With long French text and non-BMP characters, verify truncation to
  `NOTIFYICONDATAW.szTip`'s 128 WCHARs including the terminator, without splitting a surrogate pair.
  Check the localized keep-awake reason in `powercfg /requests`.
  [Microsoft `NOTIFYICONDATAW` reference](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw)
- **Packaged window (#29).** Switch between English and French in WebView2 under the strict CSP.
  Confirm that visible messages, accessible names and the window title update without a reload.
- **Core cost (#37).** Record release binary size, private idle memory, startup and locale-change
  cost against the current core baseline. Verify that localization adds no idle polling or thread.

## Open questions

None.
