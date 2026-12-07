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

## Primitive component preview

Run `pnpm --dir apps/ui run dev` and open `http://localhost:1420/?preview=primitives`.
The preview defaults to long French labels. Append `&lang=en` for English. To open the same preview
in the Tauri development window, set `$env:VITE_PRIMITIVE_PREVIEW = '1'` before running
`pnpm --dir apps/ui exec tauri dev`. The preview and its English and French catalogs
(`locales/<locale>/ui-preview.ftl`) are development-only: only the preview imports them, so the
production build leaves them out. Product strings use `locales/<locale>/ui.ftl`.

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

### SettingsExpander

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Community Toolkit SettingsExpander and WinUI Expander | [SettingsExpander template](../../docs/references/winui3/community-toolkit/SettingsExpander/SettingsExpander.xaml), [SettingsCard template](../../docs/references/winui3/community-toolkit/SettingsCard/SettingsCard.xaml), [Expander theme resources](../../docs/references/winui3/microsoft-ui-xaml/Expander/Expander_themeresources.xaml) | A named disclosure button exposes the confirmed expanded state and can return focus from the panel on collapse. The description and summary are optional text. Header content wraps and the body becomes available immediately on confirmation, with animation limited to the chevron. |

### Select

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| ComboBox | [ComboBox theme resources](../../docs/references/winui3/microsoft-ui-xaml/ComboBox/ComboBox_themeresources.xaml), [Acrylic theme resources](../../docs/references/winui3/microsoft-ui-xaml/Materials/Acrylic/AcrylicBrush_themeresources.xaml) | The customizable native select supplies keyboard selection, type-ahead, the option check and picker placement. The picker uses the documented solid acrylic fallback to keep its surface legible over the window. |

### Slider

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| Horizontal Slider | [Slider theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Slider_themeresources.xaml), [common theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Common_themeresources_any.xaml) | The native range supplies arrow and endpoint controls. Page keys request a configurable number of steps. A persistent localized readout makes the value available without a tooltip and supplies the spoken value with units. The inner thumb changes size immediately on hover and press when motion is enabled. |

### NumberInput

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| NumberBox with inline spin buttons | [NumberBox theme resources](../../docs/references/winui3/microsoft-ui-xaml/NumberBox/NumberBox_themeresources.xaml), [TextBox theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/TextBox_themeresources.xaml), [common theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/Common_themeresources.xaml) | Chromium supplies the numeric editor and inline spin buttons. An invalid draft has a localized inline error. Enter or leaving the field restores the confirmed value and announces a rejected draft in a polite live region. A valid commit reports the requested value to the caller. Escape discards the draft, and an external confirmed-value update supersedes it. Arrow, Page, Home and End work from the confirmed value. Home and End serve as value shortcuts while the number input has focus. |

With the Vite dev server running, use an installed Playwright CLI and Chrome to run the NumberInput
browser regression tests from the repository root.

```sh
playwright-cli -s=number-input open http://localhost:1420/scripts/fixtures/number-input.html --browser=chrome
playwright-cli -s=number-input run-code --filename=apps/ui/scripts/number-input.playwright.js
playwright-cli -s=number-input close
```

### Dialog

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| ContentDialog | [ContentDialog theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/ContentDialog_themeresources.xaml), [keyboard accessibility](../../docs/references/winui3/windows-design-docs/accessibility/keyboard-accessibility.md) | The native modal makes background content inert and restores focus on close. Initial focus goes to the title so users can read long content before acting. There is one close action and an optional primary action. The wide variant uses the design's comparison width, and the dialog and action row adapt to constrained space and large text. |

### PopupMenu

| WinUI counterpart | Pinned references | Deliberate differences |
|---|---|---|
| MenuFlyout, MenuFlyoutItem, ToggleMenuFlyoutItem and RadioMenuFlyoutItem | [MenuFlyout theme resources](../../docs/references/winui3/microsoft-ui-xaml/CommonStyles/MenuFlyout_themeresources.xaml), [RadioMenuFlyoutItem theme resources](../../docs/references/winui3/microsoft-ui-xaml/RadioMenuFlyoutItem/RadioMenuFlyoutItem_themeresources.xaml), [Acrylic theme resources](../../docs/references/winui3/microsoft-ui-xaml/Materials/Acrylic/AcrylicBrush_themeresources.xaml) | The trigger opens an anchored auto popover with a solid surface for predictable contrast. The menu supports arrow and endpoint navigation, locale-aware first-letter cycling and native light dismiss. Disabled items can receive focus so their unavailable state is announced. Tab exits the menu, and Escape and activation return focus to its trigger. |

The wave 2 preview includes collapsed and expanded disclosure headers, picker and menu disabled
states, and standard, wide and close-only dialogs. In the number field, submit an empty value, `9`,
or `13` to see each validation message. Exercise Page Up, Page Down, Home and End on both numeric
controls. Open the menu by pressing Enter, Space, Up or Down and type `e` in the French preview
to cycle through the options beginning with `É`.
