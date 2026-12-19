async (page, { geometry, revision, command, widths = [960] } = {}) => {
  // Geometry smoke contract for the settings shell (#205), for the browser fixture
  // (scripts/fixtures/settings-pages.html) and the isolated WebView2 mock window
  // (Capture-MockWindow.ps1 -GeometryTest). Compose it first (README "Geometry
  // harness"). It is language-neutral: destinations are reached by route id, in rail order,
  // and each is measured once the rail marks it current (#334).
  // The navigation rail keeps its bounds across destinations, the page column keeps
  // its horizontal position and width, and nothing overflows horizontally.
  const { adapter } = geometry;
  const initialViewport = page.viewportSize();
  const nav = page.getByRole('navigation');
  const main = page.getByRole('main');
  const reports = [];
  try {
    for (const width of widths) {
      if (width < 760) throw new Error('The settings shell contract needs the 760 px or wider sidebar layout.');
      await page.setViewportSize({ width, height: initialViewport?.height ?? 800 });
      await nav.locator('[data-route-id]').first().waitFor();
      const routes = await nav.locator('[data-route-id]:enabled')
        .evaluateAll((items) => items.map((item) => item.dataset.routeId));
      const states = routes.map((route, index) => ({
        name: `destination-${index + 1}`,
        apply: async () => {
          await nav.locator(`[data-route-id="${route}"]`).click();
          await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
          await main.getByRole('heading', { level: 1 }).waitFor();
        },
      }));
      reports.push(await adapter.run({
        page,
        scenario: `settings-shell-${width}`,
        component: 'settings window shell',
        subjects: { nav, main, root: page.locator('html') },
        states,
        invariants: [
          { id: 'nav-bounds-stable', kind: 'stable-bounds', subject: 'nav', properties: ['x', 'y', 'width'] },
          {
            id: 'main-column-stable', kind: 'stable-bounds', subject: 'main', properties: ['x', 'y'],
          },
          {
            // A native scrollbar takes inline space on a destination that scrolls (measured on
            // WebView2, 680 -> 664.667 px, identical on dev ef04c1c; the cause is inferred).
            // Allow up to one scrollbar (17 px at 100 % scale) and nothing more, so a real
            // change of the column's width is still caught. The tolerance is printed in the report.
            id: 'main-column-width-within-scrollbar', kind: 'stable-bounds', subject: 'main',
            properties: ['width'], tolerance: 17,
          },
          { id: 'root-no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        ],
        revision,
        command,
      }));
    }
  } finally {
    if (initialViewport) await page.setViewportSize(initialViewport);
    await nav.getByRole('button').first().click().catch(() => {});
  }
  const status = reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
