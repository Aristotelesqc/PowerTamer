# PowerTamer settings window

This Windows 11 shell displays a localized title and one placeholder line. It reads the Windows
display language on launch. Tauri checks for WebView2 `135.0.0.0` or newer before creating the
window. An older or missing runtime gets a localized native dialog with update instructions.
The window stays hidden until the frontend mounts. If startup fails or takes more than 10 seconds,
the process shows a localized native error and exits after the dialog is dismissed.

## Develop and build

Use Node from [`.node-version`](../../.node-version) and Rust from
[`rust-toolchain.toml`](../../rust-toolchain.toml). Node 26 does not bundle Corepack. Run
`npm install --global pnpm@10.28.0` to install the version in `package.json`. Run the
[UI checks](../../AGENTS.md#build-and-test) from the repository root. `pnpm --dir apps/ui exec tauri dev`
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
the native title bar with Mica. The two window permissions read shell state and report the
frontend startup outcome. The frontend and startup dialogs use [the root Fluent catalogs](../../locales/).

The design token set and runtime accent integration belong to #30. Mock core support belongs to
#50, the real core connection to #15, and the `powertamer-elevated` crate to the work after ADR 0007.
