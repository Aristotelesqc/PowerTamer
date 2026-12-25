async (page, {
  geometry, revision, command,
  destinations = [{ id: 'keep-awake', route: 'keepAwake' }, { id: 'status', route: 'status' }],
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2], fixtureHooks = false,
} = {}) => {
  // ToggleSwitch layout contract (#199, #205). For each destination with a switch in
  // a settings card, the switch, its On/Off label box and the switch's inset in the
  // card stay put across Off -> busy -> On -> Off (relative to the initial state).
  // Runs in the browser fixture (settings-pages.html, fixtureHooks: true holds the
  // write to measure the busy state) and in the isolated WebView2 mock window
  // (Capture-MockWindow.ps1 -GeometryTest; no busy state there). Destinations are
  // reached by position so the contract is language-neutral. Compose it first
  // (README "Geometry harness").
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
    // The menu is open from 760 px with text at 100 %, and folds sooner with larger text: navigate wide
    // and at 100 %, then narrow to the target width. The caller sets its text size next.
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
            const card = main.locator('[data-ui-component="settings-card"]').filter({ has: page.getByRole('switch') }).first();
            const slot = card.locator(':scope > [data-ui-slot="control"]');
            const toggle = slot.getByRole('switch');
            const control = slot.locator('.pt-switch-label');
            const initial = await toggle.isChecked();
            const settledAt = (checked) => toggle.and(page.locator(checked ? ':checked' : ':not(:checked)'))
              .and(page.locator(':not([aria-busy="true"])')).waitFor();
            const flip = (checked) => async () => {
              if (fixtureHooks) await page.evaluate(() => window.settingsFixture.nextWrite('hold'));
              await toggle.click();
              if (fixtureHooks) await toggle.and(page.locator('[aria-busy="true"]')).waitFor();
              else await settledAt(checked);
            };
            const release = (checked) => async () => {
              await page.evaluate(() => window.settingsFixture.releaseWrite());
              await settledAt(checked);
            };
            const [first, second] = initial ? ['on', 'off'] : ['off', 'on'];
            const states = fixtureHooks
              ? [
                { name: first },
                { name: `busy-to-${second}`, apply: flip(!initial) },
                { name: second, apply: release(!initial) },
                { name: `busy-to-${first}`, apply: flip(initial) },
                { name: `${first}-again`, apply: release(initial) },
              ]
              : [
                { name: first },
                { name: second, apply: flip(!initial) },
                { name: `${first}-again`, apply: flip(initial) },
              ];
            const report = await adapter.run({
              page,
              scenario: `toggle-switch-${destination.id}-${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`,
              component: 'ToggleSwitch in SettingRow',
              subjects: { card, control, switch: toggle },
              states,
              invariants: [
                { id: 'switch-bounds-stable', kind: 'stable-bounds', subject: 'switch' },
                { id: 'label-box-stable', kind: 'stable-bounds', subject: 'control' },
                { id: 'switch-inset-stable', kind: 'stable-inset', container: 'card', subject: 'switch' },
              ],
              revision,
              command,
            });
            reports.push(report);
            // Leave the setting as found even if a state change failed midway.
            if (fixtureHooks) await page.evaluate(() => window.settingsFixture.releaseWrite());
            if (await toggle.isChecked() !== initial) await flip(initial)().catch(() => {});
            if (fixtureHooks) await page.evaluate(() => window.settingsFixture.releaseWrite());
          }
        }
      }
    }
  } finally {
    await setTextScale(1);
    if (initialLocale !== undefined) await setLocale(initialLocale).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
