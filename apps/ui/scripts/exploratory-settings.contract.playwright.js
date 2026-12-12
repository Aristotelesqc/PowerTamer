async (page, { geometry, revision, command, fixtureHooks = false, captures } = {}) => {
  const { adapter } = geometry;
  const reports = [];
  const screenshots = [];
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const settings = main.getByRole('navigation');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = main.locator('[data-setting="locale"]').getByRole('combobox');
  const names = {
    en: ['Application', 'Modules', 'Updates', 'Elevated component', 'Data', 'About'],
    fr: ['Application', 'Modules', 'Mises à jour', 'Composant élevé', 'Données', 'À propos'],
  };

  async function select(index) {
    await settings.getByRole('button').nth(index).click();
    await heading.filter({ hasText: names[await page.locator('html').getAttribute('lang')][index] }).waitFor();
  }

  async function viewport(width, scale) {
    await page.setViewportSize({ width, height: 850 });
    await page.evaluate((scale) => {
      const mode = document.documentElement.style;
      if (scale === 200) mode.setProperty('font-size', '200%');
      else mode.removeProperty('font-size');
    }, scale);
  }

  async function screenshot(name, fullPage = true) {
    if (!captures) return;
    const path = captures + '/' + name + '.png';
    await page.evaluate(() => {
      const root = document.documentElement;
      const dark = root.dataset.theme === 'dark' || (!root.dataset.theme && matchMedia('(prefers-color-scheme: dark)').matches);
      root.style.backgroundColor = dark ? '#202020' : '#F3F3F3';
    });
    try {
      await page.screenshot({ path, fullPage, animations: 'disabled', scale: 'css' });
      screenshots.push(name + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }

  await viewport(960, 100);
  await nav.getByRole('button', { name: /^(Settings|Paramètres)$/ }).click();
  await settings.waitFor();
  const initial = await locale.inputValue();
  for (const lang of ['fr', 'en']) {
    await select(0);
    if (await locale.inputValue() !== lang) await locale.selectOption(lang);
    await page.waitForFunction((lang) => document.documentElement.lang === lang, lang);
    for (const [width, scale] of [[960, 100], [480, 200]]) {
      await viewport(width, scale);
      for (const scheme of ['light', 'dark']) {
        await page.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' });
        for (let i = 0; i < names[lang].length; i += 1) {
          await select(i);
          const id = ['application', 'modules', 'updates', 'elevated', 'data', 'about'][i];
          const scenario = [id, lang, scheme, width, scale].join('-');
          if (scheme === 'dark') {
            reports.push(await adapter.run({
              page, scenario, component: 'Settings module',
              subjects: { root: page.locator('html'), main, cards: adapter.all(main.locator('.pt-card')) },
              states: [{ name: 'visible' }],
              invariants: [
                { id: 'no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
                { id: 'cards-do-not-overlap', kind: 'no-overlap', group: 'cards' },
              ],
              revision, command,
            }));
          }
          if (width === 960 || (width === 480 && scheme === 'dark' && lang === 'fr')) {
            await screenshot('settings-' + scenario);
          }
        }
      }
    }
  }

  await viewport(960, 100);
  await select(1);
  const card = main.getByRole('region', { name: 'Cooling', exact: true });
  const cooling = card.getByRole('switch');
  const track = cooling.and(page.locator(':not([aria-busy="true"])'));
  await track.and(page.locator(':checked')).waitFor();
  reports.push(await adapter.run({
    page, scenario: 'module-switch-settings', component: 'ToggleSwitch',
    subjects: { track, card, root: page.locator('html') },
    states: [{ name: 'on' }, { name: 'off', apply: async () => {
      await cooling.click();
      await track.and(page.locator(':not(:checked)')).waitFor();
    } }],
    invariants: [
      { id: 'switch-position-and-size', kind: 'stable-bounds', subject: 'track', properties: ['x', 'y', 'width', 'height'] },
      { id: 'no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
    ],
    revision, command,
  }));
  await card.getByRole('button', { name: /Open.*Cooling/ }).click();
  await heading.filter({ hasText: 'Cooling' }).waitFor();
  await main.getByRole('switch', { name: 'Cooling' }).and(page.locator(':not(:checked)')).waitFor();
  await main.getByText('Disabled', { exact: true }).waitFor();
  const unavailableModule = main.getByRole('region', { name: 'Module disabled in Settings.' });
  await unavailableModule.waitFor();
  if (await main.getByRole('button', { name: /Fan curve/ }).count()) {
    throw new Error('A disabled cooling module must not offer curve editing');
  }
  await main.getByRole('switch', { name: 'Cooling' }).press('Enter');
  await unavailableModule.waitFor({ state: 'hidden' });
  await nav.getByRole('button', { name: 'Settings', exact: true }).click();
  await select(2);

  const modes = main.getByRole('radiogroup', { name: 'Update mode' });
  await modes.getByRole('radio', { name: /^Ask me/ }).and(page.locator(':checked')).waitFor();
  const channel = main.getByRole('combobox', { name: 'Release channel' });
  await channel.selectOption('dev');
  await page.waitForFunction(() => [...document.querySelectorAll('main select')].some((select) => select.value === 'dev'));
  await main.getByRole('button', { name: 'Check now' }).click();
  await main.getByText('Build staged. Review the target to confirm installation.').waitFor();
  await main.getByRole('button', { name: 'Review build', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Confirm simulated installation' });
  await dialog.getByText(/0\.0\.0-dev\.210.*UI-210/).waitFor();
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'hidden' });
  await main.getByRole('button', { name: 'Review build', exact: true }).and(page.locator(':focus')).waitFor();
  await main.getByRole('button', { name: 'Review build', exact: true }).click();
  await dialog.getByRole('button', { name: 'Install this build' }).click();
  await main.getByText('Simulated installation complete.').waitFor();
  await main.getByRole('region', { name: 'Installed build · simulated' }).getByText(/0\.0\.0-dev\.210/).waitFor();
  await main.getByRole('button', { name: /Retained Dev builds/ }).click();
  if (await main.getByRole('listitem').count() !== 10) throw new Error('Expected ten retained Dev builds');
  if (!await main.getByRole('button', { name: /Review.*0\.0\.0-dev\.204/ }).isDisabled()) {
    throw new Error('An incompatible build can be installed');
  }
  await main.getByRole('button', { name: /Review.*0\.0\.0-dev\.202/ }).click();
  await dialog.getByRole('button', { name: 'Install this build' }).click();
  await main.getByText('This build failed simulated verification. Choose a different build.', { exact: true }).waitFor();
  await main.getByRole('region', { name: 'Installed build · simulated' }).getByText(/0\.0\.0-dev\.210/).waitFor();
  await modes.getByRole('radio', { name: /^Ask me/ }).and(page.locator(':checked')).waitFor();
  await screenshot('settings-updates-verification-rejected-en-dark-960-100', false);
  await main.getByRole('button', { name: /Review.*0\.0\.0-dev\.207/ }).click();
  await dialog.getByText(/0\.0\.0-dev\.207.*UI-207.*6:00 PM.*UTC/).waitFor();
  await dialog.getByText('After returning to an earlier build, update mode becomes Manual.').waitFor();
  await screenshot('settings-updates-downgrade-en-dark-960-100', false);
  await dialog.getByRole('button', { name: 'Install this build' }).click();
  await modes.getByRole('radio', { name: /^Manual/ }).and(page.locator(':checked')).waitFor();
  await main.getByRole('region', { name: 'Installed build · simulated' }).getByText(/0\.0\.0-dev\.207/).waitFor();

  if (fixtureHooks) {
    await page.evaluate(() => window.settingsFixture.disconnect());
    await settings.waitFor({ state: 'hidden' });
    await nav.getByRole('button', { name: 'Cooling' }).waitFor({ state: 'hidden' });
    await page.evaluate(() => window.settingsFixture.resync());
    await nav.getByRole('button', { name: 'Cooling' }).click();
    await main.getByRole('switch', { name: 'Cooling' }).and(page.locator(':checked')).waitFor();
  }

  await nav.getByRole('button', { name: 'Settings', exact: true }).click();
  await select(0);
  if (initial !== 'en') await locale.selectOption(initial);
  const status = reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail';
  return { status, summary: reports.flatMap((report) => report.summary), reports, screenshots };
}
