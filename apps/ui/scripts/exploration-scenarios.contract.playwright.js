async (page, { geometry, revision, command, fixtureHooks = false, captures } = {}) => {
  const { adapter } = geometry;
  const reports = [];
  const screenshots = [];
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const chooser = main.getByRole('combobox', { name: /^(Machine scenario|Scénario de la machine)$/ });
  const names = {
    en: { settings: 'Settings', status: 'Home', activity: 'Activity', processor: 'Processor', graphics: 'Graphics', cooling: 'Cooling', monitors: 'Monitors', control: 'Who controls what', profiles: 'Profiles' },
    fr: { settings: 'Paramètres', processor: 'Processeur', graphics: 'Graphique', cooling: 'Refroidissement', monitors: 'Moniteurs', control: 'Qui contrôle quoi', profiles: 'Profils' },
  };
  let lang = 'en';
  const viewport = (width) => page.setViewportSize({ width, height: 850 });
  async function open(route) {
    await viewport(960);
    await nav.getByRole('button', { name: new RegExp('^' + names[lang][route]) }).click();
    await main.getByRole('heading', { level: 1 }).filter({ hasText: names[lang][route] }).waitFor();
  }
  async function setLanguage(locale) {
    lang = (await page.locator('html').getAttribute('lang')) === 'fr' ? 'fr' : 'en';
    await viewport(960);
    await nav.getByRole('button', { name: names[lang].settings, exact: true }).click();
    await language.waitFor();
    if (await language.inputValue() !== locale) await language.selectOption(locale);
    await page.waitForFunction((locale) => document.documentElement.lang === locale, locale);
    lang = locale;
  }
  async function selection(id) {
    await page.waitForFunction((id) => Array.from(document.querySelectorAll('main select'))
      .some((element) => element.value === id && !element.disabled), id);
  }
  async function choose(id) {
    const simSummary = main.locator('.simulation-summary');
    if (await simSummary.count() && !(await main.locator('.simulation-drawer').getAttribute('open') !== null)) {
      await simSummary.click();
    }
    await chooser.selectOption(id);
    await selection(id);
  }
  async function checkScenarioOptions() {
    const { expected, fixtureIds, browserFixtureIds, key } = await page.evaluate(async () => {
      const { exploratoryScenarios } = await import('/src/scenario-catalogue.ts');
      const { scenarios, scenarioKey } = await import('/src/exploration/scenarios.ts');
      const { scenarioOperations } = await import('/scripts/fixtures/scenarios.js');
      const { t } = await import('/src/i18n.svelte.ts');
      return {
        expected: exploratoryScenarios.ids.map((id) => [id, t('exploration-scenario-' + id)]),
        fixtureIds: Object.keys(scenarios),
        browserFixtureIds: Object.keys(scenarioOperations),
        key: scenarioKey,
      };
    });
    const options = await chooser.locator('option:not([value=""])')
      .evaluateAll((nodes) => nodes.map((node) => [node.value, node.textContent]));
    const ids = expected.map(([id]) => id);
    if (JSON.stringify(options) !== JSON.stringify(expected) || JSON.stringify(fixtureIds.sort()) !== JSON.stringify(ids.sort())) {
      throw new Error('Exploratory scenario catalogue, fixtures and localized selector must agree');
    }
    const allFixtureIds = [...fixtureIds, ...browserFixtureIds];
    if (new Set(allFixtureIds).size !== allFixtureIds.length) throw new Error('Scenario IDs must be unique across fixture adapters');
    if (key !== 'scenario.selected') throw new Error('The scenario selection adapter key changed');
  }
  async function screenshot(tag, theme) {
    if (!captures) return;
    await page.evaluate((theme) => {
      document.documentElement.style.backgroundColor = theme === 'dark' ? '#202020' : '#F3F3F3';
    }, theme);
    try {
      await page.screenshot({ path: captures + '/' + tag + '.png', fullPage: true, animations: 'disabled' });
      screenshots.push(tag + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }
  async function checkGeometry(route, width, scale, theme) {
    await open(route);
    if (route === 'cooling') {
      const simDetails = main.locator('.simulation-drawer');
      if (await simDetails.count() && !(await simDetails.getAttribute('open'))) {
        await main.locator('.simulation-summary').click();
      }
    }
    await viewport(width);
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce', forcedColors: width === 480 && !captures ? 'active' : 'none' });
    await page.evaluate((scale) => { document.documentElement.style.fontSize = scale === 200 ? '200%' : ''; }, scale);
    reports.push(await adapter.run({
      page, scenario: [route, lang, width, scale, theme].join('-'), component: 'exploratory scenario',
      subjects: { chooser, root: page.locator('html') },
      states: [{ name: 'hybrid', apply: () => choose('hybrid') }, { name: 'source-recovery', apply: () => choose('source-recovery') }],
      invariants: [
        { id: 'scenario-select-stays-put', kind: 'stable-bounds', subject: 'chooser', properties: ['x', 'y', 'width', 'height'] },
        { id: 'no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
      ], revision, command,
    }));
  }

  await setLanguage('en');
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  if (fixtureHooks) {
    for (const route of ['status', 'activity']) {
      await open(route);
      if (await chooser.count()) throw new Error(`${route} must keep its current view pending its scenario implementation`);
    }
  }
  await open('processor');
  await selection('hybrid');
  await main.locator('.utilization').getByText('Performance cores', { exact: true }).waitFor();
  await main.locator('.utilization').getByText('Efficiency cores', { exact: true }).waitFor();
  if (fixtureHooks) {
    await checkScenarioOptions();
    const stack = main.locator('.scenario-status');
    const live = main.getByRole('status').and(main.locator('.u-sr-only'));
    const failure = 'The scenario could not be changed. Try again.';
    if (await stack.getAttribute('aria-hidden') !== 'true' || await live.getAttribute('aria-live') !== 'polite') {
      throw new Error('The visual stack and the polite live region must be separate');
    }
    await viewport(480);
    await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
    reports.push(await adapter.run({
      page, scenario: 'scenario-status-failed-and-recovered', component: 'exploratory scenario',
      subjects: { stack, facts: main.getByRole('region', { name: 'Processor load' }).getByText('Processor load', { exact: true }) },
      states: [
        { name: 'ready' },
        { name: 'failed', apply: async () => {
          await page.evaluate(() => window.settingsFixture.rejectNextExplorationWrite());
          await chooser.selectOption('simple');
          await live.filter({ hasText: failure }).waitFor();
          await stack.getByText(failure, { exact: true }).waitFor({ state: 'visible' });
          await selection('hybrid');
        } },
        { name: 'recovered', apply: async () => {
          await choose('simple');
          await stack.getByText(failure, { exact: true }).waitFor({ state: 'hidden' });
          if ((await live.textContent()).trim()) throw new Error('The live region still reports a failure');
        } },
      ],
      invariants: [
        { id: 'scenario-status-bounds', kind: 'stable-bounds', subject: 'stack' },
        { id: 'scenario-facts-stay-put', kind: 'stable-bounds', subject: 'facts' },
      ], revision, command,
    }));
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    await viewport(960);
  }
  await choose('simple');
  await main.locator('.utilization').getByText('Uniform cores', { exact: true }).waitFor();
  await open('profiles');
  await selection('simple');
  await main.getByRole('region', { name: 'Profile in this scenario' })
    .getByText('Quiet', { exact: true }).waitFor();

  await choose('multi-gpu');
  await open('graphics');
  await selection('multi-gpu');
  await main.getByRole('region', { name: 'Integrated graphics' }).waitFor();
  await main.getByRole('combobox', { name: 'Graphics device' }).selectOption('discrete');
  await main.getByRole('region', { name: 'Discrete graphics' }).waitFor();
  await screenshot('multi-gpu-graphics-en-light-960', 'light');

  await choose('sensor-gaps');
  await open('cooling');
  await selection('sensor-gaps');
  await main.getByText('Fan control requires permission in this scenario.', { exact: true }).waitFor();
  await main.getByText('Unavailable', { exact: true }).first().waitFor();
  await choose('external-control');
  await open('control');
  await selection('external-control');
  await main.getByText('Another process management tool', { exact: true }).waitFor();
  await main.getByText('Controlled by another tool', { exact: true }).waitFor();

  await choose('monitor-loss');
  await open('monitors');
  await selection('monitor-loss');
  await main.getByRole('combobox', { name: 'Monitor to inspect' }).selectOption('secondary');
  await main.getByText('Missing', { exact: true }).waitFor();
  await choose('stale');
  await open('processor');
  await main.getByText(/\(stale\)/).waitFor();
  if (fixtureHooks) {
    await page.evaluate(async () => {
      const invoke = (method, options) => window.__TAURI_INTERNALS__.invoke(method, options);
      const admission = await invoke('exploration_admission', {});
      await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key: 'module.processor', value: 'off' });
    });
    await open('profiles');
    await open('processor');
    await chooser.waitFor();
    await main.getByText('Module disabled in Settings.', { exact: true }).waitFor();
    await page.evaluate(async () => {
      const invoke = (method, options) => window.__TAURI_INTERNALS__.invoke(method, options);
      const admission = await invoke('exploration_admission', {});
      await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key: 'module.processor', value: 'on' });
    });
    await open('profiles');
    await open('processor');
  }
  await choose('modules-off');
  await main.getByText('Module disabled', { exact: true }).waitFor();
  await open('graphics');
  await main.getByText('Module disabled', { exact: true }).waitFor();
  await choose('source-recovery');
  await main.getByText(/Source error/).waitFor();
  await open('processor');
  await main.getByText('Loading', { exact: true }).waitFor();

  await checkGeometry('processor', 960, 100, 'light');
  await checkGeometry('graphics', 480, 200, 'light');
  await setLanguage('fr');
  await checkGeometry('monitors', 960, 100, 'dark');
  if (fixtureHooks) await checkScenarioOptions();
  await choose('monitor-loss');
  await main.getByRole('combobox', { name: 'Moniteur à examiner' }).selectOption('secondary');
  await main.getByText('Écran introuvable', { exact: true }).waitFor();
  await screenshot('monitor-loss-monitors-fr-dark-960', 'dark');
  await checkGeometry('cooling', 480, 200, 'dark');
  await choose('stale');
  await screenshot('stale-cooling-fr-dark-480-200', 'dark');

  if (fixtureHooks) {
    await page.evaluate(() => window.settingsFixture.disconnect());
    await chooser.waitFor({ state: 'hidden' });
    await page.evaluate(() => window.settingsFixture.resync());
    await open('cooling');
    await selection('hybrid');

    const url = new URL(page.url());
    url.searchParams.set('profile', 'conformance');
    await viewport(960);
    await page.goto(url.href);
    await page.getByRole('navigation').first().waitFor();
    if (await chooser.count()) throw new Error('Conformance must have no exploratory scenario selector');
  }
  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
