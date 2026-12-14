async (page, { geometry, command, revision, captures } = {}) => {
  const { adapter } = geometry;
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const names = {
    en: { home: 'Home', settings: 'Settings', processor: 'Processor', graphics: 'Graphics', cooling: 'Cooling' },
    fr: { home: 'Accueil', settings: 'Paramètres', processor: 'Processeur', graphics: 'Graphique', cooling: 'Refroidissement' },
  };
  const reports = [];
  const screenshots = [];
  let locale = 'en';
  let theme = 'light';

  async function open(route, width = 960, scale = 100) {
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    await page.setViewportSize({ width: 960, height: 850 });
    await nav.getByRole('button', { name: new RegExp('^' + names[locale][route]) }).click();
    await page.setViewportSize({ width, height: 850 });
    await page.evaluate((scale) => { document.documentElement.style.fontSize = scale === 200 ? '200%' : ''; }, scale);
  }

  async function languageOf(next) {
    locale = (await page.locator('html').getAttribute('lang')) === 'fr' ? 'fr' : 'en';
    await open('settings');
    if (await language.inputValue() !== next) await language.selectOption(next);
    await page.waitForFunction((next) => document.documentElement.lang === next, next);
    locale = next;
  }

  async function setPreview(key, value) {
    await page.evaluate(async ({ key, value }) => {
      const invoke = (method, params) => window.__TAURI_INTERNALS__.invoke(method, params);
      const admission = await invoke('exploration_admission', {});
      if (!admission.eligible || admission.profile !== 'exploratory' || !admission.connection_epoch) {
        throw new Error('The hardware harness needs a verified exploratory connection');
      }
      await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key, value });
    }, { key, value });
  }

  async function scenario(id, route) {
    await setPreview('scenario.selected', id);
    await open('home');
    await open(route);
  }

  async function screenshot(tag) {
    if (!captures) return;
    await page.evaluate((theme) => {
      document.documentElement.style.backgroundColor = theme === 'dark' ? '#202020' : '#F3F3F3';
    }, theme);
    try {
      await page.screenshot({ path: captures + '/' + tag + '.png', scale: 'css', animations: 'disabled', fullPage: true });
      screenshots.push(tag + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }

  async function bounds(route, width, scale) {
    const subjects = { main, root: page.locator('html') };
    reports.push(await adapter.run({
      page, scenario: [route, locale, theme, width, scale].join('-'), component: 'exploratory hardware',
      states: [{ name: 'visible' }], subjects, revision, command,
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'no-page-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
      ],
    }));
  }

  await languageOf('en');
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  await scenario('hybrid', 'processor');
  await main.getByRole('heading', { name: 'Performance cores' }).first().waitFor();
  if (await main.locator('meter:visible').count() !== 8) throw new Error('Expected eight visible physical cores');
  await main.getByRole('button', { name: /Logical processor detail/ }).click();
  await main.getByRole('meter', { name: /Thread/ }).last().waitFor();
  if (await main.locator('meter:visible').count() !== 20) throw new Error('Expected twelve logical loads plus eight physical cores');
  await bounds('processor', 960, 100);
  await screenshot('hybrid-processor-en-light-960');

  await scenario('simple', 'processor');
  await main.getByRole('heading', { name: 'Uniform cores' }).first().waitFor();
  await scenario('external-control', 'processor');
  await main.getByText('Processor policy managed by another tool', { exact: true }).waitFor();
  await scenario('stale', 'processor');
  await main.getByText(/\(stale\)/).waitFor();
  if (await main.locator('meter:visible').count() !== 0) throw new Error('Stale load must never look current');

  await scenario('multi-gpu', 'graphics');
  const picker = main.getByRole('combobox', { name: 'Graphics device' });
  await picker.selectOption('discrete');
  await main.getByRole('region', { name: 'Discrete graphics' }).waitFor();
  await main.getByText(/82.*W/).waitFor();
  await bounds('graphics', 960, 100);
  await screenshot('multi-gpu-graphics-en-light-960');

  await scenario('hybrid', 'cooling');
  const curve = main.getByRole('button', { name: /Fan curve/ });
  await curve.click();
  const fans = main.locator('[data-ui-component="fan-control-card"]');
  const radiator = fans.first();
  if (await fans.count() !== 4) throw new Error('Expected four isolated fan examples');
  const demand = radiator.getByRole('meter');
  const before = await demand.getAttribute('aria-valuetext');
  await main.getByRole('slider', { name: 'Processor', exact: true }).press('End');
  if (before === await demand.getAttribute('aria-valuetext')) throw new Error('Temperature did not affect the fan');
  await main.getByRole('button', { name: 'Advance 1 s' }).first().click();
  await radiator.getByRole('button', { name: 'Adjustments' }).click();
  const dialog = page.locator('dialog[open]');
  await dialog.getByRole('combobox', { name: 'Control source' }).selectOption('manual');
  await dialog.getByRole('combobox', { name: 'Manual target unit' }).selectOption('rpm');
  await dialog.getByRole('slider', { name: 'Manual target' }).press('End');
  await dialog.getByRole('button', { name: 'Use in simulation' }).click();
  if (await demand.getAttribute('aria-valuetext') !== '100%') throw new Error('Manual target not applied');
  await radiator.getByRole('button', { name: 'Calibrate' }).click();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await radiator.getByText('Example thresholds').waitFor();
  await radiator.getByRole('button', { name: 'Calibrate' }).click();
  await screenshot('fans-calibration-en-light-960');
  await dialog.getByRole('button', { name: 'Use in simulation' }).click();
  await radiator.getByText('Calibrated in simulation').waitFor();
  await radiator.getByRole('switch').press('Space');
  if (await radiator.getByRole('combobox').isEnabled()) throw new Error('Released fan still accepts assignments');
  await main.getByRole('button', { name: 'Discard changes' }).click();
  if (await demand.getAttribute('aria-valuetext') !== before) throw new Error('Discard did not restore the fan');
  await screenshot('fans-overview-en-light-960');
  const first = main.getByRole('slider').first();
  await first.and(page.locator(':enabled')).waitFor();
  await first.focus();
  await first.press('End');
  await first.press('ArrowRight');
  const second = main.getByRole('slider').nth(1);
  await second.press('Home');
  for (const slider of [first, second]) {
    if (!await slider.evaluate((input) => {
      const bounds = document.getElementById(input.getAttribute('aria-describedby'));
      return bounds?.parentElement.contains(input) && bounds.parentElement.querySelectorAll('input').length === 1;
    })) throw new Error('Each point must group its own demand and allowed range');
    if (await slider.inputValue() !== '50' || await slider.getAttribute('min') !== '0' ||
        await slider.getAttribute('max') !== '100') throw new Error('Equal demands require the same scale and position');
  }
  await main.getByRole('button', { name: 'Save simulation' }).click();
  await main.locator('.feedback').getByText(/Example saved/).waitFor();
  await open('home');
  await open('cooling');
  await curve.click();
  await page.waitForFunction(() => document.querySelector('main input[type="range"]')?.value === '50');
  await bounds('cooling', 960, 100);
  await screenshot('hybrid-cooling-en-light-960');
  const editor = main.locator('[data-ui-component="curve-editor"]');
  const plot = editor.getByRole('img');
  await plot.scrollIntoViewIfNeeded();
  const box = await plot.boundingBox();
  if (!box) throw new Error('Curve plot missing');
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 4);
  await page.mouse.up();
  if (Number(await second.inputValue()) <= 50) throw new Error('Dragging the curve did not update the slider');
  await main.getByRole('button', { name: 'Discard changes' }).click();
  await main.getByRole('button', { name: /^Edit.*Responsive curve/ }).click();
  await main.getByRole('combobox', { name: 'Control points' }).selectOption('9');
  if (await editor.getByRole('slider').count() !== 9) throw new Error('Missing resampled points');
  await main.getByRole('combobox', { name: 'Temperature source' }).first().selectOption('custom');
  await main.getByRole('combobox', { name: 'Function' }).last().selectOption('minimum');
  await main.getByRole('combobox', { name: 'Function' }).first().selectOption('average');
  await main.getByRole('combobox', { name: 'Temperature source' }).last().selectOption('rolling');
  await main.getByRole('slider', { name: 'Time window' }).press('End');
  for (const id of ['curve-editor','sensor-card','fan-control-card','metric-bar','curve-preview']) {
    if (await main.locator('[data-ui-component="' + id + '"]').first().getAttribute('data-ui-version') !== 'v1') {
      throw new Error('Unexpected component version for ' + id);
    }
  }
  await scenario('sensor-gaps', 'cooling');
  await main.getByText('Fan control requires permission in this scenario.', { exact: true }).waitFor();
  if (await main.getByRole('slider').count()) throw new Error('A denied scenario must have no curve controls');
  await setPreview('module.cooling', 'off');
  await scenario('hybrid', 'cooling');
  await main.getByText('Module disabled in Settings.', { exact: true }).waitFor();
  if (await main.getByRole('button', { name: /Fan curve/ }).count()) throw new Error('An off module must not offer fan commands');
  await setPreview('module.cooling', 'on');
  await scenario('modules-off', 'cooling');
  await main.getByText('Module disabled', { exact: true }).waitFor();

  await languageOf('fr');
  theme = 'dark';
  for (const [route, state] of [['processor', 'simple'], ['graphics', 'multi-gpu'], ['cooling', 'sensor-gaps']]) {
    await scenario(state, route);
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce', forcedColors: captures ? 'none' : 'active' });
    await page.setViewportSize({ width: 480, height: 850 });
    await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
    await main.getByRole('region').filter({ has: page.locator('dl, .summary') }).first().waitFor();
    await bounds(route, 480, 200);
    await screenshot([state, route, 'fr-dark-480-200'].join('-'));
  }
  await scenario('hybrid', 'cooling');
  await fans.first().waitFor();
  await main.getByRole('button', { name: /Courbe de ventilation|Courbe du ventilateur/ }).click();
  await page.setViewportSize({ width: 480, height: 850 });
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await bounds('fans', 480, 200);
  await screenshot('fans-fr-dark-480-200');
  await page.setViewportSize({ width: 600, height: 850 });
  await bounds('fans', 600, 200);
  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
