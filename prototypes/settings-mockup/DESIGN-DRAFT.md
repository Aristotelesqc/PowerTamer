# PowerTamer Settings Window — Design Specification (Draft)

- **Status:** Exploratory draft (`2026-12-01`) — precursor to the repository `DESIGN.md`
- **Alignment:** [ADR 0001](../../docs/adr/0001-ui-stack.md), [ADR 0002](../../docs/adr/0002-css-architecture.md), [ADR 0003](../../docs/adr/0003-interface-language.md), [spec.md](../../docs/spec.md)
- **Visual & behavioural reference:** WinUI 3 Gallery (commit `6da9e3a`) and the Windows 11 Settings app (`ms-settings:`)

## 1. Stance and Scope

PowerTamer is a **serious Windows 11 system utility**, aligned with Windows and Microsoft while keeping its own identity.

- **No gamer-tuner aesthetic:** no neon glow, no RGB gradients, no speedometer gauges, no aggressive angles, no "boost" wording, and never dark-only.
- **Calm neutrality:** colour is reserved for the active Windows accent on primary actions, toggles, and selection pills, plus semantic icons/backgrounds in `InfoBar` notices.
- **Mockup boundary:** mockup-only controls (language/theme shortcuts, simulated-data notice) sit in a slim, clearly separated utility strip outside the WinUI window frame, or live on the General page. In the real Tauri/WebView2 app, the native Windows 11 title bar and Mica backdrop replace that strip.

---

## 2. Design Tokens (Light, Dark, and Forced Colors)

Values below come from WinUI 3 theme resources (`Common_themeresources_any.xaml` / `WinUI-Gallery` conventions). Items marked **[verify against XAML / 24H2 Settings]** must be checked directly against the pinned WinUI 3 Gallery commit and Windows 11 Settings before freezing `tokens.css`.

### 2.1 Surfaces & Strokes

| CSS Token | WinUI 3 Resource | Light | Dark | Forced Colors (`active`) | Usage |
|---|---|---|---|---|---|
| `--surface-mica-base` | `SolidBackgroundFillColorBase` | `#F3F3F3` | `#202020` | `Canvas` | Window backdrop / solid Mica fallback |
| `--surface-card` | `CardBackgroundFillColorDefault` | `rgb(255 255 255 / 0.70)` *(approx `#FBFBFB` on `#F3F3F3`)* | `rgb(255 255 255 / 0.0512)` *(approx `#2B2B2B` on `#202020`)* | `Canvas` | `SettingsCard`, `SettingsExpander` header |
| `--surface-card-secondary` | `CardBackgroundFillColorSecondary` | `rgb(246 246 246 / 0.50)` | `rgb(255 255 255 / 0.0326)` | `Canvas` | Nested rows inside expanded `SettingsExpander` |
| `--surface-dialog` | `ContentDialogBackground` *(unverified exact XAML key)* | `#FFFFFF` | `#2B2B2B` | `Canvas` | `ContentDialog` surface and `::picker(select)` popup |
| `--stroke-card` | `CardStrokeColorDefault` | `rgb(0 0 0 / 0.0578)` | `rgb(0 0 0 / 0.18)` **[verify 0.10–0.25]** | `CanvasText` | `1px` card perimeter border |
| `--stroke-divider` | `DividerStrokeColorDefault` | `rgb(0 0 0 / 0.0803)` | `rgb(255 255 255 / 0.0837)` | `CanvasText` | `1px` horizontal divider inside `SettingsExpander` |
| `--control-fill-default` | `ControlFillColorDefault` | `rgb(255 255 255 / 0.70)` | `rgb(255 255 255 / 0.0605)` | `ButtonFace` | Standard button, `ComboBox` rest fill |
| `--control-fill-hover` | `ControlFillColorSecondary` | `rgb(249 249 249 / 0.50)` | `rgb(255 255 255 / 0.0837)` | `ButtonFace` | Standard button, `ComboBox` hover fill |
| `--control-fill-active` | `ControlFillColorTertiary` | `rgb(249 249 249 / 0.30)` | `rgb(255 255 255 / 0.0326)` | `ButtonFace` | Standard button, `ComboBox` pressed fill |
| `--control-fill-disabled` | `ControlFillColorDisabled` | `rgb(249 249 249 / 0.30)` | `rgb(255 255 255 / 0.0419)` | `Canvas` | Disabled button, `ComboBox` fill |
| `--control-alt-fill` | `ControlAltFillColorSecondary` | `rgb(0 0 0 / 0.0241)` | `rgb(255 255 255 / 0.0419)` | `Canvas` | Off-state toggle track, checkbox/radio rest fill |
| `--control-subtle-hover` | `SubtleFillColorSecondary` | `rgb(0 0 0 / 0.0373)` | `rgb(255 255 255 / 0.0605)` | `Highlight` / `Canvas` | Selected nav item, hovered subtle button, hovered row |
| `--control-subtle-active` | `SubtleFillColorTertiary` | `rgb(0 0 0 / 0.0241)` | `rgb(255 255 255 / 0.0419)` | `Canvas` | Pressed nav item, pressed subtle button |
| `--stroke-control` | `ControlStrokeColorDefault` | `rgb(0 0 0 / 0.0578)` | `rgb(255 255 255 / 0.0698)` | `ButtonText` | Control perimeter stroke |
| `--stroke-control-elevation` | `ControlElevationBorderBrush` | `rgb(0 0 0 / 0.1622)` | `rgb(255 255 255 / 0.093)` | `ButtonText` | Bottom edge in light mode; top edge in dark mode **[verify exact XAML opacity]** |
| `--stroke-control-strong` | `ControlStrongStrokeColorDefault` | `rgb(0 0 0 / 0.4458)` | `rgb(255 255 255 / 0.5442)` | `ButtonText` | Off-state switch border, radio ring, slider track |

### 2.2 Text

| CSS Token | WinUI 3 Resource | Light | Dark | Forced Colors (`active`) | Usage |
|---|---|---|---|---|---|
| `--text-primary` | `TextFillColorPrimary` | `rgb(0 0 0 / 0.8956)` | `#FFFFFF` | `CanvasText` | Page titles, card titles, `InfoBar` body text, nav labels |
| `--text-secondary` | `TextFillColorSecondary` | `rgb(0 0 0 / 0.6063)` | `rgb(255 255 255 / 0.786)` | `CanvasText` | Card descriptions, metadata, non-critical captions |
| `--text-tertiary` | `TextFillColorTertiary` | `rgb(0 0 0 / 0.4458)` | `rgb(255 255 255 / 0.5442)` | `CanvasText` | Subtle helper annotations, timestamps |
| `--text-disabled` | `TextFillColorDisabled` | `rgb(0 0 0 / 0.3614)` | `rgb(255 255 255 / 0.3628)` | `GrayText` | Disabled controls and unavailable option labels |

### 2.3 Accent, Signal Colours & Focus

- **Runtime accent:** In the real app, Rust reads the Windows accent ramp from `UISettings` (ADR 0001). The mockup uses Windows' default blue (`#0078D4` light / `#60CDFF` dark).
- **Signal foreground rule:** `--status-*-fg` tokens are for **icons and compact badges only**, never multi-line body paragraphs. `InfoBar` body text always uses `--text-primary`.

| CSS Token | WinUI 3 Resource | Light | Dark | Forced Colors (`active`) | Usage |
|---|---|---|---|---|---|
| `--accent-fill-default` | `AccentFillColorDefault` | `#0078D4` | `#60CDFF` | `Highlight` | Accent buttons, checked switches, nav selection pill |
| `--accent-fill-hover` | `AccentFillColorSecondary` | `color-mix(in srgb, #0078D4 90%, #000000)` | `color-mix(in srgb, #60CDFF 90%, #000000)` | `Highlight` | Hover on accent controls |
| `--accent-fill-active` | `AccentFillColorTertiary` | `color-mix(in srgb, #0078D4 80%, #000000)` | `color-mix(in srgb, #60CDFF 80%, #000000)` | `Highlight` | Pressed on accent controls |
| `--text-on-accent` | `TextOnAccentFillColorPrimary` | `#FFFFFF` | `#000000` | `HighlightText` | Label on accent buttons, toggle thumb when checked |
| `--accent-text` | `AccentTextFillColorPrimary` | `#005A9E` | `#99EBFF` | `Highlight` | Hyperlink buttons / subtle text actions |
| `--status-caution-fg` | `SystemFillColorCaution` | `#9D5D00` | `#FCE100` | `CanvasText` | Caution `InfoBar` icon |
| `--status-caution-bg` | `SystemFillColorCautionBackground` | `#FFF4CE` | `#433519` | `Canvas` | Caution `InfoBar` background |
| `--status-critical-fg` | `SystemFillColorCritical` | `#C42B1C` | `#FF99A4` | `CanvasText` | Critical `InfoBar` icon, single-line unavailable/error note |
| `--status-critical-bg` | `SystemFillColorCriticalBackground` | `#FDE7E9` | `#442726` | `Canvas` | Critical `InfoBar` background |
| `--status-success-fg` | `SystemFillColorSuccess` | `#0F7B0F` | `#6CCB5F` | `CanvasText` | Success `InfoBar` icon |
| `--status-success-bg` | `SystemFillColorSuccessBackground` | `#DFF6DD` | `#393D1B` | `Canvas` | Success `InfoBar` background |
| `--status-info-fg` | `SystemFillColorAttention` | `#005FB8` | `#60CDFF` | `CanvasText` | Informational `InfoBar` icon |
| `--status-info-bg` | `SystemFillColorAttentionBackground` | `rgb(0 120 212 / 0.08)` | `rgb(96 205 255 / 0.12)` | `Canvas` | Informational `InfoBar` background |
| `--focus-outer` | `FocusStrokeColorOuter` | `#000000` | `#FFFFFF` | `Highlight` | `:focus-visible` `2px solid` outline (`outline-offset: 2px`) |
| `--focus-inner` | `FocusStrokeColorInner` | `#FFFFFF` | `#000000` | `Canvas` | High-contrast inner focus separation where needed |

---

## 3. Typography Ramp

Never set `font-size` on `html` or `:root` (ADR 0002). All sizes use `rem` relative to the browser/WebView root (`16 px` = `1rem`).

| Role | Font Family | Size | Weight | Line Height | Used For |
|---|---|---|---|---|---|
| **Caption** | `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif` | `0.75rem` (`12 px`) | `400` | `1.333` (`16 px`) | `SettingsCard` descriptions, secondary metadata, unavailable reason lines, slider min/max bounds |
| **Body** | `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif` | `0.875rem` (`14 px`) | `400` | `1.429` (`20 px`) | **`SettingsCard` titles**, navigation items (including selected), buttons, combo boxes, radio/checkbox labels, `InfoBar` body |
| **Body Strong** | `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif` | `0.875rem` (`14 px`) | `600` | `1.429` (`20 px`) | **Section headers** above card groups, app title in navigation pane, `InfoBar` titles |
| **Subtitle** | `"Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif` | `1.25rem` (`20 px`) | `600` | `1.4` (`28 px`) | `ContentDialog` titles |
| **Title** | `"Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif` | `1.75rem` (`28 px`) | `600` | `1.286` (`36 px`) | Page `<h1>` (always first at the top of the content column) |

---

## 4. Layout

- **Navigation pane (`>= 760 px`):**
  - Width: `17.5rem` (`280 px`).
  - Top header inside pane: `1.25rem` (`20 px`) app icon + `"PowerTamer"` in `Body Strong` (`14 px`, weight `600`).
  - Navigation rows: `min-block-size: 2.5rem` (`40 px`), `padding-inline: 0.75rem`, `border-radius: 0.25rem` (`4 px`), `0.75rem` (`12 px`) gap between icon and text.
  - Icons: `1rem` (`16 px`) Fluent UI System Icon SVGs in `--text-primary` (never tinted accent when selected).
  - Selection indicator: subtle fill (`--control-subtle-hover`), **`font-weight: 400`** (stays Regular), and a **`0.1875rem × 1rem` (`3 × 16 px`)** rounded accent pill vertically centered on the inline-start edge.
- **Content area:**
  - Alignment: left-aligned inside the remaining track (`max-inline-size: 62.5rem` / `1000 px`).
  - Padding: `padding-inline: 2.25rem` (`36 px`), `padding-block: 1.5rem 2.5rem` at `>= 760 px`; `padding-inline: 1rem` (`16 px`) below `760 px`.
  - **Page title (`<h1>`) always comes first** at the top of the page. No descriptive subtitle paragraph sits beneath `<h1>`; essential page-level actions sit inline with or directly beneath `<h1>`, and essential warnings sit in an `InfoBar` below `<h1>`.
- **Spacing scale (4 px grid):** `0.25rem` (`4 px`), `0.5rem` (`8 px`), `0.75rem` (`12 px`), `1rem` (`16 px`), `1.25rem` (`20 px`), `1.5rem` (`24 px`), `2.25rem` (`36 px`).
- **Radii:**
  - Controls, cards, `InfoBar`s, nav items: `0.25rem` (`4 px`, `ControlCornerRadius`). **[Verify 4 px vs 6 px on `SettingsCard` in Windows 11 24H2 Settings and WinUI 3 `SettingsControls`.]**
  - `ContentDialog` and floating `ComboBox` picker: `0.5rem` (`8 px`, `OverlayCornerRadius`).
  - Toggle track, selection indicator pill: `9999px`.
- **Responsive breakpoint (`@media (width < 760px)`):**
  - Strictly **under `760 px`** usable width (`760 px` itself stays in the wide two-column layout).
  - Below `760 px`, the persistent left pane hides and is replaced by a compact top row containing a **`2.5rem × 2.5rem` (`40 × 40 px`) hamburger button** + app icon + `"PowerTamer"` label. Activating the hamburger opens a `17.5rem` (`280 px`) vertical overlay drawer with the exact same vertical navigation rows and `3 × 16 px` left accent pill — **never** a horizontal tab strip.

---

## 5. Components

Every interactive control must explicitly style **rest**, **hover**, **pressed (`:active`)**, **disabled**, **`:focus-visible`**, and **`@media (forced-colors: active)`**. Spatial transitions (switch thumb, chevron rotation, drawer slide) run only inside `@media (prefers-reduced-motion: no-preference)`.

### 5.1 Settings Card (`SettingsCard`)
- **Anatomy:** Horizontal row (`min-block-size: 4.25rem` / `68 px`, `padding: 1rem 1.25rem`, `border-radius: 0.25rem` / `4 px`, `1px solid var(--stroke-card)`, `background: var(--surface-card)`):
  1. Left icon slot: `1.25rem` (`20 px`) Fluent icon in `--text-primary` (`1rem` / `16 px` gap to text).
  2. Text column (`flex: 1 1 auto; min-inline-size: 0`): `Body` (`14 px` Regular `400`) title + optional `Caption` (`12 px`, `--text-secondary`) description.
  3. Right control slot (`flex-shrink: 0`): `ToggleSwitch`, `ComboBox`, `Button`, or concise status value. On narrow screens (`< 760 px`), wraps cleanly underneath the text column without overflowing.
- **When to use:** Any standalone setting or status item.

### 5.2 Settings Group
- **Anatomy:** A `Body Strong` (`14 px` Semibold `600`) section heading (`margin-block: 1.25rem 0.5rem`) followed by a vertical stack of independent `SettingsCard`s separated by **`0.25rem` (`4 px`)** gaps.
- **Rule:** Never fuse independent top-level settings into a single divider-joined container.

### 5.3 Expander Card (`SettingsExpander`)
- **Anatomy:** Uses native `<details>` with a `68 px` `SettingsCard`-styled `<summary>` header (left `20 px` icon, `Body` title + `Caption` subtitle, optional summary text or single quick action outside `<summary>`, and a **`0.75rem` (`12 px`) Fluent chevron SVG** on the right that rotates `180deg` when `[open]`).
- **Body:** Nested rows inside `--surface-card-secondary`, separated by `1px solid var(--stroke-divider)` horizontal dividers.
- **When to use:** Per-monitor configuration on Monitors, Advanced thresholds on Tiers, Weekly schedule on Keep-awake.

### 5.4 Toggle Switch
- **Anatomy:** `<input type="checkbox" role="switch">` (`2.5rem × 1.25rem` / `40 × 20 px`, pill radius) with the `"On"` / `"Off"` state text to its **left** (`0.75rem` / `12 px` gap).
- **Accessibility:** The visual `"On"` / `"Off"` text carries `aria-hidden="true"` so it never overrides the switch's label; the switch uses `aria-labelledby` pointing to the parent card's title element.
- **States:**
  - Off rest: `1px solid var(--stroke-control-strong)`, `--control-alt-fill`, `12 px` thumb (`inset-inline-start: 0.1875rem`).
  - Off hover: `14 px` thumb; active: `17 × 14 px` pill thumb.
  - Checked: `--accent-fill-default` fill, transparent border, `--text-on-accent` thumb (`12 px` → `14 px` hover → `17 × 14 px` active).
  - Forced colors: `forced-color-adjust: none`; off uses `Canvas` / `ButtonText` border & thumb; checked uses `Highlight` fill & `HighlightText` thumb.

### 5.5 Button, Accent Button & ComboBox
- **Buttons:** `min-block-size: 2rem` (`32 px`), `padding-inline: 0.75rem`, `border-radius: 0.25rem` (`4 px`), **`font-weight: 400`** (`Body`), `white-space: nowrap`.
  - Standard: `--control-fill-default` + `--stroke-control` + directional `--stroke-control-elevation` (`border-block-end-color` in light, `border-block-start-color` in dark).
  - Accent (`data-variant="accent"`): `--accent-fill-default` + `--text-on-accent`. In `forced-colors: active`, set `forced-color-adjust: none; background-color: Highlight; color: HighlightText; border: 1px solid Highlight;` so Windows/Chromium text backplates never obscure the label.
  - Subtle (`data-variant="subtle"`): transparent background, `--accent-text` foreground, `--control-subtle-hover` on hover.
- **ComboBox (`<select>`):** `min-block-size: 2rem` (`32 px`), `4 px` radius, directional elevation border, `appearance: base-select` with `::picker(select)` (`8 px` radius, `--surface-dialog`, `1px solid var(--stroke-card)`) and a `12 px` Fluent SVG chevron indicator (fallback gracefully if a non-Chromium viewer ignores `base-select`).

### 5.6 Plain Radio Rows & Checkboxes (Never Tiles)
- **RadioButtons:** Plain vertical rows (`min-block-size: 2.25rem` / `36 px`, `padding-block: 0.375rem`), **never** bordered tile boxes (`DESIGN-PRINCIPLES.md`). Each row has a `1.25rem` (`20 px`) circular radio control (`2px` border, `10 px` inner accent dot when checked), `Body` label, optional muted `"Recommended"` text (`--accent-text` or `--text-secondary`, never a pill), `Caption` one-line description, and when disabled, a single-line plain-words reason linked via `aria-describedby`.
- **CheckBoxes:** `1.25rem × 1.25rem` (`20 × 20 px`), `4 px` radius (`ControlCornerRadius`), crisp SVG checkmark when checked, inline `Body` label — never blue chip boxes or bordered `<fieldset>` strikethroughs.

### 5.7 InfoBar
- **Anatomy:** `min-block-size: 3rem` (`48 px`), `padding: 0.75rem 1rem`, `border-radius: 0.25rem` (`4 px`), `1px solid var(--stroke-card)`, semantic background (`--status-*-bg`), `1rem` (`16 px`) semantic icon (`--status-*-fg`), `Body Strong` title + **`Body` `--text-primary`** message text, optional right action button (`white-space: nowrap`), and optional `×` dismiss button on non-blocking notices.
- **When allowed:** Only for messages that genuinely require user attention or action (simulated-data notice, unknown monitor prompt, webcam/keyboard conflict, unmanaged-monitor coexistence prompt, forced-Drowsy stream throttling warning, Modern Standby limitation). Never used as decorative headers.

### 5.8 ContentDialog (`<dialog>`)
- **Geometry:** `max-inline-size: 34.25rem` (`548 px`) for standard confirmations/wizards and `48rem` (`768 px`) for the comparison table; `border-radius: 0.5rem` (`8 px`); `--surface-dialog`; `1px solid var(--stroke-card)`.
- **Scrolling & actions:** Header holds `Subtitle` (`20 px` Semibold) title only (**no duplicate close button** in the header when the footer already has Close/Cancel). Body is the **single scroll region** (`max-block-size: min(65dvh, 36rem)`). Footer holds 1–2 action buttons (`flex-wrap: wrap`, right-aligned, accent button first in WinUI primary slot or right-most per standard layout — keep primary action visibly accent).
- **Responsive comparison dialog:** Displays a clean table at `>= 760 px` (`thead th` shaded only; `tbody th` plain row labels) and switches to **one stacked card per mode** below `760 px` so there is never horizontal scrolling inside a modal.

### 5.9 Hamburger Navigation (`< 760 px`)
- **Trigger:** `2.5rem × 2.5rem` (`40 × 40 px`) subtle button (`aria-expanded`, `aria-controls`) in a compact top header bar below `760 px`.
- **Drawer:** `17.5rem` (`280 px`) vertical overlay panel anchored to `inset-inline-start`, over a translucent scrim; contains the identical vertical navigation items with `3 × 16 px` left accent pills. Closes on item selection, `Escape`, or scrim click, and returns focus cleanly.

---

## 6. Content and Accessibility Rules

### Content Rules
1. **Plain words first:** Titles, descriptions, mode choices, and event log lines describe *user-visible outcomes* ("Turn monitor completely off", "Keep screen faintly lit so USB devices stay powered"), never raw hardware or OS internals.
2. **Technical details isolated:** VCP codes (`0xD6 = 5`, `0x10 = 0`), protocol/API names (`DDC/CI`, `HPD`, `DPMS`, `SetDisplayConfig`, `PowerCreateRequest`, `powercfg /requests`), instance IDs, and diagnostic logs live strictly inside a collapsed **"Technical details"** section or the diagnostic log viewer — never in primary labels, buttons, or events.
3. **Zero repo references in UI:** Never display GitHub issue numbers (`#52`, `#80`), ADR numbers (`ADR 0004`), or design principle numbers (`Principle 9`) in user-facing strings.
4. **Badge restraint:** Avoid coloured pills. Convey states in clean plain text or metadata; use a short muted label (`Recommended` / `Forced`) only where needed for disambiguation.
5. **French typography:** Always insert a non-breaking space (`\u00A0`) before `:`, `;`, `?`, `!` and before units (`10\u00A0min`, `1\u00A0s`, `25\u00A0%`). Format all numbers and schedule times via `Intl.NumberFormat` / `Intl.DateTimeFormat`.
6. **Message keys only:** Store only message keys and untranslated code parameters in state (`{ key, params }`); resolve `t(...)` exclusively at render time so switching FR ↔ EN updates 100% of visible notices and events immediately.

### Accessibility Rules
1. **Visible skip link:** `.pt-skip-link` stays visually hidden at rest and becomes a high-contrast floating button at `inset-block-start: 0.5rem; inset-inline-start: 0.5rem` on `:focus-visible`.
2. **Focus preservation:** Never drop focus to `<body>` during navigation, button clicks, toggles, slider drags, wizard step changes, or modal close. Keep persistent shell elements (`<nav>`, header) mounted in-place; pass explicit focus targets (with fallback when an action deletes its own button) on page re-renders.
3. **Stable accessible names:** Every `role="switch"` is named by its card title via `aria-labelledby`. Repeated row actions ("Turn on now", "Run guided test", "Release") include context in `aria-label` (e.g., `"Release Sunshine lease"`).
4. **Preserved disclosure state:** Track `<details>` open/closed state by stable ID in JS state and synchronize via `toggle` events so unrelated updates never collapse open panels.
5. **Sliders:** Every `<input type="range">` sets `aria-valuetext` with localized units (e.g., `"120 seconds"`, `"0.50 busy cores"`).
6. **Clean accessibility tree:** Never inject decorative Unicode glyphs (`▾`, `▸`) via CSS `content`; use inline `aria-hidden="true"` SVGs.
7. **Forced colors:** Every custom-painted component (`accent` button, `ToggleSwitch`, selected nav item, selected mockup bar button, radio, checkbox, slider, `InfoBar`) defines explicit system-colour pairs (`Canvas`, `CanvasText`, `Highlight`, `HighlightText`, `ButtonFace`, `ButtonText`, `GrayText`) with `1px` visible borders and `forced-color-adjust: none` where custom fills would otherwise be stripped or occluded by backplates.

---

## 7. Open Questions for the Owner

1. **Card corner radius (`4 px` vs `6 px`):** WinUI 3 `ControlCornerRadius` is `4 px` (matching `WinUI-Gallery` `SettingsCard` defaults), while some Windows 11 24H2 Settings cards appear slightly rounder (`6–8 px`). Confirm `4 px` vs `6 px` during the native Windows 11 Settings side-by-side check.
2. **Guided test persistence model:** When a user completes the guided test on a monitor and clicks **Save measurements only** (keeping `Do nothing`), should the monitor card stay collapsed with a subtle `"Tested — ready to configure"` caption, or stay expanded until a mode is picked?
3. **Webcam conflict strictness (#80):** Confirm whether declaring a Windows Hello webcam on a monitor's hub should **hard-disable** hub-cutting modes (implemented in pass 2 per #80) or allow an explicit override for users who accept typing a PIN instead of face sign-in.
4. **Keyboard/mouse secondary input declaration:** In the real core, PowerTamer may detect other connected HID keyboards/mice automatically. In Settings, should the `"Another keyboard or mouse is connected elsewhere"` option remain an editable confirmation checkbox or a read-only detected status?
5. **Modern Standby battery note wording:** Verify the exact Windows 11 / WinUI wording once #12 tests Modern Standby behaviour on hardware so the honesty `InfoBar` reflects verified behaviour rather than an unverified minute count.
