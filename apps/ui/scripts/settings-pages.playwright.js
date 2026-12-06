async (page) => {
  const main = page.getByRole('main');
  const menu = page.getByRole('button', { name: 'Menu', exact: true });
  const drawer = page.getByRole('dialog', { name: 'Settings navigation' });
  const passed = [];

  function equal(actual, expected, description) {
    if (actual !== expected) {
      throw new Error(`${description}: expected ${JSON.stringify(expected)}, received ${JSON.stringify(actual)}`);
    }
  }

  async function focused(locator) {
    const element = await locator.elementHandle();
    await page.waitForFunction((element) => document.activeElement === element, element);
  }

  async function closeToMenu() {
    await drawer.waitFor({ state: 'hidden' });
    await focused(menu);
    await page.waitForFunction((button) => button.getAttribute('aria-expanded') === 'false', await menu.elementHandle());
  }

  async function navigate(name) {
    await menu.click();
    await drawer.getByRole('button', { name, exact: true }).click();
    await drawer.waitFor({ state: 'hidden' });
    await focused(main.getByRole('heading', { name, exact: true, level: 1 }));
  }

  await page.setViewportSize({ width: 600, height: 800 });
  await main.getByText('This section’s state is unknown').waitFor();
  await main.getByText('Simulated data', { exact: true }).waitFor();
  equal(await main.locator('aside').count(), 1, 'Simulation shares the page with one notice');

  await menu.press('Enter');
  await focused(drawer.getByRole('button', { name: 'Status', exact: true }));
  await page.keyboard.press('Escape');
  await closeToMenu();
  await menu.click();
  await drawer.waitFor();
  await page.mouse.click(570, 420);
  await closeToMenu();
  await menu.click();
  await drawer.getByRole('button', { name: 'Status', exact: true }).click();
  await closeToMenu();
  await navigate('Keep-awake');
  passed.push('Drawer restores menu focus on Escape, backdrop and same-page selection, and heading focus on page change');

  const competitors = main.getByRole('listitem');
  const previousFirst = await competitors.first().elementHandle();
  await page.evaluate(() => window.settingsFixture.reorder());
  equal((await competitors.first().textContent()).includes('Caffeine'), true, 'Competitor order updates');
  equal(await competitors.last().evaluate((node, previous) => node === previous, previousFirst), true,
    'The existing PowerToys competitor node moves with its tool identity');
  passed.push('Competitor reordering preserves DOM identity');

  await navigate('General');
  const locale = main.getByRole('combobox');
  await locale.selectOption('fr');
  await main.getByRole('heading', { name: 'Général', exact: true }).waitFor();
  await locale.selectOption('en');
  await main.getByRole('heading', { name: 'General', exact: true }).waitFor();
  const tray = main.getByRole('switch', { name: 'Show the PowerTamer tray icon' });
  await tray.click();
  await page.waitForFunction(() => document.querySelector('[data-setting="tray_icon_enabled"] input')?.checked);
  await page.evaluate(() => window.settingsFixture.yieldGeneral());
  await tray.waitFor({ state: 'hidden' });
  await main.getByText('Another tool manages this setting.').first().waitFor();
  passed.push('General uses the confirmed language and presents the tray preference according to capability');

  await navigate('Tiers');
  const writesBeforeTiers = await page.evaluate(() => window.settingsFixture.requests.length);
  const away = main.getByRole('group', { name: 'Idle time before entering Away' });
  equal(await away.getByRole('spinbutton').inputValue(), '', 'Follow Windows starts with an empty override editor');
  const row = main.getByRole('group', { name: 'Single-core load threshold for leaving Drowsy' });
  const field = row.getByRole('spinbutton');
  const apply = row.getByRole('button', { name: /^Apply/ });
  const review = row.getByRole('button', { name: /^Review the draft/ });
  const dialog = page.getByRole('dialog', { name: 'Single-core load threshold for leaving Drowsy' });
  const current = (value) => row.getByText(new RegExp(`Current value:.*${value}`));
  const requests = () => page.evaluate((count) => window.settingsFixture.requests.slice(count), writesBeforeTiers);
  const setTier = (field, value) => page.evaluate(([field, value]) => window.settingsFixture.setTier(field, value),
    [field, value]);

  await field.fill('55');
  await setTier('enabled', true);
  equal(await field.inputValue(), '55', 'An unrelated update preserves typed text');
  await field.press('Enter');
  equal((await requests()).length, 0, 'Enter only proposes');
  await apply.click();
  await current(55).waitFor();
  equal((await requests())[0].expected_revision, 2, 'Apply sends the latest unrelated revision');

  await field.fill('58');
  await field.press('Tab');
  equal((await requests()).length, 1, 'Blur only proposes');
  await setTier('drowsy_exit_core_pct', 60);
  equal(await field.inputValue(), '58', 'Same-field update preserves the rejected draft');
  await review.click();
  await dialog.getByText(/Current value:.*60/).waitFor();
  await dialog.getByText(/Draft value:.*58/).waitFor();
  await dialog.getByRole('button', { name: 'Keep draft' }).click();
  await focused(review);
  equal(await field.inputValue(), '58', 'Closing review preserves the draft');
  await review.click();
  await dialog.getByRole('button', { name: 'Discard draft' }).click();
  await current(60).waitFor();
  equal(await field.inputValue(), '60', 'Discard uses the confirmed value');

  await field.fill('70');
  await setTier('drowsy_enter_core_pct', 35);
  await field.press('Tab');
  await review.click();
  await dialog.getByText(/Single-core load limit for entering Drowsy.*35/).waitFor();
  await dialog.getByRole('button', { name: 'Discard draft' }).click();

  await field.fill('75');
  await field.press('Enter');
  await page.evaluate(() => window.settingsFixture.reconnect());
  await review.click();
  await dialog.getByText(/Draft value:.*75/).waitFor();
  await dialog.getByRole('button', { name: 'Discard draft' }).click();
  equal((await requests()).length, 1, 'Conflicting and old-epoch drafts never reach IPC');
  passed.push('Numeric proposals stay local and require an explicit Apply against compatible evidence');

  await page.evaluate(() => window.settingsFixture.loseReply());
  await field.fill('80');
  await apply.click();
  await main.getByText('The change could not be confirmed').waitFor();
  await main.getByRole('button', { name: 'Review current value' }).click();
  await focused(row);
  await current(80).waitFor();
  await review.waitFor();
  await main.getByText('Simulated data', { exact: true }).waitFor();
  equal((await requests()).length, 2, 'The uncertain write is never resent');
  passed.push('An uncertain result offers the re-read value and keeps the draft in review');
  return passed;
}
