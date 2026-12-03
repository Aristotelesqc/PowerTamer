# PowerTamer settings window

This Windows 11 shell displays a localized title and one placeholder line. It reads the Windows
display language on launch. Tauri checks for WebView2 `135.0.0.0` or newer before creating the
window. An older or missing runtime gets a localized native dialog with update instructions.

## Develop and build

Use Node from [`.node-version`](../../.node-version), pnpm from `package.json`, and Rust from
[`rust-toolchain.toml`](../../rust-toolchain.toml). Run the [UI checks](../../AGENTS.md#build-and-test)
from the repository root. `pnpm --dir apps/ui exec tauri dev` opens the development window.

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
the native title bar with Mica. The two window permissions read shell state and reveal the window
after Svelte mounts. The frontend and startup dialog use [the root Fluent catalogs](../../locales/).

The design token set and runtime accent integration belong to #30. Mock core support belongs to
#50, the real core connection to #15, and the `powertamer-elevated` crate to the work after ADR 0007.
