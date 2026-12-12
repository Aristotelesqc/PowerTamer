# SettingsCard

**Stable ID:** settings-card
**Selection:** [Component manifest](../../../apps/ui/components.manifest.ts)
**Typed props:** [SettingsCardProps](../../../apps/ui/src/components/settings-card/contract.ts)

Use a card for one setting or a read-only status with optional content. The caller supplies the card's values and availability. Use SettingsExpander for content that
should collapse, Dialog for confirmation, and InfoBar for application feedback.

| Property | Use |
| --- | --- |
| title | Required localized name for the region |
| description | Optional localized effect or context |
| icon | Optional decorative icon |
| children | Optional control or content. Receives title and description IDs for control labelling. |
| variant | The stacked variant gives the body the full inline space below the heading. |

A control can reuse the title and description IDs when the card labels it.
Native controls own focus, disabled behavior and keyboard interaction. Controls
with distinct actions need their own accessible names. Keep the region, control
and description relationships across versions.

| Version | Composition | Gallery and checks |
| --- | --- | --- |
| v1 | Original WinUI-inspired row with a trailing control that wraps at narrow widths. | SettingsCard lab, Settings layout, Select card and Toggle switch geometry contracts. |
| v2 | A description header and separate action footer, so the action remains distinct after long localized copy. | SettingsCard lab in comparison mode, with or without the description, icon, and stacked content. |

Both versions must prevent heading/control overlap and keep a control's position
stable across changes in its value. Inspect wide and narrow widths, French and
English, 200% text and the state of the contained control. Keep version-specific
rules in their component stylesheet. Change the application selection in the
manifest after design review. The build resolves the chosen component and its
styles together.
