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

| Version | Composition |
| --- | --- |
| v1 (selected) | WinUI-inspired row with a trailing control that wraps below the heading at narrow widths. |
| v2 | Header for the title and description, with a separate footer for controls or stacked content. |

| Build | Checks | Controls and evidence |
| --- | --- | --- |
| Application with manifest-selected `v1` | Run the applicable host contracts with `test:geometry`. `component-selection.test.mjs` checks stable markup and CSS exclusion with the manifest selection and with `v1` forced. | Host contracts exercise controls in their pages, including selects and toggles. The PR #253 review records a passing Windows run of all 15 browser contracts. |
| Application with manifest set to `v2` for geometry, and `v2` forced for the bundle test | Run the same applicable host contracts with `test:geometry`. `component-selection.test.mjs` separately checks stable markup and CSS exclusion with `v2` forced. | The PR #253 review records all 15 browser contracts passing with `v2` selected (2,599 invariants on Windows). |
| Development lab with both versions | Run the `settings-card-versions` geometry contract. | Compare both action buttons for containment, slot separation and accessible descriptions in ordinary and stacked cards. The scenarios exercise English and French at 960 and 480 CSS px, including 200% text and emulated forced colors. |

Both versions must prevent heading/control overlap and keep a control's position
stable across changes in its value. Inspect wide and narrow widths, French and
English, 200% text and the state of the contained control. Keep version-specific
rules in their component stylesheet. Change the application selection in the
manifest after design review. The build resolves the chosen component and its
styles together.
