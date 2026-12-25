async (page, {
  geometry, revision, command,
  destinations = [{ id: 'status', route: 'status' }, { id: 'tiers', route: 'tiers' }, { id: 'keep-awake', route: 'keepAwake' }, { id: 'lighting', route: 'lighting' }, { id: 'general', route: 'general' }],
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
} = {}) => {
  // Page layout contract for the settings destinations (#202 invariant catalogue).
  // On each destination, as first shown: settings cards share their left and right
  // edges and never overlap, the heading and control stay apart inside each card,
  // every heading sits on the 4 px grid (DESIGN.md), v1 inline controls share their right edge,
  // and every Select is at least 32 px tall (DESIGN.md ComboBox). Runs in the
  // browser fixture (settings-pages.html) and in the isolated WebView2 mock window
  // (Capture-MockWindow.ps1 -GeometryTest). Destinations are reached by position,
  // so the contract is language-neutral. Compose it first (README "Geometry harness").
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
    // Measure the available width after the native scrollbar gutter. Cover both
    // sides of the content limit and the point where the navigation track stops growing.
    for (const width of [1280, 1440, 1500, 1600, 1920, 2560]) {
      for (const { route } of destinations) {
        await go(route, width);
        const { available, menu, left, pageWidth, unit, gutter } = await main.evaluate((element) => {
          const shell = element.closest('[data-settings-shell]');
          const bounds = element.getBoundingClientRect();
          const root = getComputedStyle(document.documentElement);
          return { available: shell.clientWidth, menu: shell.querySelector('.navigation').getBoundingClientRect().width,
            left: bounds.left - shell.getBoundingClientRect().left, pageWidth: bounds.width,
            unit: parseFloat(root.fontSize), gutter: root.scrollbarGutter };
        });
        const pageLimit = (1100 + 2 * 36) * unit / 16;
        const expectedMenu = Math.max(17.5 * unit, Math.min(22 * unit, available - pageLimit));
        const expectedWidth = Math.min(available - expectedMenu, pageLimit);
        const expectedLeft = expectedMenu + (available - expectedMenu - expectedWidth) / 2;
        if (gutter !== 'stable' || Math.abs(menu - expectedMenu) > 1 ||
            Math.abs(pageWidth - expectedWidth) > 1 || Math.abs(left - expectedLeft) > 1) {
          throw new Error(`${route} at ${width}: menu ${menu}, page ${pageWidth} at ${left}, gutter ${gutter}`);
        }
      }
    }
    for (const lang of locales) {
      await setLocale(lang);
      for (const width of widths) {
        for (const scale of textScales) {
          for (const destination of destinations) {
            await setTextScale(1);
            await go(destination.route, width);
            await setTextScale(scale);
            const cards = main.locator('[data-ui-component="settings-card"]:visible');
            const subjects = { cards: adapter.all(cards) };
            const invariants = [
              { id: 'cards-left-aligned', kind: 'aligned', group: 'cards', edge: 'left' },
              { id: 'cards-right-aligned', kind: 'aligned', group: 'cards', edge: 'right' },
              { id: 'cards-apart', kind: 'no-overlap', group: 'cards' },
            ];
            const slots = await cards.evaluateAll((nodes) => nodes.map((card) => {
              const control = card.querySelector(':scope > [data-ui-slot="control"]');
              const head = card.querySelector(':scope > [data-ui-slot="heading"]');
              // v1 wraps a narrow row's control under its heading, start-aligned.
              // v2 places controls in a separate footer at all widths.
              const inline = card.dataset.uiVersion === 'v1' && card.dataset.variant !== 'stacked' &&
                control && head && control.getBoundingClientRect().top < head.getBoundingClientRect().bottom - 0.5;
              return { hasControl: Boolean(control), inline: Boolean(inline) };
            }));
            const rowControls = slots.flatMap(({ inline }, index) => (inline ? [`control-${index}`] : []));
            if (rowControls.length > 1) {
              invariants.push({
                id: 'row-controls-right-aligned', kind: 'aligned', edge: 'right',
                subjects: rowControls,
              });
            }
            const selects = cards.locator('select:visible');
            if (await selects.count()) {
              subjects.selects = adapter.all(selects);
              invariants.push({ id: 'selects-min-height', kind: 'min-size', group: 'selects', height: 32 });
            }
            for (const [index, { hasControl }] of slots.entries()) {
              const card = `card-${index}`;
              const head = `card-${index}-heading`;
              const control = `control-${index}`;
              subjects[card] = cards.nth(index);
              subjects[head] = subjects[card].locator(':scope > [data-ui-slot="heading"]');
              invariants.push(
                { id: `${head}-on-grid`, kind: 'on-grid', grid: 4, edges: ['left'], container: card, subject: head },
                { id: `${head}-contained`, kind: 'contained', container: card, subject: head },
              );
              if (hasControl) {
                subjects[control] = subjects[card].locator(':scope > [data-ui-slot="control"]');
                invariants.push(
                  { id: `${control}-contained`, kind: 'contained', container: card, subject: control },
                  { id: `${card}-slots-apart`, kind: 'no-overlap', subjects: [head, control] },
                );
              }
            }
            reports.push(await adapter.run({
              page,
              scenario: `settings-layout-${destination.id}-${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`,
              component: 'SettingsCard on a settings page',
              subjects,
              states: [{ name: 'default' }],
              invariants,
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
