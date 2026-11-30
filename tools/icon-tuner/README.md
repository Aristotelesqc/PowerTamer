# Icon tuner

A single-page development tool for exploring PowerTamer's icon geometry: the smoked-glass cube,
the bolt inside it, and the notification-area glyph. It was used to pick the parameters of the
current icon (refs #63) and is kept here to revisit them later.

## Use

Open `index.html` in a browser. There is no build step and no dependency; it works from a local
file.

- The sliders recompute an orthographic projection of the cube (yaw, then tilt) and place the bolt
  in it. The app icon is previewed at 48, 32, 24 and 16 px, and the tray glyph at 16 and 24 px on
  dark and light taskbars.
- **Approved (2026-11-29)** loads the parameters chosen for the current icon. The other presets are
  earlier passes, kept for comparison.
- **Save** keeps a named variant in this browser's local storage. **Copy settings** copies the
  parameters as JSON, and the other buttons copy the generated SVG.

## What it does not do

It renders straight vectors, with no pixel fitting. The shipped small sizes are simplified and
fitted to the pixel grid separately. Treat the tool's output as a starting point for that work,
not as a final asset.

## Parameters

| Key | Meaning |
| --- | --- |
| `size`, `width` | Bolt half-height (fraction of the cube's half-edge) and horizontal stretch |
| `depth` | Bolt plane, from 0 (front face) to 1 (back wall) |
| `ox`, `oy` | Bolt centre offset in cube units |
| `tilted` | Bolt drawn in the plane parallel to the front face instead of facing the viewer |
| `c1`, `c2` | Bolt gradient, light to dark |
| `yaw`, `tilt` | Cube rotation in degrees |
| `front`, `top` | Opacity of the front and top glass |
| `rim`, `radius` | Outline width at 48 px and corner radius |
| `inner` | Dark edges where the inner walls meet |
| `glow`, `glowSpread` | Light cast by the bolt on the inner walls; 0 turns it off |
| `traySize`, `trayDepth`, `trayInner` | The same bolt settings for the tray glyph |
