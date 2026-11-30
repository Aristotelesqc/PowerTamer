# PowerTamer Tray Glyphs: States, Badges, and Sizes

Pure vector SVG sources for every PowerTamer notification-area state across 16, 20, 24, and 32 px (100 %, 125 %, 150 %, and 200 % Windows DPI scaling). Every source file uses uppercase dark-taskbar hex literals as semantic colour roles mapped in `themes.json`, contains unique IDs, uses no filters, raster images, or external references, and keeps all comments in English.

## Composition Rule

The core renders a tray icon from one **tier glyph** (`tray-<tier>-<size>.svg`) and zero or one **badge** (`badge-<kind>-<size>.svg`) at the same pixel size:

1. **Theme substitution:** Replace the dark-theme role hex literals in `themes.json` with the target theme (`dark`, `light`, `hc-white`, or `hc-black`).
   - All internal SVG `<mask>` shapes and the `badge-ring-<size>.svg` eraser files use the CSS keywords `white` and `black` rather than `#FFFFFF` / `#000000`, so a literal hex-replacement script can never accidentally corrupt luminance masks when mapping the `badgeSymbol` role (`#000000` -> `#FFFFFF` in `light` and `hc-white`).
   - Filled badges (Error, Warning, Read-only padlock keyhole) cut their interior symbols out transparently via `<mask>` rather than painting `#000000`. On dark and light taskbars the taskbar surface shows through with high contrast; in single-colour high-contrast themes (`hc-white` and `hc-black`), the cut-out remains transparent instead of collapsing into a solid blob.
2. **Tier only (no active badge):** Rasterize the themed `tray-<tier>-<size>.svg` directly.
3. **Tier + badge:**
   - **Step 1 (Ring cut):** Erase the themed tier glyph wherever `badge-ring-<size>.svg` is opaque (`destination-out` alpha compositing, or SVG luminance/alpha masking). This leaves a clean transparent moat around the badge slot regardless of taskbar theme or wallpaper.
   - **Step 2 (Badge overlay):** Draw the themed `badge-<kind>-<size>.svg` on top (`source-over`).
4. **Compatibility with every tier (including Disabled):**
   - The badge slot occupies the bottom-right corner only.
   - The lightning bolt stays fully readable on Active, Away, and Drowsy (zero pixels clipped at 24 px; at most a corner graze on one pixel of the lower-right slant at 16/20/32 px, leaving every bolt tip and the full interior cavity or muted core intact).
   - The Drowsy crescent moon sits in the opposite top-left interior corner and is never touched by the badge ring.
   - The Disabled diagonal slash remains clearly visible across the top-left 60 % of the icon (crossing the top-left cube corner and the full lightning bolt) even when a badge erases the bottom-right corner.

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

Every tier and every badge differs by **shape and silhouette**, not by colour alone, so every state remains distinguishable in a 16 px greyscale render and in single-colour high-contrast themes (`hc-white` on `#000000`, `hc-black` on `#FFFFFF`):

- **Tier glyphs:**
  - **Active:** Full-size solid filled lightning bolt inside the cube.
  - **Away:** Full-size hollow lightning bolt in the same position as Active. At 16 px and 20 px, the bolt is drawn on exact integer pixel boundaries (horizontal/vertical runs and 1:1 / 2:1 steps, `fill-rule="evenodd"`) instead of a stroked diagonal polygon, leaving a crisp, unblurred transparent cavity (`7` clear pixels in a `3 × 5 px` cross at 16 px; `14` clear pixels spanning `3 × 8 px` at 20 px).
  - **Drowsy:** Differs from Away by both silhouette and interior fill:
    - **16 px & 20 px:** Enlarged whole-pixel filled crescent moon in the top-left interior (`4 × 4 px` at 16 px; `5 × 5 px` at 20 px, separated by `1 px` from the cube walls and `≥ 1 px` from the bolt) paired with a smaller, shifted-down compact bolt (`5 × 7 px` vs Away's `7 × 9 px` at 16 px; `6 × 9 px` vs Away's `8 × 12 px` at 20 px) whose interior core is filled in the recessed `backEdges` role (`#5E626A` / `#9498A0`) inside a crisp `1 px` `accent` outline. In dark, light, and greyscale renders this creates a three-step interior ladder (Active bright solid → Drowsy muted mid-grey core + large moon → Away empty transparent cavity); in single-colour high-contrast themes (`hc-white` / `hc-black`), `backEdges` maps to the foreground colour, turning Drowsy's bolt into a compact solid bolt paired with the prominent top-left moon — unmistakable from both Active (full-size solid bolt, no moon) and Away (full-size hollow bolt with open cavity, no moon).
    - **24 px & 32 px:** Full-size hollow outlined lightning bolt plus a filled crescent moon in the top-left interior, with inner back edges masked behind both shapes.
  - **Disabled:** Active glyph crossed by a full-diagonal top-left to bottom-right slash with a transparent gap cut on both sides of the slash.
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
| Active bolt bounds | `6 × 9 px`, center `(7.5, 8.5)` | `8 × 12 px`, center `(9, 11)` | `10 × 15 px`, center `(11, 13)` | `12 × 18 px`, center `(15, 17)` |
| Disabled slash & side gap | `1 px` stroke, `1 px` gap each side (`mask 3 px`) | `1 px` stroke, `1 px` gap each side (`mask 3 px`) | `1.5 px` stroke, `1.5 px` gap each side (`mask 4.5 px`) | `2 px` stroke, `2 px` gap each side (`mask 6 px`) |
| Badge slot (`D`, center) | `7 px` at `(12.5, 12.5)` | `9 px` at `(15.5, 15.5)` | `10 px` at `(19, 19)` | `14 px` at `(25, 25)` |
| Badge ring (`R_ring`, moat) | `r = 4.5 px` (`1 px` moat) | `r = 5.5 px` (`1 px` moat) | `r = 6.5 px` (`1.5 px` moat) | `r = 9 px` (`2 px` moat) |

### Size-specific tuning notes

- **16 px:** `tray-active-16.svg` copies the approved `final/tray-16-dark.svg` verbatim. `tray-away-16.svg` uses an integer whole-pixel compound `<path>` (`7 × 9 px`, center `(7.5, 8.5)`, matching Active's height and center) with horizontal/vertical runs and `1:1`/`2:1` steps enclosing a 7-pixel transparent cavity (`3 × 5 px` cross), eliminating diagonal `1 px` stroke blur. `tray-drowsy-16.svg` pairs a whole-pixel `4 × 4 px` crescent moon in the top-left interior (`[3, 7] × [5, 9]`, `1 px` clear of both cube walls and `≥ 1 px` clear of the bolt) with a smaller, shifted-down `5 × 7 px` bolt (`[5, 10] × [6, 13]`) whose `1 × 3 px` interior core uses `backEdges` (`#5E626A`) inside a `1 px` `accent` outline, keeping the `(12.5, 12.5)` `r = 4.5` badge slot clear. Warning `!` and Paused bars sit on exact integer pixel edges.
- **20 px:** New grid-fitted intermediate size (`1 px` strokes on `.5` centers, `[1, 19]` outer bounds, `8 × 12 px` bolt — exact arithmetic midpoint between 16 and 24 px). Inner back edges are dropped because `BTL–BBL` (`x = 4.5`) would sit flush against the bolt's left tip (`x = 5`) and cross the Drowsy moon. Because `1 px` strokes on diagonal polygons and integer-`y` shelves blurred the same way as at 16 px, `tray-away-20.svg` uses a whole-pixel `8 × 12 px` hollow bolt (center `(9, 11)`, 14-pixel transparent cavity), and `tray-drowsy-20.svg` pairs a whole-pixel `5 × 5 px` top-left crescent moon (`[3, 8] × [6, 11]`) with a smaller, shifted-down `6 × 9 px` bolt (`[6, 12] × [8, 17]`) whose 6-pixel interior core uses `backEdges` (`#5E626A`) inside a `1 px` `accent` outline, keeping the `(15.5, 15.5)` `r = 5.5` badge slot clear.
- **24 px:** `tray-active-24.svg` keeps the exact geometry of `final/tray-24-dark.svg`, changing only `<mask>` internal fills/strokes from hex to CSS `white`/`black` keywords for build-script safety. `tray-away-24.svg` and `tray-drowsy-24.svg` mask the `1 px` inner back edges cleanly behind the outlined bolt and crescent moon. The `10 px` badge slot at `(19, 19)` with `r = 6.5` ring clears the entire 24 px bolt without clipping a single pixel.
- **32 px:** New exact 2× scaling of the 16 px silhouette on integer centers (`2 px` strokes aligned to `[2, 30]`, matching `app-32.svg`), with `1 px` recessed inner back edges added on `.5` centers (`x = 6.5, y = 25.5`) and masked cleanly behind the integer-aligned `12 × 18 px` bolt and crescent moon.

## Contrast Summary (WCAG 2.1 Relative Luminance)

| Role | Dark (`#202020` ground) | Light (`#F3F3F3` ground) | `hc-white` (`#000000`) | `hc-black` (`#FFFFFF`) |
| --- | --- | --- | --- | --- |
| `line` | `#E5E7EB` (**13.16:1**) | `#1F1F1F` (**14.85:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `accent` | `#60CDFF` (**9.06:1**) | `#0078D4` (**4.08:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `critical` (Error badge + cut-out ✕) | `#FF99A4` (**8.03:1**) | `#C42B1C` (**5.10:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `caution` (Warning badge + cut-out `!`) | `#FCE100` (**12.35:1**) | `#9D5D00` (**4.73:1**) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
| `backEdges` (24/32 px depth cue; 16/20 px Drowsy bolt core) | `#5E626A` (2.66:1, recessed) | `#9498A0` (2.61:1, recessed) | `#FFFFFF` (**21.00:1**) | `#000000` (**21.00:1**) |
