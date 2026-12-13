async (page) => {
  // Section "Restore defaults" (one per settings page, replacing per-switch Reset).
  // Run on scripts/fixtures/settings-pages.html with playwright-cli run-code (owner decision 2026-12-11).
  const main = page.getByRole('main');
  const nav = page.getByRole('navigation', { name: 'Settings navigation' });
  const restore = main.getByRole('button', { name: 'Restore', exact: true });
  const dialog = page.getByRole('dialog', { name: 'Restore the defaults on this page?' });
  const read = (section) => page.evaluate((section) => window.__TAURI_INTERNALS__.invoke('section_get', { params: { section } }), section);

  function equal(actual, expected, description) {
    if (actual !== expected) throw new Error(`${description}: expected ${JSON.stringify(expected)}, received ${JSON.stringify(actual)}`);
  }

  await page.setViewportSize({ width: 960, height: 800 });
  await nav.getByRole('button', { name: 'Keep-awake', exact: true }).click();
  const toggle = main.getByRole('switch');
  equal(await restore.getAttribute('aria-disabled'), 'true', 'Restore is unavailable while every value is the default');
  equal(await main.getByRole('button', { name: /^Reset .* to its default$/ }).count(), 0, 'No per-switch Reset');

  const initial = await toggle.isChecked();
  await toggle.click();
  await toggle.and(page.locator(initial ? ':not(:checked)' : ':checked')).waitFor();
  equal((await read('keepAwake')).desired_settings.values.enabled.source_profile_id, 'baseline', 'The switch overrides');
  await restore.and(page.locator(':not([aria-disabled="true"])')).waitFor();
  equal(await main.getByRole('button', { name: /^Reset .* to its default$/ }).count(), 0, 'Still no per-switch Reset');

  await restore.click();
  await dialog.waitFor();
  equal(await dialog.getByRole('listitem').allTextContents().then((items) => items.join('|')), 'Keep the PC awake', 'The confirmation names what changes');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await dialog.waitFor({ state: 'hidden' });
  equal((await read('keepAwake')).desired_settings.values.enabled.source_profile_id, 'baseline', 'Cancel keeps the value');

  await restore.click();
  await dialog.getByRole('button', { name: 'Restore', exact: true }).click();
  await dialog.waitFor({ state: 'hidden' });
  await restore.and(page.locator('[aria-disabled="true"]')).waitFor();
  const after = (await read('keepAwake')).desired_settings.values.enabled;
  equal(after.source_profile_id, 'defaults', 'Restore inherits the default');
  equal(await toggle.isChecked(), after.value, 'The switch shows the default');
  equal(await page.evaluate(() => document.activeElement?.textContent?.trim()), 'Restore', 'Focus returns to Restore');
  return { passed: true };
}
