# Tray Menu Icons

Monochrome command icons for the custom tray menu, used where Segoe Fluent Icons has no fitting
glyph ([ADR 0017](../../../docs/adr/0017-icon-sources.md#decision), source order step 2). The
other menu commands draw Segoe Fluent Icons glyphs from the system font.

| Command | Source | Files |
| --- | --- | --- |
| Keep-awake | Fluent UI System Icons `drink_coffee`, regular (owner decision on #63: a coffee cup) | `drink_coffee_{16,20,24}_regular.svg` |

The SVGs are copied unchanged from `@fluentui/svg-icons` 1.1.347
(<https://github.com/microsoft/fluentui-system-icons>), MIT licensed; see
[`LICENSE-MIT-fluentui-system-icons.txt`](LICENSE-MIT-fluentui-system-icons.txt).

`powertamer-icon-build` renders each icon as a white alpha mask at the menu icon sizes
(16, 20, 24, 28 and 32 px, for 100 % to 200 % scaling) into `../generated/menu/<name>-<size>.png`.
A size uses the matching source, or the smallest larger one; sizes above the largest source scale
it up. The core tints the mask with the row's text color.
