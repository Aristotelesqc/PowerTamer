# PowerTamer UI Stack Verification Prototype (Issue #29)

Isolated exploratory prototype verifying all open technical points for `powertamer-ui`
under [ADR 0001](../../docs/adr/0001-ui-stack.md),
[ADR 0002](../../docs/adr/0002-css-architecture.md), and
[ADR 0003](../../docs/adr/0003-interface-language.md).

## Installed Versions

### Frontend (`pnpm-lock.yaml`)

- `svelte`: `5.59.2` (`runes: true`, `fragments: 'tree'`)
- `@sveltejs/vite-plugin-svelte`: `7.3.2`
- `svelte-check`: `4.7.9`
- `vite`: `8.4.0`
- `typescript`: `5.9.3`
- `@tauri-apps/api`: `2.13.0`
- `@tauri-apps/cli`: `2.13.0`
- `uplot`: `1.6.32`
- `@fluent/bundle`: `0.19.1`
- `stylelint`: `18.1.0`
- `stylelint-config-standard`: `41.1.0`
- `stylelint-config-html`: `2.0.0`
- `stylelint-declaration-strict-value`: `1.13.0`

### Rust (`src-tauri/Cargo.lock`)

- `tauri`: `2.13.0` (`tauri-build`: `2.8.0`)
- `window-vibrancy`: `0.6.0`
- `windows`: `0.61.3` (`Foundation`, `UI_ViewManagement`)
- `fluent-bundle`: `0.16.0` (`fluent-syntax`: `0.12.0`, `unic-langid`: `0.9.6`)

## Commands

Run from the repository root:

```sh
pnpm --dir prototypes/ui-stack-check install --frozen-lockfile
pnpm --dir prototypes/ui-stack-check run lint
pnpm --dir prototypes/ui-stack-check run check
pnpm --dir prototypes/ui-stack-check run build
cargo fmt --manifest-path prototypes/ui-stack-check/src-tauri/Cargo.toml --check
cargo clippy --manifest-path prototypes/ui-stack-check/src-tauri/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path prototypes/ui-stack-check/src-tauri/Cargo.toml --locked
pnpm --dir prototypes/ui-stack-check exec tauri build --no-bundle
```

To launch interactively on Windows 11:

```sh
pnpm --dir prototypes/ui-stack-check exec tauri dev
```

> **Windows `MAX_PATH` note:** In deep worktree paths (> ~110 chars), `link.exe` can hit Windows
> `MAX_PATH` (260 chars, `LNK1104`) on `src-tauri/target/`. Setting `CARGO_TARGET_DIR` (or passing
> `--target-dir`) to a shorter path avoids the limit without changing the project configuration.

## Verification Matrix (Issue #29)

Use [LIVE-CHECK.md](LIVE-CHECK.md) to collect a JSON report from the packaged executable and
complete the visual checks. The matrix records the original build-time evidence.

| # | Point | Verification Scope | Status |
|---|---|---|---|
| 1 | Tauri 2 + strict CSP (`require-trusted-types-for 'script'; trusted-types 'none'`), `withGlobalTauri: false`, `freezePrototype: true`, minimal `capabilities/main.json` | Config compiled & packaged into `.exe`; `dist/assets/*.js` scanned for DOM/eval sinks (0 assignments, only Svelte's property exclusion check); WebView2 runtime enforcement requires live launch | Build PASS / Live launch `NEEDS_LIVE_CHECK` |
| 2 | Svelte 5 (`runes: true`, `fragments: 'tree'`, zero `{@html}`) | `svelte-check --fail-on-warnings` (0 errors, 0 warnings) + bundle scan confirms tree-based DOM creation | PASS (static) / Live launch `NEEDS_LIVE_CHECK` |
| 3 | Runtime Windows accent ramp via `windows` (`UISettings` + `ColorValuesChanged`) | Compiled with `windows 0.61.3`, `accent-changed` event + CSS custom property injection; live color change requires Windows 11 GUI session | Compile PASS / Live OS event `NEEDS_LIVE_CHECK` |
| 4 | uPlot `~1 Hz` stream over `tauri::ipc::Channel`, `<figure>`/`<figcaption>`, Pause/Resume, `<details>` table, CSS in `@layer components` | `uPlot.min.css` verified inlined inside `@layer components` before `telemetry-chart.css` in `dist/assets/*.css`; `svelte-check` verified `<figcaption>` direct child; live 1 Hz canvas draw requires GUI launch | Build PASS / Live canvas `NEEDS_LIVE_CHECK` |
| 5 | Mica + native title bar (`decorations: true`) + no white flash (`transparent: true`, `visible: false`, `apply_mica`, `show()` after mount) | Compiled with `window-vibrancy 0.6.0` + `core:window:allow-show` capability; visual transparency/flash check requires Windows 11 GUI session | Compile PASS / Visual `NEEDS_LIVE_CHECK` |
| 6 | `<meta name="text-scale" content="scale">`, no `font-size` on `html`/`:root`, `rem`, logical properties, `@media (forced-colors: active)` | Stylelint enforces logical properties and token usage; Windows text-scale & High Contrast visual check requires Windows 11 GUI session | Lint PASS / Visual `NEEDS_LIVE_CHECK` |
| 7 | Svelte `@layer views` preprocessor (`svelte.config.js`) with nesting, `@container`, `@media`, `@keyframes` | Verified in both `vite dev` transform output and `dist/assets/*.css` production bundle | PASS |
| 8 | Vite `@import "…" layer(…)` inlining with `build.cssCodeSplit: false` | Verified single CSS bundle (`dist/assets/style-*.css`) containing `reset`, `tokens`, `base`, `components`, `views`, `utilities`, and `@property` | PASS |
| 9 | Stylelint 18 + `stylelint-config-standard` + `stylelint-config-html` + `stylelint-declaration-strict-value` + `no-unknown-custom-properties` (`referenceFiles`) | All 4 plugins compatible with Stylelint 18.1.0 with zero peer-dep workarounds; `referenceFiles` resolves both `tokens.css` custom properties and `properties.css` `@property` rules | PASS |
| 10 | Shared Fluent catalogs (`locales/{en,fr}/proto.ftl`) in Rust (`fluent-bundle`) & TS (`@fluent/bundle`) | Rust `cargo test` passes EN/FR AST key + placeholder parity and plural rules (`count = 1` vs `2`); JS `@fluent/bundle` compiled cleanly; live EN<->FR toggle requires GUI session | Build + Test PASS / Live toggle `NEEDS_LIVE_CHECK` |
| 11 | WebView2 minimum version check (`tauri::webview_version()` vs `135.0.0.0`) | Unit tests verify floor comparison and localized error formatting; live runtime readback requires GUI session | Build + Test PASS / Live readback `NEEDS_LIVE_CHECK` |

## Findings for ADR / Spec Notes

- **Vite 8 minifier**: Vite `8.4.0` removes bundled `esbuild`; `build.minify: 'esbuild'` fails without an explicit `esbuild` dependency. Using `build.minify: !process.env.TAURI_ENV_DEBUG` selects Vite 8's built-in `oxc` minifier cleanly.
- **Stylelint 18 + `@property`**: Adding `src/styles/properties.css` alongside `src/styles/tokens.css` in `referenceFiles` lets core `no-unknown-custom-properties` validate `@property` custom properties without extra plugins.
- **Svelte `<figcaption>` rule**: Svelte 5 `a11y_figcaption_parent` requires `<figcaption>` to be a direct child of `<figure>`, so caption layout cannot wrap `<figcaption>` in a flex header `<div>`.
- **Simulated telemetry scope**: The telemetry stream in this prototype emits simulated test waveform data (`cpuWatts`, `gpuWatts`, `tier`) to verify the `tauri::ipc::Channel` pipeline and uPlot rendering — never real hardware telemetry. `subscribe_telemetry` returns a generation-scoped `subscription_id` (`u64`) passed to `stop_telemetry(subscription_id)` so a late cleanup for an older subscription cannot stop a newer stream. Because the prototype worker drops its mutex before invoking `emit`, a single in-flight sample released just before pause or stop can still finish emitting in this isolated prototype, while production uses [ADR 0006](../../docs/adr/0006-contracts-protocol-mock.md)'s subscription IDs and strict demand-driven lifetime.
- **Physical Fluent ID mapping (`section-key` <-> ADR 0003 logical `section.key`)**: [ADR 0003](../../docs/adr/0003-interface-language.md) names translation namespaces logically with dots (`section.key`, e.g. `common.window-title`, `telemetry.pause`, `status.rust-banner`). In Fluent `.ftl` syntax, `.` denotes a message attribute (`message-id.attribute-id`), and message identifiers only permit `[a-zA-Z0-9_-]`. Physical keys in `locales/{en,fr}/proto.ftl` therefore map the logical `section.key` namespace to hyphen-separated IDs `section-key` (for example `common-window-title`, `bootstrap-error-timeout`, `telemetry-pause`).
