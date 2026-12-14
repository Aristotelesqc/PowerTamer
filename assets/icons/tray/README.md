# PowerTamer Tray Glyphs: States, Badges, and Sizes

Pure vector SVG sources for every PowerTamer notification-area state across 16, 20, 24, and 32 px (100 %, 125 %, 150 %, and 200 % Windows DPI scaling). Every source file uses uppercase dark-taskbar hex literals as semantic colour roles mapped in `themes.json`, contains unique IDs, uses no filters, raster images, or external references, and keeps all comments in English.

The tray icon does not show the power tier (Active, Away, Drowsy): anyone looking at the taskbar is at the PC in the Active tier, so Away and Drowsy glyphs would almost never be seen. The icon uses only two base glyphs — `tray-enabled-<size>.svg` and `tray-disabled-<size>.svg` — plus at most one badge. The tier is named in words in the tray tooltip and shown in the settings window; a manual tier override, used for debugging, does not change the glyph either.

## Composition Rule

The build tool (`powertamer-icon-build`) isolates the colour-role hex literals from `themes.json` to pre-render white-alpha role layers and ring eraser masks under `generated/tray/`, and the core composes those pre-rendered layers at runtime (see [../README.md](../README.md#how-the-core-uses-the-tray-layers) for the runtime composition steps). Each tray icon combines one **state glyph** (`tray-enabled-<size>.svg` or `tray-disabled-<size>.svg`) and zero or one **badge** (`badge-<kind>-<size>.svg`) at the same pixel size:

1. **Authoring & theme mapping:** Source SVGs use the dark-theme role hex literals in `themes.json`, which the build tool maps across themes (`dark`, `light`, `hc-white`, and `hc-black`) during its composition check.
   - All internal SVG `<mask>` shapes and the `badge-ring-<size>.svg` eraser files use the CSS keywords `white` and `black` rather than `#FFFFFF` / `#000000`, so role tokenization can never accidentally affect luminance masks when mapping the `badgeSymbol` role (`#000000` -> `#FFFFFF` in `light` and `hc-white`).
   - Filled badges (Error, Warning, Read-only padlock keyhole) cut their interior symbols out transparently via `<mask>` rather than painting `#000000`. On dark and light taskbars the taskbar surface shows through with high contrast; in single-colour high-contrast themes (`hc-white` and `hc-black`), the cut-out remains transparent instead of collapsing into a solid blob.
2. **State only (no active badge):** Compose the pre-rendered role layers for `tray-enabled-<size>` or `tray-disabled-<size>` directly.
3. **State + badge:**
   - **Step 1 (Ring cut):** Erase the composed state glyph wherever `badge-ring-<size>.png` is opaque (`destination-out` alpha compositing). This leaves a clean transparent moat around the badge slot regardless of taskbar theme or wallpaper.
   - **Step 2 (Badge overlay):** Draw the composed `badge-<kind>-<size>` layers on top (`source-over`).
4. **Compatibility with both states (Enabled and Disabled):**
   - The badge slot occupies the bottom-right corner only.
   - The lightning bolt stays fully readable on Enabled (zero pixels clipped at 24 px; at most a corner graze on one pixel of the lower-right slant at 16/20/32 px, leaving every bolt tip intact).
   - The Disabled diagonal slash remains clearly visible across the top-left 60 % of the icon (crossing the top-left cube corner and the full lightning bolt) even when a badge erases the bottom-right corner.

### Mock tray glyphs

`tray-mock-{enabled,disabled}-<size>.svg` uses `mockFill` (`#744DA9`) for the filled purple cube,
`line` for the cube edges and disabled slash, and `mockBolt` for the fixed yellow bolt (`#FCE100`).
The generator tokenizes `#FCE100` as `mockBolt` in mock tray sources before substituting the
theme roles. Use the `caution` literal `#FCE100` only for the shared Warning badge source.
The bolt and purple fill have **4.71:1** contrast on both light and dark taskbars. Against the
reference taskbar backgrounds the fill has **2.62:1** contrast in dark and **5.60:1** in light.
The cube outline provides the edge contrast listed for `line` below.

Contrast Themes use a separate `<stem>.hc.png` silhouette with a transparent bolt. The SVG
bolt's `data-hc-transform` scales the 16 and 20 px cutouts and positions each size clear of the
shared badge halo. The same silhouette and disabled slash apply with or without a badge. The
solid cube and the cutout have **21.00:1** contrast on the reference `hc-white` and `hc-black`
backgrounds. Windows supplies the foreground and background in runtime Contrast Themes.

## Badge Priority Order

At most one badge is shown at a time. When multiple conditions apply, the core picks the highest-priority (lowest-numbered) badge:

| Priority | File prefix | Meaning | Shape | Colour role |
| ---: | --- | --- | --- | --- |
| 1 | `badge-error` | Unrecoverable / active error | Filled circle with transparent cut-out **✕** | `critical` (`#FF99A4` / `#C42B1C`) |
| 2 | `badge-warning` | Conflict, yielded setting, or degraded mode | Filled rounded triangle with transparent cut-out **!** | `caution` (`#FCE100` / `#9D5D00`) |
| 3 | `badge-readonly` | Another tool owns the setting or multiple interactive sessions | Padlock (open shackle arch + body with cut-out keyhole) | `line` (`#E5E7EB` / `#1F1F1F`) |
| 4 | `badge-paused` | Automation paused | Two rounded vertical bars | `line` (`#E5E7EB` / `#1F1F1F`) |
| 5 | `badge-keepawake` | Display or system keep-awake held | Outlined open eye with filled pupil | `line` (`#E5E7EB` / `#1F1F1F`) |

Badges 1–2 use filled geometric signal containers (circle vs triangle) with cut-out symbols; badges 3–5 use direct, line-coloured silhouettes framed by the transparent ring moat.

## Greyscale and High-Contrast Distinguishability

Both state glyphs and every badge differ by **shape and silhouette**, not by colour alone, so every state remains distinguishable in a 16 px greyscale render and in single-colour high-contrast themes (`hc-white` on `#000000`, `hc-black` on `#FFFFFF`):

- **State glyphs:**
  - **Enabled:** Full-size solid filled lightning bolt inside the cube.
  - **Disabled:** Enabled glyph crossed by a full-diagonal top-left to bottom-right slash with a transparent gap cut on both sides of the slash.
- **Badges (five distinct outer silhouettes at 16 px):**
  - **Error:** Round filled disc with diagonal **✕** cut-out.
  - **Warning:** Pointed filled triangle with vertical **!** cut-out.
  - **Read-only:** Padlock silhouette (arched shackle with open loop over rectangular body + cut-out keyhole).
  - **Paused:** Twin thick vertical bars (`2 × 5 px` at 16 px) with a clean `1 px` central gap — twice the weight of the cube lines and isolated by the ring moat.
  - **Keep-awake:** Horizontal almond eye outline with a central solid pupil and open sclera gap all around.

## Changes by Size

| Property | 16 px (100 %) | 20 px (125 %) | 24 px (150 %) | 32 px (200 %) |
| --- | --- | --- | --- | --- |
| Primary stroke | `1 px` on `.5` centers | `1 px` on `.5` centers | `1.5 px` on `.75`/`.25` centers | `2 px` on integer centers |
| Outer cube bounds | `[1, 15] × [1, 15]` (depth 2) | `[1, 19] × [1, 19]` (depth 3) | `[1, 23] × [1, 23]` (depth 3) | `[2, 30] × [2, 30]` (depth 4) |
| Inner back edges (`#5E626A`) | Dropped for clarity | Dropped for clarity | `1 px` on `.5` centers (`x=4.5, y=19.5`) | `1 px` on `.5` centers (`x=6.5, y=25.5`) |
| Enabled bolt bounds | `6 × 9 px`, center `(7.5, 8.5)` | `8 × 12 px`, center `(9, 11)` | `10 × 15 px`, center `(11, 13)` | `12 × 18 px`, center `(15, 17)` |
| Disabled slash & side gap | `1 px` stroke, `1 px` gap each side (`mask 3 px`) | `1 px` stroke, `1 px` gap each side (`mask 3 px`) | `1.5 px` stroke, `1.5 px` gap each side (`mask 4.5 px`) | `2 px` stroke, `2 px` gap each side (`mask 6 px`) |
| Badge slot (`D`, center) | `7 px` at `(12.5, 12.5)` | `9 px` at `(15.5, 15.5)` | `10 px` at `(19, 19)` | `14 px` at `(25, 25)` |
| Badge ring (`R_ring`, moat) | `r = 4.5 px` (`1 px` moat) | `r = 5.5 px` (`1 px` moat) | `r = 6.5 px` (`1.5 px` moat) | `r = 9 px` (`2 px` moat) |

### Size-specific tuning notes

- **16 px:** `tray-enabled-16.svg` uses `1 px` primary strokes on `.5` centers with inner back edges dropped for clarity and a `6 × 9 px` bolt centered at `(7.5, 8.5)`, keeping the `(12.5, 12.5)` `r = 4.5` badge slot clear. Warning `!` and Paused bars sit on exact integer pixel edges.
- **20 px:** New grid-fitted intermediate size (`1 px` strokes on `.5` centers, `[1, 19]` outer bounds, `8 × 12 px` bolt — exact arithmetic midpoint between 16 and 24 px). Inner back edges are dropped because `BTL–BBL` (`x = 4.5`) would sit flush against the bolt's left tip (`x = 5`), keeping the `(15.5, 15.5)` `r = 5.5` badge slot clear.
- **24 px:** `tray-enabled-24.svg` uses `1.5 px` primary strokes on `.75`/`.25` centers and `1 px` inner back edges on `.5` centers (`x = 4.5, y = 19.5`) masked cleanly behind the bolt using CSS `white`/`black` `<mask>` keywords for build-tool safety. The `10 px` badge slot at `(19, 19)` with `r = 6.5` ring clears the entire 24 px bolt without clipping a single pixel.
- **32 px:** New exact 2× scaling of the 16 px silhouette on integer centers (`2 px` strokes aligned to `[2, 30]`, matching `app-32.svg`), with `1 px` recessed inner back edges added on `.5` centers (`x = 6.5, y = 25.5`) and masked cleanly behind the integer-aligned `12 × 18 px` bolt.

## Contrast Summary (WCAG 2.1 Relative Luminance)

| Role | Dark (`#202020` ground) | Light (`#F3F3F3` ground) | `hc-white` (`#000000`) | `hc-black` (`#FFFFFF`) |
| --- | --- | --- | --- | --- |
| `line` | `#E5E7EB` (**13.16:1**) | `#1F1F1F` (**14.85:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `accent` | `#60CDFF` (**9.06:1**) | `#0078D4` (**4.08:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `critical` (Error badge + cut-out ✕) | `#FF99A4` (**8.03:1**) | `#C42B1C` (**5.10:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `caution` (Warning badge + cut-out `!`) | `#FCE100` (**12.35:1**) | `#9D5D00` (**4.73:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `backEdges` (24/32 px depth cue) | `#5E626A` (2.66:1, recessed) | `#9498A0` (2.61:1, recessed) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
