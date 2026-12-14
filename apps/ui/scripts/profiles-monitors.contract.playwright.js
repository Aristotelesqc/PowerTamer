async (page, { geometry, revision, command, captures } = {}) => {
  const { adapter } = geometry;
  const main = page.getByRole('main');
  const nav = page.getByRole('navigation').first();
  const reports = [];
  const screenshots = [];
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const selector = main.getByRole('combobox', { name: /^(Machine scenario|Scénario de la machine)$/ });
  let locale = 'en';

  async function visit(name, width = 960, scale = 100) {
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    await page.setViewportSize({ width: 960, height: 850 });
    await nav.getByRole('button', { name }).click();
    await page.setViewportSize({ width, height: 850 });
    await page.evaluate((scale) => { document.documentElement.style.fontSize = scale === 200 ? '200%' : ''; }, scale);
  }

  async function choose(id) {
    await selector.selectOption(id);
    await page.waitForFunction((id) => [...document.querySelectorAll('main select')]
      .some((item) => item.value === id && !item.disabled), id);
  }

  async function measure(scenario, theme) {
    reports.push(await adapter.run({
      page, scenario, component: 'Exploratory profiles and monitors', revision, command,
      subjects: { root: page.locator('html'), main, cards: adapter.all(main.locator('[data-ui-component="settings-card"]')) },
      states: [{ name: 'visible' }],
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'no-page-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
        { id: 'cards-do-not-overlap', kind: 'no-overlap', group: 'cards' },
      ],
    }));
    if (!captures) return;
    await page.evaluate((theme) => {
      document.documentElement.style.backgroundColor = theme === 'dark' ? '#202020' : '#F3F3F3';
      window.scrollTo(0, 0);
    }, theme);
    try {
      await page.screenshot({ path: captures + '/' + scenario + '.png', fullPage: true, scale: 'css', animations: 'disabled' });
      screenshots.push(scenario + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }

  locale = (await page.locator('html').getAttribute('lang')) === 'fr' ? 'fr' : 'en';
  await visit(locale === 'fr' ? /^Paramètres$/ : /^Settings$/);
  if (await language.inputValue() !== 'en') await language.selectOption('en');
  await page.waitForFunction(() => document.documentElement.lang === 'en');
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });

  await visit(/^Profiles/);
  const installed = main.getByRole('region', { name: 'Profile in this scenario' });
  const profile = main.getByRole('combobox', { name: 'Profile to preview' });
  await choose('hybrid');
  await installed.getByText('Balanced', { exact: true }).waitFor();
  await profile.selectOption('quiet');
  await main.getByText('Preview has omissions', { exact: true }).waitFor();
  await main.getByText(/Skipped.*This revision is not confirmed active/).waitFor();
  await installed.getByText('Balanced', { exact: true }).waitFor();
  await measure('profiles-optional-en-light', 'light');

  await choose('sensor-gaps');
  await main.getByText(/Skipped.*Cooling control requires permission/).waitFor();
  await choose('multi-gpu');
  await profile.selectOption('responsive');
  await main.getByText('Prerequisite satisfied in this scenario', { exact: true }).waitFor();
  await main.getByText('Sample plan ready', { exact: true }).waitFor();

  await page.evaluate(async () => {
    const invoke = (method, options) => window.__TAURI_INTERNALS__.invoke(method, options);
    const admission = await invoke('exploration_admission', {});
    if (!admission.eligible || admission.profile !== 'exploratory' || !admission.connection_epoch) {
      throw new Error('The contract needs a verified exploratory session');
    }
    await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key: 'module.graphics', value: 'off' });
  });
  await visit(/^Home$/);
  await visit(/^Profiles/);
  await main.getByText(/Skipped.*Module disabled in Settings/).waitFor();

  await visit(/^Monitors/);
  const monitor = main.getByRole('combobox', { name: 'Monitor to inspect' });
  await monitor.selectOption('secondary');
  const check = main.getByRole('button', { name: 'Run simulated check' });
  await check.press('Enter');
  await main.getByText('The display replied to the sample query. Software wake is still unverified.', { exact: true }).waitFor();
  await main.getByRole('button', { name: /Before managing this monitor/ }).click();
  await main.getByText(/which input and sign-in devices/).waitFor();
  await measure('monitors-connected-en-light', 'light');
  await monitor.selectOption('primary');
  await monitor.selectOption('secondary');
  await main.getByText('Ready to check this display.', { exact: true }).waitFor();
  await main.getByRole('button', { name: 'Run simulated check' }).click();
  await choose('simple');
  await choose('multi-gpu');
  await monitor.selectOption('secondary');
  await main.getByText('Ready to check this display.', { exact: true }).waitFor();

  await visit(/^Settings$/);
  await language.selectOption('fr');
  await page.waitForFunction(() => document.documentElement.lang === 'fr');
  await page.emulateMedia({ colorScheme: 'dark', forcedColors: captures ? 'none' : 'active', reducedMotion: 'reduce' });

  await visit(/^Profils/, 480, 200);
  await choose('external-control');
  await main.getByText('Plan d’exemple bloqué', { exact: true }).waitFor();
  await main.getByText(/Bloquée.*Un autre outil contrôle cette ressource/).waitFor();
  if (await main.getByText('Incluse dans le plan d’exemple', { exact: true }).count()) {
    throw new Error('A blocked plan must not show an applicable contribution');
  }
  await measure('profiles-blocked-fr-dark-480-200', 'dark');

  await visit(/^Moniteurs/, 480, 200);
  await choose('monitor-loss');
  await main.getByRole('combobox', { name: 'Moniteur à examiner' }).selectOption('secondary');
  await main.getByText('Écran introuvable', { exact: true }).waitFor();
  await main.getByText('Dernière résolution connue', { exact: true }).waitFor();
  if (!await main.getByRole('button', { name: 'Lancer la vérification simulée' }).isDisabled()) {
    throw new Error('A missing monitor must not expose an active check');
  }
  await measure('monitors-missing-fr-dark-480-200', 'dark');

  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
