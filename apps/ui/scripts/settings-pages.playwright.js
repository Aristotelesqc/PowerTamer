async (page) => {
  const main = page.getByRole('main');
  const menu = page.getByRole('button', { name: 'Menu', exact: true, includeHidden: true });
  const drawer = page.getByRole('dialog', { name: 'Settings navigation' });
  const sidebar = page.getByRole('navigation', { name: 'Settings navigation' });
  const heading = (name) => main.getByRole('heading', { name, exact: true, level: 1 });
  const passed = [];

  function equal(actual, expected, description) {
    if (actual !== expected) {
      throw new Error(`${description}: expected ${JSON.stringify(expected)}, received ${JSON.stringify(actual)}`);
    }
  }

  async function focused(locator) {
    await locator.and(page.locator(':focus')).waitFor({ timeout: 6000 });
  }

  async function closedWithFocus(target) {
    await drawer.waitFor({ state: 'hidden' });
    await focused(target);
    await menu.and(page.locator('[aria-expanded="false"]')).waitFor({ state: 'attached' });
  }

  async function navigate(name) {
    await menu.click();
    await drawer.getByRole('button', { name, exact: true }).click();
    await closedWithFocus(heading(name));
  }

  await page.setViewportSize({ width: 760, height: 800 });
  await sidebar.waitFor();
  equal(await menu.isVisible(), false, 'The desktop sidebar starts at 760 px');
  equal(await sidebar.evaluate((nav) => nav.parentElement.getBoundingClientRect().width), 280, 'Sidebar width');
  equal(await sidebar.locator('..').locator('img').count(), 0, 'The desktop rail has no branding image');
  const destinations = ['Status', 'Tiers', 'Keep-awake', 'General'];
  const buttons = sidebar.getByRole('button');
  equal(await buttons.count(), destinations.length, 'Desktop navigation destination count');
  for (const [index, name] of destinations.entries()) {
    await buttons.nth(index).and(sidebar.getByRole('button', { name, exact: true })).waitFor();
  }
  await sidebar.getByRole('button', { name: 'Status' }).focus();
  await page.keyboard.press('End');
  await focused(sidebar.getByRole('button', { name: 'General' }));
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowDown');
  await focused(sidebar.getByRole('button', { name: 'Tiers' }));
  await page.keyboard.press('Enter');
  await focused(heading('Tiers'));
  equal(await sidebar.getByRole('button', { name: 'Tiers' }).getAttribute('aria-current'), 'page',
    'Keyboard selection marks the current page');
  await sidebar.getByRole('button', { name: 'Status' }).click();
  await focused(heading('Status'));
  passed.push('Desktop sidebar stays 280 px wide at 760 px and supports keyboard navigation');

  await page.setViewportSize({ width: 600, height: 800 });
  await main.getByRole('region', { name: 'Effective tier' }).getByText('Unavailable').waitFor();
  await main.getByRole('region', { name: 'Control mode' }).getByText('Unavailable').waitFor();
  await main.getByText('On short-term power').waitFor();
  equal(await main.locator('aside strong').count(), 0, 'The real Status section is normally read-only');
  passed.push('Real Status shows unavailable tiers and short-term power without a false error');

  await menu.press('Enter');
  await focused(drawer.getByRole('button', { name: 'Status', exact: true }));
  equal(await menu.getAttribute('aria-expanded'), 'true', 'Opening expands the accessible trigger');
  equal(await menu.getAttribute('aria-controls'), await drawer.getAttribute('id'), 'The trigger identifies the drawer');
  await drawer.evaluate((dialog) => {
    const menu = document.querySelector(`button[aria-controls="${CSS.escape(dialog.id)}"]`);
    dialog.addEventListener('cancel', () => { window.drawerCancelFocusedMenu = document.activeElement === menu; },
      { once: true });
  });
  await page.keyboard.press('Escape');
  equal(await page.evaluate(() => window.drawerCancelFocusedMenu), true, 'Escape restores focus during cancel');
  await closedWithFocus(menu);
  await menu.click();
  await drawer.waitFor();
  await page.mouse.click(570, 420);
  await closedWithFocus(menu);
  await menu.click();
  await drawer.getByRole('button', { name: 'Status', exact: true }).click();
  await closedWithFocus(menu);
  await menu.click();
  await drawer.getByRole('button', { name: 'Close menu' }).click();
  await closedWithFocus(menu);

  await menu.click();
  await drawer.evaluate((dialog) => {
    dialog.close();
    // Simulate the browser losing the original focus target before the queued close event.
    document.activeElement.blur();
  });
  await closedWithFocus(menu);
  await menu.click();
  await drawer.evaluate((dialog) => {
    dialog.close();
    document.querySelector('main h1').focus();
  });
  await closedWithFocus(heading('Status'));
  passed.push('Programmatic dismissal recovers lost focus and preserves focus already moved into the page');

  await menu.click();
  await drawer.evaluate((dialog) => new Promise((resolve) => {
    const button = document.querySelector(`button[aria-controls="${CSS.escape(dialog.id)}"]`);
    dialog.addEventListener('close', () => resolve(), { once: true });
    dialog.close();
    button.click();
  }));
  await focused(drawer.getByRole('button', { name: 'Status', exact: true }));
  equal(await menu.getAttribute('aria-expanded'), 'true', 'A queued close leaves the reopened drawer expanded');
  await page.keyboard.press('Escape');
  await closedWithFocus(menu);
  passed.push('Rapid reopen retains the current destination focus and expanded state through a queued close');

  await page.setViewportSize({ width: 759, height: 800 });
  await menu.click();
  await drawer.waitFor();
  await page.setViewportSize({ width: 760, height: 800 });
  await closedWithFocus(heading('Status'));
  await sidebar.waitFor();
  equal(await menu.isVisible(), false, 'The hamburger is hidden at the desktop threshold');
  await page.setViewportSize({ width: 759, height: 800 });
  await menu.waitFor();
  await sidebar.waitFor({ state: 'hidden' });
  await closedWithFocus(heading('Status'));
  await menu.click();
  await focused(drawer.getByRole('button', { name: 'Status', exact: true }));
  await page.keyboard.press('Escape');
  await closedWithFocus(menu);
  passed.push('Resizing across 759 and 760 px closes the drawer, restores visible focus and allows reopening');

  await navigate('Keep-awake');
  passed.push('Drawer restores menu focus on Escape, backdrop, Close and same-page selection, and heading focus on page change');

  const live = main.getByRole('region', { name: 'Current Windows session' });
  equal(await main.getByRole('switch', { name: 'Keep the PC awake' }).isChecked(), false, 'Saved preference is off');
  await live.getByText(/Keep-awake for this session:.*On/).waitFor();
  await live.getByText(/Windows power request:.*Unknown/).waitFor();
  await live.getByText(/could not update the language/).waitFor();
  const setKeepAwake = (fields) => page.evaluate((fields) => window.settingsFixture.setKeepAwake(fields), fields);
  await setKeepAwake({ active: null, session_enabled: null, reason_error: null, apply_pending: true });
  await live.getByText(/Keep-awake for this session:.*Unknown/).waitFor();
  await live.getByText(/Waiting for Windows/).waitFor();
  await setKeepAwake({ active: false, session_enabled: true, apply_pending: false, apply_error: 'power_set_request_failed' });
  await live.getByText(/Windows power request:.*Inactive/).waitFor();
  await live.getByText(/could not update the Windows power request/).waitFor();
  await setKeepAwake({ active: true, apply_error: null });
  await live.getByText(/Windows power request:.*Active/).waitFor();
  passed.push('Keep-awake distinguishes account preference, session intent, pending apply, errors and Windows request state');

  const nextWrite = (outcome) => page.evaluate((outcome) => window.settingsFixture.nextWrite(outcome), outcome);
  const preference = main.getByRole('switch', { name: 'Keep the PC awake' });
  await nextWrite('persisted_apply_failed');
  await preference.click();
  await main.getByText('The change was saved but could not be applied').waitFor();
  equal(await preference.isChecked(), true, 'Saved Keep-awake preference is confirmed');
  await live.getByText(/Windows power request:.*Inactive/).waitFor();
  await main.getByRole('button', { name: 'Dismiss change notice' }).click();
  passed.push('Persisted apply failure shows the saved preference alongside the failed live request');

  const otherTools = main.getByRole('region', { name: 'Other keep-awake tools' });
  const competitors = otherTools.locator('ul > li').filter({ has: page.locator('ul') });
  await otherTools.getByText(/PowerToys Awake.*Unknown/).waitFor();
  await otherTools.getByText(/Detected from:.*Running process and configuration file/).waitFor();
  await otherTools.getByText(/Saved settings evidence:.*Out of date/).waitFor();
  const previousFirst = await competitors.first().elementHandle();
  await page.evaluate(() => window.settingsFixture.reorder());
  equal((await competitors.first().textContent()).includes('Caffeine'), true, 'Competitor order updates');
  equal(await competitors.last().evaluate((node, previous) => node === previous, previousFirst), true,
    'The existing PowerToys competitor node moves with its tool identity');
  passed.push('Real competitor evidence shows source, freshness and unknown live state while preserving DOM identity');

  await navigate('General');
  const locale = main.getByRole('combobox');
  await locale.selectOption('fr');
  await main.getByRole('heading', { name: 'Général', exact: true }).waitFor();
  await locale.selectOption('en');
  await main.getByRole('heading', { name: 'General', exact: true }).waitFor();
  await main.getByText(/Applies to the settings window, tray menu/).waitFor();
  await main.getByText('Changing tray icon visibility is unavailable.').waitFor();
  equal(await main.getByRole('switch').count(), 0, 'The unsupported tray setting cannot be written');
  await locale.focus();
  await page.evaluate(() => window.settingsFixture.yieldGeneral('config_unreadable'));
  await locale.waitFor({ state: 'hidden' });
  await focused(main.locator('[data-setting="locale"]'));
  await main.getByText('This section has limited functionality').waitFor();
  await main.getByText('PowerTamer could not read the saved settings.').first().waitFor();
  await page.evaluate(() => window.settingsFixture.yieldGeneral('config_unavailable'));
  await main.getByText('This section is unavailable').waitFor();
  passed.push('General shows confirmed locale scope, the unsupported tray action and real config notices');

  await navigate('Tiers');
  const writesBeforeTiers = await page.evaluate(() => window.settingsFixture.requests.length);
  const away = main.getByRole('group', { name: 'Idle time before entering Away' });
  equal(await away.getByRole('spinbutton').inputValue(), '', 'Follow Windows starts with an empty override editor');
  const row = main.getByRole('group', { name: 'Single-core load threshold for leaving Drowsy' });
  const field = row.getByRole('spinbutton');
  const apply = row.getByRole('button', { name: /^Apply/ });
  const review = row.getByRole('button', { name: /^Review the draft/ });
  const reset = row.getByRole('button', { name: /^Reset/ });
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
  await page.evaluate(() => window.settingsFixture.emptyBaseline());
  await main.getByText('PowerTamer could not read the settings').waitFor();
  await main.getByText(/These are the last settings received/).waitFor();
  equal(await field.inputValue(), '75', 'Empty baseline preserves the visible draft');
  equal(await field.isDisabled(), true, 'Empty baseline closes write admission');
  await page.evaluate(() => window.settingsFixture.disconnect());
  await main.getByText('PowerTamer is disconnected').waitFor();
  equal(await field.inputValue(), '75', 'Disconnect preserves the visible draft');
  await page.evaluate(() => window.settingsFixture.resync());
  await review.click();
  await dialog.getByText(/Draft value:.*75/).waitFor();
  await dialog.getByRole('button', { name: 'Discard draft' }).click();
  equal((await requests()).length, 1, 'Conflicting and old-epoch drafts never reach IPC');
  passed.push('Numeric proposals stay local and survive stale baselines, disconnects and conflicting evidence');

  await nextWrite('uncertain');
  await field.fill('80');
  await apply.click();
  await main.getByText('The change could not be confirmed').waitFor();
  await main.getByRole('button', { name: 'Review current value' }).click();
  await focused(row);
  await current(80).waitFor();
  await review.waitFor();
  equal((await requests()).length, 2, 'The uncertain write is never resent');
  passed.push('An uncertain result offers the re-read value and keeps the draft in review');
  await review.click();
  await dialog.getByRole('button', { name: 'Discard draft' }).click();

  await field.fill('77');
  await field.press('Enter');
  await field.fill('100');
  await nextWrite('not_persisted');
  await reset.click();
  await main.getByText('The change was not saved').waitFor();
  await focused(reset);
  equal(await field.inputValue(), '77', 'Failed Reset retains the draft');
  await row.getByText('Enter a number within the range shown.').waitFor();
  await current(80).waitFor();
  passed.push('Failed Reset retains the draft, validation and focus');

  await nextWrite('uncertain_before_save');
  await reset.click();
  await main.getByText('The change could not be confirmed').waitFor();
  await focused(reset);
  equal(await field.inputValue(), '77', 'Uncertain Reset retains the draft');
  await row.getByText('Enter a number within the range shown.').waitFor();
  await review.waitFor();
  await current(80).waitFor();
  passed.push('Uncertain Reset keeps the draft and validation in review and preserves focus');

  await nextWrite('old_epoch');
  await reset.click();
  await review.waitFor();
  equal(await field.inputValue(), '77', 'A late successful Reset from the old epoch retains the draft');
  await focused(reset);
  passed.push('A late old-epoch Reset cannot clear the draft');

  await nextWrite('uncertain');
  await reset.click();
  await main.getByText('The change could not be confirmed').waitFor();
  await current(50).waitFor();
  await reset.waitFor({ state: 'hidden' });
  await focused(row);
  equal(await field.inputValue(), '77', 'Uncertain saved Reset still retains the draft');
  passed.push('Uncertain Reset moves focus to the setting if the Reset control disappears');

  await setTier('drowsy_exit_core_pct', 80);
  await reset.click();
  await current(50).waitFor();
  equal(await field.inputValue(), '50', 'Confirmed Reset restores the default editor value');
  await row.getByText('Enter a number within the range shown.').waitFor({ state: 'hidden' });
  await reset.waitFor({ state: 'hidden' });
  await focused(row);
  equal((await requests()).length, 7, 'One IPC write per deliberate Apply or Reset');
  passed.push('Confirmed Reset clears the numeric draft and validation and restores focus to the setting');

  const simulatedFixture = new URL(page.url());
  simulatedFixture.searchParams.set('simulated', 'true');
  await page.goto(simulatedFixture.href);
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('region', { name: 'Effective tier' }).getByText('Active', { exact: true }).waitFor();
  await navigate('Tiers');
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('switch', { name: 'Use automatic tiers' }).waitFor();
  await navigate('Keep-awake');
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('region', { name: 'Current Windows session' })
    .getByText(/Windows power request:.*Unknown/).waitFor();
  await navigate('General');
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('combobox').waitFor();
  passed.push('Simulated snapshots remain labeled and render all four pages through the drawer');
  return passed;
}
