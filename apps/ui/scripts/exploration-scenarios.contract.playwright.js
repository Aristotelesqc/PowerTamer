async (page, { geometry, revision, command, fixtureHooks = false, captures } = {}) => {
  const { adapter } = geometry;
  const reports = [];
  const screenshots = [];
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const chooser = main.getByRole('combobox', { name: /^(Machine scenario|Scénario de la machine)$/ });
  const names = {
    en: { settings: 'Settings', processor: 'Processor', graphics: 'Graphics', cooling: 'Cooling', monitors: 'Monitors', control: 'Who controls what', profiles: 'Profiles' },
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
    await chooser.selectOption(id);
    await selection(id);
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
  await open('processor');
  await selection('hybrid');
  await main.getByText('Performance cores', { exact: true }).waitFor();
  await main.getByText('Efficiency cores', { exact: true }).waitFor();
  await choose('simple');
  await main.getByText('Uniform cores', { exact: true }).waitFor();
  await open('profiles');
  await selection('simple');
  await main.getByRole('region', { name: 'Profile in this scenario' })
    .getByText('Quiet', { exact: true }).waitFor();

  await choose('multi-gpu');
  await open('graphics');
  await selection('multi-gpu');
  await main.getByText('Integrated graphics', { exact: true }).waitFor();
  await main.getByText('Discrete graphics', { exact: true }).waitFor();
  await screenshot('multi-gpu-graphics-en-light-960', 'light');

  await choose('sensor-gaps');
  await open('cooling');
  await selection('sensor-gaps');
  await main.getByText('Permission required', { exact: true }).waitFor();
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
  await main.getByText('Disabled in this scenario', { exact: true }).waitFor();
  await open('graphics');
  await main.getByText('Disabled in this scenario', { exact: true }).waitFor();
  await choose('source-recovery');
  await main.getByText(/Source error/).waitFor();
  await open('processor');
  await main.getByText('Loading', { exact: true }).waitFor();

  await checkGeometry('processor', 960, 100, 'light');
  await checkGeometry('graphics', 480, 200, 'light');
  await setLanguage('fr');
  await checkGeometry('monitors', 960, 100, 'dark');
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
