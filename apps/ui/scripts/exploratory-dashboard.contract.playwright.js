async (page, { geometry, command, revision, captures } = {}) => {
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
    await page.waitForFunction((expected) => [...document.querySelectorAll('main .grid [data-widget]')]
      .map((node) => node.dataset.widget).join(',') === expected, expected);
  }

  async function selectScenario(id) {
    await page.evaluate(async (id) => {
      const invoke = (method, args) => window.__TAURI_INTERNALS__.invoke(method, args);
      const admission = await invoke('exploration_admission', {});
      if (!admission.eligible || admission.profile !== 'exploratory' || !admission.connection_epoch) {
        throw new Error('The dashboard needs a verified exploratory connection');
      }
      await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key: 'scenario.selected', value: id });
    }, id);
  }

  async function desktop() {
    await page.setViewportSize({ width: 1200, height: 850 });
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
  }

  async function visit(name) {
    await desktop();
    await nav.getByRole('button', { name, exact: true }).click();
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
  await visit(locale === 'fr' ? 'Paramètres' : 'Settings');
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  if (await language.inputValue() !== 'en') await language.selectOption('en');
  await page.waitForFunction(() => document.documentElement.lang === 'en');
  locale = 'en';
  await selectScenario('hybrid');
  await visit('Home');
  const fixed = main.getByRole('region', { name: 'Effective tier' });
  await fixed.waitFor();
  const tier = await fixed.innerText();
  await layout(defaults);
  await main.getByRole('meter', { name: 'Processor load' }).waitFor();
  await bounds('default', 1200, 100);
  await screenshot('default-en-light-1200');

  await button('Customize widgets').click();
  await button(/Move.*Processor.*later/).press('Enter');
  await layout('graphics,processor,memory,cooling,power,timeline');
  const gpu = tiles.filter({ has: page.getByRole('heading', { name: 'Graphics', exact: true }) });
  await gpu.getByRole('button', { name: /Drag.*Graphics/ }).dragTo(tiles.nth(2));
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
  await button('Save layout').click();
  await button('Customize widgets').waitFor();
  if (await fixed.innerText() !== tier) throw new Error('Widget changes modified the fixed tier');

  await visit('Settings');
  await selectScenario('multi-gpu');
  await visit('Home');
  await layout(customized);
  await tiles.locator('dt').filter({ hasText: 'Discrete graphics' }).first().waitFor();
  await screenshot('customized-en-light-1200');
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

  await visit('Settings');
  await language.selectOption('fr');
  await page.waitForFunction(() => document.documentElement.lang === 'fr');
  locale = 'fr';
  theme = 'dark';
  await selectScenario('monitor-loss');
  await visit('Accueil');
  await layout(customized);
  await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
  await main.getByText('Introuvable', { exact: true }).waitFor();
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
  if (await order() !== customized) throw new Error('Language or viewport changed the widget order');

  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
