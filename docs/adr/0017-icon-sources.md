# ADR 0017: Icon sources for the settings window

- Status: proposed
- Date: 2026-12-05
- Supersedes: the Icons row of [ADR 0001](0001-ui-stack.md#decision) and, for symbol glyphs only,
  the icon paragraph of [ADR 0002](0002-css-architecture.md#decision)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0002](0002-css-architecture.md)
- Issues: #133 (UX review), #141 (navigation shell)

## Context

ADR 0001 chose Fluent UI System Icons SVGs for every icon. Since then the owner made Windows 11
Settings the UX reference for the settings window: PowerTamer extends the Windows settings with
advanced power settings, some of them only found in the old Control Panel.

Windows 11 Settings uses two kinds of icons. Its navigation pane shows colored, sometimes animated
icons; Microsoft does not publish them. Its pages and commands use monoline symbols from
Segoe Fluent Icons. The Microsoft iconography guidance (pinned by #143 under
`docs/references/winui3/windows-design-docs/iconography/`) gives the same split: system icons for
navigation, commands and status, color for app icons. The navigation shell in #141 already draws
its glyphs with the system font.

A search of the Segoe Fluent Icons glyph list (1,533 glyphs) on 2026-12-05 against the planned
modules found glyphs for Status, Tiers, Keep-awake, General, Monitors, CPU, Profiles, Processes,
Telemetry, Diagnostics, Widgets and Energy. It found none for:

| Module | Segoe Fluent Icons | Fluent UI System Icons 1.1.347 |
|---|---|---|
| GPU | only `Game` (a controller, gamer styling) | `developer_board` |
| Temperature | only the generic `Sensor` | `temperature` |
| Fans | none | none |

The search was by glyph name in the pinned reference; each glyph's rendering and presence on
the Windows 11 builds PowerTamer supports are checked when its page is built.

## Decision

1. **Monochrome first.** Navigation, command, status and card icons are monochrome and follow
   `currentcolor`.
2. **Source order.** Each icon comes from the first of these that has a fitting symbol:
   1. **Segoe Fluent Icons**, through the `--font-symbol` token
      (`"Segoe Fluent Icons", "Segoe MDL2 Assets"`). The font ships with Windows 11; it is used from
      the system and never bundled. Legacy `E0xx`–`E5xx` code points, which the pinned reference
      marks deprecated, are not used, nor glyphs missing from a supported Windows 11 build (a
      missing code point falls through to another Private Use Area font).
   2. **Fluent UI System Icons**, regular or filled SVGs only, bundled one by one as in ADR 0001.
   3. **A custom monoline SVG**, drawn to the pinned iconography guidance and the same grid and
      stroke as the Fluent SVGs. Fans need one.
3. **Rendering.** A glyph is a character in markup, inside an element with `aria-hidden="true"`,
   styled with `font-family: var(--font-symbol)` by a `.pt-*` component rule (never an inline
   `style`, never CSS `content`). SVG icons keep ADR 0002's `.pt-icon` mask primitive, which sets
   `forced-color-adjust: none` under `forced-colors: active` so that its
   `background-color: currentcolor` is not forced to `Canvas`.
4. **Excluded.** The `Game` controller glyph is not used for GPU or performance.
5. **Color later.** Color navigation icons, as in Windows Settings, may replace the monochrome
   navigation icons in a later ADR. The monochrome set then stays the rendering under
   `forced-colors`, where icons use system colors only.

## Rejected

- **Fluent UI System Icons SVGs only (ADR 0001):** every glyph would be bundled and maintained,
  while the system font already matches Windows Settings at no size cost.
- **Color icons now:** the Fluent color set has no power, sleep or battery icons, and colored
  navigation needs its own design work and a high-contrast fallback.
- **Bundling Segoe Fluent Icons:** Microsoft allows the downloadable font for design and
  development only, not shipping it to another platform, and Windows 11 always includes it.

## Consequences

- The `--font-symbol` token and the DESIGN.md Iconography section follow this ADR, in the pull
  request that implements it.
- The GPU, temperature and fan pages bundle SVGs. The fan icon is new artwork and needs owner
  review.
