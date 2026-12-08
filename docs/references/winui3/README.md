# WinUI 3 & Windows 11 Design Reference (Vendored Read-Only Subset)

Synced on `2026-12-08T00:29Z` via [`tools/sync-winui-ref.ps1`](../../../tools/sync-winui-ref.ps1) so every agent and developer can inspect official WinUI 3 theme resources, control templates, and Windows 11 design guidance offline across all worktrees.

## Provenance & Licenses

| Directory | Upstream Repository | Pinned Commit SHA | License | Scope |
|---|---|---|---|---|
| `microsoft-ui-xaml/` | <https://github.com/microsoft/microsoft-ui-xaml> | `1ebb3b1bdf3b2e72b86b2b0fde9ab332fe4ac36e` | MIT ([`LICENSE-MIT-microsoft-ui-xaml.txt`](LICENSE-MIT-microsoft-ui-xaml.txt)) | 85 `controls/dev/**/*_themeresources*.xaml` files (excluding `TestUI`, `_perf*`, `*_v1.xaml`), including `Common_themeresources_any.xaml`; 12 MenuFlyout C++ sources under `dxaml/xcp/dxaml/lib/` (`MenuFlyout`, `MenuFlyoutPresenter`, `MenuFlyoutItem`, `ToggleMenuFlyoutItem` and the two item automation peers) |
| `community-toolkit/` | <https://github.com/CommunityToolkit/Windows> | `a43f66a811a798f1294c1a36a8fff60c6cd7dc2d` | MIT ([`LICENSE-MIT-community-toolkit.md`](LICENSE-MIT-community-toolkit.md)) | `SettingsCard.xaml`, `SettingsExpander.xaml`, `Themes/Generic.xaml` |
| `windows-design-docs/` | <https://github.com/MicrosoftDocs/windows-dev-docs> | `a3812316d9d6678be4e526ffb4b1c4f3958d956d` | CC-BY-4.0 ([`LICENSE-CC-BY-4.0-windows-dev-docs.txt`](LICENSE-CC-BY-4.0-windows-dev-docs.txt)) | Windows 11 design guidance (`motion/`, `signature-experiences/`, `style/`, `layout/`, `accessibility/`, `app-settings/`, `iconography/`, `design-principles.md`, `guidelines-overview.md`), plus `controls/menus-and-context-menus.md` from `hub/apps/develop/ui/controls/` |

### Attribution Notices

- `microsoft-ui-xaml` files: Copyright (c) Microsoft Corporation, licensed under the MIT License.
- `CommunityToolkit/Windows` files: Copyright (c) .NET Foundation and Contributors, licensed under the MIT License.
- `MicrosoftDocs/windows-dev-docs` files: Copyright (c) Microsoft Corporation, licensed under CC-BY-4.0.

## Rules

1. **Read-only:** never hand-edit any file under `docs/references/winui3/`.
2. **Never copy XAML or C++ into app code:** the MenuFlyout C++ sources document behaviour the templates leave to code, such as when the check and icon columns are reserved; read them, do not port them line by line. PowerTamer's settings window uses plain HTML, modern CSS, and Svelte 5 ([ADR 0001](../../adr/0001-ui-stack.md), [ADR 0002](../../adr/0002-css-architecture.md)).
3. **Extract only what PowerTamer uses:** copy verified token values, dimensions, states, and motion timings needed by PowerTamer into `DESIGN.md` and `tokens.css`, keeping `DESIGN.md` lean and free of unused WinUI controls.
4. **Refresh only in a dedicated PR:** bump pinned SHAs by updating and running `tools/sync-winui-ref.ps1` in its own pull request.
