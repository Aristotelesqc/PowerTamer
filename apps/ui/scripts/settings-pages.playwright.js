async (page) => {
  const main = page.getByRole('main');
  const menu = page.getByRole('button', { name: 'Menu', exact: true, includeHidden: true });
  const drawer = page.getByRole('dialog', { name: 'Navigation' });
  const sidebar = page.getByRole('navigation', { name: 'Navigation' });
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
  const destinations = ['Home', 'Power tiers', 'Keep-awake', 'Settings'];
  const buttons = sidebar.getByRole('button');
  equal(await buttons.count(), destinations.length, 'Desktop navigation destination count');
  for (const [index, name] of destinations.entries()) {
    await buttons.nth(index).and(sidebar.getByRole('button', { name, exact: true })).waitFor();
  }
  await sidebar.getByRole('button', { name: 'Home' }).focus();
  await page.keyboard.press('End');
  await focused(sidebar.getByRole('button', { name: 'Settings' }));
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowDown');
  await focused(sidebar.getByRole('button', { name: 'Power tiers' }));
  await page.keyboard.press('Enter');
  await focused(heading('Power tiers'));
  equal(await sidebar.getByRole('button', { name: 'Power tiers' }).getAttribute('aria-current'), 'page',
    'Keyboard selection marks the current page');
  await sidebar.getByRole('button', { name: 'Home' }).click();
  await focused(heading('Home'));
  passed.push('Desktop sidebar stays 280 px wide at 760 px and supports keyboard navigation');

  await page.setViewportSize({ width: 600, height: 800 });
  await main.getByRole('region', { name: 'Effective power tier' }).locator('strong').filter({ hasText: /^Unavailable$/ }).waitFor();
  await main.getByText('PowerTamer cannot report an effective tier yet.').waitFor();
  const systemSignals = main.getByRole('button', { name: 'System signals', exact: true });
  await main.getByText('On short-term power').waitFor({ state: 'hidden' });
  await systemSignals.click();
  await main.getByText('On short-term power').waitFor();
  await systemSignals.click();
  equal(await main.locator('aside strong').count(), 0, 'The real Status section is normally read-only');
  for (const [cause_code, effective_tier, message] of [
    ['startup_initial_active', 'active', 'PowerTamer started in Active.'],
    ['system_resumed', 'away', 'Windows resumed from sleep.'],
    ['apply_failed', 'away', 'PowerTamer recorded a failure applying a tier policy.'],
    ['future_cause', 'active', 'PowerTamer reported a reason this window cannot explain.'],
    [null, 'active', 'No reason was reported for this state.'],
  ]) {
    await page.evaluate((state) => window.settingsFixture.setStatusState(state),
      { cause_code, effective_tier, control_mode: 'automatic' });
    await main.getByText(message, { exact: true }).waitFor();
  }
  passed.push('Status distinguishes normal, degraded, unrecognized and absent causes');

  const quickAwake = main.getByRole('switch', { name: 'Keep the PC awake', exact: true });
  await page.evaluate(() => window.settingsFixture.nextWrite('validation_rejected'));
  await quickAwake.click();
  await main.getByRole('button', { name: 'Dismiss change notice' }).click();
  equal(await quickAwake.isChecked(), false, 'Rejected quick action leaves the saved preference off');
  await quickAwake.click();
  await quickAwake.and(page.locator(':checked')).waitFor();
  await quickAwake.click();
  await quickAwake.and(page.locator(':not(:checked)')).waitFor();
  passed.push('Status quick action shows rejections and uses core-confirmed Keep-awake changes');

  await menu.press('Enter');
  await focused(drawer.getByRole('button', { name: 'Home', exact: true }));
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
  await drawer.getByRole('button', { name: 'Home', exact: true }).click();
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
  await closedWithFocus(heading('Home'));
  passed.push('Programmatic dismissal recovers lost focus and preserves focus already moved into the page');

  await menu.click();
  await drawer.evaluate((dialog) => new Promise((resolve) => {
    const button = document.querySelector(`button[aria-controls="${CSS.escape(dialog.id)}"]`);
    dialog.addEventListener('close', () => resolve(), { once: true });
    dialog.close();
    button.click();
  }));
  await focused(drawer.getByRole('button', { name: 'Home', exact: true }));
  equal(await menu.getAttribute('aria-expanded'), 'true', 'A queued close leaves the reopened drawer expanded');
  await page.keyboard.press('Escape');
  await closedWithFocus(menu);
  passed.push('Rapid reopen retains the current destination focus and expanded state through a queued close');

  await page.setViewportSize({ width: 759, height: 800 });
  await menu.click();
  await drawer.waitFor();
  await page.setViewportSize({ width: 760, height: 800 });
  await closedWithFocus(heading('Home'));
  await sidebar.waitFor();
  equal(await menu.isVisible(), false, 'The hamburger is hidden at the desktop threshold');
  await page.setViewportSize({ width: 759, height: 800 });
  await menu.waitFor();
  await sidebar.waitFor({ state: 'hidden' });
  await closedWithFocus(heading('Home'));
  await menu.click();
  await focused(drawer.getByRole('button', { name: 'Home', exact: true }));
  await page.keyboard.press('Escape');
  await closedWithFocus(menu);
  passed.push('Resizing across 759 and 760 px closes the drawer, restores visible focus and allows reopening');

  await navigate('Keep-awake');
  passed.push('Drawer restores menu focus on Escape, backdrop, Close and same-page selection, and heading focus on page change');

  const live = main.getByRole('region', { name: 'Current Windows session' });
  equal(await main.getByRole('switch', { name: 'Keep the PC awake' }).isChecked(), false, 'Saved preference is off');
  await live.getByText(/Keep-awake for this session:.*On/).waitFor();
  await live.getByText(/Windows power request:.*Unknown/).waitFor();
  await main.getByText(/could not update the language/).waitFor();
  const setKeepAwake = (fields) => page.evaluate((fields) => window.settingsFixture.setKeepAwake(fields), fields);
  await setKeepAwake({ active: null, session_enabled: null, reason_error: null, apply_pending: true });
  await live.getByText(/Keep-awake for this session:.*Unknown/).waitFor();
  await main.getByText(/Waiting for Windows/).waitFor();
  await setKeepAwake({ active: false, session_enabled: true, apply_pending: false, apply_error: 'power_set_request_failed' });
  await live.getByText(/Windows power request:.*Inactive/).waitFor();
  await main.getByText(/could not update the Windows power request/).waitFor();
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

  const otherToolsButton = main.getByRole('button', { name: 'Other keep-awake tools', exact: true });
  await otherToolsButton.click();
  const otherTools = main.locator(`[id="${await otherToolsButton.getAttribute('aria-controls')}"]`);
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

  await navigate('Settings');
  const locale = main.getByRole('combobox');
  await locale.selectOption('fr');
  await main.getByRole('heading', { name: 'Général', exact: true }).waitFor();
  await locale.selectOption('en');
  await main.getByRole('heading', { name: 'Settings', exact: true }).waitFor();
  const localeContract = () => page.evaluate(async () => {
    const snapshot = await window.__TAURI_INTERNALS__.invoke('section_get', { params: { section: 'general' } });
    return {
      patch: window.settingsFixture.requests.filter((request) => request.section === 'general').at(-1).patches.locale,
      source: snapshot.desired_settings.values.locale.source_profile_id,
      value: snapshot.desired_settings.values.locale.value,
    };
  });
  await locale.selectOption('system');
  await locale.locator('option[value="system"]:checked').waitFor({ state: 'attached' });
  equal(JSON.stringify(await localeContract()),
    JSON.stringify({ patch: { op: 'override', value: 'system' }, source: 'baseline', value: 'system' }),
    'Using Windows explicitly overrides the inherited language');
  await locale.selectOption(':inherit');
  await locale.locator('option[value=":inherit"]:checked').waitFor({ state: 'attached' });
  equal(JSON.stringify(await localeContract()),
    JSON.stringify({ patch: { op: 'inherit' }, source: 'defaults', value: 'system' }),
    'Restoring inheritance retains the resolved value and clears explicit provenance');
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

  await navigate('Power tiers');
  const enabled = main.getByRole('switch', { name: 'Automatic power tiers', exact: true });
  const away = main.getByRole('combobox', { name: 'Switch to Away after', exact: true });
  const preset = main.getByRole('radiogroup', { name: 'Drowsy sensitivity', exact: true });
  const presetRadio = (value) => preset.locator(`input[value="${value}"]`);
  const selectPreset = (value) => presetRadio(value).click();
  const expectPreset = (value) => presetRadio(value).and(page.locator(':checked')).waitFor({ state: 'attached' });
  const expander = main.getByRole('button', { name: 'Custom Drowsy limits', exact: true });
  const modified = expander.getByText('Modified', { exact: true });
  const announcement = main.locator('.u-sr-only[aria-live="polite"]');
  const busiest = main.getByRole('group', { name: 'Busiest core', exact: true });
  const enter = busiest.getByRole('spinbutton', { name: 'Single-core load limit for entering Drowsy' });
  const exit = busiest.getByRole('spinbutton', { name: 'Single-core load threshold for leaving Drowsy' });
  const dwell = main.getByRole('combobox', { name: 'Low load needed for', exact: true });
  const confirm = main.getByRole('combobox', { name: 'Exit confirmation delay', exact: true });
  const save = main.getByRole('button', { name: 'Save custom Drowsy limits', exact: true });
  const review = main.getByRole('button', { name: 'Review custom Drowsy limits draft', exact: true });
  const reset = main.getByRole('button', { name: 'Reset to Balanced profile', exact: true });
  const dialog = page.getByRole('dialog', { name: 'Custom Drowsy limits', exact: true });
  const keep = dialog.getByRole('button', { name: 'Keep draft', exact: true });
  const discard = dialog.getByRole('button', { name: 'Discard draft', exact: true });
  const tierTarget = { section: 'tiers' };
  const writesBeforeTiers = await page.evaluate(() => window.settingsFixture.requests.length);
  const requests = () => page.evaluate(
    (count) => window.settingsFixture.requests.slice(count).filter(({ section }) => section === 'tiers'),
    writesBeforeTiers,
  );
  const setTier = (field, value) => page.evaluate(([field, value]) => window.settingsFixture.setTier(field, value),
    [field, value]);
  const getTier = () => page.evaluate((params) => window.__TAURI_INTERNALS__.invoke('section_get', { params }), tierTarget);
  const overrides = (values) => Object.fromEntries(Object.entries(values).map(([field, value]) =>
    [field, { op: 'override', value }]));
  const balanced = {
    drowsy_dwell_sec: 120,
    drowsy_enter_core_pct: 25,
    drowsy_exit_core_pct: 50,
    drowsy_enter_total_pct: 10,
    drowsy_exit_total_pct: 20,
    drowsy_enter_busy_cores: 0.5,
    drowsy_exit_busy_cores: 0.8,
    load_exit_confirm_samples: 2,
  };
  const inheritBalanced = Object.fromEntries(Object.keys(balanced).map((field) => [field, { op: 'inherit' }]));
  const cautious = {
    drowsy_dwell_sec: 300,
    drowsy_enter_core_pct: 15,
    drowsy_exit_core_pct: 40,
    drowsy_enter_total_pct: 5,
    drowsy_exit_total_pct: 15,
    drowsy_enter_busy_cores: 0.3,
    drowsy_exit_busy_cores: 0.65,
    load_exit_confirm_samples: 1,
  };
  const obsolete = /Current value:|Source:|New value for|Allowed range:|Manual test lasts/;
  const plain = (message) => message.replace(/[\u2068\u2069]/g, '');
  let writes = 0;

  async function expectPatch(patches, revision) {
    const sent = await requests();
    equal(sent.length, ++writes, 'The action sends one Tiers patch');
    const last = sent.at(-1);
    equal(Object.keys(last.patches).sort().join(), Object.keys(patches).sort().join(), 'Patched fields');
    for (const [field, operation] of Object.entries(patches)) {
      equal(last.patches[field].op, operation.op, `${field} operation`);
      equal(last.patches[field].value, operation.value, `${field} patch value`);
    }
    if (revision !== undefined) equal(last.expected_revision, revision, 'Patch uses the latest unrelated revision');
  }

  async function expectValues(values) {
    const { desired_settings } = await getTier();
    for (const [field, value] of Object.entries(values)) {
      equal(desired_settings.values[field].value, value, `${field} confirmed value`);
    }
  }

  async function expectBalancedSource(source) {
    const { desired_settings } = await getTier();
    for (const field of Object.keys(balanced)) {
      equal(desired_settings.values[field].source_profile_id, source, `${field} source profile`);
    }
  }

  async function selectValue(locator, value) {
    await locator.locator(`option[value="${value}"]:checked`).waitFor({ state: 'attached' });
    equal(await locator.inputValue(), value, 'Confirmed selection');
  }

  async function expectSummary(presetName, duration) {
    const summary = expander.getByText(new RegExp(`${presetName}.* · after .*${duration}`));
    await summary.waitFor();
    equal(plain(await summary.textContent()), `${presetName} · after ${duration}`, 'Expander summary');
  }

  async function expectPairError(message, detail, field) {
    const inline = busiest.getByText(detail);
    await inline.waitFor();
    const errorId = await inline.getAttribute('id');
    equal((await field.getAttribute('aria-describedby')).split(' ').includes(errorId), true,
      'The input describes its inline error');
    equal(await field.getAttribute('aria-invalid'), 'true', 'The failing input is marked invalid');
    await announcement.filter({ hasText: detail }).waitFor({ state: 'attached' });
    equal(plain(await inline.textContent()).trim(), message, 'Inline error text');
    equal(plain(await announcement.textContent()).trim(), message, 'The live region repeats the inline error');
  }

  const automatic = main.getByRole('region', { name: 'Automatic power tiers', exact: true });
  const awayCard = main.getByRole('region', { name: 'Switch to Away after', exact: true });
  const overview = main.getByRole('region', { name: 'How the three tiers work', exact: true });
  for (const [card, codepoint] of [[automatic, 0xE7E8], [awayCard, 0xE917], [overview, 0xE946], [expander, 0xE713]]) {
    const glyph = card.locator('[aria-hidden="true"] > .pt-card-glyph');
    await glyph.waitFor();
    equal((await glyph.textContent()).codePointAt(0), codepoint, 'The decorative glyph matches the Windows reference');
    equal(await glyph.evaluate((node) => getComputedStyle(node).fontFamily.includes('Segoe Fluent Icons')), true,
      'The glyph uses the Segoe Fluent Icons stack');
  }
  passed.push('Every Tiers card and the custom limits expander render a decorative Segoe Fluent glyph');

  const runtimeUnavailable = 'Automatic tier switching is currently unavailable.';
  await automatic.getByText(runtimeUnavailable, { exact: false }).waitFor();
  async function expectUnavailableSettings() {
    await automatic.getByText('Unavailable', { exact: true }).waitFor();
    equal(await enabled.count(), 0, 'The unavailable switch has a read-only value');
    await selectValue(away, '');
    equal(await away.locator('option').allTextContents().then((labels) => labels.join()), 'Unavailable',
      'Unavailable Away delay uses the read-only placeholder');
    equal(await away.isDisabled(), true, 'Unavailable delay cannot be edited');
    equal(await preset.locator(':checked').count(), 0, 'Unavailable limits have no selected preset');
    for (const option of await preset.getByRole('radio').all()) {
      equal(await option.isDisabled(), true, 'Unavailable sensitivity options cannot be edited');
    }
    await expander.getByText('Unavailable', { exact: true }).waitFor();
    equal(await modified.count(), 0, 'Unavailable limits are not flagged as modified');
    equal((await requests()).length, writes, 'Unavailable values leave IPC untouched');
  }
  for (const reason of ['config_unreadable', 'config_unavailable']) {
    await page.evaluate((reason) => window.settingsFixture.setTiersUnavailable(reason), reason);
    await expectUnavailableSettings();
  }
  await page.evaluate(async () => {
    await window.settingsFixture.setTiersUnavailable(null);
    await window.settingsFixture.omitTierSettings(['enabled', 'away_idle_override_sec', 'drowsy_exit_core_pct']);
  });
  await expectUnavailableSettings();
  await page.evaluate(() => window.settingsFixture.setTiersUnavailable(null));
  await enabled.waitFor();
  await selectValue(away, 'inherit');
  passed.push('Unavailable tier settings render read-only while usable null Away settings inherit the Windows timeout');

  equal(await enabled.isChecked(), false, 'Automatic power tiers starts off');
  equal(await main.getByText(obsolete).count(), 0, 'Obsolete Tiers labels are absent');
  equal(await announcement.count(), 1, 'Tiers has a single polite validation region');
  await expander.click();
  await dwell.selectOption('300');
  equal(await save.isEnabled(), true, 'Save is available for the draft before the write');
  equal(await reset.isEnabled(), true, 'Reset is available for the draft before the write');
  await expander.click();
  await page.evaluate(() => {
    const bridge = window.__TAURI_INTERNALS__;
    const invoke = bridge.invoke;
    const { promise, resolve } = Promise.withResolvers();
    window.heldTierWrites = 0;
    bridge.invoke = async (command, args, options) => {
      if (command === 'section_patch' && args.params.section === 'tiers') {
        window.heldTierWrites += 1;
        await promise;
      }
      return invoke(command, args, options);
    };
    window.releaseTierWrites = () => {
      bridge.invoke = invoke;
      resolve();
    };
  });
  try {
    await enabled.click();
    await automatic.locator('[data-setting="enabled"][aria-busy="true"]').waitFor();
    for (const control of [enabled, away, preset, expander]) {
      equal(await control.isEnabled(), true, 'Tiers controls retain their enabled appearance during IPC');
    }
    await focused(enabled);
    await enabled.press('Space');
    await away.selectOption('600');
    await selectPreset('cautious');
    equal(await enabled.isChecked(), false, 'The switch still shows the confirmed setting');
    equal(await away.inputValue(), 'inherit', 'Away ignores changes during the write');
    equal(await presetRadio('balanced').isChecked(), true, 'Drowsy ignores changes during the write');
    await expander.click();
    equal(await expander.getAttribute('aria-expanded'), 'true', 'Custom limits can open during the write');
    await dwell.selectOption('600');
    await confirm.selectOption('3');
    equal(await dwell.inputValue(), '300', 'The draft dwell value is preserved during the write');
    equal(await confirm.inputValue(), '2', 'The confirmation delay is preserved during the write');
    for (const input of await main.getByRole('spinbutton').all()) {
      equal(await input.isEnabled(), true, 'Numeric inputs stay enabled during an in-flight write');
    }
    equal(await reset.isDisabled(), false, 'Reset retains its enabled appearance during an in-flight write');
    equal(await save.isDisabled(), false, 'Save retains its enabled appearance for the active draft during an in-flight write');
    await enter.focus();
    await focused(enter);
    await reset.click();
    await save.click();
    equal(await page.evaluate(() => window.heldTierWrites), 1, 'Only the first action dispatches an IPC write');
  } finally {
    await page.evaluate(() => window.releaseTierWrites());
  }
  await enabled.and(page.locator(':checked')).waitFor();
  await automatic.locator('[data-setting="enabled"][aria-busy="true"]').waitFor({ state: 'hidden' });
  await expectPatch(overrides({ enabled: true }));
  await dwell.selectOption('120');
  equal(await save.isDisabled(), true, 'Discarding the edit leaves no draft to save');
  await expander.click();
  passed.push('An in-flight write preserves focus and enabled controls while guarding duplicate submissions');
  await enabled.click();
  await expectPatch(overrides({ enabled: false }));
  equal(await enabled.isChecked(), false, 'Automatic tiers can be disabled');
  for (const control of [away, preset, expander]) {
    equal(await control.isEnabled(), true, 'Sub-settings remain available with Automatic tiers off');
  }
  passed.push('Automatic tiers toggles independently of its sub-settings');

  await selectValue(away, 'inherit');
  equal(await away.locator('option:checked').textContent(), 'Match display turn-off timeout', 'Default Away label');
  const awayWidth = (await away.boundingBox()).width;
  await away.selectOption({ label: '30 min' });
  await selectValue(away, '1800');
  equal((await away.boundingBox()).width, awayWidth, 'Away keeps its width for a short option');
  await expectPatch(overrides({ away_idle_override_sec: 1800 }));
  await expectValues({ away_idle_override_sec: 1800 });
  await away.selectOption('inherit');
  await selectValue(away, 'inherit');
  await expectPatch({ away_idle_override_sec: { op: 'inherit' } });
  await expectValues({ away_idle_override_sec: null });
  await setTier('away_idle_override_sec', 450);
  await selectValue(away, '450');
  equal(await away.locator('option:checked').isDisabled(), true, 'Unlisted Away duration is selected and disabled');
  await away.selectOption('inherit');
  await selectValue(away, 'inherit');
  await expectPatch({ away_idle_override_sec: { op: 'inherit' } });
  await expectValues({ away_idle_override_sec: null });
  passed.push('Away delay writes overrides and inheritance and preserves an unlisted confirmed value');

  await expectPreset('balanced');
  const presetWidth = (await preset.boundingBox()).width;
  await selectPreset('cautious');
  await expectPreset('cautious');
  await expectPatch(overrides(cautious));
  await expectValues(cautious);
  equal(await presetRadio('custom').count(), 0, 'Custom is absent for an exact preset');
  await expectSummary('Cautious', '5 min');
  equal(await modified.count(), 0, 'An exact preset is unmodified');
  await setTier('drowsy_exit_core_pct', 50);
  await expectPreset('custom');
  equal((await preset.boundingBox()).width, presetWidth, 'Drowsy keeps its width when Custom is added');
  equal(await presetRadio('custom').isDisabled(), true, 'The displayed Custom option is disabled');
  await expectSummary('Custom', '5 min');
  await modified.waitFor();
  passed.push('Cautious commits all eight fields at once and an external departure displays Custom and Modified');

  await expander.click();
  equal(await expander.getAttribute('aria-expanded'), 'true', 'Custom limits open');
  const busyCores = main.getByRole('group', { name: 'Busy cores', exact: true });
  const busyCoresExample = 'Sum of loads from cores above the floor (e.g., 2 cores at 15% = 0.3).';
  const pairs = [busiest, main.getByRole('group', { name: 'Total CPU load', exact: true }), busyCores];
  for (const pair of pairs) {
    const inputs = pair.getByRole('spinbutton');
    equal(await inputs.count(), 2, 'Each metric has an Enter and a Leave input');
    for (const input of await inputs.all()) equal(await input.isEnabled(), true, 'Limits remain editable with tiers off');
  }
  const busyCoresHelp = busyCores.locator('small').filter({ hasText: busyCoresExample });
  await busyCoresHelp.waitFor();
  const busyCoresHelpId = await busyCoresHelp.getAttribute('id');
  for (const input of await busyCores.getByRole('spinbutton').all()) {
    const describedBy = (await input.getAttribute('aria-describedby')) ?? '';
    equal(describedBy.split(/\s+/).includes(busyCoresHelpId), true,
      'Busy cores spinbutton references the visible explanation');
  }
  await selectValue(dwell, '300');
  await selectValue(confirm, '1');
  const confirmOptions = await confirm.locator('option').evaluateAll((options) =>
    options.map(({ value, label }) => `${value}=${label}`));
  equal(confirmOptions.join(), '1=0 sec,2=1 sec,3=2 sec,4=3 sec,5=4 sec',
    'Confirmation options map one to five samples to zero through four seconds');
  equal(await main.getByText(obsolete).count(), 0, 'Custom limits omit obsolete labels');
  equal(await announcement.count(), 1, 'Opening the expander still shows exactly one polite validation region');

  await enter.fill('51');
  await enter.press('Tab');
  await expectPairError('Single-core load limit for entering Drowsy: enter a number from 5 to 50.', 'enter a number from', enter);
  equal(await enter.inputValue(), '15', 'Out-of-range text restores the confirmed number on blur');
  equal((await requests()).length, writes, 'Out-of-range blur leaves IPC untouched');
  await enter.fill('45');
  await save.click();
  await expectPairError('Busiest core: Leave must be at least 10 percentage points higher than Enter.',
    'percentage points higher than Enter', exit);
  await focused(exit);
  equal((await requests()).length, writes, 'Invalid hysteresis leaves IPC untouched');
  await expectValues({ drowsy_enter_core_pct: 15, drowsy_exit_core_pct: 50 });
  passed.push('Range and gap errors appear inline and in one polite live region, and Save focuses the gap input');

  const batch = { drowsy_dwell_sec: 600, drowsy_enter_core_pct: 30, drowsy_exit_core_pct: 55 };
  await dwell.selectOption('600');
  await enter.fill('30');
  await enter.press('Enter');
  await exit.fill('55');
  await exit.press('Tab');
  const { revision } = await setTier('enabled', true);
  equal(await enabled.isChecked(), true, 'The unrelated setting is updated');
  equal(await enter.inputValue(), '30', 'The unrelated update preserves the Enter draft');
  equal(await exit.inputValue(), '55', 'The unrelated update preserves the Leave draft');
  equal((await requests()).length, writes, 'Draft edits leave IPC untouched');
  await save.click();
  await expectSummary('Custom', '10 min');
  await expectPatch(overrides(batch), revision);
  await expectValues(batch);
  await expectPreset('custom');
  await modified.waitFor();
  equal(await save.isDisabled(), true, 'A successful batch clears the draft');
  passed.push('Save commits the full batch using the latest unrelated revision');

  await exit.fill('70');
  await exit.press('Tab');
  await setTier('drowsy_enter_core_pct', 35);
  await review.getByText('Review draft', { exact: true }).waitFor();
  await review.click();
  await dialog.and(page.locator('dialog[open]')).waitFor();
  await dialog.getByText('Single-core load limit for entering Drowsy', { exact: true }).waitFor();
  await dialog.getByText(/35\s*%/).waitFor();
  await dialog.getByText(/Draft value:.*70/).waitFor();
  await keep.click();
  await dialog.waitFor({ state: 'hidden' });
  await focused(review);
  equal(await exit.inputValue(), '70', 'Keep draft preserves the typed value');
  await review.click();
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  equal(await enter.inputValue(), '35', 'Discard shows the latest external Enter value');
  equal(await exit.inputValue(), '55', 'Discard shows the confirmed Leave value');

  await dwell.selectOption('900');
  await page.evaluate(() => window.settingsFixture.reconnect());
  await review.click();
  await dialog.getByText(/Draft value:.*15 min/).waitFor();
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  await selectValue(dwell, '600');
  equal((await requests()).length, writes, 'Field conflicts and old-epoch drafts leave IPC untouched');
  passed.push('Changed evidence opens draft review and lets the user keep or discard the draft');

  const partialBatch = { drowsy_dwell_sec: 900, drowsy_exit_core_pct: 75 };
  const beforePartial = await getTier();
  await dwell.selectOption('900');
  await exit.fill('75');
  await nextWrite('validation_rejected');
  await save.click();
  await expectPairError('Busiest core: Leave must be at least 10 percentage points higher than Enter.',
    'percentage points higher than Enter', exit);
  await expectPatch(overrides(partialBatch));
  equal((await getTier()).revision, beforePartial.revision, 'Typed validation rejection commits no fields');
  for (const [outcome, title] of [
    ['not_dispatched', 'The change was never sent'], ['not_persisted', 'The change was not saved'],
  ]) {
    await nextWrite(outcome);
    await save.click();
    await main.getByText(title, { exact: true }).waitFor();
    await expectPatch(overrides(partialBatch));
    await selectValue(dwell, '900');
    equal(await exit.inputValue(), '75', 'Both staged values survive an unsuccessful write');
    equal((await getTier()).revision, beforePartial.revision, 'The server retains the original batch');
    equal(await save.isEnabled(), true, 'Only a deliberate Save retries the draft');
  }
  passed.push('Typed validation, pre-dispatch failure and persistence failure preserve the full draft');

  const readLog = () => page.evaluate(() => window.settingsFixture.reads.slice());
  let readsBeforeWrite = (await readLog()).length;
  await nextWrite('persisted_apply_failed');
  await save.click();
  await main.getByText('The change was saved but could not be applied', { exact: true }).waitFor();
  await expectPatch(overrides(partialBatch));
  equal((await readLog()).slice(readsBeforeWrite).map(({ command }) => command).join(), 'section_get',
    'Apply failure rereads the section on the same connection');
  await expectValues(partialBatch);
  equal(await save.isDisabled(), true, 'Matching saved readback clears the draft');
  await main.getByRole('button', { name: 'Dismiss change notice' }).click();
  passed.push('Persisted apply failure resyncs saved limits and shows the apply failure without replay');

  await exit.fill('77');
  await nextWrite('persisted_apply_failed_superseded');
  await save.click();
  await main.getByText('The change was saved but could not be applied', { exact: true }).waitFor();
  await review.click();
  await dialog.getByText(/Draft value:.*77/).waitFor();
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  await expectPatch(overrides({ drowsy_exit_core_pct: 77 }));
  equal(await exit.inputValue(), '75', 'Review retains the newer confirmed value');
  passed.push('An apply failure keeps the draft when a concurrent edit supersedes the saved intent');

  await enter.fill('37');
  await enter.press('Tab');
  await nextWrite('not_persisted');
  await reset.click();
  await main.getByText('The change was not saved', { exact: true }).waitFor();
  await expander.getByText(/Draft value:.*Reset to Balanced/).waitFor();
  await expectPatch(inheritBalanced);
  await expectValues(partialBatch);
  equal(await enter.inputValue(), '37', 'An unsuccessful Reset keeps the local Enter edit');
  passed.push('An unsuccessful Reset shows its pending intent and preserves the local draft');

  await nextWrite('old_epoch');
  await reset.click();
  await review.click();
  await dialog.getByText(/Draft value:.*37/).waitFor();
  await dialog.getByText('Draft value: inherit the default.', { exact: true }).first().waitFor();
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  await expectPatch(inheritBalanced);
  await expectValues(partialBatch);
  equal(await enter.inputValue(), '35', 'The new connection retains its confirmed Enter value');
  passed.push('A late Reset reply from the old epoch leaves both the local edit and the reset intent in review');

  readsBeforeWrite = (await readLog()).length;
  await nextWrite('uncertain');
  await exit.fill('80');
  await save.click();
  await main.getByText('The change could not be confirmed', { exact: true }).waitFor();
  await main.getByRole('button', { name: 'Review current value', exact: true }).click();
  await focused(main.locator('[data-setting="drowsy_dwell_sec"]'));
  await review.click();
  await dialog.getByText(/Draft value:.*80/).waitFor();
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  equal(await exit.inputValue(), '80', 'The uncertain write is read back from the server');
  await expectPatch(overrides({ drowsy_exit_core_pct: 80 }));
  equal((await readLog()).slice(readsBeforeWrite).map(({ command }) => command).join(), 'section_get',
    'Uncertainty rereads the section on the same connection');
  await expectValues({ drowsy_exit_core_pct: 80 });
  passed.push('An uncertain reply offers the confirmed value and never resends the write');

  await expander.click();
  await nextWrite('uncertain_before_save');
  await selectPreset('cautious');
  await review.click();
  await dialog.getByText(/Draft value:.*5 min/).waitFor();
  await expectPreset('custom');
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  await expectPatch(overrides(cautious));
  await expectValues({ drowsy_dwell_sec: 900, drowsy_exit_core_pct: 80 });
  passed.push('An uncertain preset retains the proposed limits when readback shows the saved values are unchanged');

  await reset.click();
  await expectPreset('balanced');
  await expectPatch(inheritBalanced);
  await expectValues(balanced);
  await expectBalancedSource('defaults');
  await expectSummary('Balanced', '2 min');
  equal(await modified.count(), 0, 'Balanced clears the Modified note');
  equal(await presetRadio('custom').count(), 0, 'Balanced removes the Custom option');
  equal(await reset.isDisabled(), true, 'Reset is disabled for clean inherited Balanced values');

  for (const [name, values] of [['cautious', cautious], ['balanced', balanced]]) {
    await selectPreset(name);
    await expectPreset(name);
    await expectPatch(overrides(values));
  }
  await expectBalancedSource('baseline');
  equal(await reset.isEnabled(), true, 'Equal explicit Balanced values can be reset');
  await reset.click();
  await expectPatch(inheritBalanced);
  await expectBalancedSource('defaults');
  equal(await reset.isDisabled(), true, 'Equal inherited Balanced values cannot be reset again');

  await dwell.selectOption('300');
  await reset.click();
  await expectPatch(inheritBalanced);
  await selectValue(dwell, '120');
  equal(await reset.isDisabled(), true, 'A confirmed Reset clears a partial draft');
  passed.push('Reset inherits all eight fields from Custom, explicit Balanced and partial drafts');

  await dwell.selectOption('300');
  await setTier('drowsy_enter_core_pct', 25);
  await reset.click();
  await dialog.getByText(/Draft value:.*5 min/).waitFor();
  equal((await requests()).length, writes, 'Reset cannot overwrite an intervening equal-value override');
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  await reset.click();
  await expectPatch(inheritBalanced);
  await expectBalancedSource('defaults');
  passed.push('Reset reviews concurrent provenance changes before clearing overrides');

  const baseline = await getTier();
  for (const [field, value, code] of [
    ['manual_override_ttl_sec', 299, 'out_of_bounds'],
    ['drowsy_exit_core_pct', 34, 'invariant_violation'],
    ['drowsy_exit_total_pct', 14, 'invariant_violation'],
    ['drowsy_exit_busy_cores', 0.74, 'invariant_violation'],
  ]) {
    // Send a valid companion field to check that rejection leaves the whole batch intact.
    const patches = overrides({ drowsy_dwell_sec: 600, [field]: value });
    const error = await page.evaluate(async (params) => {
      try {
        await window.__TAURI_INTERNALS__.invoke('section_patch', { params });
      } catch (error) {
        return error;
      }
    }, { ...tierTarget, expected_revision: baseline.revision, connection_epoch: baseline.connection_epoch, patches });
    equal(error?.error_code, code, `${field} is rejected by fixture IPC`);
    equal(error?.details?.field, field, 'The rejection identifies the offending field');
    await expectPatch(patches);
    const after = await getTier();
    equal(after.revision, baseline.revision, 'Rejected batches leave the revision unchanged');
    equal(JSON.stringify(after.desired_settings), JSON.stringify(baseline.desired_settings), 'Rejected batches are atomic');
  }
  passed.push('Fixture IPC rejects a bounds error and all three gap violations atomically');

  const originalViewport = page.viewportSize();
  const originalFont = await page.evaluate(() => [
    document.documentElement.style.getPropertyValue('font-size'),
    document.documentElement.style.getPropertyPriority('font-size'),
  ]);
  const setLocale = (value) => page.evaluate((value) => window.settingsFixture.setLocale(value), value);
  try {
    await setLocale('fr');
    await main.getByRole('heading', { name: 'Paliers', exact: true, level: 1 }).waitFor();
    await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
    const metricNames = ['Cœur le plus chargé', 'Charge CPU globale', 'Cœurs occupés'];
    const awayFr = main.getByRole('combobox', { name: 'Passer en Absence après', exact: true });
    const presetFr = main.getByRole('radiogroup', { name: 'Sensibilité de la somnolence', exact: true });
    const exampleFr = main.getByRole('group', { name: 'Cœurs occupés', exact: true }).locator('small')
      .filter({ hasText: 'Somme de la charge des cœurs actifs au-delà du seuil (ex. 2 cœurs à 15 % = 0,3).' });
    equal(await awayFr.locator('option:checked').textContent(), 'Selon le délai d’extinction de l’écran',
      'French default Away label');
    await main.getByRole('combobox', { name: 'Délai de confirmation avant la sortie', exact: true }).waitFor();
    await main.getByRole('button', { name: 'Rétablir le profil Équilibré', exact: true }).waitFor();
    for (const width of [600, 480]) {
      await page.setViewportSize({ width, height: originalViewport.height });
      for (const element of [awayFr, presetFr, exampleFr]) {
        const box = await element.boundingBox();
        equal(box !== null && box.x >= 0 && box.x + box.width <= width, true,
          `French Away, preset group and Busy cores caption fit at ${width} px`);
      }
      for (const header of ['Entrer sous', 'Quitter à partir de']) {
        const column = main.getByText(header, { exact: true });
        equal(await column.count(), 1, `Desktop header exists at ${width} px`);
        await column.waitFor({ state: 'hidden' });
      }
      for (const name of metricNames) {
        const pair = main.getByRole('group', { name, exact: true });
        for (const [index, label] of ['Entrer', 'Quitter'].entries()) {
          const direction = pair.getByText(label, { exact: true });
          await direction.waitFor();
          const labelBox = await direction.boundingBox();
          const inputBox = await pair.getByRole('spinbutton').nth(index).boundingBox();
          equal(labelBox !== null && inputBox !== null && labelBox.y + labelBox.height <= inputBox.y, true,
            `${name}: ${label} sits above its input at ${width} px`);
        }
      }
      equal(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth),
        true, `French at 200% has no horizontal overflow at ${width} px`);
    }
  } finally {
    await page.evaluate(([value, priority]) => {
      document.documentElement.style.setProperty('font-size', value, priority);
    }, originalFont);
    await page.setViewportSize(originalViewport);
    await setLocale('en');
    await main.getByRole('heading', { name: 'Tiers', exact: true, level: 1 }).waitFor();
  }
  passed.push('French Tiers at 200% fits the Away and Drowsy controls, the Busy cores caption and all paired inputs at 600 and 480 px');

  await dwell.selectOption('300');
  await page.evaluate(() => window.settingsFixture.yieldTiers());
  await automatic.getByText('Another tool manages this setting.', { exact: true }).waitFor();
  await review.click();
  await discard.click();
  await dialog.waitFor({ state: 'hidden' });
  for (const control of [enabled, away, ...await preset.getByRole('radio').all(), dwell, confirm, save, reset, ...await main.getByRole('spinbutton').all()]) {
    equal(await control.isDisabled(), true, 'Tiers editing is disabled while another tool owns it');
  }
  equal((await requests()).length, writes, 'Yielding takes the draft through review without IPC');
  passed.push('Tiers becomes read-only when another tool owns it and offers review of an existing draft');

  try {
    await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
    for (const [language, labels] of [
      ['en', ['Home', 'Power tiers', 'Keep-awake', 'Settings']],
      ['fr', ['Accueil', 'Paliers d’alimentation', 'Maintien en éveil', 'Paramètres']],
    ]) {
      await setLocale(language);
      const navigationButton = page.locator('button.menu-button, button.pt-hamburger').first();
      const narrowNav = page.locator('dialog[open] .pt-nav-item');
      for (const [colorScheme, forcedColors] of [['light', 'none'], ['dark', 'none'], ['light', 'active']]) {
        await page.emulateMedia({ colorScheme, forcedColors, reducedMotion: 'reduce' });
        for (const width of [480, 600]) {
          await page.setViewportSize({ width, height: 850 });
          for (const name of labels) {
            await navigationButton.click();
            await narrowNav.filter({ hasText: name }).click();
            await heading(name).waitFor();
            const fits = await main.evaluate((surface) => {
              const elements = surface.querySelectorAll('[data-ui-component="settings-card"], .pt-expander, .pt-radio-group, .tier-overview');
              return surface.scrollWidth <= surface.clientWidth + 1 &&
                Array.from(elements).every((element) => !element.getClientRects().length ||
                  element.scrollWidth <= element.clientWidth + 1);
            });
            equal(fits, true, `${name} fits at ${width}px at 200%, ${language}, ${colorScheme}, ${forcedColors}`);
          }
        }
      }
    }
  } finally {
    await page.evaluate(([value, priority]) => {
      document.documentElement.style.setProperty('font-size', value, priority);
    }, originalFont);
    await page.emulateMedia({ colorScheme: null, forcedColors: null, reducedMotion: null });
    await setLocale('en');
  }
  passed.push('Four pages fit at 200% and 480/600px in EN and FR, light/dark, forced colors and reduced motion');

  const simulatedFixture = new URL(page.url());
  simulatedFixture.searchParams.set('simulated', 'true');
  await page.goto(simulatedFixture.href);
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('region', { name: 'Effective power tier' }).getByText('Active', { exact: true }).waitFor();
  await navigate('Power tiers');
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('switch', { name: 'Automatic power tiers', exact: true }).waitFor();
  equal(await main.getByText(runtimeUnavailable, { exact: false }).count(), 0, 'Active simulated tiers have no unavailable note');
  await navigate('Keep-awake');
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('region', { name: 'Current Windows session' })
    .getByText(/Windows power request:.*Unknown/).waitFor();
  await navigate('Settings');
  await main.getByText('Simulated data', { exact: true }).waitFor();
  await main.getByRole('combobox').waitFor();
  passed.push('Simulated snapshots remain labeled and render all four pages through the drawer');
  return passed;
}
