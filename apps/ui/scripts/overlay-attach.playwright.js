async (page, { geometry, overlay: options = {} } = {}) => {
  // Attaches the geometry overlay (#205) for manual dogfooding and returns its
  // description. Used by Capture-MockWindow.ps1 -Overlay on the isolated WebView2
  // mock window; in a browser fixture, compose it and run it with playwright-cli.
  // In the page: hold Alt and move the pointer to select an element, or call
  // window.__ptGeometryOverlay.configure({ grid: 8 }) / .select('css') / .remove().
  // PowerTamer's containers; the overlay itself knows no project selectors.
  const containers = ['nav', 'main', '.pt-card', '.pt-card-heading', '.pt-card-control', '.pt-expander'];
  return geometry.overlay.install(page, { containers, ...options });
}
