async (page, {
  geometry, revision, command,
  destinations = [{ id: 'status', index: 0 }, { id: 'tiers', index: 1 }, { id: 'keep-awake', index: 2 }, { id: 'general', index: 3 }],
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
} = {}) => {
  // Page layout contract for the settings destinations (#202 invariant catalogue).
  // On each destination, as first shown: settings cards share their left and right
  // edges and never overlap, the controls of cards whose control shares the
  // heading's row share their right edge, every card's heading sits on the 4 px grid (DESIGN.md) inside its card,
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

  async function go(index, width) {
    await page.setViewportSize({ width: Math.max(width, 960), height });
    await nav.getByRole('button').nth(index).click();
    await heading.waitFor();
    if (width < 960) await page.setViewportSize({ width, height });
  }

  async function setLocale(value) {
    await go(3, 960);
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
    await go(3, 960);
    initialLocale = await locale.inputValue();
    for (const lang of locales) {
      await setLocale(lang);
      for (const width of widths) {
        for (const scale of textScales) {
          for (const destination of destinations) {
            await setTextScale(1);
            await go(destination.index, width);
            await setTextScale(scale);
            const cards = main.locator('.pt-card:visible');
            const subjects = { cards: adapter.all(cards) };
            const invariants = [
              { id: 'cards-left-aligned', kind: 'aligned', group: 'cards', edge: 'left' },
              { id: 'cards-right-aligned', kind: 'aligned', group: 'cards', edge: 'right' },
              { id: 'cards-apart', kind: 'no-overlap', group: 'cards' },
            ];
            // Only controls that share their row with the card heading are compared:
            // a narrow card wraps its control under the heading, start-aligned, by
            // design (WinUI SettingsCard), so wrapped rows are left out, not excused.
            const inline = await cards.evaluateAll((nodes) => nodes.map((card) => {
              const control = card.querySelector(':scope > .pt-card-control');
              const head = card.querySelector(':scope > .pt-card-heading');
              if (card.dataset.variant === 'stacked' || !control || !head) return false;
              return control.getBoundingClientRect().top < head.getBoundingClientRect().bottom - 0.5;
            }));
            const rowControls = inline.flatMap((value, index) => (value ? [index] : []));
            if (rowControls.length > 1) {
              for (const index of rowControls) subjects[`control-${index}`] = cards.nth(index).locator(':scope > .pt-card-control');
              invariants.push({
                id: 'row-controls-right-aligned', kind: 'aligned', edge: 'right',
                subjects: rowControls.map((index) => `control-${index}`),
              });
            }
            const selects = main.locator('.pt-card select:visible');
            if (await selects.count()) {
              subjects.selects = adapter.all(selects);
              invariants.push({ id: 'selects-min-height', kind: 'min-size', group: 'selects', height: 32 });
            }
            const count = await cards.count();
            for (let index = 0; index < count; index += 1) {
              subjects[`card-${index}`] = cards.nth(index);
              subjects[`card-${index}-heading`] = cards.nth(index).locator(':scope > .pt-card-heading');
              invariants.push({
                id: `card-${index}-heading-on-grid`, kind: 'on-grid', grid: 4, edges: ['left'],
                container: `card-${index}`, subject: `card-${index}-heading`,
              });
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
