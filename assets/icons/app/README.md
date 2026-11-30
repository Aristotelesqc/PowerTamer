# PowerTamer Final Icon Set

Rendered from the owner's tuned parameters, set in the icon tuner (`tools/icon-tuner/`). All SVGs are pure vector, use two stops per linear gradient, have unique descriptive IDs per file, contain no filters, raster images, or external references, and use English comments only.

## Global Rendering Improvements Over the References

1. **Consistent top-left ambient light on all inner walls.**
   In the tuner's reference 48 px render, all linear gradients run from top-left (`7%, 25%`) to bottom-right (`93%, 75%`), so the glass (`glass-top`, `glass-front`), bevel, rim, and bolt are lighter at the top left. However, the four inner wall gradients (`gb`, `gl`, `gf`, `gr`) put their darker stop at `0%` and their lighter stop at `100%`, making the back, left, floor, and right walls brighten toward the bottom right. All app icons reverse those four pairs so `0%` (top-left) is lighter and `100%` (bottom-right) is darker, using the exact same color stops:
   - Back wall (`wall-back`): `#373A41` -> `#282A2F`
   - Right wall (`wall-right`): `#33363C` -> `#26282D`
   - Left wall (`wall-left`): `#2C2F35` -> `#1F2126`
   - Floor (`wall-floor`): `#22252A` -> `#17191D`
2. **Bolt glow preserved.**
   The three radial glow gradients (`glow-back`, `glow-floor`, `glow-left`) keep the exact 13-stop `#60CDFF` irradiance falloff from `glowSVG()`, scaled cleanly to 256, 48, and 32 px and dropped at 24 and 16 px.

## Changes by Size

### `app-256.svg` (256 px master)

- Exact 16/3× scaling of the orthographic projection (`yaw = 10°`, `tilt = 10°`, `box = 213.33 px`), bolt placement (`size = 0.65`, `depth = 0.98`, `ox = -0.25`, `oy = -0.25`), corner rounding (`r = 1.22 px`), stroke widths (`rim = 10.93 px`, inner/bevel `= 6.11 px`), and radial glow matrices.
- Inner wall gradients reversed to match top-left ambient light.

### `app-48.svg` (48 px, pixel-fitted with glow)

- **Cube grid fit (max vertex delta: 0.46 px):**
  - Outer vertical edges (`FTL–FBL` at `x = 4`, `BTR–BBR` at `x = 44`) and outer top/bottom endpoints (`y = 4, 5, 43, 44`) snapped to integers so the `2 px` rim (adjusted from `2.05 px`) lands crisply on `[3, 45] × [3, 45]`.
  - Inner vertical edges (`BTL–BBL` at `x = 10.5`, `FTR–FBR` at `x = 37.5`) and inner bevel/floor endpoints (`y = 9.5, 10.5, 37.5, 38.5`) snapped to half-pixels so `1 px` interior/bevel strokes (adjusted from `1.15 px`) render sharp.
  - Preserves exact orthographic parallelogram symmetry and the 1 px top/bottom yaw slant (`+1 px` over `33.5 px`).
  - Rounded outer path corners recalculated around the fitted vertices (`r = 0.23 px`).
- **Bolt grid fit (max vertex delta: 0.46 px):**
  - Horizontal waist bars snapped to integers `y = 24` and `y = 26`; tips snapped to `(24.5, 14)` and `(20.5, 36)` for exact point symmetry around `(22.5, 25)` while keeping width (`14 px` vs `13.99 px`) and height (`22 px` vs `21.59 px`).
- **Lighting:** Inner wall gradients aligned to top-left light; radial glow kept and clipped to the fitted wall polygons.

### `app-32.svg` (32 px, pixel-fitted with glow)

- **Cube grid fit (max vertex delta: 0.38 px):**
  - Outer rim set to `1.5 px` (scaled `1.37 px`) on `(2.75, 29.25)` horizontally and `(2.75..3.25, 28.75..29.25)` vertically so the outer boundary sits on exact integers `[2, 30] × [2, 30]`.
  - Preserves exact orthographic parallelogram symmetry, 45° depth diagonals (`±3.75 px`), and a subtle `0.5 px` yaw slant.
  - Inner back corner edges (`x = 6.5`) and front bevel (`x = 25.5`) set to `1 px` at `0.85` opacity (matching the visual weight of the scaled `0.77 px` line without sub-pixel blur).
  - Sub-0.2 px Bezier corner arcs replaced by `stroke-linejoin="round"` on the crisp 6-point silhouette.
- **Bolt grid fit (max vertex delta: 0.45 px):**
  - Horizontal waist bars snapped to integers `y = 16` and `y = 18`; point-symmetric around `(15, 17)` (`9 × 14 px` vs raw `9.33 × 14.39 px`) with clean clearance above the inner floor edge.
- **Lighting:** Inner wall gradients aligned to top-left light; radial glow matrices scaled by `2/3` from 48 px.

### `app-24.svg` (24 px, pixel-fitted and simplified)

- **Cube grid fit (max vertex delta: 0.62 px on `FTL.y`/`BBR.y`, ≤ 0.50 px on all outer corners):**
  - Flattened the sub-pixel `0.51 px` yaw drop so all horizontal and vertical strokes sit on `.5` centers (`2.5, 5.5, 18.5, 21.5`), giving exact `16 × 16 px` front and back faces, 45° `±3 px` depth diagonals, and crisp outer bounds `[2, 22] × [2, 22]` with a `1 px` rim.
  - Front bevel set to `1 px` at `0.8` opacity on `.5` centers.
- **Simplification:**
  - Dropped the bolt glow.
  - Dropped the `#101215` dark inner corner lines because the inner floor line (`y = 18.5`) would run right into the bottom tip of the bolt (`y = 18`). The four shaded inner wall polygons remain, keeping the smoked-glass depth legible.
- **Bolt grid fit (max vertex delta: 0.23 px):**
  - Exact point-symmetric bolt around `(11.5, 12.5)` with `1 px` waist on integers `y = 12` and `y = 13`, preserving full reference size (`7 × 11 px` vs raw `7.00 × 10.80 px`).

### `app-16.svg` (16 px, pixel-fitted and simplified)

- **Cube grid fit (max vertex delta: 0.24 px):**
  - Flattened the `0.34 px` yaw drop so all horizontal and vertical edges sit on `.5` centers (`1.5, 3.5, 12.5, 14.5`), giving `11 × 11 px` front and back faces, 45° `±2 px` depth diagonals, and crisp outer bounds `[1, 15] × [1, 15]` with a `1 px` rim (upgraded from sub-pixel `0.68 px` for sharp edges and full contrast).
  - Front bevel set to `1 px` at `0.7` opacity on `.5` centers.
- **Simplification:**
  - Dropped the bolt glow and dark inner corner lines (which would blur into the bolt at 16 px); kept the four top-left-lit inner wall polygons.
- **Bolt grid fit (max vertex delta: 0.36 px):**
  - Point-symmetric bolt around `(7.5, 8.5)` with crisp `1 px` horizontal waist on integers `y = 8` and `y = 9` (`5 × 7 px` vs raw `4.66 × 7.20 px`), leaving clean padding from every glass edge.

### `tray-16-dark.svg` & `tray-16-light.svg` (16 px tray glyphs)

- **Cube grid fit (max vertex delta: 0.33 px):**
  - Flattened the `0.33 px` yaw drop onto exact `.5` centers (`1.5, 3.5, 12.5, 14.5`) with a crisp `1 px` stroke (`#E5E7EB` dark, `#1F1F1F` light), spanning `[1, 15] × [1, 15]`.
- **Simplification & mask decision:**
  - Dropped the `0.75 px` inner back edges (`BTL–BBL`, `BBL–BBR`, `BBL–FBL`). In the reference, `BTL–BBL` sat `0.33 px` from the bolt's left tip, `BBL–BBR` was pierced directly by the bolt's bottom tip with only a `1 px` slit above `FBL–FBR`, and the `2 px` mask reduced the inner edges to noisy 1–2 px fragments. Dropping them eliminates the noise, so no mask is needed at 16 px.
- **Bolt grid fit (max vertex delta: 0.31 px):**
  - Point-symmetric around `(7.5, 8.5)` at `6 × 9 px` (raw `6.16 × 9.50 px`, where `0.19 px` of the top tip was previously covered by the top-front stroke). Waist edges sit cleanly on integers `y = 8` and `y = 9`; top tip meets the bottom of the top-front stroke (`y = 4`) without bleeding through, and bottom tip clears the bottom stroke by `1 px`.
  - Bolt fill: `#60CDFF` (dark) and `#0078D4` (light).

### `tray-24-dark.svg` & `tray-24-light.svg` (24 px tray glyphs)

- **Cube grid fit (max vertex delta: 0.31 px):**
  - Flattened the `0.53 px` yaw drop onto `.75`/`.25` centers (`1.75, 4.75, 19.25, 22.25`) so the `1.5 px` outer and front strokes (`#E5E7EB` dark, `#1F1F1F` light) align cleanly to integer outer bounds `[1, 23] × [1, 23]` with 45° `±3 px` depth diagonals.
- **Inner edges & mask decision:**
  - Kept the three inner back edges (`#5E626A` dark, `#9498A0` light), adjusted from `1.125 px` to a crisp `1 px` stroke on half-pixels (`x = 4.5`, `y = 19.5`), terminated neatly inside the outer `1.5 px` frame so they never bleed past outer corners.
  - Kept the `2 px` masked gap (`#bolt-gap`) around the bolt because the bolt's lower tip cleanly crosses `BBL–BBR` (`y = 19.5`) while staying `1 px` clear of `BTL–BBL` (`x = 4.5`). The mask opens a crisp halo across the floor line without breaking the left back edge.
- **Bolt grid fit (max vertex delta: 0.34 px):**
  - Point-symmetric around `(11, 13)` at `10 × 15 px` (raw `9.94 × 15.34 px`, where `0.58 px` of the top tip was previously occluded by the top-front stroke). Waist bars sit cleanly on integers `y = 12` and `y = 14`; top tip starts cleanly at `y = 5.5` (bottom edge of `FTL–FTR`).
  - Bolt fill: `#60CDFF` (dark) and `#0078D4` (light).

## Contrast Ratios (WCAG 2.1 Relative Luminance)

Background relative luminances:
- `#FFFFFF`: `L = 1.0000`
- `#F3F3F3`: `L = 0.8963`
- `#202020`: `L = 0.0144`
- `#000000`: `L = 0.0000`

### App Icon Rim (`#7D7F84` -> `#77797E`)

Both gradient stops exceed the 3.0:1 minimum on all four required backgrounds:

| Rim stop | Luminance (`L`) | vs `#FFFFFF` | vs `#F3F3F3` | vs `#202020` | vs `#000000` | Status |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `#7D7F84` (0%, top-left) | `0.2120` | **4.01:1** | **3.61:1** | **4.07:1** | **5.24:1** | Pass (>= 3:1) |
| `#77797E` (100%, bottom-right) | `0.1910` | **4.36:1** | **3.93:1** | **3.74:1** | **4.82:1** | Pass (>= 3:1) |

### Tray Icons (Bolt and Cube Strokes)

| Element | Color | Luminance (`L`) | Taskbar ground | Contrast ratio | Status |
| --- | --- | ---: | --- | ---: | --- |
| Dark tray bolt | `#60CDFF` | `0.5337` | `#202020` | **9.06:1** | Pass (>= 3:1) |
| Light tray bolt | `#0078D4` | `0.1819` | `#F3F3F3` | **4.08:1** | Pass (>= 3:1) |
| Dark tray cube stroke | `#E5E7EB` | `0.7981` | `#202020` | **13.16:1** | Pass (>= 3:1) |
| Light tray cube stroke | `#1F1F1F` | `0.0137` | `#F3F3F3` | **14.85:1** | Pass (>= 3:1) |
| Dark tray inner depth stroke (24 px only) | `#5E626A` | `0.1216` | `#202020` | **2.66:1** | Intentional recessed depth cue |
| Light tray inner depth stroke (24 px only) | `#9498A0` | `0.3129` | `#F3F3F3` | **2.61:1** | Intentional recessed depth cue |
