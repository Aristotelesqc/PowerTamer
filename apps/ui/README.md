# PowerTamer settings window

The Windows 11 settings window opens on Status, with General, Keep-awake and Tiers in the
navigation pane. It reads the Windows display language on launch and applies the language
reported by the core when General becomes available. Tauri checks for WebView2 `135.0.0.0` or
newer before creating the window. An older or missing runtime gets a localized native dialog
with update instructions.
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
the native title bar with Mica. Main-window permissions cover startup, section access, events
and title updates. The frontend and startup dialogs use [the root Fluent catalogs](../../locales/).

The design token set and runtime accent integration belong to #30. Mock core support belongs to
#50, the real core connection to #15, and the `powertamer-elevated` crate to the work after ADR 0007.

## First settings pages

Start the [mock core](../../docs/core-pipe-mock.md) in a separate terminal, then open the Tauri
development window. Each of the four pages uses its own section snapshot. To exercise
read-only states, restart the mock with `--mock-state=<section>=<state>`; use `keepAwake` on the
command line for the Keep-awake page. The window displays simulated provenance and keeps the
selected page when reconnecting. Reconnect reads fresh values before accepting another edit.

- **Status** shows the reported observations and effective tier/control as text, with a separate
  line for applied-setting evidence. Unknown observations stay unknown.
- **General** offers the Windows language or the two shipped catalog languages, and preserves any
  other language tag reported by the core. An unavailable row explains that the contract has no
  startup setting. The tray visibility field is outside this page slice.
- **Keep-awake** shows the preference and the separately reported detections of competing tools.
  The preference does not establish that a Windows power request is active.
- **Tiers** offers the enable switch and the ten user-settable numbers from ADR 0004. A numeric
  draft is separate from the confirmed value until Apply. The UI shows the documented input
  bounds and minimum entry/exit gaps, and the core validates each change. Presets and runtime
  actions are outside this page slice.

Reset removes an explicit baseline override with `inherit`. For the Away timeout, the resulting
null value means the core follows Windows. These pages have no transient field that uses
`release`. A stale revision refreshes the affected section. An interrupted write requires a
fresh read, and the window never automatically resends the write.

Section text is split into English and French Fluent files. The native `keep-awake.ftl` has an
exact signature for the Windows power-request reason, so the page uses `keep-awake-settings.ftl`.

## Primitive component preview

Run `pnpm --dir apps/ui run dev` and open `http://localhost:1420/?preview=primitives`.
The preview defaults to long French labels. Append `&lang=en` for English. To open the same preview
in the Tauri development window, set `$env:VITE_PRIMITIVE_PREVIEW = '1'` before running
`pnpm --dir apps/ui exec tauri dev`. The preview and its English and French catalogs
(`locales/<locale>/ui-preview.ftl`) are development-only: only the preview imports them, so the
production build leaves them out. Shared window strings use `locales/<locale>/ui.ftl`.

Use the OS theme and contrast settings for light, dark, Aquatic, Desert, Dusk and Night sky. Check
with Windows animation effects off and with increased Windows text size. Compare each sample with
the [pinned WinUI 3 Gallery](https://github.com/microsoft/WinUI-Gallery/tree/6da9e3ab57e4bdfd00082d47b151ac96b5d7ce9a)
in light, dark and high contrast. Tab and Shift+Tab through the preview, hover and press the
interactive samples, and check names, states and notice announcements with Narrator. The preview
uses the document's existing text-scale opt-in, which requires support in the WebView2 runtime.

The tables record source-based differences. Side-by-side Gallery, Windows appearance and
Narrator checks are pending.

### NavigationView

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| NavigationView in the left pane, NavigationViewItem | [NavigationView theme resources](../../docs/references/winui3/microsoft-ui-xaml/NavigationView/NavigationView_themeresources.xaml), [keyboard accessibility](../../docs/references/winui3/windows-design-docs/accessibility/keyboard-accessibility.md) | A named navigation landmark and list use buttons to activate in-window destinations. Tab enters at the current enabled destination or the first enabled item. Up and Down move focus without changing the destination, and Home and End move to the first or last enabled item. The pane and its shell integration are composed separately. |

### SettingsCard

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Community Toolkit SettingsCard | [SettingsCard template](../../docs/references/winui3/community-toolkit/SettingsCard/SettingsCard.xaml) | A named section hosts independently focusable controls. The action wraps according to available space and text size, and the leading icon stays visible at narrow widths. This preserves the header and control at larger text sizes. |

### Button

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Button, AccentButtonStyle, SubtleButtonStyle | [Button theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Button_themeresources.xaml), [common theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Common_themeresources_any.xaml) | A directional border approximates WinUI's elevation brush. The subtle variant uses the PowerTamer accent text token, as specified by `DESIGN.md`. Labels can wrap to accommodate long translations and text scaling. |

### ToggleSwitch

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| ToggleSwitch | [ToggleSwitch theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/ToggleSwitch_themeresources.xaml), [high contrast themes](../../docs/references/winui3/windows-design-docs/accessibility/high-contrast-themes.md) | The visual state label appears before the track per `DESIGN.md`. The native checkbox supplies Space activation and the checked state. Enter activates the same input. Pointer activation uses the label's normal click behavior. The thumb and text also show state without relying on the accent color. |

### InfoBar

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| InfoBar, informational through error severity | [InfoBar theme resources](../../docs/references/winui3/microsoft-ui-xaml/InfoBar/InfoBar_themeresources.xaml), [high contrast themes](../../docs/references/winui3/windows-design-docs/accessibility/high-contrast-themes.md) | Local SVGs represent the severity and dismiss symbols at the WinUI icon size. Text updates use polite `status` regions, with `alert` reserved for critical notices. The optional action and dismiss buttons stay outside the live regions. Keep the component mounted with `open={false}` to announce a later reveal. On dismiss, the caller supplies a focus destination before closing the notice. |
