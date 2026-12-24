async (page, {
  geometry, revision, command,
  destinations = [{ id: 'status', route: 'status' }, { id: 'tiers', route: 'tiers' }, { id: 'keep-awake', route: 'keepAwake' }, { id: 'lighting', route: 'lighting' }, { id: 'general', route: 'general' }],
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
} = {}) => {
  // Keyboard focus order contract (#202). On every settings destination, Tab moves
  // through the page content in reading order: each stop is at or below the
  // previous one, and to its right on the same row. Also needs at least two stops,
  // so an empty page cannot pass. The sequence starts at the page heading and
  // stops when focus leaves the main region. Runs in the browser fixture
  // (settings-pages.html) and in the isolated WebView2 mock window
  // (Capture-MockWindow.ps1 -GeometryTest). Compose it first (README "Geometry harness").
  const { adapter } = geometry;
  const nav = page.getByRole('navigation');
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = page.locator('[data-setting="locale"]').getByRole('combobox');
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;
  const reports = [];
  let initialLocale;

  async function go(route, width) {
    // The menu folds sooner with large text: navigate at 100 %. The caller sets its text size next.
    await setTextScale(1);
    await page.setViewportSize({ width: Math.max(width, 960), height });
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
    await heading.waitFor();
    if (width < 960) await page.setViewportSize({ width, height });
  }

  async function setLocale(value) {
    await go('general', 960);
    if (await locale.inputValue() !== value) await locale.selectOption(value);
    await page.waitForFunction((value) => document.documentElement.lang === value, value);
  }

  async function setTextScale(scale) {
    await page.evaluate((scale) => {
      const style = document.documentElement.style;
      if (scale === 1) style.removeProperty('font-size');
      else style.setProperty('font-size', `${scale * 100}%`);
    }, scale);
  }

  try {
    await go('general', 960);
    initialLocale = await locale.inputValue();
    for (const lang of locales) {
      await setLocale(lang);
      for (const width of widths) {
        for (const scale of textScales) {
          for (const destination of destinations) {
            await setTextScale(1);
            await go(destination.route, width);
            await setTextScale(scale);
            reports.push(await adapter.run({
              page,
              scenario: `tab-order-${destination.id}-${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`,
              component: 'Settings page keyboard order',
              subjects: { main },
              sequences: { tab: () => adapter.tabSequence(page, { start: heading, scope: main }) },
              states: [{ name: 'default' }],
              invariants: [{ id: 'tab-order-follows-reading-order', kind: 'focus-order', sequence: 'tab' }],
              revision,
              command,
            }));
          }
        }
      }
    }
  } finally {
    await setTextScale(1);
    if (initialLocale !== undefined) await setLocale(initialLocale).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = reports.length && reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
