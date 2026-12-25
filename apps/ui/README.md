# PowerTamer main window (`powertamer-ui`)

`powertamer-ui.exe` is PowerTamer's main window ([ADR 0023](../../docs/adr/0023-main-application-interface.md)),
built with Tauri 2 and Svelte 5 ([ADR 0001](../../docs/adr/0001-ui-stack.md)). It started as the
settings window, and some files and messages still use that name. The tray's **Open PowerTamer**
item starts it from the folder that holds `powertamer.exe`. It holds no settings of its own: it
reads and changes them through the core's per-session named pipe
([`docs/core-pipe-mock.md`](../../docs/core-pipe-mock.md)), using the types in
[`crates/powertamer-contracts`](../../crates/powertamer-contracts/).

This README is mostly for developers. It covers the pages on `dev`, how to build and check the
window, the exploratory mock profile, and RenderRail, the development harness used to measure and
inspect the interface.

## What the window shows

The window opens on **Home** (the Status page). The navigation pane groups **Tiers** and
**Keep-awake** under **Automation** and ends with **Settings** (the General page). It reads the
Windows display language on launch and applies the language reported by the core when General
becomes available. Tauri checks for WebView2 `135.0.0.0` or newer before creating the window. An
older or missing runtime gets a localized native dialog with update instructions.
The window stays hidden until the frontend mounts. If startup fails or takes more than 10 seconds,
the process shows a localized native error and exits after the dialog is dismissed.

Started against a mock core with the exploratory profile
([ADR 0022](../../docs/adr/0022-mock-profiles.md)), the window also shows the proposed navigation
tree of [the information architecture brief](../../docs/design/information-architecture.md), with
exploratory pages marked as such and simulated data. On `local`, `pr` and `dev` builds, start it
with **Open exploratory mock** in the tray's developer mode, or run
`powertamer --mock --mock-profile=exploratory`, then
`powertamer-ui --mock-pipe=default --mock-profile=exploratory`. Stable builds leave that profile
out.

### Planned

Open issues for the window, not built yet:

- The information architecture for the whole app
  ([#198](https://github.com/Aristotelesqc/PowerTamer/issues/198)).
- Page waves: Monitors ([#52](https://github.com/Aristotelesqc/PowerTamer/issues/52)), CPU and
  Process Lasso ([#53](https://github.com/Aristotelesqc/PowerTamer/issues/53)), GPU
  ([#54](https://github.com/Aristotelesqc/PowerTamer/issues/54)); fan pages
  ([#127](https://github.com/Aristotelesqc/PowerTamer/issues/127)).
- "Who controls what": the ownership view and the Why? explanation pattern
  ([#136](https://github.com/Aristotelesqc/PowerTamer/issues/136)); observation mode
  ([#135](https://github.com/Aristotelesqc/PowerTamer/issues/135)).
- UX review and reorganization of the settings pages
  ([#133](https://github.com/Aristotelesqc/PowerTamer/issues/133)), an accessible telemetry chart
  ([#32](https://github.com/Aristotelesqc/PowerTamer/issues/32)) and the acceptance checks of the
  wave 2 primitive components ([#55](https://github.com/Aristotelesqc/PowerTamer/issues/55):
  contrast themes, Narrator, comparison with the WinUI Gallery).
- Tiers page fix: remove the duplicated "Busy cores" explanation
  ([#219](https://github.com/Aristotelesqc/PowerTamer/issues/219)).
- RenderRail: see [its README](harness/README.md).

## Develop and build

Use Node from [`.node-version`](../../.node-version) and Rust from
[`rust-toolchain.toml`](../../rust-toolchain.toml). Node 26 does not bundle Corepack. Run
`npm install --global pnpm@10.28.0` to install the version in `package.json`. Run the
[UI checks](AGENTS.md#build-and-test) from the repository root. `pnpm --dir apps/ui exec tauri dev`
opens the development window. Vite reports development errors in the terminal and browser console.

In deep worktrees, the MSVC linker can hit `MAX_PATH`. Set `CARGO_TARGET_DIR` to a short writable
absolute path outside the worktree before running Cargo or Tauri. The no-bundle build writes
`release/powertamer-ui.exe` under that directory.

## Cargo workspace

`src-tauri` is a separate Cargo workspace with its own `Cargo.lock`. Core `cargo test --workspace`
continues to cover the core alone, so core-only CI avoids compiling Tauri and WebView2 bindings.
The two lockfiles can resolve their dependency trees independently. The UI inherits the root Rust
toolchain pin and has a dedicated Windows CI job.

## Scope

The shell follows the verified prototype for Tauri's CSP and Trusted Types, Svelte tree fragments,
the CSS layers and the view preprocessor, Vite's built-in minifier, Stylelint reference files, and
the native title bar with Mica. Main-window permissions cover startup, section access, events
and title updates. The frontend and startup dialogs use [the root Fluent catalogs](../../locales/).

The design tokens are in [`src/styles/tokens.css`](src/styles/tokens.css), kept in step with
`DESIGN.md` by `pnpm --dir apps/ui run check:tokens`, and the window follows the Windows accent
color at runtime ([`src/accent-refresh.ts`](src/accent-refresh.ts)). No `powertamer-elevated`
helper exists yet ([ADR 0007](../../docs/adr/0007-elevated-helper.md),
[#24](https://github.com/Aristotelesqc/PowerTamer/issues/24)).

## First settings pages

Start the [mock core](../../docs/core-pipe-mock.md) in a separate terminal (`powertamer --mock`),
then open the Tauri development window with the same pipe tag:
`pnpm --dir apps/ui exec tauri dev -- -- --mock-pipe=default`. Without `--mock-pipe`, the window
connects to the resident core instead. Each of the four pages uses its own section snapshot. To exercise
read-only states, restart the mock with `--mock-state=<section>=<state>`; use `keepAwake` on the
command line for the Keep-awake page. The window displays simulated provenance and keeps the
selected page when reconnecting. Reconnect reads fresh values before accepting another edit.

- **Status** (Home in the navigation pane) shows the reported observations and effective tier/control as text, with a separate
  line for applied-setting evidence. Unknown observations stay unknown.
- **General** (Settings in the navigation pane) offers the Windows language or any language with a
  catalog, each under its own name, and preserves any other tag reported by the core. It also sets the
  window theme (follow Windows, light or dark). Tray icon visibility follows the reported value and
  write capability. An unavailable row explains that the contract has no startup setting.
- **Keep-awake** shows the preference and the separately reported detections of competing tools.
  The preference does not establish that a Windows power request is active.
- **Tiers** offers the enable switch and the ten user-settable numbers from ADR 0004. A numeric
  draft is separate from the confirmed value until Apply. The UI shows the documented input
  bounds and minimum entry/exit gaps, and the core validates each change. Presets and runtime
  actions are outside this page slice.

Reset removes an explicit baseline override with `inherit`. For the Away timeout, the resulting
null value means the core follows Windows. These pages have no transient field that uses
`release`. A stale revision refreshes the affected section and preserves the draft. Apply can
use the newer revision after comparing the field, its paired threshold if any, and write
capability on the same connection. Changes to that evidence require draft review. After an
interrupted write, the window re-reads the core and offers to show the current value. It never
automatically resends the write.

Section text is split into Fluent files, one set per language. The native `keep-awake.ftl` has an
exact signature for the Windows power-request reason, so the page uses `keep-awake-settings.ftl`.

With the development server running, exercise the page interactions through the browser fixture:

```powershell
playwright-cli -s=settings-pages open --browser=chrome http://localhost:1420/scripts/fixtures/settings-pages.html
playwright-cli -s=settings-pages run-code --filename=apps/ui/scripts/settings-pages.playwright.js
playwright-cli -s=settings-pages close
```

## Captures from CI

The `UI captures` workflow (#509) takes captures of the settings pages of a pull request in Chrome on
`windows-latest`, for reviewers who cannot run them. It runs only on request, for a branch of this
repository:

```powershell
gh workflow run ui-captures.yml -f pull_request=500 -f state=hdr -f 'click=Example 27'
```

| Input | Default | Meaning |
| --- | --- | --- |
| `pages` | `monitors` | Route IDs: `status`, `tiers`, `keepAwake`, `monitors`, `general`... |
| `languages` | `en,fr` | Any language of the browser fixture, and its pseudo-languages where the branch has them |
| `schemes`, `widths`, `text` | `light,dark`, `960`, `100` | Every combination gives one image, 40 at most |
| `state` | `default` | One word for the file names. Required with `click`, `profile`, `scenario` or `expand=false` |
| `click` | none | Texts to click first, in order, separated by <code>&#124;</code>. They are matched as displayed, so ask for one language at a time when they are translated. |
| `expand` | `true` | Unfolds the expanders |
| `profile`, `scenario` | none | `exploratory` for the pages of the preview, and a scenario of `src/scenario-catalogue.ts` whose adapter is `browser` |

The images go to `pr-<number>/<commit>/chrome/` on `ui-screenshots`, with a manifest. They show the browser
fixture with simulated data in Chrome. They help a visual review and do not replace the native captures that
[AGENTS.md](AGENTS.md#visual-review-evidence) asks for.

The first job runs the code of the pull request and can only read. The second one checks the files, scans them
for machine-specific data and writes to `ui-screenshots`. A pull request that changes the workflow or its scripts
runs both and publishes nothing.

## Live window check

`scripts/live-window.playwright.js` drives the real debug window against the mock core over the
WebView2 debugging port. It checks navigation order and drawer focus, exercises a toggle, a
numeric draft with Apply, an invalid draft and the language select, and saves screenshots
(English and French, light and dark, 960 px and 600 px) to `target/live-window/`. It also
captures the open drawer and the hamburger's focus ring after Escape. The CLI `--json` result
is the report. Build the core and the window, copy `powertamer.exe` next to
`powertamer-ui.exe` (the window checks the server image location), start both, then from the
repository root:

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
playwright-cli -s=live attach --cdp=http://127.0.0.1:9222
playwright-cli -s=live --json run-code --filename=apps/ui/scripts/live-window.playwright.js
playwright-cli -s=live detach
```

The script detects the mock profile from the window title. On the exploratory profile (`-MockProfile
exploratory`, or `?profile=exploratory` in the browser fixture) it inspects only the four integrated
pages, which the navigation tree calls Home and Settings (Accueil and Paramètres), and checks that they keep
their relative order inside the larger tree; the placeholder pages are not inspected. The report records the
profile in `profile`. The `?scenario=` URL switch belongs to the browser fixture, and so does `?page=<id>`,
which opens an integrated settings page first (`tiers`, `keepAwake`, `monitors`, `general`; Home when it is
missing or unknown). The fixture keeps that switch in its address as you navigate, without reloading.

Set the environment variable before starting `powertamer-ui.exe`. Published runs live on the
`ui-screenshots` branch, which is never merged.

## Geometry harness

The repository-native development harness is named **RenderRail**. See [its entry point](harness/README.md) for the tooling map, [vision](harness/VISION.md) for future direction, and [tooling design scope](harness/DESIGN.md) for its own visual identity. The actual application continues to follow the root DESIGN.md and accepted ADRs. The commands below describe the existing tooling.

`scripts/geometry/` measures layout stability objectively (#205). It has two parts:

- `core.mjs`: pure geometry and report core. It works only on serializable rectangles, padding
  and scroll metrics, and imports nothing (no PowerTamer code, Playwright, Svelte, Tauri or Vite).
  Invariants: `stable-bounds` (position and size across states), `stable-inset` (distance to a
  container's edges across states), `no-overflow` and `contained`.
- `adapter.mjs`: thin Playwright adapter. It settles each state, measures locators and hands the
  data to the core. It works on a browser fixture page and on the isolated WebView2 mock window
  attached over CDP.

Measurement rules:

- **Settled state.** The adapter emulates `reducedMotion: "reduce"`, waits until no finite
  animation or transition runs on the subject, its subtree or its ancestors, then waits two
  animation frames. Infinite animations (a busy spinner) are a steady state and are counted in
  the snapshot, not awaited. Busy states are measured as their own state.
- **Tolerance.** CSS pixels. The default tolerance is 0.5 px for sub-pixel rounding at fractional
  DPI; a shift of 1 px or more is flagged as structural. An invariant can override its tolerance,
  and the report always prints the tolerance applied. Intended reflow is declared as an exception
  with a reason, and the report lists it as `excepted`, never as a silent pass.
- **Evidence.** Headless Linux Chromium runs are valid for geometry only. They are never visual
  evidence; native WebView2 screenshots remain the visual evidence.

Each run returns a JSON report (`ui-geometry-report/1`) with the scenario, invariant, expected
and observed values, bounds before and after, displacement, tolerance, viewport,
`devicePixelRatio`, text scale, theme, locale, runtime, platform (the operating system the browser
ran on: `windows`, `linux` or `macos`, so a cloud Linux run is never read as Windows evidence, #457),
revision and the reproduce command, plus one human line per invariant. Missing data is reported as `unavailable` with its reason.

`playwright-cli run-code` accepts a single function expression without imports, so a host test
(`async (page, { geometry, ...options }) => …`) is composed with the core and the adapter first.
With the Vite dev server running, from the repository root:

```sh
node apps/ui/scripts/geometry/compose.mjs apps/ui/scripts/geometry-fixture.playwright.js --out target/geometry-fixture.js
playwright-cli -s=geometry open --browser=chrome http://localhost:1420/scripts/fixtures/geometry.html
playwright-cli -s=geometry --json run-code --filename=target/geometry-fixture.js
playwright-cli -s=geometry close
```

`geometry-fixture.playwright.js` is the harness self-test: on `scripts/fixtures/geometry.html`,
the stable toggle row and card must pass, the deliberately broken ones must fail on the expected
invariant (EN and FR, 960 and 600 px, and 200 % text), a missing subject must be unavailable,
and the knob's transition must be fully settled when measured.

`settings-geometry.playwright.js` is a smoke contract for the settings shell (navigation rail and
page column stable across destinations, no horizontal overflow). Run it in the browser against
`scripts/fixtures/settings-pages.html?simulated=true`, or against the isolated native mock window
through the existing verified attachment:

```powershell
apps/ui/scripts/Capture-MockWindow.ps1 -BinaryDirectory <binaries> -OutputDirectory target/geometry `
  -GeometryTest apps/ui/scripts/settings-geometry.playwright.js -GeometryOptions '{"widths":[960,760]}'
```

The script writes `geometry-report.json` to the output directory and fails unless every
invariant passes.

Component contracts are host tests built the same way. Each one runs in the browser fixture and,
through `-GeometryTest`, against the native mock window:

| Contract | Checks | Browser fixture |
|---|---|---|
| `toggle-switch.contract.playwright.js` (#199) | Switch, On/Off label box and switch inset in its card stay put across Off, busy, On and Off on Keep-awake and Status; EN, FR, 960 and 600 px, 100 % and 200 % text | `settings-pages.html?simulated=true` with `{"fixtureHooks":true}` to hold the write and measure the busy state |
| `select-card.contract.playwright.js` (#200) | Card, heading, control slot and select bounds and the select's inset stay put across every option that keeps the window language (General language, Tiers away); same matrix | `settings-pages.html?simulated=true` (EN) and `?simulated=true&system=fr` with `{"locales":["fr"]}` |
| `window-language.contract.playwright.js` | The window opens in the language of its Windows tag, an underscore included, and formats numbers with its region; a pseudo-language of RenderRail does not reach the English texts of a page in French | `settings-pages.html?simulated=true&system=fr_CA` |
| `radio-expander.contract.playwright.js` | Tiers: selecting any preset leaves the RadioGroup, each option row and each radio input in place; the Custom-limits expander keeps its header and chevron in place across preset changes and across collapse/expand (the header losing one stroke of height when expanded is a declared exception); same matrix | `settings-pages.html?simulated=true` |
| `number-input.contract.playwright.js` | Tiers custom limits: an invalid draft (out of range, not a number) moves and resizes nothing: not the header, any input or its cell; frames stay at least 32 px tall. The error line, header note and summary reserve their space (DESIGN.md rule 13) | `settings-pages.html?simulated=true` |
| `dialog-nav.contract.playwright.js` | Navigation drawer (600 px): menu button at least 40 x 40, drawer inside the viewport, items 36 px tall, left-aligned, not overlapping. "Restore defaults" dialog at every width and text scale: inside the viewport, no overflow, buttons at least 32 px tall, not overlapping, same top edge | `settings-pages.html?simulated=true` |
| `navigation-fold.contract.playwright.js` (#511) | The menu folds into the drawer when the page beside it is too narrow for its text: Monitors and General at 960, 1280 and 1600 px with text at 100, 125, 150 and 200 %, the page keeps at least 29 rem beside an open menu and nothing overflows; at 100 % the menu folds between 760 and 759 px; when the menu comes back, the drawer closes and the page title takes the focus. EN, FR, and once from right to left | `settings-pages.html?simulated=true`, and with `&system=ar-XB` and `{"locales":["ar-XB"]}` |
| `motion.contract.playwright.js` | Navigation motion with reduced motion off, then on: no entrance on first render; one selection pill animation on the new item and a header and rows entrance per pane selection, lasting 600 ms and 250 ms also with the tokens written in seconds as the release minifier writes them; a quick A -> B -> A leaves only the selected item's pill; turning on reduced motion mid-move settles every scripted animation at once with the pill at rest; with reduced motion on, nothing plays. Returns its own checks, no geometry report | `settings-pages.html?simulated=true` |
| `exploration-shell.contract.playwright.js` | Exploratory mock profile (ADR 0022, #226): proposed navigation tree in three labelled groups, every exploratory destination marked, integrated pages unchanged, arrow keys across groups, narrow drawer; items 36 px tall, left-aligned, not overlapping. Browser fixture only | `settings-pages.html?simulated=true&profile=exploratory` |
| `exploratory-dashboard.contract.playwright.js` | Home grid and catalogue: add, resize, drag, keyboard reorder, remove, cancel, save and preserve layout across language, viewport and scenario changes; two themes and 480/600 px at 200% text | `settings-pages.html?simulated=true&profile=exploratory`; native with `-MockProfile exploratory` |
| `tab-order.contract.playwright.js` | Keyboard: on every destination, Tab goes through the page in reading order (from the heading to the end of the main region); same matrix | `settings-pages.html?simulated=true` |
| `settings-layout.contract.playwright.js` | Page-level layout on all four destinations: card alignment and non-overlap, row controls aligned, headings on the 4 px grid, Select height; EN, FR, 960 and 600 px, 100 % and 200 % text | `settings-pages.html?simulated=true` |
| `overlay.contract.playwright.js` | Installing, selecting and removing the overlay moves no card, navigation or page column and leaves it fixed, passive and outside `<body>` | `settings-pages.html?simulated=true`, and `overlay-csp.html` with `{"csp":true}` for the window's CSP and Trusted Types |
| `harness-workbench.contract.playwright.js` (#323) | RenderRail workbench: hiding either panel, switching the tools theme and each overlay layer (grid, bounds, measure, all) leave the viewport size, the toolbar and the inspected application's navigation, page, heading and first card in place, at a fixed width and at the fill size. Layers are independent, all-off removes the overlay, the tools theme never reaches the preview, toolbar controls are named, and Escape leaves inspect mode from the chrome and from the preview. Saves review screenshots next to the report, including the French lab in its state matrix and its interactive view | `harness/index.html?lang=en` |
| `harness-inspection.contract.playwright.js` (#324) | RenderRail inspection: turning inspect on, clicking a card in a list of settings cards, copying the context and turning inspect off leave the viewport and the application's navigation, page, heading and cards in place. The facts name the clicked card (component, version, its place among the visible cards, its title, its bounds, the contracts that locate it); an element outside every anchor reports none; "Copied" does not resize its button; the copied context has the documented shape and no machine data; Open in lab shows the same component and version, takes focus there, and the lab context has no command. Saves review screenshots | `harness/index.html?lang=en` |
| `harness-showcase.contract.playwright.js` (#456) | RenderRail showcase: every lab entry opens on its state matrix (or, for a modal dialog, on the interactive view with the matrix switch disabled); every state is drawn in light and dark, no cell overlaps another, no component overflows its cell or the lab page, the dark column renders dark, and the guide names the components shown with no unresolved text. Picking an entry from the list goes back to its matrix, and switching between the matrix and the interactive view leaves the viewport and the toolbar in place. Saves review screenshots | `harness/index.html?lang=en` |
| `right-to-left-pages.contract.playwright.js` (#486) | Each page of the exploratory window opens from right to left without overflow; the axis of the curve editor keeps its numbers outside the plot, and the arrow of a closed section points to its title | `settings-pages.html?simulated=true&profile=exploratory&system=ar-XB` |
| `component-languages.contract.playwright.js` (#483) | Every catalogued component with text at 200 %, in each pseudo-language: no text is cut, crossed by another or left in English; in English, the layout from right to left is the reflection of the other one, and the monitor drawing keeps its sides. Known defects are listed with their issue in `contracts.mjs`: they are reported, and the run fails once one is fixed and still listed |
| `icons.contract.playwright.js` (#537) | Each symbol is drawn by Segoe Fluent Icons (a computer without that font says so and does not judge it); each drawing gives the same picture as its SVG placed in the page, at the sizes in use and at 100, 150 and 200 % display scale, under the window's rule for images; from right to left, only the icons that show a direction are mirrored; in each component that shows one, it has the size of its slot and the color of the text around it, at rest, under the pointer, disabled and in high contrast; in a menu, the first letter of a checked item reaches it | `harness/lab.html?lang=en` |
| `script-fonts.contract.playwright.js` (#488) | The font that draws the text of each language is the Windows interface font of its script, and Latin letters beside it stay in Segoe UI. A font that the computer does not have is reported as unavailable |

### Invariant catalogue

`core.CATALOG` lists every invariant kind with its description, required and optional parameters and
the exceptions it accepts. A spec with an unknown or missing parameter is rejected, so a typo cannot
silently weaken a contract. Multi-subject kinds take `subjects: [names]` or `group: name`; a group is
measured from `adapter.all(locator)` (every rendered match, in document order, hidden matches counted
in the snapshot).

| Kind | Checks |
|---|---|
| `stable-bounds` | Subject keeps position and size across states |
| `stable-inset` | Subject keeps its distance to each container edge across states |
| `no-overflow` | No scrollable overflow beyond the client box |
| `contained` | Subject stays inside the container's border box |
| `mirrored` | With the same text, a right-to-left layout is the reflection, inside the container, of the first state (left to right). A drawing of physical space uses `stable-inset` instead |
| `aligned` | Members share an edge or centre line (`edge`: left, right, top, bottom, center-x, center-y) |
| `no-overlap` | No two members intersect (reports the overlap depth) |
| `on-grid` | Insets from the container's padding box (or `from: 'border'`) are multiples of `grid` (4 px per DESIGN.md) |
| `min-size` | Subject or every member is at least `width` and/or `height` (hit targets, collapsed controls) |
| `focus-order` | Each stop of a measured Tab sequence is at or below the previous one, and after it on the same row (to its right, or to its left with `direction: 'rtl'`, one direction for all the states of a run). `adapter.tabSequence(page, { start, scope })` records the sequence; pass it to `adapter.run({ sequences: { name: fn } })` and name it in `sequence` |

`settings-layout.contract.playwright.js` applies them to every settings page: cards share their left
and right edges and never overlap, controls on the heading's row share their right edge, card
headings sit on the 4 px grid, and Selects are at least 32 px tall. Cards whose control wraps under
the heading are left out of the right-edge check (WinUI wraps by design). Browser fixture:
`settings-pages.html?simulated=true`; native: `-GeometryTest` as above.

### Languages and pseudo-languages

`createLanguages` in `geometry/languages.mjs` (#483) holds what any host needs to check a language it does not have yet. A
host declares its source language and its languages with `declareLanguages`; the direction comes from
the script. The harness adds three pseudo-languages, each a function on the source text:

| Tag | Shows |
|---|---|
| `en-XA` | Accented text between brackets, at least 40 % longer and twice as long for one or two words: cut or overflowing text |
| `ar-XB` | The same letters from right to left |
| `ja-XC` | Han, kana and Hangul without spaces: font fallback, line breaks and line height |

`untranslated(text, data)` lists the words of a visible text that did not go through the
pseudo-language: text written in code, or glued to a message. In `en-XA` it also finds two messages
glued together. Names that come from the system are the host's `data`. The host formats numbers,
dates and plurals with its source language; a formatted date or unit is `data` too. An access key
stays a Latin letter in `ja-XC`. No pseudo-language is offered to users.

`createLanguageChecks` in `geometry/language-checks.mjs` checks the regions of a page. `textDefects` finds text
that is cut, crossed by another text or not translated, accessible names included. Symbols of an icon font
stacked in one element are one icon and cross nothing. `mirroringDefects`
compares the layouts of the same text in both directions: every element must be at the mirrored place,
and what a drawing of physical space holds must keep its own. They see neither the text inside a native
`select`, nor the direction of an icon, nor a character that no font has.

PowerTamer declares its languages in `harness/languages.ts`: its catalogs, and the pseudo-languages made
from the English one when a message is displayed. The workbench offers them for each view; `lab.html` and
`primitives.html` take `?lang=<tag>`, and `settings-pages.html` takes `?system=<tag>`.

### Reading reports: digest and comparison

`geometry/digest.mjs` (Node, reads files only; never bundled) turns the `geometry-report.json` of any
run into something short enough to act on:

```sh
node apps/ui/scripts/geometry/digest.mjs target/g-layout/geometry-report.json          # only problems, worst first, with the reproduce command
node apps/ui/scripts/geometry/digest.mjs target/g-layout/geometry-report.json --json    # same, machine-readable (ui-geometry-digest/1)
node apps/ui/scripts/geometry/digest.mjs --compare browser.json native.json            # pair by scenario and invariant (ui-geometry-comparison/1)
```

The comparison reports status differences (passes in one runtime, fails in the other), measurements
whose worst shifts differ by more than the larger tolerance (override with `--slack <px>`) and scenarios
present in only one run. Two reports that share a scenario and an invariant are an error, since they
could not be told apart. Exit code 1 means failures or differences. It states measured facts only.

### Diagnostic overlay

`geometry/overlay.mjs` draws container bounds, a spacing grid (4 px by default) and the size,
padding and container insets of a selected element. It is injected through Playwright/CDP only,
so nothing under `src/` loads it and the application bundle has no overlay code
(`geometry.test.mjs` checks this). The layer is fixed, `pointer-events: none`, placed after
`<body>` in a shadow root, and built with DOM and CSSOM APIs only, so the strict CSP and Trusted
Types stay as they are. To use it on the isolated native mock window:

```powershell
apps/ui/scripts/Capture-MockWindow.ps1 -BinaryDirectory <binaries> -OutputDirectory target/overlay -Overlay -GeometryOptions '{"grid":4}'
```

Use the window normally. The mock window keeps its remote debugging port open on `127.0.0.1` until you close it, so any local process can attach to it; the instance is the isolated mock only. Hold Alt and move the pointer to select an element. From the DevTools
console, `window.__ptGeometryOverlay.configure({ grid: 8, showBounds: false })`, `.select('<css>')`
and `.remove()` adjust or remove it. Close the window to finish. In a browser fixture, compose
`overlay-attach.playwright.js` and run it with `playwright-cli run-code`.

## Running every contract: `pnpm test:geometry`

`pnpm --dir apps/ui run test:geometry` starts the Vite dev server, opens Chrome through `playwright-core`
(`PT_CHROME=<path>` picks an executable, otherwise the installed Chrome is used), runs every contract of
`scripts/geometry/contracts.mjs` on its fixture page and prints one line per contract plus the digest.
It writes `target/geometry/geometry-report.json` (all reports, readable with `digest.mjs`) and
`run-summary.json`, and exits 1 if any contract fails or is unavailable. A contract also fails when its page
raises an uncaught error, even if every invariant passed. A contract that throws midway still contributes the
reports it had measured. Two reports of one run that share a scenario and an invariant fail the run
(`unique-report-ids`); a second run of a host gives its reports their own ids (`select-card-fr` passes
`variant: 'system-fr'`). Contracts open a destination by its route id (`data-route-id`) and wait until it is
the current page (`aria-current="page"`) before measuring; the rail marks a settings sub-page's parent as current, so a
click on that parent from one of its sub-pages also waits on the page's own content, and a drawer click waits on the new
heading since the drawer closes on selection. CI runs it on the Windows runner and uploads the
folder as the `geometry-report` artifact.

```powershell
pnpm --dir apps/ui run test:geometry -- --only tiers            # a page or component tag
pnpm --dir apps/ui run test:geometry -- --only settings-card    # every contract that locates a component anchor
pnpm --dir apps/ui run test:geometry -- --only number-input --only dialog-nav
pnpm --dir apps/ui run test:geometry -- --list                  # names, tags and anchors
```

A new `*.contract.playwright.js` must be added to `contracts.mjs` (a test fails otherwise), with an
`anchors` list of the `data-ui-component` anchors its host locates (a test compares it with the host). This is the
browser run: geometry only, never visual evidence. The native window still runs through
`Capture-MockWindow.ps1 -GeometryTest`.

### Contracts on Linux

Windows is the reference: `ci.yml` runs every contract there on each pull request, and that run judges. Linux gives a
first answer to someone who has no Windows machine (#457). It is the same Chrome engine with other fonts, so
[`harness/LINUX-GAP.md`](harness/LINUX-GAP.md) says what its answer is worth, and for which kind of check. A contract takes as
long on both systems: ask for the few you need with `--only`, since a full run takes about eleven minutes.

A contract whose result depends on the Windows fonts carries the `windows-fonts` tag in `contracts.mjs`. On another
system, unless Selawik drew its page (below), the runner prints it as `ADVISORY` with what it measured: neither a pass
nor a failure, and it does not change the exit code. A contract that checks something only Windows has carries `windows-only`
and is always `ADVISORY` elsewhere. A contract that throws, or whose page raises an uncaught error, still fails.
`run-summary.json` names the system and, for each contract, the fonts that drew its page.

**With Chrome or Chromium on your Linux machine or sandbox**, from the repository root, with the dependencies installed:

```sh
export "$(node apps/ui/scripts/geometry/host-fonts.mjs selawik)"   # once per shell; needs unzip
PT_CHROME=/usr/bin/chromium pnpm --dir apps/ui run test:geometry -- --only tiers   # without PT_CHROME: the installed Chrome
```

The first line downloads [Selawik](https://github.com/microsoft/Selawik), Microsoft's open-source stand-in for Segoe UI
(SIL Open Font License), into `target/host-fonts/`, checks its SHA-256 and prints a `FONTCONFIG_FILE` that only the
programs of that shell read. It installs nothing on the system, and the application never contains it.

To open the workbench itself, run `pnpm --dir apps/ui run dev` and open `http://localhost:1420/harness/` in that browser,
or use the published [browser preview](https://aristotelesqc.github.io/PowerTamer/harness/).

**Without a browser**, as in many cloud agent sandboxes, ask GitHub Actions. The `RenderRail hosts` workflow runs on any
branch of this repository that contains it:

```sh
gh workflow run renderrail-hosts.yml --ref <branch> -f only='tiers select-card'   # Linux only; empty runs every contract
gh workflow run renderrail-hosts.yml --ref <branch> -f compare=true               # Windows, Linux and the gap report
gh api -X POST repos/{owner}/{repo}/actions/workflows/renderrail-hosts.yml/dispatches -f ref=<branch> -f 'inputs[only]=tiers'   # the same, REST only
```

The log of each `Contracts` job holds the results, and the log and summary of `Compare with Windows` hold the gap. The
reports are artifacts of the run. These runs publish no image: see
[Captures from CI](#captures-from-ci), on Windows.

`host-gap.mjs` compares any runs of the same revision, the reference first, when you have their output folders:

```sh
node apps/ui/scripts/geometry/host-gap.mjs windows=target/windows linux=target/linux --out gap.md
```

What is specific to this project (the reference, the tag, the fonts and the pages the report sums up) is in
[`harness/hosts.mjs`](harness/hosts.mjs).

## Scenario catalogue

[`src/scenario-catalogue.ts`](src/scenario-catalogue.ts) defines each scenario's ID, adapter,
description key and applicable routes. The gallery shows both sets. It runs browser scenarios in
its preview and lists machine scenarios under “Verified exploratory mock only”. The machine
entries use the same localized labels as the exploratory selector. Each adapter owns its fixture
implementation ([ADR 0022 §4](../../docs/adr/0022-mock-profiles.md#4-scenarios-and-promotion)).

### Exploratory machine scenarios

A verified exploratory mock can select a shared machine scenario from Processor,
Graphics, Cooling, Monitors, Profiles, and Who controls what. The fixtures in
[`src/exploration/scenarios.ts`](src/exploration/scenarios.ts) describe the same hardware, readout quality and
profile across those destinations. The Tauri exploration adapter retains only
the chosen scenario ID for the current connection. Reconnecting starts at the
default. The catalogue also includes Home (`status`) and Activity as destinations for their
exploratory views (#256 and #257). Integrated sections still use the isolated core's normal snapshots.
Stable builds exclude exploratory scenarios and their labels.

Run the browser contract with pnpm --dir apps/ui test:geometry -- --only
exploration-scenarios. Run the same contract on Windows via Capture-MockWindow.ps1
with -MockProfile exploratory and -GeometryTest
apps/ui/scripts/exploration-scenarios.contract.playwright.js. Set the captures
property in -GeometryOptions to the absolute output directory for native images.

### Browser scenario laboratory

[`scripts/fixtures/scenarios.js`](scripts/fixtures/scenarios.js) maps each browser scenario ID to
operations on the browser fixture's simulated core. They exercise integrated pages using the shapes
of the section contracts. Live conformance uses the shared pipe and its own fixtures. Open a browser
scenario with
`settings-pages.html?simulated=true&system=fr&scenario=<id>`, with `settingsFixture.applyScenario(id)`, or in
the gallery's Application mode. The page sets `data-scenario-applied` on `<html>` only once the scenario has been
applied (to an empty value when none was asked for); `load` comes earlier, so contracts and the inspector wait
on that attribute. A scenario that fails to apply never sets it and raises a page error.

`scenario-layout.contract.playwright.js` runs the layout invariants (cards aligned, apart, no sideways
overflow, headings on the grid) on every destination that shows each scenario, with expanders open, EN and FR,
960 and 600 px, 100 and 200 % text. Add a browser scenario to the catalogue with the applicable
route IDs and provide its fixture operation. The gallery and contract use the same discovery data.

## Inspector: where a layout comes from

```powershell
node apps/ui/scripts/geometry/inspector.mjs "http://localhost:1420/scripts/fixtures/settings-pages.html?simulated=true" ".pt-card" [--index n] [--json]
node apps/ui/scripts/geometry/inspector.mjs --cdp http://127.0.0.1:9222 ".pt-card"   # an attached window
node apps/ui/scripts/geometry/inspector.mjs '/scripts/fixtures/settings-pages.html?simulated=true' '.pt-card' --viewport 600x800 --theme dark --text-scale 200 --scroll 0,320
```

A URL that starts with `/` is resolved against `$env:PT_DEV_URL` (default `http://localhost:1420`), so a
command copied from the workbench works on any machine. `--viewport WxH` sets the page size (default
`960x800`), `--theme light|dark` the color scheme the page sees (default light), `--text-scale` the root text
size in percent and `--scroll x,y` the document scroll offset. They need a page the script opens: with `--cdp`
the attached window keeps its own, and the script stops with a usage error.

For one element it prints the Svelte component and line that render it, its box (size, padding, margin,
border, gap), its computed layout and the CSS rules that set it, in cascade order, each with source file and
line, the `@layer` and the design token it uses with its value (`padding: var(--space-4) [--space-4 = 1rem]`);
declarations a later rule overrides are marked. Everything comes from Chrome's own style engine
(`CSS.getMatchedStylesForNode`) and source maps (`css.devSourcemap` in the dev server), not from an analysis of
ours. A production bundle, such as the Tauri release window, carries neither component locations nor source
maps: the inspection then gives the box, computed layout and selectors with `source: null`. Facts only, no cause.

## Harness gallery (development only)

`pnpm --dir apps/ui dev`, then open `http://localhost:1420/harness/` (`?lang=en` for English), or open the published
browser preview at <https://aristotelesqc.github.io/PowerTamer/harness/> (#455), rebuilt from `dev` on every merge and
marked "Browser preview": browser rendering on simulated data, never native evidence. `pnpm test:geometry -- --site
<dir>` runs contracts against a built preview (`pnpm build:renderrail`); CI runs the two workbench contracts on it. The gallery is
the RenderRail workbench (#323): a full-width toolbar of two fixed rows, a navigation panel, the stage with the inspected render
in its own frame, and a tools panel. It adds:

- a component list that jumps to each section of the primitive preview (`harness/primitives.html`, the same preview as `/?preview=primitives`);
- a lab ("Lab" view): every component in `src/components` (#456). Each lab entry opens on its **state matrix**: its named states side by side, in light and dark, in the preview's language and text size; a switch moves to the **interactive** view, where you toggle its properties and use it (a modal dialog has no matrix and opens in the interactive view). The **guide** beside it gives each component's purpose, when to use it, its accessibility, its versions (the shipped one marked) and what it is built from. The catalogue is `harness/component-catalogue.ts` (guide text in `ui-preview.ftl` as `preview-catalogue-<id>-*`), the lab entries and their states are `harness/lab-components.ts`, and `LabItem.svelte` renders them; `component-catalogue.test.mjs` fails when a component has no entry;
- an "Application" view: the real settings pages on the simulated core (`scripts/fixtures/settings-pages.html`) in a named scenario you pick from a list. The fixture's address follows the open page (`?page=`), so an inspection records and reproduces that page; exploratory pages stay out of the address because they open only in an admitted session;
- preview settings: language (the catalogs, then the pseudo-languages), preview theme (system, light, dark), viewport width (fill by default, or 320 to 1280 px)
  and height (600 to 1000 px, or fill) and text size (100, 150, 200 %), applied to the real components. The
  viewport always has an explicit size: the fill size is computed as if both panels were open, so showing
  or hiding a panel never resizes the render;
- independent overlay layers: grid, container bounds and measure (hold Alt over the preview to measure an
  element). With every layer off the overlay leaves the inspected document;
- a tools language and a tools theme (system, light, dark) for the workbench only: they never change the preview's;
- an inspector (#324): switch on "Inspect element" and click an element in the preview. The tools panel
  shows where it was captured, its component (the nearest `data-ui-component` anchor, or none), version,
  which instance it is among the rendered components of the same kind with its name, the components
  around it, the component's and the element's bounds and the contracts that locate the component. "Copy context" copies the inspection context below; "Copy diagnostic"
  copies the box and layout with the CLI command that adds rule files and lines; "Open in lab" shows the
  component, in the same version, in the lab when the lab has it. Esc leaves inspect mode;
- a contracts panel: open the `geometry-report.json` of a contract run to read its digest.

### Inspection context (`renderrail.inspection-context/1`)

"Copy context" puts one JSON object on the clipboard, to paste in an issue, a review or an agent's prompt.
It describes what was clicked with the preview settings it was clicked with, and holds nothing specific to
the machine: no absolute path, host, port or user name (`inspector.test.mjs` checks it). Keys, in order:

| Key | Value |
|---|---|
| `schema` | `"renderrail.inspection-context/1"`; a change to a key's meaning gets a new number |
| `revision` | `{ commit, dirty }` from the dev server's `git` at copy time (`dirty`: tracked files changed), or `null` |
| `platform` | the operating system of the browser that rendered it (`windows`, `linux`, `macos`), or `null` |
| `view` | `"app"`, `"lab"` or `"preview"` |
| `route` | the preview's path and query, relative to the dev server, as the preview holds them when you click (in the application view, with the open page) |
| `scenario` | the application scenario (`"app"` view only) |
| `lab` | `{ component, view, state, scheme, props }` (`"lab"` view only): the lab component, `view` (`"matrix"` or `"interactive"`) and the props it rendered. In the matrix, `state` and `scheme` name the inspected cell's state and theme (the top-level `colorScheme` stays the frame's), and `props` are that state's values; outside a cell, `state` and `scheme` are `null` and `props` is empty. In the interactive view, `state` and `scheme` are `null` and `props` are the lab controls |
| `locale`, `previewTheme` | the preview's language and theme setting (`system`, `light`, `dark`) |
| `colorScheme` | the scheme the preview rendered with (`light` or `dark`), which is what `system` resolved to |
| `textScale` | the preview's text size in percent |
| `viewport` | `{ width, height }` of the preview in CSS pixels |
| `scroll` | `{ x, y }`, the preview document's scroll offset: every bounds value is in viewport coordinates at this offset |
| `component` | `{ id, version, instance: { index, count, name }, enclosing, bounds, contracts }`, or `null` outside every anchor. `index` counts from 1 in document order among the rendered anchors with the same id (a hidden instance is not counted); `name` is the anchor's `aria-label`, its `aria-labelledby` text, the text of a button or link, or its first heading or legend; `enclosing` lists the anchors around it, nearest first; `bounds` is the anchor's own border box; `contracts` names the contracts whose `anchors` list the id (`contracts.mjs`) |
| `element` | `{ tag, selector }` of the clicked element |
| `bounds`, `box` | the clicked element's border box (`x`, `y`, `width`, `height`) and its padding, border, margin and gap |
| `source` | `{ file, line }` of the Svelte markup that renders it, from the repository root, or `null` |
| `command` | the CLI inspector command that reproduces the inspection (route, selector, size, `colorScheme`, text size, scroll), with PowerShell single quotes, or `null` for the lab view, which renders what the workbench posts to it |

`harness-inspection.contract.playwright.js` checks the context the workbench copies against this shape.

The workbench's own tokens (`harness/tokens.css`, `--rr-*`) are scoped to its root and never declared on
`:root`; `harness-workbench.contract.playwright.js` checks that the chrome never moves the render.

It lives in `apps/ui/harness/`, outside `src/`, and is not an input of `vite build`.
`geometry.test.mjs` runs a real production build and fails if any harness, gallery or overlay code reaches
it. This is a browser view for humans: it never counts as visual evidence of the Windows app.

## Primitive component preview

Run `pnpm --dir apps/ui run dev` and open `http://localhost:1420/?preview=primitives`.
The preview defaults to long French labels. Append `&lang=en` for English. To open the same preview
in the Tauri development window, set `$env:VITE_PRIMITIVE_PREVIEW = '1'` before running
`pnpm --dir apps/ui exec tauri dev`. The preview and its English and French catalogs
(`locales/<locale>/ui-preview.ftl`) are development-only: only the preview imports them, so the
production build leaves them out. Shared window strings use `locales/<locale>/ui.ftl`.

Use the OS theme and contrast settings for light, dark, Aquatic, Desert, Dusk and Night sky. Check
with Windows animation effects off and with increased Windows text size. Compare each sample with
the [pinned WinUI 3 Gallery](https://github.com/microsoft/WinUI-Gallery/tree/6da9e3ab57e4bdfd00082d47b151ac96b5d7ce9a)
in light, dark and high contrast. Tab and Shift+Tab through the preview, hover and press the
interactive samples, and check names, states and notice announcements with Narrator. The preview
uses the document's existing text-scale opt-in, which requires support in the WebView2 runtime.

The tables record source-based differences. Side-by-side Gallery, Windows appearance and
Narrator checks are pending.

### NavigationView

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| NavigationView in the left pane, NavigationViewItem | [NavigationView theme resources](../../docs/references/winui3/microsoft-ui-xaml/NavigationView/NavigationView_themeresources.xaml), [keyboard accessibility](../../docs/references/winui3/windows-design-docs/accessibility/keyboard-accessibility.md) | A named navigation landmark and list use buttons to activate in-window destinations. Tab enters at the current enabled destination or the first enabled item. Up and Down move focus without changing the destination, and Home and End move to the first or last enabled item. The pane and its shell integration are composed separately. |

### SettingsCard

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Community Toolkit SettingsCard | [SettingsCard template](../../docs/references/winui3/community-toolkit/SettingsCard/SettingsCard.xaml) | A named section hosts independently focusable controls. The action wraps according to available space and text size, and the leading icon stays visible at narrow widths. This preserves the header and control at larger text sizes. |

### Button

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Button, AccentButtonStyle, SubtleButtonStyle | [Button theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Button_themeresources.xaml), [common theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Common_themeresources_any.xaml) | A directional border approximates WinUI's elevation brush. The subtle variant uses the PowerTamer accent text token, as specified by `DESIGN.md`. Labels can wrap to accommodate long translations and text scaling. |

### ToggleSwitch

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| ToggleSwitch | [ToggleSwitch theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/ToggleSwitch_themeresources.xaml), [high contrast themes](../../docs/references/winui3/windows-design-docs/accessibility/high-contrast-themes.md) | The visual state label appears before the track per `DESIGN.md`. Both On and Off labels share one grid cell, right-aligned against the track, so the control keeps the width of the longer label and the track never moves when the state changes, as in WinUI's `RightAlignedCompactToggleSwitchStyle` (#199; contract `scripts/toggle-switch.contract.playwright.js`). The native checkbox supplies Space activation and the checked state. Enter activates the same input. Pointer activation uses the label's normal click behavior. The thumb and text also show state without relying on the accent color. |

### InfoBar

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| InfoBar, informational through error severity | [InfoBar theme resources](../../docs/references/winui3/microsoft-ui-xaml/InfoBar/InfoBar_themeresources.xaml), [high contrast themes](../../docs/references/winui3/windows-design-docs/accessibility/high-contrast-themes.md) | Local SVGs represent the severity and dismiss symbols at the WinUI icon size. Text updates use polite `status` regions, with `alert` reserved for critical notices. The optional action and dismiss buttons stay outside the live regions. Keep the component mounted with `open={false}` to announce a later reveal. On dismiss, the caller supplies a focus destination before closing the notice. |

### SettingsExpander

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Community Toolkit SettingsExpander and WinUI Expander | [SettingsExpander template](../../docs/references/winui3/community-toolkit/SettingsExpander/SettingsExpander.xaml), [SettingsCard template](../../docs/references/winui3/community-toolkit/SettingsCard/SettingsCard.xaml), [Expander theme resources](../../docs/references/winui3/microsoft-ui-xaml/Expander/Expander_themeresources.xaml) | A named disclosure button exposes the confirmed expanded state and can return focus from the panel on collapse. The description and summary are optional text. Header content wraps and the body becomes available immediately on confirmation, with animation limited to the chevron. |

### Select

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| ComboBox | [ComboBox theme resources](../../docs/references/winui3/microsoft-ui-xaml/ComboBox/ComboBox_themeresources.xaml), [Acrylic theme resources](../../docs/references/winui3/microsoft-ui-xaml/Materials/Acrylic/AcrylicBrush_themeresources.xaml) | The customizable native select supplies keyboard selection, type-ahead, the option check and picker placement. As in WinUI, the trigger sizes to its widest option through a hidden sizer that stacks every label (and `reserveLabels` for labels that change with state), so the selection never resizes it (#200; contract `scripts/select-card.contract.playwright.js`). The picker uses the documented solid acrylic fallback to keep its surface legible over the window. |

### Slider

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Horizontal Slider | [Slider theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Slider_themeresources.xaml), [common theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Common_themeresources_any.xaml) | The native range supplies arrow and endpoint controls. Page keys request a configurable number of steps. A persistent localized readout makes the value available without a tooltip and supplies the spoken value with units. The inner thumb changes size immediately on hover and press when motion is enabled. |

### NumberInput

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| NumberBox with inline spin buttons | [NumberBox theme resources](../../docs/references/winui3/microsoft-ui-xaml/NumberBox/NumberBox_themeresources.xaml), [TextBox theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/TextBox_themeresources.xaml), [common theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Common_themeresources.xaml) | Chromium supplies the numeric editor and inline spin buttons. An invalid draft has a localized inline error. Enter or leaving the field restores the confirmed value and announces a rejected draft in a polite live region. A valid commit reports the requested value to the caller. Escape discards the draft, and an external confirmed-value update supersedes it. Arrow, Page, Home and End work from the confirmed value. Home and End serve as value shortcuts while the number input has focus. |

With the Vite dev server running, use an installed Playwright CLI and Chrome to run the NumberInput
browser regression tests from the repository root.

```sh
playwright-cli -s=number-input open http://localhost:1420/scripts/fixtures/number-input.html --browser=chrome
playwright-cli -s=number-input run-code --filename=apps/ui/scripts/number-input.playwright.js
playwright-cli -s=number-input close
```

### Dialog

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| ContentDialog | [ContentDialog theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/ContentDialog_themeresources.xaml), [keyboard accessibility](../../docs/references/winui3/windows-design-docs/accessibility/keyboard-accessibility.md) | The native modal makes background content inert and restores focus on close. Initial focus goes to the title so users can read long content before acting. There is one close action and an optional primary action. The wide variant uses the design's comparison width, and the dialog and action row adapt to constrained space and large text. |

### PopupMenu

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| MenuFlyout, MenuFlyoutItem, ToggleMenuFlyoutItem and RadioMenuFlyoutItem | [MenuFlyout theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/MenuFlyout_themeresources.xaml), [RadioMenuFlyoutItem theme resources](../../docs/references/winui3/microsoft-ui-xaml/RadioMenuFlyoutItem/RadioMenuFlyoutItem_themeresources.xaml), [Acrylic theme resources](../../docs/references/winui3/microsoft-ui-xaml/Materials/Acrylic/AcrylicBrush_themeresources.xaml) | The trigger opens an anchored auto popover with a solid surface for predictable contrast. The menu supports arrow and endpoint navigation, locale-aware first-letter cycling and native light dismiss. Disabled items can receive focus so their unavailable state is announced. Tab exits the menu, and Escape and activation return focus to its trigger. |

The wave 2 preview includes collapsed and expanded disclosure headers, picker and menu disabled
states, and standard, wide and close-only dialogs. In the number field, submit an empty value, `9`,
or `13` to see each validation message. Exercise Page Up, Page Down, Home and End on both numeric
controls. Open the menu by pressing Enter, Space, Up or Down and type `e` in the French preview
to cycle through the options beginning with `É`.
