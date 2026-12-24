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

  // The settings sub-pages in order, by route id; names[lang][index] is each one's heading.
  const subPages = ['general', 'settings-modules', 'settings-updates', 'settings-elevated', 'settings-data', 'settings-about'];
  async function select(index) {
    const lang = await page.locator('html').getAttribute('lang');
    await settings.locator(`[data-route-id="${subPages[index]}"]`).click();
    await settings.locator(`[data-route-id="${subPages[index]}"][aria-current="page"]`).waitFor();
    await main.getByRole('heading', { level: 1, name: names[lang][index], exact: true }).waitFor();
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
  await nav.locator('[data-route-id="general"]').click();
  await nav.locator('[data-route-id="general"][aria-current="page"]').waitFor();
  await settings.waitFor();
  const initial = await locale.inputValue();
  for (const lang of ['fr', 'en']) {
    await select(0);
    if (await locale.inputValue() !== lang) await locale.selectOption(lang);
    await page.waitForFunction((lang) => document.documentElement.lang === lang, lang);
    for (const [width, scale] of [[960, 100], [480, 200]]) {
      await viewport(width, scale);
      reports.push(await adapter.run({
        page, scenario: ['settings-navigation', lang, width, scale].join('-'), component: 'Settings navigation',
        subjects: { settings },
        states: names[lang].map((name, index) => ({ name, apply: async () => {
          await select(index);
          await page.evaluate(() => window.scrollTo(0, 0));
        } })),
        invariants: [
          { id: 'navigation-bounds-across-routes', kind: 'stable-bounds', subject: 'settings',
            properties: ['x', 'y', 'width', 'height'] },
        ],
        revision, command,
      }));
      for (const scheme of ['light', 'dark']) {
        await page.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' });
        for (let i = 0; i < names[lang].length; i += 1) {
          await select(i);
          const id = ['application', 'modules', 'updates', 'elevated', 'data', 'about'][i];
          const scenario = [id, lang, scheme, width, scale].join('-');
          if (scheme === 'dark') {
            reports.push(await adapter.run({
              page, scenario, component: 'Settings module',
              subjects: { root: page.locator('html'), main, cards: adapter.all(main.locator('[data-ui-component="settings-card"]')) },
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
  await nav.locator('[data-route-id="general"]').click();
  await nav.locator('[data-route-id="general"][aria-current="page"]').waitFor();
  await select(2);

  const modes = main.getByRole('radiogroup', { name: 'Update mode' });
  const automatic = modes.getByRole('radio', { name: /^Automatic/ });
  const ask = modes.getByRole('radio', { name: /^Ask me/ });
  const manual = modes.getByRole('radio', { name: /^Manual/ });
  const installed = main.getByRole('region', { name: 'Installed build · simulated' });
  const check = main.getByRole('button', { name: 'Check now' });
  const review = main.getByRole('button', { name: 'Review build', exact: true });
  const dialog = page.getByRole('dialog', { name: 'Confirm simulated installation' });
  const install = dialog.getByRole('button', { name: 'Install this build' });
  const downgrade = dialog.getByText('After returning to an earlier build, update mode becomes Manual.');
  await ask.and(page.locator(':checked')).waitFor();

  // The previously installed Dev build has lower precedence but was published later.
  await main.getByRole('button', { name: 'Revert to previous version' }).click();
  await dialog.getByText(/0\.0\.0-dev\.209.*0\.0\.0-dev\.208.*UI-208.*7:00 PM.*UTC/).waitFor();
  if (!await downgrade.isVisible()) throw new Error('The previous Dev build is a downgrade by version');
  await install.click();
  await installed.getByText(/0\.0\.0-dev\.208/).waitFor();
  await manual.and(page.locator(':checked')).waitFor();

  // ADR 0027: a Dev build has developer mode on; the channel follows the selection.
  const developer = main.getByRole('switch', { name: /^(Developer mode|Mode développeur)$/ });
  const channel = main.getByRole('combobox', { name: 'Release channel' });
  const returnSource = main.getByRole('combobox', { name: /^(Simulated return to Stable|Retour à Stable simulé)$/ });
  const reason = main.locator('.developer .reason');
  await developer.and(page.locator(':checked:enabled')).waitFor();
  if (await channel.inputValue() !== 'dev') throw new Error('A Dev build starts on the Dev channel');
  await ask.click();
  await ask.and(page.locator(':checked')).waitFor();
  await check.click();
  await review.click();
  await dialog.getByText(/0\.0\.0-dev\.208.*0\.0\.0-dev\.210/).waitFor();
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'hidden' });

  // The row and its explanation keep their place while the core's answer changes.
  const blockedReasons = {
    en: {
      checking: 'Checking whether', offline: 'cannot be reached', no_stable: 'no Stable release can be installed',
      stable_lacks_developer_mode: 'has no developer mode yet',
    },
    fr: {
      checking: 'Vérification de la possibilité', offline: 'est injoignable',
      no_stable: 'aucune version Stable ne peut remplacer', stable_lacks_developer_mode: 'n’a pas encore ce mode',
    },
  };
  const blockedStates = Object.keys(blockedReasons.en);
  const described = await developer.getAttribute('aria-describedby');
  if (!described?.split(' ').includes(await reason.getAttribute('id'))) {
    throw new Error('The developer switch must be described by its explanation');
  }
  // A Select shows its old value until the write is done; wait for the committed one.
  async function selectValue(control, value) {
    await control.selectOption(value);
    await control.locator('option[value="' + value + '"]:checked').waitFor({ state: 'attached' });
  }
  async function returnState(value) {
    await selectValue(returnSource, value);
    await developer.and(page.locator(value === 'available' ? ':enabled' : ':disabled')).waitFor();
    if (value !== 'available') {
      const lang = await page.locator('html').getAttribute('lang');
      await reason.getByText(blockedReasons[lang][value]).and(page.locator(':not([aria-hidden="true"])')).waitFor();
    }
  }
  async function greyedSwitch(lang, width, scale) {
    await viewport(width, scale);
    reports.push(await adapter.run({
      page, scenario: ['developer-switch', lang, width, scale].join('-'), component: 'Settings developer mode',
      subjects: { toggle: developer, reason, source: returnSource },
      states: ['available', ...blockedStates, 'available'].map((value, index) => ({
        name: index + '-' + value, apply: async () => {
          await returnState(value);
          await developer.scrollIntoViewIfNeeded();
        },
      })),
      invariants: [
        { id: 'switch-does-not-move', kind: 'stable-bounds', subject: 'toggle', properties: ['x', 'y', 'width', 'height'] },
        { id: 'reason-area-keeps-its-size', kind: 'stable-bounds', subject: 'reason', properties: ['x', 'y', 'width', 'height'] },
        { id: 'following-row-does-not-move', kind: 'stable-bounds', subject: 'source', properties: ['x', 'y', 'width', 'height'] },
      ],
      revision, command,
    }));
    await viewport(960, 100);
  }
  await greyedSwitch('en', 960, 100);
  for (const value of blockedStates) {
    await returnState(value);
    await screenshot('settings-updates-developer-' + value + '-en-dark-960-100', false);
  }
  await returnState('available');
  await select(0);
  await locale.selectOption('fr');
  await page.waitForFunction(() => document.documentElement.lang === 'fr');
  await select(2);
  await greyedSwitch('fr', 480, 200);
  await select(0);
  await locale.selectOption('en');
  await page.waitForFunction(() => document.documentElement.lang === 'en');
  await select(2);

  // Upgrading to Stable from the Dev build keeps developer mode on.
  await selectValue(channel, 'stable');
  // Stable has higher precedence despite its earlier publication. The reverse move is a downgrade.
  await ask.click();
  await ask.and(page.locator(':checked')).waitFor();
  await check.click();
  await review.click();
  await dialog.getByText(/0\.0\.0-dev\.208.*0\.1\.0.*STABLE-1.*6:00 PM.*UTC/).waitFor();
  if (await downgrade.isVisible()) throw new Error('The older Stable publication is an upgrade by version');
  await install.click();
  await installed.getByText(/0\.1\.0/).waitFor();
  await developer.and(page.locator(':checked')).waitFor();

  // On Stable, turning the mode off hides the controls and resets the channel without a prompt.
  await selectValue(channel, 'dev');
  await developer.click();
  await channel.waitFor({ state: 'hidden' });
  await installed.getByText(/STABLE-1/).waitFor();
  if (await main.getByRole('button', { name: /Retained builds/ }).count()) {
    throw new Error('The build list must stay hidden while developer mode is off');
  }
  if (!await main.getByRole('button', { name: 'Revert to previous version' }).isVisible()) {
    throw new Error('Reverting to the previous build must stay available without developer mode');
  }
  await screenshot('settings-updates-developer-off-stable-en-dark-960-100', false);
  const enableDialog = page.getByRole('dialog', { name: 'Turn on developer mode?' });
  await developer.click();
  await enableDialog.waitFor();
  await page.keyboard.press('Escape');
  await enableDialog.waitFor({ state: 'hidden' });
  if (await developer.isChecked()) throw new Error('Cancelling must leave developer mode off');
  await developer.click();
  await enableDialog.waitFor();
  await screenshot('settings-updates-developer-enable-dialog-en-dark-960-100', false);
  await enableDialog.getByRole('button', { name: 'Turn on' }).click();
  await developer.and(page.locator(':checked')).waitFor();
  await channel.waitFor();
  if (await channel.inputValue() !== 'stable') throw new Error('Expected Stable after leaving developer mode');

  await automatic.click();
  await automatic.and(page.locator(':checked')).waitFor();
  await main.getByRole('button', { name: /Retained builds/ }).click();
  if (await main.getByRole('listitem').count() !== 2) throw new Error('Expected the retained Stable releases');
  await main.getByRole('button', { name: /Retained builds/ }).click();
  await selectValue(channel, 'dev');
  await check.click();
  await main.getByText('Build staged. Review the target to confirm installation.').waitFor();
  await review.click();
  await dialog.getByText(/0\.1\.0.*0\.0\.0-dev\.210.*UI-210.*6:00 PM.*UTC/).waitFor();
  if (!await downgrade.isVisible()) throw new Error('The newer Dev publication is a downgrade by version');
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'hidden' });
  await installed.getByText(/0\.1\.0/).waitFor();
  await review.and(page.locator(':focus')).waitFor();
  await review.click();
  await install.click();
  await main.getByText('Simulated installation complete.').waitFor();
  await installed.getByText(/0\.0\.0-dev\.210/).waitFor();
  await manual.and(page.locator(':checked')).waitFor();
  await ask.click();
  await ask.and(page.locator(':checked')).waitFor();
  await main.getByRole('button', { name: /Retained builds/ }).click();
  if (await main.getByRole('listitem').count() !== 10) throw new Error('Expected ten retained Dev builds');
  if (!await main.getByRole('button', { name: /Review.*0\.0\.0-dev\.204/ }).isDisabled()) {
    throw new Error('An incompatible build can be installed');
  }
  await main.getByRole('button', { name: /Review.*0\.0\.0-dev\.202/ }).click();
  await install.click();
  await main.getByText('This build failed simulated verification. Choose a different build.', { exact: true }).waitFor();
  await installed.getByText(/0\.0\.0-dev\.210/).waitFor();
  await ask.and(page.locator(':checked')).waitFor();
  await screenshot('settings-updates-verification-rejected-en-dark-960-100', false);
  await main.getByRole('button', { name: /Review.*0\.0\.0-dev\.207/ }).click();
  await dialog.getByText(/0\.0\.0-dev\.207.*UI-207.*6:00 PM.*UTC/).waitFor();
  await downgrade.waitFor();
  await screenshot('settings-updates-downgrade-en-dark-960-100', false);
  await install.click();
  await manual.and(page.locator(':checked')).waitFor();
  await installed.getByText(/0\.0\.0-dev\.207/).waitFor();

  // Turning developer mode off on Dev is one confirmed switch to Stable. It is not a downgrade
  // and leaves the update mode alone.
  await selectValue(channel, 'stable');
  const leaveDialog = page.getByRole('dialog', { name: 'Return to Stable?' });
  await developer.click();
  await leaveDialog.getByText(/0\.0\.0-dev\.207.*0\.1\.0.*STABLE-1.*6:00 PM.*UTC/).waitFor();
  await page.keyboard.press('Escape');
  await leaveDialog.waitFor({ state: 'hidden' });
  await developer.and(page.locator(':checked')).waitFor();
  await installed.getByText(/0\.0\.0-dev\.207/).waitFor();
  await screenshot('settings-updates-return-cancelled-en-dark-960-100', false);
  if (captures) {
    async function leaveCapture(name) {
      await developer.click();
      await page.getByRole('dialog').waitFor();
      await screenshot(name, false);
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'hidden' });
    }
    await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
    await leaveCapture('settings-updates-return-dialog-en-light-960-100');
    await select(0);
    await locale.selectOption('fr');
    await page.waitForFunction(() => document.documentElement.lang === 'fr');
    await select(2);
    await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' });
    await leaveCapture('settings-updates-return-dialog-fr-dark-960-100');
    await viewport(480, 200);
    await developer.scrollIntoViewIfNeeded();
    await screenshot('settings-updates-developer-on-fr-dark-480-200', false);
    await leaveCapture('settings-updates-return-dialog-fr-dark-480-200');
    await returnState('offline');
    await developer.scrollIntoViewIfNeeded();
    await screenshot('settings-updates-developer-offline-fr-dark-480-200', false);
    await returnState('available');
    await viewport(960, 100);
    await select(0);
    await locale.selectOption('en');
    await page.waitForFunction(() => document.documentElement.lang === 'en');
    await select(2);
  }
  await developer.click();
  await leaveDialog.getByRole('button', { name: 'Return to Stable' }).click();
  await installed.getByText(/0\.1\.0/).waitFor();
  await developer.and(page.locator(':not(:checked)')).waitFor();
  await channel.waitFor({ state: 'hidden' });
  await manual.and(page.locator(':checked')).waitFor();

  // Reverting to a Dev build with the mode off turns it on again.
  await main.getByRole('button', { name: 'Revert to previous version' }).click();
  await install.click();
  await installed.getByText(/0\.0\.0-dev\.207/).waitFor();
  await developer.and(page.locator(':checked')).waitFor();
  if (await channel.inputValue() !== 'stable') throw new Error('Reverting must not change the selected channel');

  if (fixtureHooks) {
    await page.evaluate(() => window.settingsFixture.disconnect());
    await settings.waitFor({ state: 'hidden' });
    await nav.getByRole('button', { name: 'Cooling' }).waitFor({ state: 'hidden' });
    await installed.waitFor({ state: 'hidden' });
    if (await page.title() !== 'PowerTamer (Exploration)') throw new Error('Mock identity changed on disconnect');
    await page.evaluate(() => window.settingsFixture.resync());
    await nav.locator('[data-route-id="cooling"]').click();
    await nav.locator('[data-route-id="cooling"][aria-current="page"]').waitFor();
    await main.getByRole('switch', { name: 'Cooling' }).and(page.locator(':checked')).waitFor();
    await nav.locator('[data-route-id="general"]').click();
    await nav.locator('[data-route-id="general"][aria-current="page"]').waitFor();
    await select(2);
    await check.and(page.locator(':enabled')).waitFor();
    await installed.getByText(/0\.0\.0-dev\.209/).waitFor();

    await nav.locator('[data-route-id="tiers"]').click();
    await nav.locator('[data-route-id="tiers"][aria-current="page"]').waitFor();
    const limits = main.getByRole('button', { name: /^Custom Drowsy limits/ });
    const expanded = limits.and(page.locator('[aria-expanded="true"]'));
    await limits.click();
    const dwell = main.getByRole('combobox', { name: 'Low load needed for' });
    const draft = await dwell.evaluate((select) =>
      [...select.options].find((option) => option.value && option.value !== select.value).value);
    const writes = await page.evaluate(() => window.settingsFixture.requests.length);
    await dwell.selectOption(draft);
    await main.getByText('Unsaved limits', { exact: true }).waitFor();
    await page.evaluate(() => window.settingsFixture.disconnect());
    await nav.getByRole('button', { name: 'Cooling' }).waitFor({ state: 'hidden' });
    await page.evaluate(() => window.settingsFixture.resync());
    await nav.getByRole('button', { name: 'Cooling' }).waitFor();
    if (!await expanded.isVisible() || await dwell.inputValue() !== draft) {
      throw new Error('Reconnect discarded the integrated Tiers draft or closed its editor');
    }
    if (await page.evaluate(() => window.settingsFixture.requests.length) !== writes) {
      throw new Error('Reconnect submitted the integrated Tiers draft');
    }
  }

  await nav.locator('[data-route-id="general"]').click();
  await nav.locator('[data-route-id="general"][aria-current="page"]').waitFor();
  await select(0);
  if (initial !== 'en') await locale.selectOption(initial);
  const status = reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail';
  return { status, summary: reports.flatMap((report) => report.summary), reports, screenshots };
}
