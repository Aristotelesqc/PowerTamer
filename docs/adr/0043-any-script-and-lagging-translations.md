# ADR 0043: Any script and direction, and translations that may lag behind English

- Status: proposed
- Date: 2026-12-22
- Partially supersedes: [ADR 0003](0003-interface-language.md#languages-and-catalogs), Languages
  and catalogs, first bullet (left-to-right languages only, right-to-left out of scope), and
  [Checks](0003-interface-language.md#checks), first bullet, for languages other than English and
  French (a missing message fails the build); [ADR 0010](0010-message-catalogs.md#decision),
  Build-time checks, for the same languages (missing keys), and Win32 text, for right-to-left
  languages only (`use_isolating` set to `false`)
- Extends: [ADR 0003](0003-interface-language.md#runtime), Locale resolution, and
  [ADR 0010](0010-message-catalogs.md#decision), Catalog and formatting locales (script-aware
  matching)
- Builds on: [ADR 0002](0002-css-architecture.md) (logical properties),
  [ADR 0009](0009-releases-channels-updater.md)
- Issues: #485 (this decision), #33, #483, #484, #486, #487, #488, #489, #490, #491, #493

## Context

ADR 0003 made English the source language and French the first translation, planned other
left-to-right languages as added catalogs, and left right-to-left languages out of scope until one
is requested. ADR 0010 chose Fluent and requires every catalog to have every key.

On 2026-12-22 the owner decided:

1. English is the canonical application. It is never blocked by the progress of a translation.
2. French is developed at the same time as English, in the catalog files, never in code.
3. The foundations must accept right-to-left languages, Chinese and other scripts, so that
   international adoption meets no obstacle and later languages need no rework.

Two accepted rules stand in the way. The scope of ADR 0003 excludes right-to-left. And a check that
fails on a missing message in **any** language would make each new English sentence wait for every
translator, or push unreviewed translations in.

The code was read at `b139e90`. The settings window is nearly ready: its components use logical
properties and a linter rejects most physical ones. Two gaps are known: `dir` is fixed to `ltr`, and
the monitor layout would mirror (#486). The tray menu is drawn from the left, and the core and the
window's native message box turn Fluent's bidi isolation off.

## Decision

### 1. Languages in scope

- English stays the source and the fallback. French stays complete: a pull request that adds or
  changes an English message updates the French one. CI fails on a missing message or different
  arguments; the review checks that the French text still matches. This is ADR 0003's rule,
  unchanged for these two languages.
- Every other language is in scope, whatever its script or direction. No code, layout or check may
  assume left to right, the Latin alphabet, spaces between words, or two plural forms.
- A right-to-left language is offered to users only once the window (#486), the text of the core's
  own surfaces (#490) and the tray menu (#491) handle that direction. `pwrtmr` help stays in
  English for these languages until its console output is checked.

### 2. Other languages may lag

- A catalog other than English and French may lack messages. A missing message is shown in English,
  as the runtime fallback of ADR 0010 already does. Where it is visible text in the window, its
  element also carries `lang="en"` and `dir="ltr"` (#486). Attributes and Win32 text cannot carry a
  language and show the English text only.
- A missing message in such a catalog never fails a pull request. CI reports, per language, the share
  of messages translated and the missing ones.
- A syntax error, a message English does not have, or a signature different from English fails in
  every language. This never requires a translation: a pull request that removes an English message,
  or changes its arguments or its meaning, deletes that message from the lagging catalogs. It then
  counts as missing and is shown in English.
- A language is listed in stable builds when at least **90 %** of the messages shipped in stable
  builds are translated. The threshold is one constant. It is a judgment, not a measurement: high
  enough that a page reads as translated, low enough that one new feature does not remove a language.
- When the application follows Windows, only listed languages are considered. A language the user
  chose stays in use if it later falls below the threshold, so its catalog stays in the build.
- Dev-channel and local builds also list the languages that are not ready, marked as incomplete:
  below the threshold, or right to left before §1 is met. They are used only when chosen.

### 3. Matching a language

- The input is the user's choice if set, otherwise the Windows list in order. A choice without a
  matching catalog gives English, as today.
- For each tag, a missing script is first completed with the likely one (`zh-TW` means `zh-Hant`).
  Then: the exact tag, else a catalog with the same language and script. If several fit, the one
  without a region comes first, then the one with the likely region, then the first in tag order.
- Two scripts are never exchanged: a user of Traditional Chinese is not given Simplified Chinese.
  When following Windows, the next language of the list is tried, then English.
- The window, the core and `pwrtmr` give the same answer for the same input.

### 4. Direction

- The direction comes from the script of the catalog in use, never from a list of languages in code.
- The interface mirrors as a whole. These do not: a drawing of physical space (the monitor layout),
  gauges, the axes of plotted data, icons that do not show a direction, and identifiers, paths and
  commands.
- A name that comes from the system or the user keeps its own direction inside a sentence in
  the window. Win32 surfaces follow §5.

### 5. Core surfaces

- For a right-to-left language, Fluent's isolation marks are used on each Win32 surface that is
  proven to keep them invisible. For English and French, and wherever that proof is missing, they
  stay off as ADR 0010 decided.
- If a surface shows the marks, its right-to-left messages put the name on its own line or leave it
  out.

### 6. Verification without translations

- CI checks the interface with generated pseudo-languages: longer accented text, right to left, and
  Chinese, Japanese and Korean text (#483). RenderRail supplies them for any host project;
  PowerTamer is the first. They are development tools: no user-facing list or build offers one.

## Rejected

- **Keep right-to-left out until requested.** Each page written meanwhile would have to be reworked.
- **Require every language to be complete.** It makes English wait, which the owner excludes.
- **Let French lag too.** The owner wants it at the same time as English.
- **No threshold.** A language could then be mostly English without anyone deciding it.
- **Mark a language as complete by hand.** A count is checked by CI; a mark can be forgotten.

## Consequences

- Adding a left-to-right language needs catalog files only, once #484 ships.
- Users of a lagging language see some English sentences, up to about one in ten before the language
  stops being listed for new users.
- Right-to-left languages wait for the tray renderer of ADR 0024 (#206, proposed), or for the same
  work in the current renderer if that decision is rejected.
- A reviewer who speaks the language is still needed: no check here judges a translation.
- Interface fonts per script (#488), number entry and regional formats (#489) and installer languages
  (#487) follow this scope and need no further decision here.

## Claims to verify

- Isolation marks on each Win32 surface: tooltip, notification, power-request reason, both menus and
  the message box (#490).
- The mirrored window against the unmirrored one, per component (#483, #486).
- That the count excludes messages which exist only in mock or development builds (#493).

## Open questions

None.
