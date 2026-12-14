# PowerTamer Icons

## Layout

- `app/` — Full-colour app icon SVGs (`app-<size>.svg`). Never tinted.
- `app-mock/` — Full-colour purple mock app icon SVGs (`app-mock-<size>.svg`) for non-`stable` (`--mock-pipe`) windows. Never tinted.
- `tray/` — Tray state glyphs (`tray-enabled-<size>.svg`, `tray-disabled-<size>.svg`, and simulated-instance `tray-mock-enabled-<size>.svg`, `tray-mock-disabled-<size>.svg`), badge overlays (`badge-<kind>-<size>.svg`), ring eraser masks (`badge-ring-<size>.svg`), and `themes.json`.
- `menu/` — Tray menu command icons copied unchanged from Fluent UI System Icons (`<name>_<size>_regular.svg`, MIT, see its README). Rendered as white alpha masks.
- `build/` — Standalone Rust rasterizer crate (`powertamer-icon-build`).
- `generated/` — Rendered app and tray PNGs, `menu/` command icon masks, `app/powertamer.ico`, `brand/` banner and social preview PNGs, and `manifest.json` produced by the build tool.

## Rules

- Every file in `generated/` comes from `powertamer-icon-build` and is never edited by hand.
- When you change a source SVG, `themes.json`, or a source under [`../brand/`](../brand/), rerun the tool and commit the source and `generated/` changes together.

## Commands

Rebuild `generated/` and run the tint composition check:

```sh
cargo run --release --manifest-path assets/icons/build/Cargo.toml
```

Verify `generated/` matches the sources byte for byte (used in CI with `--locked`):

```sh
cargo run --release --locked --manifest-path assets/icons/build/Cargo.toml -- --check
```

## App ICO Sizes

`generated/app/powertamer.ico` contains 14 PNG entries in ascending order. Each target size uses the matching `app-<size>.svg`, or scales down the smallest larger source SVG when no exact source exists. Adding a hand-tuned `app-<size>.svg` later picks it up automatically.

| Target size (px) | Source SVG | Notes |
| ---: | --- | --- |
| 16 | `app-16.svg` | Hand-tuned |
| 20 | `app-24.svg` | Scaled down, not hand-tuned yet |
| 24 | `app-24.svg` | Hand-tuned |
| 30 | `app-32.svg` | Scaled down, not hand-tuned yet |
| 32 | `app-32.svg` | Hand-tuned |
| 36 | `app-48.svg` | Scaled down, not hand-tuned yet |
| 40 | `app-48.svg` | Scaled down, not hand-tuned yet |
| 48 | `app-48.svg` | Hand-tuned |
| 60 | `app-256.svg` | Scaled down, not hand-tuned yet |
| 64 | `app-256.svg` | Scaled down, not hand-tuned yet |
| 72 | `app-256.svg` | Scaled down, not hand-tuned yet |
| 80 | `app-256.svg` | Scaled down, not hand-tuned yet |
| 96 | `app-256.svg` | Scaled down, not hand-tuned yet |
| 256 | `app-256.svg` | Master vector |

## How the Core Uses the Tray Layers

The core does not rasterize SVGs at runtime. Instead, it composites the pre-rendered white-alpha layers in `generated/tray/` at the target DPI size:

1. Tint each role layer (`<stem>.<role>.png`) with that role's colour for the active theme, taking the `accent` colour from the Windows accent colour (issue #14).
2. Sum the tinted layers additively (never with `"over"`), because each layer already encodes its exact occluded coverage.
3. If a badge is active, erase `badge-ring-<size>.png` from the composed glyph using `destination-out`, then draw the composed badge on top using `"over"`.

## Brand Outputs

`powertamer-icon-build` also renders the README banners (`generated/brand/banner-light.png`, `banner-light@2x.png`, `banner-dark.png`, `banner-dark@2x.png`) and the GitHub social preview (`generated/brand/social-preview.png`) from [`../brand/`](../brand/) by injecting `app/app-256.svg` into each brand SVG's icon placeholder and using only the bundled Selawik fonts, recording them in `generated/manifest.json` and `--check`. See [`../brand/README.md`](../brand/README.md) for details.

## Why `resvg`

`powertamer-icon-build` depends only on `resvg` (bringing `usvg` and `tiny-skia`) because it is pure Rust, builds on the same Rust toolchain as the core, produces byte-identical outputs on the tested Windows build and Windows CI environment (cross-platform byte identity across other operating systems or architectures is not yet tested), and requires no system graphics or SVG library.
