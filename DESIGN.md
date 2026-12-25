---
version: alpha
name: PowerTamer Settings
description: >-
  Fluent 2 visual language and design tokens for the PowerTamer Windows 11
  main application window (powertamer-ui), aligned with WinUI 3 and, for preference pages, Windows 11 Settings.
colors:
  primary: "#005FB8"
  primary-hover: "#186EBE"
  on-primary: "#FFFFFF"
  accent-text: "#003E92"
  surface-base: "#F3F3F3"
  surface-card: "#FBFBFB"
  surface-card-secondary: "#F5F5F5"
  surface-dialog: "#FFFFFF"
  surface-picker-solid: "#F9F9F9"
  control-fill-default: "#FBFBFB"
  control-fill-hover: "#F6F6F6"
  control-fill-active: "#F5F5F5"
  control-alt-fill: "#EDEDED"
  control-subtle-hover: "#EAEAEA"
  control-subtle-active: "#EDEDED"
  text-primary: "#1B1B1B"
  text-secondary: "#5F5F5F"
  status-caution-fg: "#9D5D00"
  status-caution-bg: "#FFF4CE"
  status-critical-fg: "#C42B1C"
  status-critical-bg: "#FDE7E9"
  status-success-fg: "#0F7B0F"
  status-success-bg: "#DFF6DD"
  status-info-fg: "#0078D4"
  status-info-bg: "#F5F5F5"
typography:
  caption:
    fontFamily: "Segoe UI Variable Text"
    fontSize: 0.75rem
    fontWeight: 400
    lineHeight: 1.333
  body:
    fontFamily: "Segoe UI Variable Text"
    fontSize: 0.875rem
    fontWeight: 400
    lineHeight: 1.429
  body-strong:
    fontFamily: "Segoe UI Variable Text"
    fontSize: 0.875rem
    fontWeight: 600
    lineHeight: 1.429
  subtitle:
    fontFamily: "Segoe UI Variable Display"
    fontSize: 1.25rem
    fontWeight: 600
    lineHeight: 1.4
  title:
    fontFamily: "Segoe UI Variable Display"
    fontSize: 1.75rem
    fontWeight: 600
    lineHeight: 1.286
rounded:
  none: 0px
  control: 0.25rem
  overlay: 0.5rem
  full: 9999px
spacing:
  space-1: 0.25rem
  space-2: 0.5rem
  space-3: 0.75rem
  space-4: 1rem
  space-5: 1.25rem
  space-6: 1.5rem
  space-9: 2.25rem
  space-10: 2.5rem
  nav-width: 17.5rem
  content-max: 73.25rem
components:
  page-canvas:
    backgroundColor: "{colors.surface-base}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    padding: "{spacing.space-9}"
  settings-card:
    backgroundColor: "{colors.surface-card}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-4}"
    height: 4.25rem
  settings-card-description:
    backgroundColor: "{colors.surface-card}"
    textColor: "{colors.text-secondary}"
    typography: "{typography.caption}"
  settings-expander-body:
    backgroundColor: "{colors.surface-card}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    padding: "{spacing.space-4}"
  nav-item:
    backgroundColor: "{colors.surface-base}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-3}"
    height: 2.25rem
  nav-item-selected:
    backgroundColor: "{colors.control-subtle-hover}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
  nav-item-active:
    backgroundColor: "{colors.control-subtle-active}"
    textColor: "{colors.text-primary}"
  nav-indicator:
    backgroundColor: "{colors.primary}"
    rounded: "{rounded.full}"
    width: 0.1875rem
    height: 1rem
  toggle-switch:
    backgroundColor: "{colors.control-alt-fill}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.full}"
    width: 2.5rem
    height: 1.25rem
  toggle-switch-checked:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.full}"
  button-standard:
    backgroundColor: "{colors.control-fill-default}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: 0.6875rem
    height: 2rem
  button-standard-hover:
    backgroundColor: "{colors.control-fill-hover}"
    textColor: "{colors.text-primary}"
  button-standard-active:
    backgroundColor: "{colors.control-fill-active}"
    textColor: "{colors.text-primary}"
  button-accent:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: 0.6875rem
    height: 2rem
  button-accent-hover:
    backgroundColor: "{colors.primary-hover}"
    textColor: "{colors.on-primary}"
  button-subtle:
    backgroundColor: "{colors.surface-base}"
    textColor: "{colors.accent-text}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: 0.6875rem
    height: 2rem
  button-subtle-hover:
    backgroundColor: "{colors.control-subtle-hover}"
    textColor: "{colors.accent-text}"
  combobox:
    backgroundColor: "{colors.control-fill-default}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-3}" # Inline-start from ComboBoxPadding
    height: 2rem
  combobox-picker:
    backgroundColor: "{colors.surface-picker-solid}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.overlay}"
    padding: 0px
  radio-row:
    backgroundColor: "{colors.surface-card}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    height: 2.25rem
  checkbox:
    backgroundColor: "{colors.surface-card}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    size: 1.25rem
  infobar-caution:
    backgroundColor: "{colors.status-caution-bg}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-4}"
    height: 3rem
  infobar-caution-icon:
    backgroundColor: "{colors.status-caution-bg}"
    textColor: "{colors.status-caution-fg}"
    size: 1rem
  infobar-critical:
    backgroundColor: "{colors.status-critical-bg}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-4}"
    height: 3rem
  infobar-critical-icon:
    backgroundColor: "{colors.status-critical-bg}"
    textColor: "{colors.status-critical-fg}"
    size: 1rem
  infobar-success:
    backgroundColor: "{colors.status-success-bg}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-4}"
    height: 3rem
  infobar-success-icon:
    backgroundColor: "{colors.status-success-bg}"
    textColor: "{colors.status-success-fg}"
    size: 1rem
  infobar-info:
    backgroundColor: "{colors.status-info-bg}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.space-4}"
    height: 3rem
  infobar-info-icon:
    backgroundColor: "{colors.status-info-bg}"
    textColor: "{colors.status-info-fg}"
    size: 1rem
  content-dialog:
    backgroundColor: "{colors.surface-dialog}"
    textColor: "{colors.text-primary}"
    typography: "{typography.body}"
    rounded: "{rounded.overlay}"
    padding: "{spacing.space-6}"
    width: 34.25rem
  table-header:
    backgroundColor: "{colors.surface-card-secondary}"
    textColor: "{colors.text-primary}"
    typography: "{typography.caption}"
---

# PowerTamer Main Application Window

## Overview

PowerTamer is a serious Windows 11 system utility. Its main application window (`powertamer-ui`, [ADR 0023](docs/adr/0023-main-application-interface.md)) follows Fluent 2 as implemented in WinUI 3, using Windows 11 Settings (`ms-settings:`) as the pattern for preference pages, while keeping PowerTamer's own identity.

- **Stance:** Calm, neutral, and legible in both light and dark themes. Never a gamer PC tuner: no neon glow, no RGB gradients, no decorative automotive-style instrumentation, no aggressive angles, no "boost" language, and never dark-only. Purpose-built gauges that communicate meaningful measurements are permitted. Deviate from a Windows convention only deliberately and with a reason.
- **Native integration:** The window runs in Tauri 2 on evergreen WebView2 (Windows 11 only) with a native title bar (`decorations: true`, preserving Windows 11 Snap Layouts), a Mica backdrop, Segoe UI Variable, the live Windows accent ramp, and high-contrast support. See [ADR 0001](docs/adr/0001-ui-stack.md).
- **Visual and behavioural reference:** Compare conventional controls in light, dark, and high contrast against applicable patterns in Microsoft's [WinUI 3 Gallery](https://github.com/microsoft/WinUI-Gallery/tree/6da9e3ab57e4bdfd00082d47b151ac96b5d7ce9a) at commit `6da9e3a` and the Windows 11 Settings app. For original domain-specific components, use the same visual language and interaction principles without requiring a matching Gallery example. Use the Gallery as a reference, not code to copy: components stay plain HTML and modern CSS.
- **Relationship to `tokens.css`:** `src/styles/tokens.css` is the executable source of CSS values ([ADR 0002](docs/adr/0002-css-architecture.md)). The YAML front matter stores light-theme sRGB baselines, the type ramp, radii, spacing, and component dimensions. The tables below also document the dark theme, translucent fills, runtime accent, and forced colors. `pnpm --dir apps/ui run check:tokens` checks documented token names, duplicate declarations within a CSS scope, and directly comparable literals.

### Design from first principles

**Fluent is the design language, not the boundary of the component vocabulary.**
PowerTamer is a system utility with several distinct kinds of workspace, not a reproduction
of Windows Settings. Agents are expected to exercise creative design judgment, including
imagining a module from a blank canvas. The best solution can use existing components,
new components, or a combination of both.

**Why this matters (2026-12-14, #276).** The owner found that WinUI-compliant controls
formed a generic settings page rather than a cooling workspace. Expressive fan, curve and
sensor objects, compact previews and visible relationships showed why domain-specific design
matters. Design for the task without copying another application's appearance or layout.
Preserve this rationale when condensing the guidance.

- **Conventional interactions:** Use the familiar WinUI anatomy, states and behavior of
  buttons, toggles, menus, fields and ordinary expanders. Reuse a suitable in-house
  implementation rather than inventing an alternative for a solved problem.
- **Original components:** Design the representation around the actual domain object,
  such as a fan, temperature curve, sensor expression, processor topology or ownership
  relationship. Choose an appropriate visual metaphor, layout, interaction, and
  information density. Data-driven geometry, graphs, gauges for meaningful measurements,
  compact previews, connected objects and focused editing surfaces are valid design
  tools when useful. Avoid decorative instrumentation and gamer-tuner aesthetics.
- **Original compositions:** Consider the workspace as a whole: what the user needs to
  see together, compare, navigate, change and understand. A grid, overview/detail layout,
  inline editor or other original composition can be more effective than stacked
  SettingsCards. Neither cards nor tabs nor any particular diagram are mandatory.
  Use existing modules when they are the best fit, not simply because they exist.
- **Coherent constraints:** Keep the shared visual language, semantic colors, type ramp,
  spacing, surfaces, focus, motion, localization and accessible interaction principles.
  Use the token and CSS architecture under ADR 0002; do not invent undocumented WinUI
  values or treat creativity as permission to bypass an ADR, safety guard or settled
  owner decision. A novel interaction must have meaningful keyboard and accessible
  equivalents and remain usable in light, dark and contrast themes.
- **Explore and evaluate:** Consider alternative compositions when useful, using the
  actual shared renderer and RenderRail where appropriate. Assess hierarchy, clarity,
  density, legibility, discoverability, functional expressiveness, coherent interaction
  and aesthetics in context. A set of individually compliant controls can still form
  a poor design. Grow the component library from successful designs and promote
  genuinely reusable parts using the existing component conventions. No arbitrary
  novelty requirement, mandatory alternative count or additional approval gate.

### Decide what the user should control

Start with what someone is trying to accomplish. Sketch the shortest understandable
path, including what they need to see together and what must stay in place while they
compare items. Then map that path to the available data and actions. A useful page may
show a relationship, an answer or a single action where the engine exposes many fields.

- **Choose what to leave out.** If removing a setting leaves the task intact, omit it
  from the main flow. Use a safe automatic result when the user has no meaningful
  decision. Keep uncommon, consequential choices discoverable where they matter.
  Never infer consent or conceal required warnings, unavailable capabilities or recovery.
- **Write for the moment of choice.** Use words people would use to describe the result.
  Make clear whether an action changes a drawing, a saved preference, Windows or a
  device. Let users compare alternatives before committing when the difference is
  hard to predict. Keep specialist terms when the audience needs them for the task.
- **Review from the screen.** Before consulting the implementation, say what each
  prominent choice appears to do. Exercise it and compare the result with that prediction.
  Check whether the same goal would be clearer with fewer controls, different grouping
  or direct interaction. Explain mismatches in terms of the task and the cost to the user.
  When rendering is unavailable, mark predictions as inferred and follow the visual
  evidence rules.

**Example — comparing monitors.** Someone comparing two displays of equal diagonal but
different resolutions needs to understand why they look different in Windows. Offer a
choice between physical dimensions and desktop pixels with an explanation of the drawing.
A placement calculation that produces the same picture for every option gives that
person nothing to decide. Keep the selected monitor and open details stable while
they compare. Make actual changes to Windows unmistakable and subject to their own guards.

## Colors

The palette is mostly neutral. Color is reserved for the active Windows accent on primary actions, checked toggles, and the navigation selection pill, plus compact semantic icons and tinted surfaces in `InfoBar` notices. Coloured badges are avoided.

### Runtime Accent and Theme Pairing

- **Dual-theme tokens:** Every semantic token in `tokens.css` pairs light and dark values using CSS `light-dark(light, dark)`. The General `theme` setting (Auto, Light, Dark) forces `color-scheme` on `:root` through `data-theme`, and the native window theme with it; Auto follows Windows.
- **Runtime system accent:** Rust reads the current Windows ramp through WinRT `UISettings`. The page sets `--win-accent`, `--win-accent-light-1`, `--win-accent-light-2`, `--win-accent-light-3`, `--win-accent-dark-1`, and `--win-accent-dark-2` on `:root`. The pinned XAML identifies the Windows resource keys. The hex literals in CSS are the default Windows blue fallbacks carried forward from the UI stack prototype. With those fallbacks, `--accent-fill-default` uses `var(--win-accent-dark-1)` (`#005FB8`) in light mode and `var(--win-accent-light-2)` (`#60CDFF`) in dark mode.
- **Derived accent states ([ADR 0002](docs/adr/0002-css-architecture.md)):** Hover and pressed accent fills always derive via WinUI 3's exact `color-mix(in srgb, var(--accent-fill-default) 90%, transparent)` (`--accent-fill-hover`, `AccentFillColorSecondaryBrush` `Opacity="0.9"`) and `color-mix(in srgb, var(--accent-fill-default) 80%, transparent)` (`--accent-fill-active`, `AccentFillColorTertiaryBrush` `Opacity="0.8"`); never mix with `#000000` and never use `color-mix(in oklch, …)`. Resting (`#005FB8`, `6.50:1`), hover (`#186EBE`, `5.30:1`), and High Contrast (`forced-colors: active`) all exceed WCAG AA `4.5:1`. In light mode, WinUI 3's transient mouse-down `:active` fill composites to `#317DC4` (`4.32:1` over `#F3F3F3`) / `#327EC5` (`4.26:1` over `#FBFBFB`) against `#FFFFFF` (and `#52A9D3`, `8.04:1` vs `#000000` in dark mode). Rather than altering Windows 11's pressed appearance, PowerTamer preserves WinUI 3's exact `80%` active fill and excludes the transient `:active` accent state from static YAML component contrast checks. Both `#30` and `#51` must still validate resting/hover runtime Windows accent ramps and card-composited contrast.
- **Signal foreground rule:** `--status-*-fg` tokens are for icons and compact status glyphs only, never multi-line paragraphs. `InfoBar` body text always uses `--text-primary`.
- **Front-matter sRGB baseline and compositing surface:** Where WinUI 3 uses translucent overlays (`rgb(... / alpha)`) or `color-mix(..., transparent)`, the YAML front matter records the sRGB hex rounded half-up (`Math.round(fg * alpha + bg * (1 - alpha))`) so automated WCAG contrast checks evaluate the rendered appearance:
  - **Composited over `#F3F3F3` (`surface-base` light) / `#202020` (dark):** `surface-card`, `surface-card-secondary`, `control-fill-default`, `control-fill-hover`, `control-fill-active`, `control-alt-fill`, `control-subtle-hover`, `control-subtle-active`, `primary-hover`, `status-info-bg`.
  - **Composited over `#FBFBFB` (`surface-card` light) / `#2B2B2B` (dark):** `text-primary`, `text-secondary`.
  - **Subtle-button / nav-item YAML contrast fixture:** In CSS (`tokens.css` and component styles), resting `button-subtle` and `nav-item` backgrounds are `transparent`. Because `@google/design.md` lint checks `contrast-ratio` literally against a component's declared `backgroundColor` (warning on `transparent`), the YAML front matter sets `backgroundColor: "{colors.surface-base}"` (`#F3F3F3`) as a contrast-test fixture; `tokens.css` remains the executable source of truth.

### YAML-to-CSS Key Mapping

This table maps `@google/design.md` front-matter keys to CSS custom properties in `src/styles/tokens.css`. The sync check compares opaque light colors, spacing, radii, font sizes, component dimensions and motion literals where both files specify the same value. Composited baselines, the conditional window fill, runtime accents and CSS aliases receive name coverage. Validate dark and forced colors, actual accent updates and rendered contrast in WebView2 (`#30` / `#51`).

| YAML Key | ADR 0002 CSS Custom Property | Light Baseline / Reference Surface |
|---|---|---|
| `colors.primary` | `--accent-fill-default` | `#005FB8` (`var(--win-accent-dark-1)` fallback) |
| `colors.primary-hover` | `--accent-fill-hover` | `#186EBE` (`90%` `#005FB8` over `#F3F3F3`; `#196FBF` over `#FBFBFB`) |
| `colors.on-primary` | `--text-on-accent-primary` | `#FFFFFF` (opaque) |
| `colors.accent-text` | `--accent-text` | `#003E92` (`var(--win-accent-dark-2)` fallback) |
| `colors.surface-base` | `--surface-window` | `#F3F3F3` (`:root[data-backdrop="solid"]` fallback; `transparent` on Mica) |
| `colors.surface-card` | `--surface-card` | `#FBFBFB` (over `#F3F3F3`) |
| `colors.surface-card-secondary` | `--surface-card-secondary` | `#F5F5F5` (over `#F3F3F3`) |
| `colors.surface-dialog` | `--surface-dialog` | `#FFFFFF` (opaque) |
| `colors.surface-picker-solid` | `--surface-picker-solid` | `#F9F9F9` (acrylic fallback) |
| `colors.control-fill-default` | `--control-fill-default` | `#FBFBFB` (over `#F3F3F3`) |
| `colors.control-fill-hover` | `--control-fill-hover` | `#F6F6F6` (over `#F3F3F3`) |
| `colors.control-fill-active` | `--control-fill-active` | `#F5F5F5` (over `#F3F3F3`) |
| `colors.control-alt-fill` | `--control-alt-fill` | `#EDEDED` (over `#F3F3F3`) |
| `colors.control-subtle-hover` | `--control-subtle-hover` | `#EAEAEA` (over `#F3F3F3`) |
| `colors.control-subtle-active` | `--control-subtle-active` | `#EDEDED` (over `#F3F3F3`) |
| `colors.text-primary` | `--text-primary` | `#1B1B1B` (over `#FBFBFB`) |
| `colors.text-secondary` | `--text-secondary` | `#5F5F5F` (over `#FBFBFB`) |
| `colors.status-caution-fg` / `-bg` | `--status-caution-fg` / `--status-caution-bg` | `#9D5D00` / `#FFF4CE` (opaque) |
| `colors.status-critical-fg` / `-bg` | `--status-critical-fg` / `--status-critical-bg` | `#C42B1C` / `#FDE7E9` (opaque) |
| `colors.status-success-fg` / `-bg` | `--status-success-fg` / `--status-success-bg` | `#0F7B0F` / `#DFF6DD` (opaque) |
| `colors.status-info-fg` / `-bg` | `--status-info-fg` / `--status-info-bg` | `#0078D4` (`var(--win-accent)` fallback) / `#F5F5F5` (over `#F3F3F3`) |
| `typography.<role>` | `--font-text` / `--font-display`, `--text-size-<role>`, `--weight-regular` / `--weight-semibold`, `--leading-<role>` | Exact ramp match (`caption`, `body`, `body-strong`, `subtitle`, `title`) |
| `rounded.<level>` | `--radius-<level>` | Exact match (`none`, `control`, `overlay`, `full`) |
| `spacing.space-1..10`, `nav-width`, `content-max` | `--space-1..10`, `--nav-width`, `--content-max` | Exact `rem` match |

### Surfaces, Fills and Strokes

Values below are verified against our pinned local WinUI 3 XAML subset in `docs/references/winui3/` (`microsoft-ui-xaml` `1ebb3b1b`, `Common_themeresources_any.xaml`, `ContentDialog_themeresources.xaml`, and `CommunityToolkit/Windows` `a43f66a8`).

| CSS Token | WinUI 3 Resource | Light | Dark | Forced Colors (`active`) | Usage |
|---|---|---|---|---|---|
| `--surface-window` | `SolidBackgroundFillColorBase` | `transparent` (`#F3F3F3` when `[data-backdrop="solid"]`) | `transparent` (`#202020` when `[data-backdrop="solid"]`) | `Canvas` | Window backdrop and `:root[data-backdrop="solid"]` fallback |
| `--surface-card` | `CardBackgroundFillColorDefault` | `rgb(255 255 255 / 0.702)` *(sRGB `#FBFBFB` over `#F3F3F3`)* | `rgb(255 255 255 / 0.051)` *(sRGB `#2B2B2B` over `#202020`)* | `Canvas` | `SettingsCard`, `SettingsExpander` header and nested `SettingsExpander` item rows (`DefaultSettingsExpanderItemStyle`) |
| `--surface-card-secondary` | `CardBackgroundFillColorSecondary` | `rgb(246 246 246 / 0.502)` *(sRGB `#F5F5F5` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0314)` *(sRGB `#272727` over `#202020`)* | `Canvas` | `SettingsExpander` and raw `Expander` content areas, comparison table headers (`thead th`), inset log/detail blocks |
| `--surface-dialog` | `ContentDialogTopOverlay` (`LayerFillColorAlt`) over `ContentDialogBackground` | `#FFFFFF` | `#2B2B2B` (white at `13/255` over `#202020`) | `Canvas` | Opaque `ContentDialog` body |
| `--surface-dialog-footer` | `ContentDialogBackground` (`SolidBackgroundFillColorBase`) | `#F3F3F3` | `#202020` | `Canvas` | `ContentDialog` command footer |
| `--surface-picker` | `ComboBoxDropDownBackground` → `AcrylicInAppFillColorDefaultBrush` | `rgb(252 252 252 / 85%)` | `rgb(44 44 44 / 96.6%)` | `Canvas` | `::picker(select)` acrylic tint |
| `--surface-picker-solid` | `AcrylicInAppFillColorDefaultBrush` (`FallbackColor`) | `#F9F9F9` | `#2C2C2C` | `Canvas` | Solid `::picker(select)` fallback |
| `--stroke-card` | `CardStrokeColorDefault` | `rgb(0 0 0 / 0.0588)` | `rgb(0 0 0 / 0.098)` | `CanvasText` | `1px` card perimeter border and single `1px` top border on `SettingsExpander` item rows (`SettingsExpanderItemBorderThickness`: `0,1,0,0`) |
| `--stroke-flyout` | `SurfaceStrokeColorFlyout` | `#0000000F` | `#00000033` | `CanvasText` | `ComboBox` picker and `MenuFlyout` perimeter |
| `--shadow-flyout` | ThemeShadow CSS approximation using [Fluent 2 elevation](https://fluent2.microsoft.design/elevation) at depth 16 and [neutral key opacity](https://fluent2.microsoft.design/color-tokens#neutral-shadow) | `0 0.5rem 1rem rgb(0 0 0 / 14%)` | `0 0.5rem 1rem rgb(0 0 0 / 28%)` | `none` | `ComboBox` picker elevation |
| `--stroke-divider` | `DividerStrokeColorDefault` | `rgb(0 0 0 / 0.0588)` | `rgb(255 255 255 / 0.0824)` | `CanvasText` | `1px` horizontal divider inside blocks (slider rows, tables, inset detail lists) |
| `--control-fill-default` | `ControlFillColorDefault` | `rgb(255 255 255 / 0.702)` *(sRGB `#FBFBFB` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0588)` *(sRGB `#2E2E2E` over `#202020`)* | `ButtonFace` | Standard button and `ComboBox` rest fill |
| `--control-fill-hover` | `ControlFillColorSecondary` | `rgb(249 249 249 / 0.502)` *(sRGB `#F6F6F6` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0824)` *(sRGB `#323232` over `#202020`)* | `ButtonFace` | Standard button and `ComboBox` hover fill |
| `--control-fill-active` | `ControlFillColorTertiary` | `rgb(249 249 249 / 0.302)` *(sRGB `#F5F5F5` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0314)` *(sRGB `#272727` over `#202020`)* | `ButtonFace` | Standard button and `ComboBox` pressed fill |
| `--control-fill-disabled` | `ControlFillColorDisabled` | `rgb(249 249 249 / 0.302)` | `rgb(255 255 255 / 0.0431)` | `ButtonFace` | Disabled button and `ComboBox` fill |
| `--control-fill-input-active` | `ControlFillColorInputActive` | `#FFFFFF` | `#1E1E1EB3` | `Field` | Focused `NumberBox` input fill |
| `--control-solid-fill` | `ControlSolidFillColorDefault` | `#FFFFFF` | `#454545` | `ButtonFace` | `Slider` outer thumb fill |
| `--control-alt-fill` / `-hover` / `-active` | `ControlAltFillColorSecondary` / `Tertiary` / `Quarternary` | `rgb(0 0 0 / 0.0235)` / `0.0588` / `0.0941` *(rest sRGB `#EDEDED` over `#F3F3F3`)* | `rgb(0 0 0 / 0.098)` / `rgb(255 255 255 / 0.0431)` / `0.0706` *(rest sRGB `#1D1D1D` over `#202020`)* | `ButtonFace` | Off/unchecked toggle track, checkbox, and radio rest/hover/pressed fill |
| `--control-subtle-hover` | `SubtleFillColorSecondary` | `rgb(0 0 0 / 0.0353)` *(sRGB `#EAEAEA` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0588)` *(sRGB `#2E2E2E` over `#202020`)* | `ButtonFace` | Selected nav item, hovered subtle button, hovered row |
| `--control-subtle-active` | `SubtleFillColorTertiary` | `rgb(0 0 0 / 0.0235)` *(sRGB `#EDEDED` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0392)` *(sRGB `#292929` over `#202020`)* | `ButtonFace` | Pressed nav item and pressed subtle button |
| `--stroke-control` | `ControlStrokeColorDefault` | `rgb(0 0 0 / 0.0588)` | `rgb(255 255 255 / 0.0706)` | `ButtonText` | Control perimeter stroke |
| `--stroke-control-elevation` | `ControlElevationBorderBrush` | `rgb(0 0 0 / 0.1608)` *(33% stop to `0.0588`)* | `rgb(255 255 255 / 0.0941)` *(33% stop to `0.0706`)* | `ButtonText` | Bottom edge in light mode, top edge in dark mode |
| `--stroke-control-strong` | `ControlStrongStrokeColorDefault` | `rgb(0 0 0 / 0.4471)` | `rgb(255 255 255 / 0.5451)` | `ButtonText` | Off-state switch border, radio ring, slider track |

The picker tint approximates the pinned acrylic brush in sRGB. Light uses the brush's
`0.85` luminosity opacity with zero tint opacity. Dark combines the same tint color at
`0.96` luminosity opacity and `0.15` tint opacity (`0.96 + 0.04 × 0.15 = 0.966`).

### Text

| CSS Token | WinUI 3 Resource | Light | Dark | Forced Colors (`active`) | Usage |
|---|---|---|---|---|---|
| `--text-primary` | `TextFillColorPrimary` | `rgb(0 0 0 / 0.8941)` *(sRGB `#1B1B1B` over `#FBFBFB`)* | `#FFFFFF` | `CanvasText` | Page titles, card titles, `InfoBar` body text, nav labels |
| `--text-secondary` | `TextFillColorSecondary` | `rgb(0 0 0 / 0.6196)` *(sRGB `#5F5F5F` over `#FBFBFB`)* | `rgb(255 255 255 / 0.7725)` *(sRGB `#CFCFCF` over `#2B2B2B`)* | `CanvasText` | Card descriptions, metadata, non-critical captions |
| `--text-tertiary` | `TextFillColorTertiary` | `rgb(0 0 0 / 0.4471)` | `rgb(255 255 255 / 0.5294)` | `CanvasText` | Subtle helper annotations, timestamps |
| `--text-disabled` | `TextFillColorDisabled` | `rgb(0 0 0 / 0.3608)` | `rgb(255 255 255 / 0.3647)` | `GrayText` | Disabled controls and unavailable option labels |

### Accent, Signal Colors and Focus

| CSS Token | WinUI 3 Resource | Light | Dark | Forced Colors (`active`) | Usage |
|---|---|---|---|---|---|
| `--accent-fill-default` | `AccentFillColorDefault` | `#005FB8` *(runtime `--win-accent-dark-1` / `SystemAccentColorDark1`)* | `#60CDFF` *(runtime `--win-accent-light-2` / `SystemAccentColorLight2`)* | `Highlight` | Accent buttons, checked switches, nav selection pill |
| `--accent-fill-hover` | `AccentFillColorSecondary` | `color-mix(in srgb, var(--accent-fill-default) 90%, transparent)` *(sRGB `#186EBE` over `#F3F3F3`)* | `color-mix(in srgb, var(--accent-fill-default) 90%, transparent)` *(sRGB `#5ABCE9` over `#202020`)* | `Highlight` | Hover on accent controls |
| `--accent-fill-active` | `AccentFillColorTertiary` | `color-mix(in srgb, var(--accent-fill-default) 80%, transparent)` *(sRGB `#317DC4` over `#F3F3F3`, `#327EC5` over `#FBFBFB`)* | `color-mix(in srgb, var(--accent-fill-default) 80%, transparent)` *(sRGB `#52A9D3` over `#202020`, `#55ADD5` over `#2B2B2B`)* | `Highlight` | Pressed on accent controls (transient `:active`) |
| `--text-inverse` | `TextFillColorInverse` | `#FFFFFF` | `#000000E4` | `Canvas` | Symbol on the filled circle of an `InfoBar` severity icon |
| `--text-on-accent-primary` | `TextOnAccentFillColorPrimary` | `#FFFFFF` | `#000000` | `HighlightText` | Label on accent buttons, toggle thumb when checked |
| `--accent-text` | `AccentTextFillColorPrimaryBrush` | `#003E92` *(runtime `--win-accent-dark-2` / `SystemAccentColorDark2`)* | `#99EBFF` *(runtime `--win-accent-light-3` / `SystemAccentColorLight3`)* | `CanvasText` (`SystemColorWindowTextColor`) | Subtle text actions and hyperlink buttons |
| `--status-caution-fg` | `SystemFillColorCaution` | `#9D5D00` | `#FCE100` | `CanvasText` | Caution `InfoBar` icon |
| `--status-caution-bg` | `SystemFillColorCautionBackground` | `#FFF4CE` | `#433519` | `Canvas` | Caution `InfoBar` background |
| `--status-critical-fg` | `SystemFillColorCritical` | `#C42B1C` | `#FF99A4` | `CanvasText` | Critical `InfoBar` icon, single-line unavailable or error note |
| `--status-critical-bg` | `SystemFillColorCriticalBackground` | `#FDE7E9` | `#442726` | `Canvas` | Critical `InfoBar` background |
| `--status-success-fg` | `SystemFillColorSuccess` | `#0F7B0F` | `#6CCB5F` | `CanvasText` | Success `InfoBar` icon |
| `--status-success-bg` | `SystemFillColorSuccessBackground` | `#DFF6DD` | `#393D1B` | `Canvas` | Success `InfoBar` background |
| `--status-info-fg` | `SystemFillColorAttentionBrush` | `#0078D4` *(runtime `--win-accent` / `SystemAccentColor`)* | `#60CDFF` *(runtime `--win-accent-light-2` / `SystemAccentColorLight2`)* | `CanvasText` | Informational `InfoBar` icon |
| `--status-info-bg` | `SystemFillColorAttentionBackground` (`InfoBarInformationalSeverityBackgroundBrush`) | `rgb(246 246 246 / 0.502)` *(`#80F6F6F6`, sRGB `#F5F5F5` over `#F3F3F3`)* | `rgb(255 255 255 / 0.0314)` *(`#08FFFFFF`, sRGB `#272727` over `#202020`)* | `Canvas` | Informational `InfoBar` background |
| `--focus-outer` | `FocusStrokeColorOuter` | `rgb(0 0 0 / 0.8941)` *(`#E4000000`)* | `#FFFFFF` | `Highlight` | `:focus-visible` `2px solid` outline (`outline-offset: 1px`) |
| `--focus-inner` | `FocusStrokeColorInner` | `rgb(255 255 255 / 0.702)` *(`#B3FFFFFF`)* | `rgb(0 0 0 / 0.702)` *(`#B3000000`)* | `Canvas` | `:focus-visible` `1px` inner ring (`--shadow-focus-inner`), between the control and the outer outline |

### Forced Colors (High Contrast)

One `@media (forced-colors: active)` block in `tokens.css` remaps semantic tokens to CSS system colors (`Canvas`, `CanvasText`, `Highlight`, `HighlightText`, `ButtonFace`, `ButtonText`, `GrayText`). Every custom-painted component (`ToggleSwitch`, accent button, selected nav item, radio, checkbox, slider, `InfoBar`) sets explicit `1px` borders and uses `forced-color-adjust: none` where custom fills would otherwise be stripped or hidden behind text backplates. Verify `ToggleSwitch` and accent button rendering across all four Windows 11 contrast themes ([ADR 0002](docs/adr/0002-css-architecture.md)).

## Typography

Use **Segoe UI Variable** optical families. Never set `font-size` on `html` or `:root` ([ADR 0002](docs/adr/0002-css-architecture.md)). Express all font sizes in `rem` (`1rem = 16 px` at 100% scale) and all `line-height` values as unitless multipliers. Use `min-block-size` rather than a fixed `height` on every text container.

### Font Stacks

- **Text optical family** (`caption`, `body`, `body-strong`): `"Segoe UI Variable Text", "Segoe UI"`, the script font, `system-ui, sans-serif`
- **Display optical family** (`subtitle`, `title`): `"Segoe UI Variable Display", "Segoe UI Variable Text", "Segoe UI"`, the script font, `system-ui, sans-serif`
- **Script font** (`--font-script`): the Windows interface font of a script that Segoe UI does not have, chosen by the page's language: Microsoft YaHei UI (Simplified Chinese), Microsoft JhengHei UI (Traditional Chinese), Yu Gothic UI (Japanese), Malgun Gothic (Korean), Leelawadee UI (Thai, Lao, Khmer), Nirmala UI (Indic scripts). It comes after Segoe UI, so Latin names, numbers and units look the same in every language; punctuation that Segoe UI also has (“ ” … —) comes from it too. All ship with Windows 11. Where a font has no semibold, its bold is used.
- **Shell symbols** (`--font-symbol`): locally installed `"Segoe Fluent Icons", "Segoe MDL2 Assets"`. Both Windows fonts map the shell's glyphs at the same code points.

### Type Ramp

| Token | Role | Optical Family | Size | Weight | Line Height | Usage |
|---|---|---|---|---|---|---|
| `caption` | Caption | Text | `0.75rem` (`12 px`) | `400` | `1.333` (`16 px`) | `SettingsCard` descriptions, secondary metadata, unavailable reason lines, slider bounds |
| `body` | Body | Text | `0.875rem` (`14 px`) | `400` | `1.429` (`20 px`) | `SettingsCard` titles, navigation items (including selected), buttons, combo boxes, radio and checkbox labels, `InfoBar` body |
| `body-strong` | Body Strong | Text | `0.875rem` (`14 px`) | `600` | `1.429` (`20 px`) | Section headers above card groups, `InfoBar` titles |
| `subtitle` | Subtitle | Display | `1.25rem` (`20 px`) | `600` | `1.4` (`28 px`) | `ContentDialog` titles, Status summary card tier name |
| `title` | Title | Display | `1.75rem` (`28 px`) | `600` | `1.286` (`36 px`) | Page `<h1>` (always first at the top of the content column) |

### Typographic Rules

- **Hierarchy through tone, not weight bloat:** `SettingsCard` titles and selected navigation rows stay Regular (`400`). Secondary lines use `--text-secondary`, never a smaller size alone.
- **Tabular numerals:** Apply `.u-tabular` (`font-variant-numeric: tabular-nums`) to live telemetry numbers, counters, timestamps, and slider readouts so digits stay aligned during updates.
### Localization ([ADR 0003](docs/adr/0003-interface-language.md), [ADR 0043](docs/adr/0043-any-script-and-lagging-translations.md))

- **Catalogs and key parity:** English is the source language and French is the first translation, with message keys namespaced by section (`common.*`, `status.*`, `tiers.*`, `keepAwake.*`, `monitors.*`, `cpu.*`, `gpu.*`, `general.*`, `tray.*`). Plurals and select variants live inside a single key (never `_one` / `_other` suffixes). Both English and French catalogs are updated together in the same PR with matching key sets and identical placeholder names and types. Any other catalog may lack messages, which then show in English.
- **Scripts and directions:** Every script and direction is in scope. The interface mirrors as a whole in a right-to-left language, except drawings of physical space (the monitor layout), gauges, plotted axes, icons that do not show a direction, identifiers, paths and commands. A name from the system or the user keeps its own direction inside a sentence. No layout assumes the Latin alphabet or spaces between words.
- **User-facing scope:** Every visible or spoken string resolves from message keys at render time—text nodes, window title, page `<h1>` titles, `<figcaption>`, table headers, `.u-sr-only` text, TypeScript UI errors and chart labels, and accessibility attributes (`aria-label`, `aria-description`, `aria-valuetext`, `title`, `placeholder`, `alt`). System/user identifiers (EDID monitor models, process names, Windows power plan names) and developer logs stay untranslated.
- **Locale resolution and core ownership:** Resolution follows `user preference -> Windows language list, in order -> English` via BCP 47 matching that respects the script (`fr-CA -> fr -> en`; `zh-TW` never gets Simplified Chinese), falling back at runtime to English then the key itself. The core owns and persists the language preference; changing it on the General page updates `lang` and `dir` on `<html>` and re-renders the window immediately without restart, while the core rebuilds its tray menu and keep-awake reason.
- **Language-neutral core wire contract:** The core sends only language-neutral codes, identifiers, and numeric/unit values over IPC—never pre-formatted sentences—and the window maps codes to localized strings at render time.
- **Formatting and French typography:** Format numbers, units, durations, and dates via `Intl.NumberFormat` and `Intl.DateTimeFormat`. In French, always insert a non-breaking space (`\u00A0`) before `:`, `;`, `?`, `!`, and before units (`10\u00A0min`, `1\u00A0s`, `25\u00A0%`).

## Layout

The **shell breakpoint** switches between the two-column desktop layout and the single-column layout with an overlay navigation drawer. The menu and the page grow with the text, so the breakpoint does too: `47.5rem` of window, which is `760 px` with text at 100 %, `1140 px` at 150 % and `1520 px` at 200 %. It is a container query on the room that the shell has beside the scrollbar (usually `15 px`), so the page always keeps at least `29rem` beside an open menu. At exactly `760 px` and 100 %, the `280 px` sidebar remains open alongside a `480 px` content track (before padding). A width given in `px` next to a `rem` value is for text at 100 %. Use logical CSS properties (`inline-start`, `inline-end`, `block-start`, `block-end`, `min-block-size`, `max-inline-size`) everywhere.

### Comparing monitors

Keep the diagram and the selected monitor's summary together. Draw the monitors with the [monitor layout](#monitor-layout-pt-monitor-layout) in a single recessed canvas, as in Windows Settings > Display: generous room on every side, a stage whose height (`--monitors-diagram-block-size`, `clamp(8rem, 34cqi, 15rem)` of the canvas width) depends on the window, never on the chosen drawing, so that switching drawings never moves what follows. Panels narrower than `6rem` show their name in caption text so that model names stay whole, and the commands along the canvas's bottom edge. Identify stays visible there at the end. A collapsed "Customize diagram" disclosure at the start unfolds below the commands, inside the same frame, with the expander's motion, and offers physical dimensions or pixel resolution as two radio choices, each explained with a concrete example. Animate the change of drawing with the shared slow motion token unless reduced motion is requested. Offer a placement reference only when it affects the drawing. The selected monitor's summary adds "HDR" only while it is on. Its details list what is known about this monitor: a value Windows fills in by default is left out, and a better resolution or refresh rate is named beside the current one only when it is not in use. The Windows display settings shortcut sits outside the diagram. Preserve focus, scroll position during pointer selection and the selected monitor and expanded details across navigation within the window.

### Shell Geometry and Container Adaptation

- **Navigation pane (from the shell breakpoint):** The menu stays at the leading edge in a track that starts at `17.5rem` (`280 px`). Navigation rows start `0.25rem` (`4 px`) below the native title bar. They have `min-block-size: 2.25rem` (`36 px`, `NavigationViewItemOnLeftMinHeight`), `padding-inline: 0.75rem`, `0.25rem` (`4 px`) radius, and a `1rem` (`16 px`) gap between the `1rem` (`16 px`) Fluent icon and label, so labels start `44 px` from the row edge as in `NavigationView`. Group headings in the pane use `Body Strong` (`NavigationViewItemHeaderTextStyle`, `14 px` SemiBold) in `--text-secondary`.
- **Narrow navigation (under the shell breakpoint):** The persistent pane hides. The compact top bar contains a `2.5rem × 2.5rem` (`40 × 40 px`) subtle hamburger button. It opens a `17.5rem` (`280 px`) inline-start overlay drawer with a close-menu button at the top and the same vertical navigation rows and `3 × 16 px` accent pill below. Never replace the drawer with a horizontal tab strip.
- **Content column:** Fill the remaining track up to `73.25rem` (`1172 px` including padding). PowerTamer uses the upper end of the [Windows app settings guidance](docs/references/winui3/windows-design-docs/app-settings/guidelines-for-app-settings.md) as the usable width (`1100 px`) and adds both desktop insets (`2 × 36 px`). The guide gives an approximate range and leaves the padding convention open. Once the page reaches its limit, let the navigation track absorb up to two extra insets (`72 px`) while keeping menu items at their usual width. Center the page within the remaining track beyond that point. Reserve the document scrollbar across all routes so opening details or moving between pages keeps the content edges stable. Padding is `padding-inline: 2.25rem` (`36 px`) and `padding-block: 1.5rem 2.5rem` from the shell breakpoint, dropping to `padding-inline: 1rem` (`16 px`) under it.
- **Responsive component adaptation:** Card control slots and `.pt-infobar` actions wrap based on their content and available inline size. `.pt-expander` headers, `.pt-slider` rows, action button groups (`.u-cluster`), and comparison tables use `@container` inline-size queries for layout changes. Check layouts at `760 px` (where the sidebar leaves a `480 px` track), `501 px`, and narrower split panes.
- **Page header:** The `<h1>` (`Title`) always comes first at the top of the content column (`tabindex="-1"` so drawer navigation can focus it). Do not place a descriptive subtitle paragraph under `<h1>`. Place essential page-level actions inline with or directly below `<h1>`, and essential warnings in an `InfoBar` below `<h1>`.

### Page Organization

The following rules were developed for preference and status pages: Status, "what is PowerTamer doing now, and why?"; Tiers, "when does it act, and how hard?"; Keep awake, "will my PC stay awake?"; General, "how does PowerTamer itself behave?". App-level settings come last in navigation. Use these patterns where appropriate, not as a universal workspace template. For specialized monitoring, editing and control modules, the one-control card anatomy, card counts, grouping/order, control-slot alignment and preference-specific reset layout are scoped to ordinary settings groups, not the module's overall composition. The underlying goals of clear hierarchy, useful first viewport, related values together, stable interactions, truthful state, accessible responsive layout and safe commits apply throughout. See [Design from first principles](#design-from-first-principles).

1. **Answer first.** By default, the first viewport of each page (`960 × 760` and `600 × 760`, English and French) answers the page's main question without scrolling. Users come for one answer. Documented exceptions apply for accessibility text scaling, longer translations, and safety notices.
2. **Quiet when normal.** A read-only value that is nominal ("No", "None", "Off") and offers no action is not a top-level card; it goes into a details expander. Exceptions become `InfoBar` notices. By default in the nominal Status scenario, the page has at most four top-level blocks, with documented exceptions for safety notices, accessibility scaling, and translations. "Quiet when normal" never hides degraded state, unverified recovery, or unresolved safety and ownership faults: exceptions must stand out.
3. **One setting card, one idea, one control.** An ordinary SettingsCard has a title, a one- or two-line description by default (with documented exceptions for complex controls, accessibility scaling, translations, and safety notices), and one control or one paired row. The control shows the current value: no "Current value:" echo and no visible repetition of the title.
4. **Group preferences, then order by use.** A preference page with more than three settings cards uses `Body Strong` group headings (`.pt-group`). Within a page: master switch, then common settings, then an advanced expander, then troubleshooting and About. Use at most five top-level cards per group by default, with documented exceptions for complex controls, accessibility scaling, translations, and safety notices. Hierarchy comes from structure, not styling.
5. **Related values together.** Values that constrain each other, such as enter and leave thresholds, sit in one row, are saved as one patch and show one error.
6. **Human units.** Durations in s, min or h (seconds only below 2 min), loads in %, no sample counts or internal parameter names. Prefer a `ComboBox` of sensible values over a free number for durations.
7. **Explain the effect, not the mechanism.** Primary text says what the user will notice. Internal implementation nouns (core, engine, sampler, PDH, lease) appear only in Technical details unless they are themselves the subject of a user-facing diagnostic workflow. Domain concepts the user actively works with, including profiles and baselines, can be named in their appropriate workspace.
8. **Provenance only when it helps.** Show "Modified" only on values that differ from their default or preset; never "Source: Default". Resetting is per section, not per control (owner decision, 2026-12-11): each settings page ends with a "Restore defaults" card whose button, after confirmation, returns every value the page overrides to its default in one patch, and is unavailable when nothing is overridden. Switches have no Reset of their own. Revisit when profile composition ships.
9. **State has a cause.** Every tier or mode shown to the user carries its cause and since when it has applied.
10. **Commit like Windows.** Ordinary preferences (toggles, combo boxes, and presets with no hardware hazard or coupling) apply immediately without a confirmation button. Coupled values that depend on each other use a single Save patch. Hazardous hardware actions, calibration, explicit risk acceptance, and profile activation require preview, confirmation, or verified transactions as defined by their governing ADRs.
11. **Numbers follow the interface language, inputs included.** Format with `Intl` in the interface locale and parse input in the same locale. A number shown as `0.5` must never sit next to an input showing `0,5`.
12. **Wrap predictably.** Every ordinary settings control slot in a group aligns to the same inline edge from the [shell breakpoint](#layout). Under it, a slot stays beside its title while both fit, and otherwise wraps under it. No row changes layout because of the length of its caption.
13. **No layout shift from feedback.** Validation messages, status notes and summaries that change with a value never move, resize or reflow the controls or rows around them, and never blink in and out of the layout (owner decision, 2026-12-11). Reserve their space up front: lay every possible text out hidden in the message's own grid cell, as `Select` does for its labels, so the slot is as large as the longest one, and show the current text in place. Example: the Tiers editor's per-pair error line. The Custom-limits header shows its summary and note on a reserved status line under the title. Intended reflow (responsive width, text growth, expanding a body) stays explicit in the contracts of `apps/ui/scripts/geometry`.

In exploratory Settings, the page title reserves room for the tallest of the six translated
headings. Secondary navigation keeps the same bounds across destinations as contextual notices
appear below it and scrollbars become necessary.

### Product UX Review

Use the [pinned historical mockup](https://github.com/Aristotelesqc/PowerTamer/blob/13334361b5769ee983b7d8a525fc2ed69242f7b0/prototypes/settings-mockup/index.html)
to recover the user's tasks, vocabulary and mental model where relevant. It is historical evidence,
not a ceiling on new compositions. Record deliberate departures from settled UX, and distinguish
original exploratory design proposals from decisions already accepted by the owner. Derive
conventional control appearance and behavior from the pinned WinUI references, original
domain-specific designs from the principles above, technical behavior and scope from accepted
ADRs and contracts, and settled product UX from this document and the owner's review decisions.
Review the actual workspace as a composition, including how users move between related objects,
rather than treating component parity as sufficient.

Explore representative workflows in Svelte before requesting production plumbing. When a design
needs more evidence, identify which part depends on Windows behavior, an implementation or an
authorization decision. Keep unavailable or uncertain states explicit. User intent, effective
behavior and verified system effects each need their own evidence. Use
[the four acceptance stages](AGENTS.md#ui-first-product-design) when reviewing a slice.

### Visual Evidence

Capture the reviewed Windows Tauri/WebView2 build for visual acceptance. For substantial
redesigns, include before and after views with a representative mix of English and French,
light and dark, and widths and text scaling relevant to the work. Capture meaningful expanded,
disabled, error, or interaction states. Choose cases that exercise the change. Small changes
usually need only the affected states. Link the captures and checks report according to the
[repository visual review rule](apps/ui/AGENTS.md#visual-review-evidence).

Label the solid WinUI background when it stands in for transparent Mica. Record native
Contrast Themes, keyboard, animation, or Narrator evidence when relevant, with any remaining
checks identified. Browser and headless illustrations can support exploration and regression
testing. Visual acceptance requires actual Windows Tauri/WebView2 evidence. Automated checks
support the owner's visual review.

### Spacing Scale (4 px Grid)

| Token | Value | px (100%) | Primary Usage |
|---|---|---|---|
| `space-1` | `0.25rem` | `4 px` | Gap between independent `SettingsCard`s in a group |
| `space-2` | `0.5rem` | `8 px` | Compact inline gaps |
| `space-3` | `0.75rem` | `12 px` | `ComboBox` inline-start padding, switch label gap |
| `space-4` | `1rem` | `16 px` | Card padding, nav icon-to-label gap, `InfoBar` inline padding, narrow page inline padding |
| `space-5` | `1.25rem` | `20 px` | Card icon-to-text gap (`SettingsCardHeaderIconMargin`) |
| `space-6` | `1.5rem` | `24 px` | Page top padding, `ContentDialog` padding |
| `space-9` | `2.25rem` | `36 px` | Desktop page inline padding |
| `space-10` | `2.5rem` | `40 px` | Page bottom padding |

### Allowed Utilities ([ADR 0002](docs/adr/0002-css-architecture.md))

`src/styles/utilities.css` defines exactly six layout, accessibility, and typography utilities:

- `.u-stack` — vertical flex/grid rhythm
- `.u-cluster` — horizontal wrapping group
- `.u-sr-only` — visually hidden, screen-reader accessible text (the only rule permitted to use `!important`)
- `.u-tabular` — tabular numerals (`font-variant-numeric: tabular-nums`)
- `.u-truncate` — single-line ellipsis truncation
- `.u-scroll-region` — bounded scroll container with `scrollbar-gutter: stable` to prevent width jumps when content expands (never `scrollbar-width: thin`)

Adding any other utility requires the owner's approval, a new ADR superseding that part of ADR 0002, and an update to this file.

## Elevation & Depth

Hierarchy comes from **Mica backdrop translucency**, **tonal surface layering**, and **`1px` hairline strokes** — never heavy drop shadows on settings cards.

1. **Window canvas:** Mica backdrop (`--surface-window: transparent`) with no visible inner border around the content area. When Mica is unavailable, `:root[data-backdrop="solid"]` sets `--surface-window` to opaque `light-dark(#F3F3F3, #202020)`.
2. **Primary card layer:** `--surface-card` framed by `1px solid var(--stroke-card)`. Every bordered surface paints its fill inside the border (`background-clip: padding-box`), as `BackgroundSizing="InnerBorderEdge"` does in WinUI, so a translucent stroke reads against the page and not against the fill.
3. **Expander and inset layers:** Nested `SettingsExpander` item rows use `--surface-card` separated by a single `1px solid var(--stroke-card)` top border (`SettingsExpander.xaml`), with no doubled `2px` seam beneath `<summary>`. Raw `Expander` content areas, table headers, and inset log/detail surfaces use `--surface-card-secondary`; internal list dividers use `1px solid var(--stroke-divider)`.
4. **Interactive controls:** `--control-fill-default` framed by `1px solid var(--stroke-control)` plus a `1px` directional `--stroke-control-elevation` edge (`border-block-end-color` in light mode, `border-block-start-color` in dark mode) to match WinUI 3's subtle bevel. Accent buttons use `--stroke-accent` with a darker `--stroke-accent-elevation` bottom edge (`AccentControlElevationBorderBrush`).
5. **Floating overlays:** `ContentDialog` (`<dialog>`) uses the opaque `--surface-dialog`, a translucent `::backdrop` scrim and a `--stroke-card` perimeter. The select picker and popup menu use the WinUI acrylic fallback `--surface-picker-solid` for predictable contrast over the window, `--stroke-flyout` for their contour and `--shadow-flyout` for elevation.

### Motion

Keep motion fast, subtle, and purely functional, aligned with `docs/references/winui3/` (`Common_themeresources_any.xaml`, `ToggleSwitch_themeresources.xaml`, `ContentDialog_themeresources.xaml`, `SettingsExpander.xaml`, `ComboBox_themeresources.xaml`, and `windows-design-docs/motion/timing-and-easing.md`), and, for the navigation selection pill, `controls/dev/NavigationView/NavigationView.cpp` at the pinned `microsoft-ui-xaml` commit `1ebb3b1` (outside the vendored subset).

#### Motion Tokens

| CSS Token | Value | WinUI 3 / Fluent Reference | Usage |
|---|---|---|---|
| `--motion-duration-fast` | `83ms` | `ControlFasterAnimationDuration` | Color micro-states (hover/active), `ToggleSwitch` thumb resize (`12 -> 14 -> 17 × 14 px`), `ContentDialog` opacity fade, fast `ComboBox` exit, reduced-motion overlay fade |
| `--motion-duration-normal` | `167ms` | `ControlFastAnimationDuration` | `ToggleSwitch` track/travel, chevron rotation, `ComboBox` open (`167ms` fast variant of XAML `250ms`), `SettingsExpander` / `ContentDialog` / drawer close, `RadioButton` dot |
| `--motion-duration-slow` | `250ms` | `ControlNormalAnimationDuration` | `ContentDialog` open (`scale(1.05) -> 1`), `ComboBox` picker shadow settle, narrow navigation drawer open, page-switch entrance |
| `--motion-duration-expand` | `333ms` | `SettingsExpander` (`0:0:0.333`) | `SettingsExpander` and inline `<details>` expansion |
| `--motion-ease-decelerate` | `cubic-bezier(0, 0, 0, 1)` | `ControlFastOutSlowInKeySpline` (`0,0,0,1`) | Entrances, openings, and expansions |
| `--motion-ease-accelerate` | `cubic-bezier(1, 0, 1, 1)` | `windows-design-docs/motion/timing-and-easing.md` | Exits, closings, and collapses |
| `--motion-ease-standard` | `cubic-bezier(0.55, 0.55, 0, 1)` | Fluent Point-to-Point | Point-to-point motion of visible elements (`ToggleSwitch` track/travel, chevron, color micro-states) |
| `--motion-duration-indicator` | `600ms` | `NavigationView.cpp` `PlayIndicatorAnimations` (`0.6 s`) | Whole move of the navigation selection pill between two items |
| `--motion-duration-indicator-stretch` | `200ms` | `NavigationView.cpp` (first third of the move) | Stretch phase of the selection pill; the settle phase takes the remaining `400ms` |
| `--motion-ease-indicator-stretch` | `cubic-bezier(0.9, 0.1, 1, 0.2)` | `NavigationView.cpp` `c_frame1point1`, `c_frame1point2` | Selection pill stretching toward the new item |
| `--motion-ease-indicator-settle` | `cubic-bezier(0.1, 0.9, 0.2, 1)` | `NavigationView.cpp` `c_frame2point1`, `c_frame2point2` | Selection pill shrinking onto the new item |

#### Per-Control Motion Rules

| Control / Surface | Animated Properties | Timing (Open / Close or State) | Reduced-Motion Behavior (`prefers-reduced-motion: reduce`) |
|---|---|---|---|
| Color micro-states (`.pt-button`, `.pt-nav-item`, `.pt-select`, `.pt-hamburger`, `.pt-expander-summary`, `.pt-radio`, `.pt-checkbox`) | `background-color`, `border-color`, `color` | `83ms` (`--motion-ease-standard`) | Remains active (non-spatial) |
| `ToggleSwitch` (`.pt-switch`) | Thumb `inline-size`, `block-size` (`12 px` rest -> `14 px` hover -> `17 × 14 px` active) in `83ms` decelerate; thumb `inset-inline-start` & track `background-color`, `border-color` in `167ms` standard | Thumb resize `83ms` decelerate; travel/track `167ms` standard | Spatial thumb travel/resize disabled; color transition remains |
| `SettingsExpander` (`.pt-expander`) | The clipped body animates between zero and its intrinsic block size with a fade. The header rounds again on collapse and the chevron rotates `180deg`. | Expand `333ms` decelerate, collapse `167ms` accelerate, chevron `167ms` standard | The disclosure and chevron update instantly |
| Disclosure (`.pt-disclosure-panel`, `.pt-disclosure-chevron`) | The same clipped unfolding with a fade as `SettingsExpander`'s body; the button's chevron rotates `180deg`. | Expand `333ms` decelerate, collapse `167ms` accelerate, chevron `167ms` standard | The panel and chevron update instantly |
| Monitor layout (`.pt-monitor-layout-diagram`, its tiles) | The drawing's inline size and aspect ratio and each tile's box move to the new drawing. | `250ms` decelerate | The drawing changes instantly |
| `ComboBox` (`.pt-select`, `::picker(select)`, `::picker-icon`) | From `@starting-style`, the picker travels `--select-picker-enter-offset` (`0.375rem`, from the settings mockup), unfolds from `--select-picker-enter-scale` (`0.9` on the block axis), and fades in while its shadow settles. The chevron rotates `180deg`. | Open `167ms` decelerate, shadow `250ms` decelerate, exit `83ms` accelerate, chevron `167ms` standard | Chevron and shadow update instantly and the `83ms` picker fade remains |
| `ContentDialog` (`.pt-dialog`) | Dialog fades through `@starting-style` with discrete `display` and `overlay` transitions. It enters at `--dialog-enter-scale` (`1.05`, from the XAML showing keyframes). | Open scale `250ms` decelerate and opacity `83ms` standard in both directions | Fade only |
| `NavigationView` & pages (`.pt-nav-item[aria-current="page"]::before`, page header and content `main > .page-header`, `main > .rows`, narrow drawer & scrim) | When the selection moves, the pill first keeps the old item's far edge and stretches on the block axis until it covers the new item, then keeps the new item's far edge and shrinks onto it (`NavigationView.cpp` `AnimateSelectionChanged` for items in one column, animated with the Web Animations API). The first selection shows the pill without motion. When the navigation pane selection changes, and not between a page and its subpages, the page, title included, rises `--page-enter-offset` (`0.75rem`) and fades in, like the Windows page refresh (`motion.md`: "Top-level pages slide up from the bottom"). Narrow drawer `translateX(-100%) -> 0` + scrim fade via `@starting-style` + `transition-behavior: allow-discrete` | Pill `600ms` (stretch `200ms`, settle `400ms`); page switch `250ms` decelerate; drawer `250ms` decelerate open / `167ms` accelerate close | Pill moves instantly and page content appears in place, like WinUI with animations turned off; drawer slide disabled; drawer/scrim keeps `83ms` opacity fade |
| `RadioButton`, `CheckBox`, `Slider` (`.pt-radio`, `.pt-checkbox`, `.pt-slider`) | Radio dot `12 px` rest (`14 px` hover, `10 px` pressed) + `scale(0) -> 1`; checkbox SVG checkmark stroke-dashoffset draw (component-private `--_mark-delay: 40ms`, `pathLength="1"`); slider inner thumb changes diameter on hover and press | Radio `250ms` decelerate; checkbox stroke `167ms` decelerate after `40ms` delay; slider diameter changes instantly | Slider keeps its resting thumb diameter. Spatial scales and stroke animation are disabled. |

#### Reduced-Motion and CSS Guardrails

- Wrap all spatial motion (`transform`, `block-size`, switch thumb travel/stretch, chevron rotation, drawer slide) inside `@media (prefers-reduced-motion: no-preference)`.
- Keep non-spatial color transitions (`83ms`) and brief overlay opacity fades (`83ms`) active under `@media (prefers-reduced-motion: reduce)` so overlays never snap out invisibly or get stuck at `opacity: 0`.
- Motion driven from script (`Element.animate`) reads its durations, curves and distances from `tokens.css`, parses times with `cssTimeMs` (`apps/ui/src/css-time.ts`) because the release build's minifier writes `600ms` as `.6s`, and starts only when Svelte's `prefersReducedMotion.current` is false, the script equivalent of the media query. With reduced motion, the end state applies at once.
- Never use `transition: all`, never place `allow-discrete` inside a `transition` shorthand (always declare `transition-behavior: allow-discrete` separately), and never set `overflow: hidden` on `::picker(select)`.

## Shapes

Shapes follow Fluent 2's restrained geometry: crisp rectangular containers with small corner radii, and full pills reserved strictly for switches, radios, and selection indicators.

### Corner Radii

| Token | Value | WinUI 3 Resource | Usage |
|---|---|---|---|
| `rounded.none` | `0px` | — | Flush edges (drawer anchor edge, internal dividers) |
| `rounded.control` | `0.25rem` (`4 px`) | `ControlCornerRadius` | Buttons, `ComboBox` triggers, `CheckBox`, navigation rows, `InfoBar`, `SettingsCard`, and `SettingsExpander` |
| `rounded.overlay` | `0.5rem` (`8 px`) | `OverlayCornerRadius` | `ContentDialog` (`<dialog>`) and floating `ComboBox` picker (`::picker(select)`) |
| `rounded.full` | `9999px` | — | `ToggleSwitch` track and thumb, `RadioButton` circle, `3 × 16 px` navigation selection pill |

- **Settings card radius decision:** Controls, `SettingsCard` (`SettingsCard.xaml`), and `SettingsExpander` (`SettingsExpander.xaml`) all use WinUI's `ControlCornerRadius` (`0.25rem` / `4 px`), while floating dialogs and pickers use `OverlayCornerRadius` (`0.5rem` / `8 px`).

### Iconography

- Use monochrome, `currentcolor` symbols for navigation, commands, status, and cards. Choose the first fitting source in [ADR 0017](docs/adr/0017-icon-sources.md#decision): system **Segoe Fluent Icons** via `--font-symbol`, then regular or filled **Fluent UI System Icons** SVGs, then a custom monoline SVG on the Fluent grid and stroke. Bundle only SVGs the UI uses.
- Show every icon with `<Icon name="…" />` (`src/components/Icon.svelte`), never by writing a code point or drawing an SVG in a component or a page. Its names are in `src/icons.ts`. The container sets its size and rotation: the icon fills it.
- A symbol of the Windows font is a character in `aria-hidden="true"` markup (`.pt-symbol`, `components/icon.css`), the only rule that uses `--font-symbol`. Use glyphs available on supported Windows 11 builds and avoid deprecated `U+E0xx`–`U+E5xx` code points. `--symbol-size` (`100cqmin`) makes the character as large as its slot and `--leading-symbol` (`1`) centers it. The severity icons of an `InfoBar` are two characters, as in WinUI: the circle in the signal color and its symbol over it in `--text-inverse`. In high contrast, WinUI draws them in `Highlight` and `HighlightText`; here they keep `CanvasText` and `Canvas`, like the text beside them.
- The navigation shell uses the Windows symbol font stack for **GlobalNavigationButton** (`U+E700`), **Info** (`U+E946`, Status), **PowerButton** (`U+E7E8`, Tiers), **Cafe** (`U+EC32`, Keep-awake), and **Settings** (`U+E713`, General). The native title bar displays the app icon and localized window title.
- An SVG is used only when the font has no fitting symbol. It is a `.pt-icon` (`components/icon.css`): a `currentcolor` mask selected through `--icon`. Today only exploratory pages have some, in `src/styles/exploratory-icons.css`, which stable builds leave out. The mask keeps `forced-color-adjust: none` under `forced-colors: active` so it follows the surrounding system text color ([ADR 0002](docs/adr/0002-css-architecture.md), as partially superseded by ADR 0017).
- To add a drawing, put one file in `src/icons/<name>.svg`, its name in `src/icons.ts` and its variable in the list; a check compares the three. The files stay separate in the build, because the window's security policy blocks `data:` images. RenderRail shows every icon by name.
- From right to left, `Icon` mirrors the names in `DIRECTIONAL_ICONS` and no other (ADR 0043 §4). A chevron that a component turns is mirrored by its container.
- Standard sizes: `1rem` (`16 px`) in navigation rows and `InfoBar`s, `1.25rem` (`20 px`) in `SettingsCard`s, and `0.75rem` (`12 px`) for expander and combo-box chevrons.
- Navigation icons stay `--text-primary` even when the row is selected. `.pt-symbol` and `.pt-icon` use `--icon-fill` (`currentcolor`) to follow their surrounding text or signal color. Decorative icons belong in `aria-hidden="true"` markup. Keep glyphs out of CSS `content`.

## Components

The main window uses an evolving library of in-house Svelte 5 components built on native HTML elements and appropriate data-driven graphics ([ADR 0001](docs/adr/0001-ui-stack.md)). Primitive CSS rules live in `src/styles/components/<name>.css` under `@layer components`, using flat `.pt-<component>` and `.pt-<component>-<part>` class names. Components in `src/components/*.svelte` never contain `<style>` blocks ([ADR 0002](docs/adr/0002-css-architecture.md)). A component with several reviewed versions has one stylesheet per version and the build manifest selects one ([ADR 0026](docs/adr/0026-component-version-selection.md)); this document describes each selectable version and says which one is selected.

- **Variants and states:** Use `data-variant`, `data-tone`, and `data-size` for variants. Style states with native pseudo-classes (`:hover:not(:disabled)`, `:active:not(:disabled)`, `:focus-visible`, `:disabled`, `:checked`, `:user-invalid`, `:open`, `:popover-open`, `:modal`), ARIA attribute selectors (`[aria-expanded="true"]`, `[aria-current="page"]`), and `:has()`. Never use BEM or state classes (`.is-open`, `.active`).
- **Required states:** Every interactive control styles rest, hover, active, disabled, `:focus-visible` (`2px solid var(--focus-outer)`, `outline-offset: 1px`, with the `1px` `--focus-inner` ring between, minimum 3:1 contrast), and `@media (forced-colors: active)`.
- **Front-matter dimensions:** In the YAML front matter, `height` on text-bearing components (`settings-card`, `nav-item`, `button-*`, `combobox`, `radio-row`, `infobar-*`) represents `min-block-size` in CSS, never a fixed `height`. Fixed geometric controls (`toggle-switch`, `checkbox`, `nav-indicator`) use exact dimensions.

### Settings Card v1 (`.pt-card`, selected)

The [SettingsCard guide](docs/design/components/settings-card.md) defines the common props and gallery scenarios. The application manifest selects one implementation and its component styles per build.

- **Anatomy:** Horizontal row (`min-block-size: 4.25rem` / `68 px`, `padding: 1rem` per `SettingsCardPadding`, `border-radius: 0.25rem`, `1px solid var(--stroke-card)`, `background: var(--surface-card)`):
  1. Inline-start icon slot: `1.25rem` (`20 px`) Fluent icon in `--text-primary`, `2px` inline-start margin (`--settings-card-icon-margin-inline-start`) and `1.25rem` (`20 px`) gap to text (`SettingsCardHeaderIconMargin 2,0,20,0`).
  2. Text column (`flex: 1 1 auto; min-inline-size: 0`): `Body` (`14 px` Regular `400`) title plus optional `Caption` (`12 px`, `--text-secondary`) description.
  3. Inline-end control slot (`flex-shrink: 0`): `ToggleSwitch`, `ComboBox`, `Button`, or concise status value. Flex wrapping moves the slot below the header and its icon as available space narrows. The preferred header basis is `--settings-card-content-min-inline-size` (`7.5rem` / `120 px`, adapted from `SettingsCardContentMinWidth` in `SettingsCard.xaml`).
- **Stable control slot:** The control slot's size never depends on the control's state, so a state change neither moves the control nor reflows the card. `ToggleSwitch` reserves its longer On/Off label, and nothing appears beside or under a switch when its value changes (#199; checked by `apps/ui/scripts/toggle-switch.contract.playwright.js`).
- **Usage:** Standalone preferences and concise status items where the row pattern fits. Do not use SettingsCard as the default shell for specialized domain objects or workspaces.

A `SettingsCard` can stack its content below the heading for a single structured read-only
explanation. Use this for related definitions that should stay visible and could not fit
in a trailing control slot.

### Settings Card v2 (`.pt-card-v2`, comparison version)

- **Anatomy.** A grid card with a `4.25rem` (`68 px`) minimum block size
  (`--settings-card-min-block-size`), a `1px` `--stroke-card` border, a `0.25rem` `--radius-control`
  corner radius, and a `--surface-card` background.
  1. The header (`data-ui-slot="heading"`) centers an optional decorative `1.25rem` (`20 px`)
     leading icon and the copy in a flex row with `1rem` padding and gap (`--space-4`). The copy
     can shrink and wrap within its available width. It contains a Body Strong title (`14 px`,
     Semibold `600`) and an optional Caption description (`12 px`, `--text-secondary`).
  2. The footer (`data-ui-slot="control"`) appears when the caller supplies content. It has a
     `1px` `--stroke-card` divider at the block start, a `--surface-card-secondary` background,
     and `1rem` padding (`--space-4`). A single grid column can shrink to the available width.
     Controls align to the inline end. With `data-variant="stacked"`, the content stretches
     across the column.
- **Forced colors.** The card border and footer divider use `CanvasText`, and both surfaces
  resolve to `Canvas`.

### Settings Group (`.pt-group`)

- **Anatomy:** A `Body Strong` (`14 px` Semibold `600`) section heading (`SettingsSectionHeaderTextBlockStyle` `Margin="1,30,0,6"`: `--section-heading-space-before`, `--section-heading-space-after` and `--section-heading-inset`, less the `4 px` row gap) followed by a vertical stack of independent `.pt-card` rows separated by `0.25rem` (`4 px`) gaps.
- **Rule:** Never merge independent top-level settings into a single divider-separated box.

### Status Summary Card

- **Anatomy:** The first block under the Status `<h1>`: a `.pt-card` with a `2rem` (`32 px`) tier icon, the tier name in `Subtitle`, one or two `Body` lines giving the cause, since when, and the effect the user will notice, and at most one state-dependent action (for example Turn on or Resume).
- **Rule:** It is a card, not an `InfoBar` and not a subtitle under `<h1>`. Exceptions (yielded, stream lease, sampling failure, another tool in control, apply failure) still use `InfoBar` notices below it.

### Expander Card (`.pt-expander`)

- **Anatomy:** A native disclosure button uses the `68 px` card minimum (`--settings-card-min-block-size`), with an optional `20 px` icon, `Body` title, `Caption` description, optional summary value, and a `0.75rem` (`12 px`) chevron driven by `aria-expanded`.
- **Body:** Uses `--surface-card-secondary` (`ExpanderContentBackground`, which `SettingsExpander.xaml` sets on its `Expander`) painted inside the border (`background-clip: padding-box`), with `ExpanderContentPadding` `16 px` and its own `1px solid var(--stroke-card)` border, whose block-start edge is the single seam under the header (the header drops its block-end border while open). The header's block-end border returns when the collapse finishes.
- **State persistence:** The consumer owns the expanded state. On confirmation of collapse, focus returns to the header if it was inside the body. The body becomes inert immediately and finishes its exit before it stops rendering.

### Disclosure (`.pt-disclosure-*`)

- **Anatomy:** `DisclosureButton` is a subtle `.pt-button` whose label ends with the `0.75rem` (`12 px`) chevron driven by `aria-expanded`. It controls a `DisclosurePanel` placed elsewhere through `aria-controls`, for optional settings that belong to something already on screen, such as a diagram's commands. Use `SettingsExpander` when the disclosure is itself a settings row.
- **Panel:** Uses `--surface-card` with a single `1px solid var(--stroke-card)` seam on the block-start edge, `1rem` padding and gap, and the expander's motion. Collapsed, it is `hidden` and inert; folding it returns focus to its button when focus was inside.

### Monitor Layout (`.pt-monitor-layout`)

- **Anatomy:** An original component for the monitors' arrangement: a recessed canvas (`--monitor-layout-area`, `--stroke-card` border, overlay radius) holding a radio group of monitor tiles on a stage of constant height, optional commands along its bottom edge (the first keeps to the start, the others to the end) and an optional footer such as a `DisclosurePanel`. Each tile is a bezel with button dots on the panel's native bottom-right corner, carried round as the monitor is rotated, around a screen showing the monitor's name. See [Comparing monitors](#comparing-monitors) for its use.
- **States:** Hover lightens the screen (`--monitor-screen-hover`); the selected monitor's screen uses `--accent-fill-default` with `--text-on-accent-primary`; keyboard focus draws the standard focus outline around the bezel. Forced colors outline each screen in `ButtonText` and fill the selected one with `Highlight`.
- **Interaction:** Arrow keys move between monitors as in any radio group. A pointer click selects without scrolling the page.

### Toggle Switch (`.pt-switch`)

- **Anatomy:** `<input type="checkbox" role="switch">` (`2.5rem × 1.25rem` / `40 × 20 px`, pill radius) with its `"On"` / `"Off"` state text to its **inline-start** separated by `0.75rem` (`12 px`).
- **Accessibility:** The `"On"` / `"Off"` text carries `aria-hidden="true"`. The switch is named by its parent card title via `aria-labelledby`.
- **States:**
  - Off rest: `1px solid var(--stroke-control-strong)`, `--control-alt-fill`, `0.75rem` (`12 px`) circular thumb at `inset-inline-start: 0.1875rem`.
  - Thumb geometry (`ToggleSwitch_themeresources.xaml`): `--switch-thumb-size` (`0.75rem` / `12 px`) at rest, `--switch-thumb-hover-size` (`0.875rem` / `14 px`) on hover, and `--switch-thumb-active-inline-size` (`1.0625rem` / `17 px`) wide by `14 px` tall when pressed. Reduced motion keeps the resting thumb dimensions.
  - Checked: `--accent-fill-default` fill, transparent border, `--text-on-accent-primary` thumb (`12 px` rest, `14 px` hover, `17 × 14 px` active).
  - Busy: `aria-busy` announces the pending change. The switch keeps its existing focus and checked-state colors and ignores activation until the pending change finishes.
  - Disabled: transparent off track with `--stroke-control-strong-disabled` (`ControlStrongStrokeColorDisabled`, light `#37000000`, dark `#28FFFFFF`) and `--text-disabled` thumb. The checked track uses `--accent-fill-disabled` (`AccentFillColorDisabled`, the same light/dark values) and `--text-on-accent-disabled` (`TextOnAccentFillColorDisabled`, light `#FFFFFF`, dark `#87FFFFFF`). The hex values here use XAML ARGB ordering when an alpha channel is present. Forced colors use `GrayText` for the disabled track outline and thumb over `Canvas`.
  - Forced colors: `forced-color-adjust: none`; off uses `Canvas` fill with `ButtonText` border and thumb; checked uses `Highlight` fill with `HighlightText` thumb.

### Button and ComboBox (`.pt-button`, `.pt-select`)

- **Button (`.pt-button`):** `min-block-size: 2rem` (`32 px`), `padding-inline: 0.6875rem` (`11 px`), `--button-padding-block-start: 0.3125rem` (`5 px`) and `--button-padding-block-end: 0.375rem` (`6 px`) from `ButtonPadding`, `0.25rem` (`4 px`) radius, and `Body` (`font-weight: 400`). Labels wrap when space is constrained so long translations and scaled text remain readable.
  - Standard (default): `--control-fill-default`, `1px solid var(--stroke-control)`, directional `--stroke-control-elevation` (`border-block-end-color` in light, `border-block-start-color` in dark).
  - Accent (`data-variant="accent"`): `--accent-fill-default` fill, `--text-on-accent-primary` text. In `forced-colors: active`, apply `forced-color-adjust: none; background-color: Highlight; color: HighlightText; border: 1px solid Highlight` so backplates never obscure the label.
  - Subtle (`data-variant="subtle"`): transparent background, `--accent-text` foreground, `--control-subtle-hover` on hover.
- **ComboBox (`.pt-select`):** Native `<select>` styled with `appearance: base-select`, `min-block-size: 2rem` (`32 px`), `0.25rem` (`4 px`) radius, directional elevation border and a native chevron at `0.75rem` (`12 px`). Like a WinUI `ComboBox`, the trigger is as wide as its widest option (at least `--select-inline-size`, `12rem`, capped by the available width) and as tall as its tallest wrapped option, whatever is selected, so a selection never resizes it or reflows its card (#200). A hidden sizer stacks every option label, plus labels an option takes in other states, in the trigger's grid cell; it wraps long labels only when the available width is narrower than the widest one. Inside a `SettingsCard` the card title labels the control, so the `ComboBox` has no visible header (`hideLabel`). It reserves `--space-3` at each inline edge and uses `ComboBoxPadding` for its 5 px and 7 px block padding (`--button-padding-block-start` and `--select-padding-block-end`).
- **ComboBox picker:** The `0.5rem` (`8 px`) radius frames `--surface-picker-solid` with zero padding per `ComboBoxDropdownBorderPadding`, `--stroke-flyout` and `--shadow-flyout`. The selected option displays an inline-start `--accent-fill-default` pill (`Highlight` in forced colors), sized by `--select-pill-inline-size` and `--select-pill-block-size` (`0.1875rem × 1rem`, from `ComboBoxItemPillWidth` and `ComboBoxItemPillHeight`). Option padding reserves space for it.

### Radio Buttons, Checkboxes and Sliders (`.pt-radio`, `.pt-checkbox`, `.pt-slider`)

- **Radio group (`.pt-radio-group`, `.pt-radio-row`, `.pt-radio`):** A native fieldset and named
  radio inputs support Tab, Space, and arrow keys. The browser's arrows wrap at the ends of the
  group. Titles provide accessible names and separately associated descriptions explain options.
  Long labels wrap and the radio stays aligned with the first line. Selection follows the
  confirmed value while a change is pending. An unavailable option uses native `disabled`.
  The XAML `OuterEllipse` maps to `--radio-size` (20 px); `--radio-dot-size`,
  `--radio-dot-hover-size`, and `--radio-dot-pressed-size` map to its 12, 14, and 10 px check glyphs.
  Reuse the normal WinUI control strokes, alternate fills and accent palette. In forced colors,
  preserve both ring and dot with system colors, and use GrayText for disabled options.
- **Checkboxes (`.pt-checkbox`):** `1.25rem × 1.25rem` (`20 × 20 px`), `0.25rem` (`4 px`) radius, `1px` border, `ControlAltFillColorSecondary/Tertiary/Quarternary` unchecked rest/hover/pressed fills, `AnimatedIcon`-style SVG checkmark stroke draw when checked, inline `Body` label, and a shared Windows Settings row focus ring (`.pt-check-item:has(> .pt-checkbox:focus-visible)` matching `CheckBoxFocusVisualMargin`) — never chip boxes or bordered strikethroughs.
- **Sliders (`.pt-slider`):** Native `<input type="range">` with a `--space-1` (`4 px`) `--stroke-control-strong` track and `--accent-fill-default` active fill. `--slider-thumb-size` is `1.125rem` (`18 px`) from `SliderHorizontalThumbWidth`. The accent dot uses the existing 12 px and 14 px thumb dimensions and `--slider-dot-pressed-size` (`0.625rem` / `10 px`), based on the XAML pressed keyframes. The track spans the field width and the label and tabular readout wrap as needed. The readout supplies localized `aria-valuetext` with units.

### NumberBox (`.pt-number`)

- The native `<input type="number">` uses `--number-padding-inline-start` (`0.625rem` / `10 px`) and `--number-padding-inline-end` (`0.375rem` / `6 px`) from `TextControlThemePadding` in `Common_themeresources.xaml`. A separate inline-end grid column holds Segoe Fluent Icons ChevronUp (`E70E`) and ChevronDown (`E70D`) at `--text-size-caption`. Each button prefers `--space-6` (`1.5rem` / `24 px`), and the column takes at most half the field width.
- The spin buttons use the WinUI `TextControlButton` brushes via `--text-secondary`, `--control-subtle-hover`, `--control-subtle-active` and `--text-tertiary`. They keep focus on the editor and step from the confirmed value, like the arrow keys. While a draft is invalid, the field describes its localized inline error in `--text-primary`. On blur or commit, the field replaces an invalid draft with the confirmed value and announces the reason in a polite live region.
- The native widget displays numbers in the Windows locale, which breaks Page Organization rule 11 when the interface language differs. Display and parsing move to the interface locale; until then, prefer a `ComboBox` where rule 6 allows one.

### MenuFlyout (`.pt-menu`)

- A native auto popover anchors to its trigger, `0.25rem` (`--space-1`) away on the block axis, and can flip to fit. It uses `--surface-picker-solid`, `--stroke-flyout`, `--shadow-flyout` and the overlay radius, as WinUI's MenuFlyout casts a ThemeShadow. Items use the narrow `MenuFlyoutItemThemePaddingNarrow` in `MenuFlyout_themeresources.xaml` (`11,4,11,5`), with wrapping labels, a checkmark slot for checkable groups and internal keyboard focus outlines.

### Tray Menu

- The owner chose that the tray menu matches the Windows 11 XAML menus (File Explorer, the taskbar) in material, corners, shadow, outline and motion. The core draws it, outside the main window and its tokens, so the values live in [ADR 0024](docs/adr/0024-tray-menu-composition.md) and are not copied here. Not implemented yet (#206).

### InfoBar (`.pt-infobar`)

- **Anatomy:** `min-block-size: 3rem` (`48 px`), `padding-block: 0.875rem` (`--infobar-padding-block`, the `14 px` title margin, which puts the icon `16 px` from the top as `InfoBarIconMargin` does), `padding-inline: 1rem`, `0.25rem` (`4 px`) radius, `1px solid var(--stroke-card)`, semantic background (`--status-*-bg` via `data-tone="info" | "success" | "caution" | "critical"`), `1rem` (`16 px`) semantic icon (`--status-*-fg`) `0.875rem` (`14 px`, `--infobar-icon-gap`) before the text, drawn for every tone as a filled circle with its glyph knocked out (information, check, exclamation for caution, cross for critical), `Body Strong` title, `Body` `--text-primary` message, optional inline-end action that can wrap below the message, and optional dismiss button on non-blocking notices (`--infobar-dismiss-size`, `2.375rem` / `38 px` from `InfoBarCloseButtonSize`).
- **Usage:** Reserved strictly for notices that require user attention or action (limitations, conflicts, active overrides, or errors). Never use as a decorative page header or summary banner.

### ContentDialog (`.pt-dialog`)

- **Geometry:** Native `<dialog>`, `--dialog-max-inline-size` at `34.25rem` (`548 px`) for standard confirmations and guided flows, `--dialog-wide-max-inline-size` at `48rem` (`768 px`) for comparison tables, `0.5rem` (`8 px`) radius, `--surface-dialog`, and `1px solid var(--stroke-card)`.
- **Structure and scrolling:** The header holds the `Subtitle` (`20 px` Semibold) title. The body scrolls within `--dialog-body-max-block-size` (`min(65dvh, 36rem)`) and the entire dialog can scroll if the title and actions exceed the available height. The footer holds one or two buttons that can wrap, with the primary action styled as `data-variant="accent"`.
- **Responsive comparison tables:** Adapt via `@container` inline-size inside `.pt-dialog`—rendering a table when container inline-size permits (shading `thead th` only; `tbody th` stays plain row labels) and switching to stacked cards at narrow container widths so modals never scroll horizontally.

### Navigation Pane and Narrow Drawer (`.pt-nav`)

- **Desktop (from the [shell breakpoint](#layout)):** Persistent menu in the [adaptive navigation track](#shell-geometry-and-container-adaptation). Selected item uses `[aria-current="page"]`, `--control-subtle-hover`, Regular (`400`) weight, `--text-primary` icon, and a `0.1875rem × 1rem` (`3 × 16 px`) centered inline-start `--accent-fill-default` pill. When the selection changes and motion is enabled, the pill travels to the new item as the Motion section describes.
- **Narrow (under it):** `2.5rem × 2.5rem` (`40 × 40 px`) subtle hamburger button (`aria-expanded`, `aria-controls`) opens a `17.5rem` (`280 px`) inline-start overlay drawer over a translucent scrim. The modal drawer makes the background inert while open. Pressing `Escape`, clicking the scrim or close button, or reselecting the current page closes the drawer and returns focus to the hamburger button. Selecting a different page closes the drawer, updates `[aria-current="page"]`, and moves focus to the destination page's `<h1>` (`tabindex="-1"`).

### Telemetry Chart (`.pt-telemetry-chart`)

- Built on uPlot ([ADR 0001](docs/adr/0001-ui-stack.md)), wrapped in `<figure>` with a `<figcaption>`, an accessible text table alternative, `.u-tabular` readouts, and a pause control.
- uPlot's stylesheet is imported in `index.css` into `@layer components` before `components/telemetry-chart.css` ([ADR 0002](docs/adr/0002-css-architecture.md)).

### Load Meter (`.pt-load-meter`, exploratory only)

The exploratory hardware spaces use a native `meter` for bounded utilization.
It exposes the complete label and localized percentage. The value and label stay
readable beside the accent bar. Stale and unavailable readings are explicit text
states. The bar follows the system highlight colors in forced-colors mode.
Compare the track and fill with the pinned WinUI ProgressBar resources.

### Skip Link (`.pt-skip-link`)

- Visually hidden at rest and revealed on `:focus-visible` as a high-contrast floating control at `inset-block-start: 0.5rem; inset-inline-start: 0.5rem`.

### Core State Presentation and Action Availability

The settings window renders language-neutral state and authorization data from the core ([ADR 0004](docs/adr/0004-tier-state-machine.md), [ADR 0005](docs/adr/0005-mutation-journal.md)) without inventing client-side claims:

- **Command success vs. physical observation:** Never present tier intent, queued dispatch (`pending`), unverified write completion (`applied` / `restore_unverified`), or ownership yield (`relinquished`) as physically verified (`verified`).
- **Core-authorized action availability:** Action enabled/disabled state comes strictly from core authorization metadata, never inferred from UI state alone. When blocked (e.g., `Passive / Yielded`, active `stream_lease`, journal fault, unsupported hardware, or higher-precedence control state), the control renders disabled with a concise single-line plain-words unavailable reason linked via `aria-describedby`.

| Core State | Meaning (ADR 0004 / ADR 0005) | UI Presentation | Action / Label Rule |
|---|---|---|---|
| `pending` | Intent persisted or hardware call queued/in flight | Neutral muted status (`Caption`, `--text-secondary`) | Never label as applied or verified; disable conflicting mutations |
| `applied` | Write succeeded; read-back unavailable (`presumed`) | Plain status distinguishing `"applied (unverified)"` | Never label `verified`; explain limited read-back in `Caption` if shown |
| `verified` | Write succeeded and semantic read-back matched (`confirmed`) | Plain confirmed status in card metadata | Nominal state; no alert banner or coloured pill badge |
| `failed` | Write failed, read-back contradicted, or apply breaker tripped (`uncertain`) | Critical `InfoBar` (`data-tone="critical"`) or single-line `--status-critical-fg` note | Never claim rollback succeeded; expose core-authorized retry/restore or manual guidance |
| `recovery_only` | Owned record kept only for safe restore while opted out, `Disabled`, or `Paused` | Muted status line (`Caption`, `--text-secondary`) | Show restore pending safe conditions; keep feature switch off and new Off disabled |
| `restore_unverified` | Restore write succeeded without read-back (`presumed`, non-authorizing) | Caution/info notice (`"restored, unverified"`) | Never label `verified`; offer core-authorized explicit forget/dismiss and physical-button note |
| `relinquished` | Permanent ownership loss (`external_owner`, `user_action`, `Passive / Yielded`) | Info/caution notice explaining external/session ownership | Stop automatic claims; allow only core-authorized manual recovery or explicit forget |
| `stream_lease` | Temporary display-policy yield and `Away` hold during live remote stream | Info `InfoBar` (`data-tone="info"`) + lease rows with owner and `.u-tabular` age | Offer core-authorized **Release** / **Release all** (`aria-label` per lease); warn in caution `InfoBar` if debug `Drowsy` override is forced |
| `degraded` | Fail-closed subsystem fault (PDH sampler stale/unavailable, journal error, blocked native call) | Caution `InfoBar` for sampler fallback (`"sampling suspended"`); critical `InfoBar` for blocked journal | Never display stale/frozen load as current; disable blocked write actions with plain reason |

## Do's and Don'ts

### Visual and Structural

- **Do** align conventional controls with Windows 11 Settings and WinUI 3 Gallery `6da9e3a` in light, dark, and high contrast. Design original components in the same visual language when the domain warrants them.
- **Do** keep `<h1>` first at the top of every page without a descriptive subtitle paragraph beneath it.
- **Do** stack independent top-level preferences as separate `.pt-card` rows with `0.25rem` (`4 px`) gaps where the settings pattern applies. Give specialized workspaces a purpose-built composition when appropriate.
- **Don't** use gamer-tuner aesthetics: no neon glow, no RGB gradients, no decorative automotive-style instrumentation, no aggressive angles, no dark-only themes. Use meaningful measurement gauges when appropriate.
- **Don't** render radio choices as bordered tile boxes, or checkboxes as coloured chips.
- **Don't** fuse independent preferences into one divider-joined container or replace the narrow application navigation drawer with horizontal tabs. This does not prohibit grouping related domain objects or using local workspace navigation.
- **Don't** tint navigation icons with the accent color when selected, or bold selected navigation labels.

### Content and Localization

- **Do** write plain words describing user-visible outcomes in titles, descriptions, choices, and event lines.
- **Do** isolate protocol names, VCP codes, API names, and raw diagnostics inside a collapsed "Technical details" area or diagnostic log view.
- **Do** store message keys and parameters in state and resolve `t(...)` only at render time so language switching updates every visible string immediately.
- **Do** format numbers, units, durations, and dates with `Intl`, and apply French non-breaking spaces (`\u00A0`) in the French catalog.
- **Don't** show repository references (issue numbers, ADR numbers, design principle numbers) or "boost" wording in user-facing text.
- **Don't** decorate status text with coloured pill badges; use plain text or short muted metadata.

### Accessibility

- **Do** preserve keyboard focus across navigation, toggles, button clicks, slider drags, step changes, and dialog closes — never drop focus to `<body>`.
- **Do** provide contextual `aria-label` text on repeated row actions (for example, naming the target item or lease) and localized `aria-valuetext` on every slider.
- **Do** style `:focus-visible` (3:1 minimum contrast) and `@media (forced-colors: active)` on every interactive control, and gate spatial motion with `@media (prefers-reduced-motion: no-preference)`.
- **Don't** inject decorative Unicode glyphs via CSS `content` or let `"On"` / `"Off"` switch labels override the switch's accessible name.

### CSS and Implementation

- **Do** keep `@layer` exclusively in `src/styles/index.css`, `@property` exclusively in `src/styles/properties.css`, tokens in `src/styles/tokens.css`, and primitives in `src/styles/components/*.css`.
- **Do** update `DESIGN.md` and `tokens.css` together whenever a token changes, and run CSS lint, `svelte-check`, architecture/token-sync checks, and `design.md lint` before pushing.
- **Don't** use raw colors or magic numbers outside `tokens.css`, Tailwind, CSS-in-JS, `{@html}`, remote content, `*` resets, ID selectors, `!important` (except `.u-sr-only`), `outline: none`, `transition: all`, `scrollbar-width: thin`, `color-mix(in oklch, …)`, `:global()`, physical spacing/border properties, or `font-size` on `html`/`:root`.

### Verification Items Before Freezing `tokens.css`

All static XAML colors, opacities, corner radii, thumb sizes, and animation timings have been verified against `docs/references/winui3/`. Only runtime/OS checks remain before freezing `tokens.css`:

- Confirm in `#30` and `#51` that runtime Windows accent ramps and card-composited surfaces (`#FBFBFB` / `#2B2B2B`) pass WCAG AA contrast in WebView2.
- Confirm floating overlay shadow blur/spread/opacity and side-by-side layout parity in a live Windows 11 Settings / WinUI 3 Gallery `6da9e3a` check.
- Confirm `forced-colors` rendering of `ToggleSwitch` and accent buttons across all four Windows 11 contrast themes.

## Exploratory cooling components

The Cooling workspace uses three manifest-selected v1 components in exploratory builds only. MetricBar wraps LoadMeter for a
percentage and its formatted reading; a fan card uses it for the target, next to the simulated speed. CurvePreview plots one curve
with its current operating point and dashed guides to both axes; the caller supplies the sampling function so the plot and the
simulation share one interpolation. See the guides in docs/design/components.
CalibrationDialog is the standard dialog with a stacked result region: illustrative speeds, the proposed start and stop thresholds, and an explicit accept or cancel.
