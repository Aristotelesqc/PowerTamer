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
  const fans = main.locator('[data-ui-component="fan-control-card"]');
  const radiator = fans.first();
  await radiator.waitFor();
  if (await fans.count() !== 4) throw new Error('Expected four isolated fan examples');
  if (!await fans.last().evaluate(el => el.getBoundingClientRect().bottom <= innerHeight)) {
    throw new Error('The fourth fan is below the fold at 960 CSS px');
  }
  await screenshot('fans-overview-en-light-960');
  const button = name => main.getByRole('button', { name, exact: true }).first();
  const demand = radiator.getByRole('meter');
  const before = await demand.getAttribute('aria-valuetext');
  const reading = radiator.locator('[data-ui-slot="reading"]');
  const beforeSpeed = await reading.textContent();
  await radiator.getByRole('img').waitFor();
  await button('Temperature sensors').click();
  if (await main.locator('[data-ui-component="sensor-card"]').count() < 3) {
    throw new Error('Derived sensor inventory missing');
  }
  await main.getByRole('slider', { name: 'Processor', exact: true }).press('End');
  await button('Fans').click();
  if (before === await demand.getAttribute('aria-valuetext')) throw new Error('Temperature did not affect the fan');
  if (beforeSpeed !== await reading.textContent()) throw new Error('Target change was presented as an immediate speed change');
  await button('Advance 1 s').click();
  if (beforeSpeed === await reading.textContent()) throw new Error('Simulated speed did not respond to the next tick');
  await radiator.getByRole('button', { name: 'Adjustments' }).click();
  const dialog = page.getByRole('dialog', { name: 'Radiator', exact: true });
  await dialog.getByRole('combobox', { name: 'Control source' }).selectOption('manual');
  await dialog.getByRole('combobox', { name: 'Manual target unit' }).selectOption('rpm');
  await dialog.getByRole('slider', { name: 'Manual target' }).press('End');
  const calibration = page.getByRole('dialog', { name: /Simulated calibration/ });
  await dialog.getByRole('button', { name: 'Calibrate' }).click();
  await calibration.getByRole('button', { name: 'Cancel' }).click();
  await dialog.getByText('Example thresholds').waitFor();
  await dialog.getByRole('button', { name: 'Calibrate' }).click();
  await calibration.getByRole('button', { name: 'Use in simulation' }).click();
  await dialog.getByText('Calibrated in simulation').waitFor();
  await dialog.getByRole('button', { name: 'Use in simulation' }).click();
  if (await demand.getAttribute('aria-valuetext') !== '100%') throw new Error('Manual target not applied');
  await radiator.getByRole('switch').press('Space');
  if (await radiator.getByRole('combobox').isEnabled()) throw new Error('Released fan accepts assignments');
  await button('Discard changes').click();
  if (await demand.getAttribute('aria-valuetext') !== before) throw new Error('Discard failed');

  await radiator.getByRole('combobox').selectOption('responsive');
  await radiator.getByRole('button', { name: 'Curves' }).click();
  await main.getByRole('button', { name: 'Responsive curve', pressed: true }).waitFor();
  if (await main.locator('[data-ui-component="curve-preview"]').count() !== 3) {
    throw new Error('Both curve previews and the focused editor must be present');
  }
  await button('Sources').click();
  await button('New sensor').click();
  await main.getByRole('combobox', { name: 'Sources', exact: true }).selectOption('mix');
  await main.getByRole('button', { name: /^Sensor.*1.*CPU and GPU/ }).click();
  await screenshot('fans-linked-en-light-960');
  await button('Remove sensor').click();
  await button('New sensor').click();
  await button('Run').click();
  await button('Pause').click();
  await main.getByRole('slider', { name: 'Hottest cores to include' }).waitFor();
  await main.getByRole('combobox', { name: 'Calculate first' }).selectOption('groupFirst');
  await main.getByRole('combobox', { name: 'Calculate first' }).selectOption('timeFirst');
  await button('Advance 1 s').click();
  await screenshot('fan-formula-en-light-960');
  await main.getByRole('button', { name: /^Use for.*Responsive curve/ }).click();
  const source = main.getByRole('combobox', { name: 'Temperature source' });
  if (await source.inputValue() !== '2') throw new Error('Custom source binding was lost');
  const editor = main.locator('[data-ui-component="curve-editor"]');
  const plot = editor.getByRole('img');
  const points = editor.getByRole('combobox').locator('option');
  const n = await points.count();
  await button('Add point').click();
  if (await points.count() !== n + 1) throw new Error('Point insertion failed');
  await button('Remove point').click();
  await plot.scrollIntoViewIfNeeded();
  const box = await plot.boundingBox();
  if (!box) throw new Error('Missing curve');
  const x = v => box.x + box.width * (10 + 2.8 * v) / 300;
  const y = v => box.y + box.height * (110 - v) / 120;
  await page.mouse.move(x(50), y(55));
  await page.mouse.down();
  await page.mouse.move(x(48), y(50));
  await page.mouse.up();
  const coords = editor.locator('input[type=number]');
  if (await coords.first().inputValue() !== '48' || await coords.last().inputValue() !== '50') throw new Error('XY drag failed');
  await coords.first().fill('46');
  await coords.first().press('Enter');
  await main.getByRole('combobox', { name: 'Interpolation' }).selectOption('linear');
  await button('Save simulation').click();
  await main.locator('.feedback').getByText(/Example saved/).waitFor();
  await open('home');
  await open('cooling');
  await radiator.getByRole('button', { name: 'Curves' }).click();
  if (await source.inputValue() !== '2') throw new Error('Restored source mismatch');
  await editor.getByRole('combobox').selectOption('2');
  if (await coords.first().inputValue() !== '46') throw new Error('Keyboard edit did not persist');
  await bounds('cooling', 960, 100);
  await screenshot('fan-editor-en-light-960');
  await button('Sources').click();
  if (await button('Remove sensor').isEnabled()) throw new Error('A linked sensor could be removed');
  await button('Curves').click();
  await button('Quiet curve').click();
  await screenshot('fan-smooth-en-light-960');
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
  await screenshot('fans-overview-fr-dark-960');
  await main.getByRole('button', { name: /^Courbes$/ }).first().click();
  await page.setViewportSize({ width: 480, height: 850 });
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await bounds('fans', 480, 200);
  await screenshot('fans-fr-dark-480-200');
  await page.setViewportSize({ width: 600, height: 850 });
  await bounds('fans', 600, 200);
  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
