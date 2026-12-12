# SettingsCard v1 and v2 in native WebView2

PR head reviewed is `e0920cdbba5c75bc53508dfbbbc851bae900bc8d`. The v1 composition is `e907a46320809d38116e4498634cb1f6e3327e51`. The review-only v2 composition is `cf1b00a984b51c6d69d8c2e32c859f800b0a5ac3`. The v2 build selects SettingsCard v2 through the component manifest. Both windows use the same isolated mock core.

| WebView2 viewport | SettingsCard v1 | SettingsCard v2 |
| --- | --- | --- |
| English, light, 960 CSS px, 100% text | [Capture](v1-modules-en-light-960-100.png) | [Capture](v2-modules-en-light-960-100.png) |
| French, dark, 480 CSS px, 200% text | [Capture](v1-modules-fr-dark-480-200.png) | [Capture](v2-modules-fr-dark-480-200.png) |

Eight geometry invariants passed per variant. The native runner confirmed the selected variant, toggled a module and waited for its confirmed state. It measured horizontal overflow, card separation, and the switch's position and dimensions. The full-page captures followed measurement and restoration.

[Measured checks](results.json)

Windows Contrast Themes and Narrator still need native verification.
