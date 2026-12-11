async (page, { geometry, overlay: options = {} } = {}) => {
  // Attaches the geometry overlay (#205) for manual dogfooding and returns its
  // description. Used by Capture-MockWindow.ps1 -Overlay on the isolated WebView2
  // mock window; in a browser fixture, compose it and run it with playwright-cli.
  // In the page: hold Alt and move the pointer to select an element, or call
  // window.__ptGeometryOverlay.configure({ grid: 8 }) / .select('css') / .remove().
  return geometry.overlay.install(page, options);
}
