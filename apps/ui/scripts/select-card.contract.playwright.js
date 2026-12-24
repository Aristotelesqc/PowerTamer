async (page, {
  geometry, revision, command,
  targets = [
    { id: 'general-language', route: 'general', select: '[data-setting="locale"] select' },
    { id: 'tiers-away', route: 'tiers', select: 'select' },
  ],
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
  // Names a second run of this host (another system language, say) in its scenario
  // ids, so its reports never share an id with the first run's (#334).
  variant = '',
} = {}) => {
  // Select in a settings card layout contract (#200, #205). Whatever option is
  // selected, the card, its heading, the control slot and the select keep their
  // bounds, and the select keeps its inset in the card. Options that would change
  // the window language are skipped, since a new language reflows the whole page
  // by design. Runs in the browser fixture (settings-pages.html; add ?system=fr to
  // exercise the inherited choices in French) and in the isolated WebView2 mock
  // window (Capture-MockWindow.ps1 -GeometryTest). Compose it first (README
  // "Geometry harness").
  const { adapter } = geometry;
  const nav = page.getByRole('navigation');
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = page.locator('[data-setting="locale"]').getByRole('combobox');
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;
  const reports = [];
  const skipped = [];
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

  const language = () => page.evaluate(() => document.documentElement.lang);

  async function choose(select, value) {
    if (await select.inputValue() !== value) await select.selectOption(value);
    const node = await select.elementHandle();
    try {
      await page.waitForFunction(({ node, value }) => node.value === value, { node, value });
    } finally {
      await node.dispose();
    }
  }

  async function setLocale(value) {
    await go('general', 960);
    await choose(locale, value);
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
      for (const target of targets) {
        await go(target.route, 960);
        const select = main.locator(target.select).first();
        const original = await select.inputValue();
        const candidates = await select.evaluate((node) => [...node.options]
          .filter((option) => !option.disabled).map((option) => option.value));
        // Keep only the options that leave the window language unchanged.
        const values = [];
        for (const value of candidates) {
          await choose(select, value);
          if (await language() === lang) values.push(value);
          else await setLocale(lang).then(() => go(target.route, 960));
        }
        await choose(select, original);
        if (values.length < 2) {
          skipped.push(`${target.id}-${lang}: fewer than two options keep the language`);
          continue;
        }
        const order = [original, ...values.filter((value) => value !== original), original];
        for (const width of widths) {
          for (const scale of textScales) {
            await setTextScale(1);
            await go(target.route, width);
            await setTextScale(scale);
            const card = main.locator(`[data-ui-component="settings-card"]:has(${target.select})`).first();
            const states = order.map((value, position) => ({
              name: position === order.length - 1 ? `${value}-again` : value,
              apply: position === 0 ? undefined : () => choose(select, value),
            }));
            reports.push(await adapter.run({
              page,
              scenario: ['select-card', variant, target.id, lang, width, scale === 1 ? '' : `text-${scale * 100}`].filter(Boolean).join('-'),
              component: 'Select in SettingsCard',
              subjects: {
                card, select,
                heading: card.locator(':scope > [data-ui-slot="heading"]'),
                control: card.locator(':scope > [data-ui-slot="control"]'),
              },
              states,
              invariants: [
                { id: 'card-bounds-stable', kind: 'stable-bounds', subject: 'card' },
                { id: 'heading-bounds-stable', kind: 'stable-bounds', subject: 'heading' },
                { id: 'control-bounds-stable', kind: 'stable-bounds', subject: 'control' },
                { id: 'select-bounds-stable', kind: 'stable-bounds', subject: 'select' },
                { id: 'select-inset-stable', kind: 'stable-inset', container: 'card', subject: 'select' },
                { id: 'select-inside-card', kind: 'contained', container: 'card', subject: 'select' },
              ],
              revision,
              command,
            }));
            await choose(select, original).catch(() => {});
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
  return { status, skipped, summary: reports.flatMap((report) => report.summary), reports };
}
