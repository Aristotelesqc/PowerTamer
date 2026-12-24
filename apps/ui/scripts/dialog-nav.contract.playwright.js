async (page, {
  geometry, revision, command,
  locales = ['en', 'fr'], textScales = [1, 2], widths = [960, 600],
} = {}) => {
  // Dialog and navigation layout contract (#202). Navigation: below 760 px the open
  // drawer stays inside the viewport and its items keep a 36 px row, left edges
  // aligned, no overlap; the menu button is at least 40 x 40 px. Dialog: the
  // "Restore defaults" confirmation stays inside the viewport at every width and text
  // scale, does not overflow, and its buttons are at least 32 px tall, do not overlap
  // and share their top edge. Restore needs an overridden value, so the contract
  // flips the Keep-awake switch for the dialog and flips it back. Runs in the browser
  // fixture (settings-pages.html) and in the isolated WebView2 mock window
  // (Capture-MockWindow.ps1 -GeometryTest). Compose it first (README "Geometry harness").
  const { adapter } = geometry;
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = page.locator('[data-setting="locale"]').getByRole('combobox');
  const root = page.locator('html');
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
      for (const scale of textScales) {
        // Navigation drawer, narrow window only.
        await setTextScale(1);
        await page.setViewportSize({ width: 600, height });
        await setTextScale(scale);
        const menu = page.locator('.pt-hamburger').first();
        const drawer = page.locator('dialog:not(.pt-dialog)[open], dialog[open]:has(nav)').first();
        if (await menu.isVisible()) {
          const items = drawer.locator('.pt-nav-item');
          reports.push(await adapter.run({
            page,
            scenario: `nav-drawer-${lang}-600${scale === 1 ? '' : `-text-${scale * 100}`}`,
            component: 'NavigationView drawer',
            subjects: { root, viewport: adapter.viewport(page), menu, drawer, items: adapter.all(items) },
            states: [
              { name: 'closed' },
              { name: 'open', apply: async () => { await menu.click(); await drawer.waitFor(); } },
            ],
            invariants: [
              { id: 'menu-button-min-size', kind: 'min-size', subject: 'menu', width: 40, height: 40 },
              { id: 'menu-button-stable', kind: 'stable-bounds', subject: 'menu' },
            ],
            revision,
            command,
          }));
          // The drawer is open now; measure it as its own state, then close it.
          reports.push(await adapter.run({
            page,
            scenario: `nav-drawer-items-${lang}-600${scale === 1 ? '' : `-text-${scale * 100}`}`,
            component: 'NavigationView drawer items',
            subjects: { root, viewport: adapter.viewport(page), drawer, items: adapter.all(drawer.locator('.pt-nav-item')) },
            states: [{ name: 'open' }],
            invariants: [
              { id: 'drawer-inside-viewport', kind: 'contained', container: 'viewport', subject: 'drawer', edges: undefined },
              { id: 'drawer-items-min-height', kind: 'min-size', group: 'items', height: 36 },
              { id: 'drawer-items-left-aligned', kind: 'aligned', group: 'items', edge: 'left' },
              { id: 'drawer-items-apart', kind: 'no-overlap', group: 'items' },
            ].map(({ edges, ...spec }) => spec),
            revision,
            command,
          }));
          await page.keyboard.press('Escape');
          await drawer.waitFor({ state: 'hidden' });
        } else {
          reports.push({ status: 'unavailable', summary: [`UNAVAILABLE nav-drawer-${lang}: no menu button at 600 px`] });
        }

        // Restore defaults dialog, every width.
        for (const width of widths) {
          await setTextScale(1);
          await go('keepAwake', width);
          await setTextScale(scale);
          const toggle = main.getByRole('switch');
          const card = main.locator('[data-ui-component="settings-card"]:visible').last();
          const restore = card.locator(':scope > [data-ui-slot="control"]').getByRole('button');
          const dialog = page.locator('dialog.pt-dialog[open]');
          const flipped = await restore.getAttribute('aria-disabled') === 'true';
          const was = await toggle.isChecked();
          if (flipped) {
            await toggle.click();
            await toggle.and(page.locator(was ? ':not(:checked)' : ':checked')).waitFor();
            await restore.and(page.locator(':not([aria-disabled="true"])')).waitFor();
          }
          await page.evaluate(() => window.scrollTo(0, 0));
          await restore.click();
          await dialog.waitFor();
          reports.push(await adapter.run({
            page,
            scenario: `restore-dialog-${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`,
            component: 'Dialog (Restore defaults)',
            subjects: {
              root, viewport: adapter.viewport(page), dialog, body: dialog.locator('.pt-dialog-body'), buttons: adapter.all(dialog.locator('.pt-dialog-actions button')),
            },
            states: [{ name: 'open' }],
            invariants: [
              { id: 'dialog-inside-viewport', kind: 'contained', container: 'viewport', subject: 'dialog' },
              { id: 'dialog-no-inline-overflow', kind: 'no-overflow', subject: 'dialog', axis: 'inline' },
              { id: 'dialog-buttons-min-height', kind: 'min-size', group: 'buttons', height: 32 },
              { id: 'dialog-buttons-apart', kind: 'no-overlap', group: 'buttons' },
              { id: 'dialog-buttons-same-top', kind: 'aligned', group: 'buttons', edge: 'top' },
            ],
            revision,
            command,
          }));
          await dialog.getByRole('button').last().click();
          await dialog.waitFor({ state: 'hidden' });
          if (flipped) {
            await toggle.click();
            await toggle.and(page.locator(was ? ':checked' : ':not(:checked)')).waitFor();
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
