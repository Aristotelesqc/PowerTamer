async (page, { geometry, command, revision, captures, fixtureHooks } = {}) => {
  const { adapter } = geometry;
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const tiles = main.locator('.grid [data-widget]');
  const order = () => tiles.evaluateAll((nodes) => nodes.map((node) => node.dataset.widget).join(','));
  const defaults = 'processor,graphics,memory,cooling,power,timeline';
  const reports = [];
  const screenshots = [];
  let locale = 'en';
  let theme = 'light';

  function button(name) { return main.getByRole('button', { name, exact: typeof name === 'string' }); }

  async function layout(expected) {
    try {
      await page.waitForFunction((expected) => [...document.querySelectorAll('main .grid [data-widget]')]
        .map((node) => node.dataset.widget).join(',') === expected, expected, { timeout: 5000 });
    } catch (error) {
      throw new Error('Expected widget order ' + expected + ', got ' + await order(), { cause: error });
    }
  }

  async function saveExploration(key, value) {
    await page.evaluate(async ({ key, value }) => {
      const invoke = (method, args) => window.__TAURI_INTERNALS__.invoke(method, args);
      const admission = await invoke('exploration_admission', {});
      if (!admission.eligible || admission.profile !== 'exploratory' || !admission.connection_epoch) {
        throw new Error('The dashboard needs a verified exploratory connection');
      }
      await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key, value });
    }, { key, value });
  }

  const selectScenario = (id) => saveExploration('scenario.selected', id);

  async function desktop() {
    await page.setViewportSize({ width: 1200, height: 850 });
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
  }

  async function visit(route) {
    await desktop();
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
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

  async function bounds(state, width, scale) {
    reports.push(await adapter.run({
      page, scenario: ['home', state, locale, theme, width, scale].join('-'), component: 'exploratory dashboard',
      states: [{ name: 'visible' }], subjects: { main, root: page.locator('html'), grid: main.locator('.grid') },
      revision, command,
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'no-home-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
        { id: 'no-grid-overflow', kind: 'no-overflow', subject: 'grid', axis: 'inline' },
      ],
    }));
  }

  await desktop();
  await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
  locale = (await page.locator('html').getAttribute('lang')) === 'fr' ? 'fr' : 'en';
  await visit('general');
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  if (await language.inputValue() !== 'en') await language.selectOption('en');
  await page.waitForFunction(() => document.documentElement.lang === 'en');
  locale = 'en';
  await selectScenario('hybrid');
  await visit('status');
  const fixed = main.getByRole('region', { name: 'Effective power tier' });
  await fixed.waitFor();
  const tier = await fixed.innerText();
  await layout(defaults);
  await main.getByRole('article', { name: 'Memory' }).getByText(/ of .* GiB$/).waitFor();
  await main.getByRole('meter', { name: 'Processor load' }).waitFor();
  await bounds('default', 1200, 100);
  await screenshot('default-en-light-1200');

  await button('Customize widgets').click();
  const later = button(/Move.*Processor.*later/);
  await later.press('Enter');
  await layout('graphics,processor,memory,cooling,power,timeline');
  await later.and(page.locator(':focus')).waitFor();
  const earlier = button(/Move.*Processor.*earlier/);
  await earlier.press('Enter');
  await layout(defaults);
  await earlier.and(page.locator(':focus')).waitFor();
  await later.press('Enter');
  await layout('graphics,processor,memory,cooling,power,timeline');
  const gpu = tiles.filter({ has: page.getByRole('heading', { name: 'Graphics', exact: true }) });
  const grip = gpu.getByRole('button', { name: /Drag.*Graphics/ });
  const memory = tiles.nth(2);
  async function dragToMemory(run) {
    const before = await grip.boundingBox();
    const below = await memory.boundingBox();
    if (!before || !below) throw new Error('Expected two drag items before scrolling');
    const middle = (before.y + before.height / 2 + below.y + below.height / 2) / 2;
    await page.evaluate((middle) => window.scrollBy({ top: middle - window.innerHeight / 2, behavior: 'instant' }), middle);
    await grip.click({ trial: true, timeout: 5000 });
    const source = await grip.boundingBox();
    const destination = await memory.boundingBox();
    if (!source || !destination) throw new Error('Expected both drag items to be visible');
    const from = { x: source.x + source.width / 2, y: source.y + source.height / 2 };
    const to = { x: destination.x + destination.width / 2, y: destination.y + destination.height / 2 };
    async function hit(point) {
      return await page.evaluate(({ x, y }) => {
        const result = document.elementFromPoint(x, y);
        return { widget: result?.closest('[data-widget]')?.dataset.widget, tag: result?.tagName, aria: result?.closest('button')?.getAttribute('aria-label') };
      }, point);
    }
    const initial = await hit(from);
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps: 8 });
    try {
      await main.locator('[data-widget="memory"][data-target="true"]').waitFor({ timeout: 2500 });
    } catch {
      throw new Error('Drag ' + run + ': ' + JSON.stringify({ from, to, initial, hit: await hit(to),
        dragging: await main.locator('[data-dragging="true"]').count(), scroll: await page.evaluate(() => window.scrollY) }));
    }
  }
  await dragToMemory('cancel');
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await layout('graphics,processor,memory,cooling,power,timeline');
  await dragToMemory('drop');
  await page.mouse.up();
  await layout('processor,memory,graphics,cooling,power,timeline');
  await main.getByRole('combobox', { name: /Size of.*Processor/ }).selectOption('large');
  await main.locator('[data-widget="processor"] [data-size="large"]').waitFor();
  await button('Widget catalogue').click();
  const dialog = page.getByRole('dialog', { name: 'Widget catalogue' });
  await dialog.getByText('Which displays are connected.').waitFor();
  await screenshot('catalogue-en-light-1200');
  await dialog.getByRole('button', { name: /Add.*Monitors/ }).click();
  await button('Widget catalogue').click();
  await dialog.getByRole('button', { name: /Add.*Profiles/ }).click();
  await button('Widget catalogue').click();
  await dialog.getByRole('button', { name: /Add.*Keep awake/ }).click();
  const customized = 'processor,memory,graphics,cooling,power,timeline,monitors,profiles,keepAwake';
  await layout(customized);
  await bounds('customize', 1200, 100);
  if (fixtureHooks) {
    await page.evaluate(() => window.settingsFixture.rejectNextExplorationWrite());
    await button('Save layout').click();
    await main.getByText('The dashboard layout could not be loaded or saved.').waitFor();
    await layout(customized);
  }
  await button('Save layout').click();
  await button('Customize widgets').waitFor();
  if (await fixed.innerText() !== tier) throw new Error('Widget changes modified the fixed tier');

  await visit('general');
  await selectScenario('multi-gpu');
  await visit('status');
  await layout(customized);
  await tiles.getByText('Primary monitor', { exact: true }).waitFor();
  await tiles.locator('dt').filter({ hasText: 'Discrete graphics' }).first().waitFor();
  await screenshot('customized-en-light-1200');
  await visit('general');
  await saveExploration('module.cooling', 'off');
  await visit('status');
  await layout(customized);
  await tiles.filter({ has: page.getByRole('heading', { name: 'Cooling', exact: true }) })
    .getByText('Module disabled in Settings.', { exact: true }).waitFor();
  await visit('general');
  await saveExploration('module.cooling', 'on');
  await visit('status');
  await layout(customized);
  await button('Customize widgets').click();
  await button(/Remove.*Memory/).click();
  await layout('processor,graphics,cooling,power,timeline,monitors,profiles,keepAwake');
  await button('Cancel').click();
  await layout(customized);
  await button('Customize widgets').click();
  await button('Restore defaults').click();
  await layout(defaults);
  await button('Cancel').click();
  await layout(customized);

  await visit('general');
  await language.selectOption('fr');
  await page.waitForFunction(() => document.documentElement.lang === 'fr');
  locale = 'fr';
  theme = 'dark';
  await selectScenario('monitor-loss');
  await visit('status');
  await layout(customized);
  await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
  await main.getByRole('article', { name: 'M\u00e9moire' }).getByText(/ sur .*\u00a0Gio$/).waitFor();
  await main.getByRole('article', { name: 'Moniteurs' }).getByText('Absent', { exact: true }).waitFor();
  await bounds('customized', 1200, 100);
  await screenshot('customized-fr-dark-1200');

  await page.setViewportSize({ width: 480, height: 850 });
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await page.emulateMedia({ colorScheme: theme, forcedColors: captures ? 'none' : 'active', reducedMotion: 'reduce' });
  await bounds('compact', 480, 200);
  await screenshot('customized-fr-dark-480-200');
  await page.setViewportSize({ width: 600, height: 850 });
  await bounds('compact', 600, 200);
  await page.setViewportSize({ width: 480, height: 850 });
  await button('Personnaliser les widgets').click();
  await bounds('customize-compact', 480, 200);
  const narrowGrip = button(/Faire glisser.*Processeur/);
  await narrowGrip.evaluate((button) => button.scrollIntoView({ block: 'center' }));
  await narrowGrip.click({ trial: true });
  const narrowSource = await narrowGrip.boundingBox();
  if (!narrowSource) throw new Error('The narrow widget drag handle must be visible');
  const y = narrowSource.y + narrowSource.height / 2;
  await page.mouse.move(narrowSource.x + narrowSource.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(465, y, { steps: 6 });
  await main.locator('[data-widget="processor"][data-dragging="true"]').waitFor();
  await bounds('drag-compact', 480, 200);
  await page.keyboard.press('Escape');
  await page.mouse.up();
  if (await order() !== customized) throw new Error('Language or viewport changed the widget order');

  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
