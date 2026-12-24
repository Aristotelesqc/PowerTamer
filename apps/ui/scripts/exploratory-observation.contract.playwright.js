async (page, { geometry, revision, command, fixtureHooks = false, captures } = {}) => {
  const { adapter } = geometry;
  const main = page.getByRole('main');
  const nav = page.getByRole('navigation').first();
  const reports = [];
  const screenshots = [];

  async function visit(route) {
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    await page.setViewportSize({ width: 960, height: 850 });
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
  }

  async function measure(scenario, theme) {
    reports.push(await adapter.run({
      page, scenario, component: 'Exploratory Observation', revision, command,
      subjects: { root: page.locator('html'), main }, states: [{ name: 'visible' }],
      invariants: [
        { id: 'root-no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'main-no-inline-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
      ],
    }));
    if (!captures) return;
    await page.evaluate((theme) => {
      document.documentElement.style.backgroundColor = theme === 'dark' ? '#202020' : '#F3F3F3';
      window.scrollTo(0, 0);
    }, theme);
    try {
      await page.screenshot({ path: captures + '/' + scenario + '.png', fullPage: true, animations: 'disabled', scale: 'css' });
      screenshots.push(scenario + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }

  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const french = (await page.locator('html').getAttribute('lang')) === 'fr';
  await visit('general');
  if (await language.inputValue() !== 'en') await language.selectOption('en');
  await page.waitForFunction(() => document.documentElement.lang === 'en');

  await visit('activity');
  const control = main.getByRole('switch', { name: 'Observation mode' });
  await main.getByText('Observation is off', { exact: true }).waitFor();
  await control.press('Enter');
  await main.getByText('Preparing to observe', { exact: true }).waitFor();
  await main.getByText('Observation is active', { exact: true }).waitFor();
  const decisions = main.getByRole('region', { name: 'Simulated decisions' });
  await decisions.getByText('Would apply a light processor limit', { exact: true }).waitFor();
  await decisions.locator('time[datetime]').waitFor();
  await measure('activity-observing-en-light', 'light');

  await visit('status');
  await main.getByText('Observation is active', { exact: true }).waitFor();
  await main.getByRole('region', { name: 'Effective power tier' }).waitFor();
  await main.getByRole('button', { name: 'View decisions' }).click();
  await decisions.getByText('Would apply a light processor limit', { exact: true }).waitFor();
  await visit('status');
  await main.getByRole('button', { name: 'Stop observing' }).click();
  await main.getByRole('button', { name: 'View decisions' }).waitFor({ state: 'hidden' });
  await visit('activity');
  await main.getByText('Observation is off', { exact: true }).waitFor();
  await decisions.getByText('Would apply a light processor limit', { exact: true }).waitFor();

  async function chooseScenario(id) {
    await page.evaluate(async (scenario) => {
      const invoke = (method, parameters) => window.__TAURI_INTERNALS__.invoke(method, parameters);
      const admission = await invoke('exploration_admission', {});
      if (!admission.eligible || admission.profile !== 'exploratory' || !admission.connection_epoch) {
        throw new Error('The contract needs a verified exploratory session');
      }
      await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key: 'scenario.selected', value: scenario });
    }, id);
  }
  for (const id of ['stale', 'source-recovery', 'modules-off']) {
    await chooseScenario(id);
    await control.press('Enter');
    await main.getByText('Observation is active', { exact: true }).waitFor();
    await decisions.getByText(/^No Drowsy decision/).waitFor();
    if (await decisions.locator('time').count()) throw new Error('Unexpected processor decision for ' + id);
    await control.press('Enter');
    await main.getByText('Observation is off', { exact: true }).waitFor();
  }
  await chooseScenario('hybrid');
  await control.press('Enter');
  await main.getByText('Preparing to observe', { exact: true }).waitFor();
  await control.press('Enter');
  await main.getByText('Observation stopped · recovery unconfirmed').waitFor();
  await visit('status');
  await main.getByText('Observation stopped · recovery unconfirmed').waitFor();
  await chooseScenario('external-control');
  await visit('general');
  await language.selectOption('fr');
  await page.waitForFunction(() => document.documentElement.lang === 'fr');
  await visit('activity');
  await main.getByText('Observation arrêtée · récupération non confirmée').waitFor();
  const translatedControl = main.getByRole('switch', { name: 'Mode Observation' });
  await translatedControl.press('Enter');
  await main.getByText(/^V\u00e9rification de la restitution/).waitFor();
  await translatedControl.and(page.locator(':checked')).waitFor();
  await main.getByText('Observation · récupération non résolue', { exact: true }).waitFor();
  await main.getByText('Aucune décision n’a été consignée, car la récupération reste non résolue.', { exact: true }).waitFor();
  await translatedControl.press('Enter');
  await main.getByText('Observation arrêtée · récupération non confirmée').waitFor();
  await visit('status');
  await main.getByText('Observation arrêtée · récupération non confirmée').waitFor();
  await visit('activity');
  await main.getByText('Observation arrêtée · récupération non confirmée').waitFor();
  await page.setViewportSize({ width: 480, height: 850 });
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await page.emulateMedia({ colorScheme: 'dark', forcedColors: captures ? 'none' : 'active', reducedMotion: 'reduce' });
  await measure('activity-unresolved-fr-dark-480-200', 'dark');

  if (fixtureHooks) {
    await page.evaluate(() => window.settingsFixture.disconnect());
    await main.getByRole('switch', { name: 'Mode Observation' }).waitFor({ state: 'hidden' });
    await page.evaluate(() => window.settingsFixture.resync());
    await visit('activity');
    await main.getByText('Observation désactivée', { exact: true }).waitFor();

    const url = new URL(page.url());
    url.searchParams.set('profile', 'conformance');
    await page.goto(url.href);
    await page.getByRole('navigation').first().waitFor();
    if (await page.getByRole('button', { name: /^(Activity|Activité)/ }).count()) {
      throw new Error('Conformance exposes the exploratory Activity destination');
    }
  }

  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
