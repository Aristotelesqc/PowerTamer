async (page, { geometry, command, revision, captures } = {}) => {
  const { adapter } = geometry;
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const root = page.locator('html');
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const reports = [];
  const screenshots = [];

  function assert(condition, message) {
    if (!condition) throw new Error(message);
  }

  async function setLanguage(locale) {
    const current = (await root.getAttribute('lang')) === 'fr' ? 'fr' : 'en';
    if (current === locale) return;
    await page.setViewportSize({ width: 960, height: 850 });
    await nav.locator('[data-route-id="general"]').click();
    await nav.locator('[data-route-id="general"][aria-current="page"]').waitFor();
    await language.selectOption(locale);
    await page.waitForFunction((expected) => document.documentElement.lang === expected, locale);
  }

  async function openCooling(width = 1440, height = 900) {
    await page.setViewportSize({ width, height });
    if (await nav.locator('[data-route-id="cooling"]').isVisible()) {
      await nav.locator('[data-route-id="cooling"]').click();
      await nav.locator('[data-route-id="cooling"][aria-current="page"]').waitFor();
    } else {
      await page.getByRole('button', { name: /^(Menu|Fermer le menu)$/ }).click();
      const drawer = page.getByRole('dialog');
      await drawer.locator('[data-route-id="cooling"]').click();
    }
    await main.locator('.cooling-workspace').waitFor();
  }

  async function checkBounds(tag) {
    reports.push(await adapter.run({
      page,
      scenario: tag,
      component: 'cooling-v2',
      states: [{ name: 'visible' }],
      subjects: { main, root },
      revision,
      command,
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'no-page-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
      ],
    }));
  }

  // 1. Wide desktop layout (1440px, English, Light): full-width workspace, 3 sections, auto-fill, align-items: start.
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  await setLanguage('en');
  await openCooling(1440, 900);

  const mainWidth = await main.evaluate((el) => el.getBoundingClientRect().width);
  assert(mainWidth > 1050, `Expected wide cooling workspace > 1050px at 1440px viewport, got ${mainWidth}`);

  for (const name of ['Controls', 'Curves', 'Custom Sensors']) {
    await main.getByRole('heading', { level: 2, name }).waitFor();
  }

  const controlCards = main.locator('.control-card');
  const controlCount = await controlCards.count();
  assert(controlCount >= 6, `Expected rich desktop control topology (>=6), got ${controlCount}`);

  // Verify uniform column widths with auto-fill (last-row card matches first-row card width).
  const firstBox = await controlCards.nth(0).boundingBox();
  const secondBox = await controlCards.nth(1).boundingBox();
  const lastBox = await controlCards.nth(controlCount - 1).boundingBox();
  assert(firstBox && secondBox && lastBox, 'Expected measurable control card boxes');
  assert(Math.abs(firstBox.width - lastBox.width) <= 2,
    `Expected auto-fill uniform column widths (${firstBox.width} vs ${lastBox.width})`);

  // Verify expanding <details> on card 0 does not stretch sibling card 1 in the same row (align-items: start).
  assert(await controlCards.nth(0).locator('.pt-curve-preview').count() === 1, 'Expected the assigned curve preview on a curve-driven control');
  assert(await controlCards.nth(0).locator('.readout-target .pt-metric-bar').count() === 1, 'Expected the target meter on the control card');
  const siblingHeightBefore = secondBox.height;
  await controlCards.nth(0).locator('.tuning-summary').click();
  await controlCards.nth(0).locator('.tuning-grid').waitFor({ state: 'visible' });
  const card0After = await controlCards.nth(0).boundingBox();
  const siblingAfter = await controlCards.nth(1).boundingBox();
  assert(card0After.height > firstBox.height + 40, 'Expected tuning details expansion to increase card height');
  assert(Math.abs(siblingAfter.height - siblingHeightBefore) <= 1,
    `Sibling card stretched when neighbor expanded (${siblingHeightBefore} -> ${siblingAfter.height})`);
  await controlCards.nth(0).locator('.tuning-summary').click();

  // 2. Popover overflow menu & + Add menu.
  await main.getByRole('button', { name: 'Add' }).click();
  const addMenu = main.locator('.pt-menu:popover-open');
  await addMenu.waitFor({ state: 'visible' });
  await addMenu.getByRole('menuitem', { name: 'Mix sensor' }).click();
  await addMenu.waitFor({ state: 'hidden' });
  assert(await main.locator('.sensor-card').count() === 3, 'Expected new Mix sensor card added');

  // A preset adds an aggregate sensor that reads the simulated processor cores and applies time before space.
  await main.getByRole('button', { name: 'Add' }).click();
  await addMenu.waitFor({ state: 'visible' });
  await addMenu.getByRole('menuitem', { name: 'Preset: core peaks' }).click();
  await addMenu.waitFor({ state: 'hidden' });
  assert(await main.locator('.sensor-card').count() === 4, 'Expected the core peaks preset sensor card added');
  assert(await main.locator('.sensor-card .core-strip').count() === 1, 'Expected the per-core strip on the preset sensor');

  await controlCards.nth(0).getByRole('button', { name: /Actions for/ }).click();
  const ctrlMenu = controlCards.nth(0).locator('.pt-menu:popover-open');
  await ctrlMenu.waitFor({ state: 'visible' });
  await ctrlMenu.getByRole('menuitemcheckbox', { name: 'Manual speed override' }).click();
  await controlCards.nth(0).locator('.manual-tag').waitFor({ state: 'visible' });
  // Switch back to curve control via overflow menu.
  await controlCards.nth(0).getByRole('button', { name: /Actions for/ }).click();
  await ctrlMenu.waitFor({ state: 'visible' });
  await ctrlMenu.getByRole('menuitemcheckbox', { name: 'Manual speed override' }).click();
  await controlCards.nth(0).locator('.manual-tag').waitFor({ state: 'hidden' });

  // Calibration: a simulated flow with speed previews and proposed thresholds. Cancel changes nothing; Apply marks the fan calibrated.
  const psuCard = controlCards.nth(controlCount - 1);
  assert((await psuCard.locator('.status-note').innerText()) === 'Uncalibrated', 'Expected an uncalibrated last fan');
  const psuMenu = psuCard.locator('.pt-menu:popover-open');
  await psuCard.getByRole('button', { name: /Actions for/ }).click();
  await psuMenu.getByRole('menuitem', { name: 'Calibrate channel' }).click();
  const calibration = page.getByRole('dialog', { name: /Simulated calibration/ });
  await calibration.waitFor({ state: 'visible' });
  assert(await calibration.locator('.pt-metric-bar').count() === 4, 'Expected four speed previews in the calibration dialog');
  assert(/Start\s*\d+\s*%\s*·\s*Stop\s*\d+/.test((await calibration.innerText()).replace(/[⁦-⁩]/g, '')), 'Expected proposed thresholds in the calibration dialog');
  await calibration.getByRole('button', { name: 'Cancel' }).click();
  await calibration.waitFor({ state: 'hidden' });
  assert((await psuCard.locator('.status-note').innerText()) === 'Uncalibrated', 'Cancel must leave the fan uncalibrated');
  await psuCard.getByRole('button', { name: /Actions for/ }).click();
  await psuMenu.getByRole('menuitem', { name: 'Calibrate channel' }).click();
  await calibration.waitFor({ state: 'visible' });
  await calibration.getByRole('button', { name: 'Apply' }).click();
  await calibration.waitFor({ state: 'hidden' });
  assert((await psuCard.locator('.status-note').innerText()) === 'Calibrated', 'Apply must mark the fan calibrated');
  await psuCard.getByRole('button', { name: /Actions for/ }).click();
  await psuMenu.getByRole('menuitem', { name: 'Roll back calibration' }).click();
  assert((await psuCard.locator('.status-note').innerText()) === 'Uncalibrated', 'Rollback must restore the previous state');

  // Manual command unit: percent or RPM, illustrative only.
  await controlCards.nth(0).getByRole('button', { name: /Actions for/ }).click();
  await ctrlMenu.waitFor({ state: 'visible' });
  await ctrlMenu.getByRole('menuitemcheckbox', { name: 'Manual speed override' }).click();
  await controlCards.nth(0).getByRole('combobox', { name: /Manual command unit/ }).selectOption('rpm');
  await controlCards.nth(0).getByRole('spinbutton', { name: /Manual speed in RPM/ }).waitFor();
  await controlCards.nth(0).getByRole('button', { name: /Actions for/ }).click();
  await ctrlMenu.waitFor({ state: 'visible' });
  await ctrlMenu.getByRole('menuitemcheckbox', { name: 'Manual speed override' }).click();

  // A curve that a control still uses is not deleted, and the refusal names its users.
  const firstCurve = main.locator('.curve-card').first();
  const curveCount = await main.locator('.curve-card').count();
  await firstCurve.getByRole('button', { name: /Actions for/ }).click();
  await firstCurve.locator('.pt-menu:popover-open').getByRole('menuitem', { name: 'Delete' }).click();
  await main.getByText(/was not deleted/).waitFor();
  assert(await main.locator('.curve-card').count() === curveCount, 'A used curve must not be deleted');

  // 3. Wide split inspector (>= 1100px): open via Edit, adjust curve point, observe live readout update, close with Esc.
  const firstCurveEdit = main.locator('.curve-card').first().getByRole('button', { name: 'Edit', exact: true });
  await firstCurveEdit.click();
  const inspector = main.locator('aside.inspector-pane');
  await inspector.waitFor({ state: 'visible' });
  assert(await page.locator('dialog.curve-dialog[open]').count() === 0, 'Wide layout must use split inspector, not modal dialog');

  // The target (setpoint) follows an edited curve at once; the simulated speed follows only the time step.
  const beforeTarget = await controlCards.nth(0).locator('.readout-target').innerText();
  const beforeSpeed = await controlCards.nth(0).locator('.readout-pct').innerText();
  const speedInput = inspector.getByRole('spinbutton', { name: /Speed/ });
  await speedInput.fill('88');
  await speedInput.press('Enter');
  const afterTarget = await controlCards.nth(0).locator('.readout-target').innerText();
  const afterSpeed = await controlCards.nth(0).locator('.readout-pct').innerText();
  assert(afterTarget !== beforeTarget, `Expected the target readout to follow the edited curve (${beforeTarget} -> ${afterTarget})`);
  assert(afterSpeed === beforeSpeed, `Simulated speed must not jump with the target (${beforeSpeed} -> ${afterSpeed})`);
  await checkBounds('cooling-v2-wide-1440-en-light-inspector');
  await page.keyboard.press('Escape');
  await inspector.waitFor({ state: 'hidden' });

  await main.locator('.simulation-summary').click();
  await main.getByRole('button', { name: /^(Advance 1 s|Avancer de 1 s)$/ }).click();
  const steppedSpeed = await controlCards.nth(0).locator('.readout-pct').innerText();
  assert(steppedSpeed !== beforeSpeed, `Expected the time step to move the simulated speed (${beforeSpeed} -> ${steppedSpeed})`);
  const discard = main.getByRole('button', { name: 'Discard changes' });
  assert(await discard.isEnabled(), 'Expected unsaved changes after the time step');
  await discard.click();
  assert(await discard.isDisabled(), 'Discard must restore the saved state');
  await main.locator('.simulation-summary').click();

  // 4. Narrow/medium (< 1100px, 960px, French, Dark): native modal <dialog> opens via showModal() with no manual ARIA overrides.
  await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' });
  await setLanguage('fr');
  await openCooling(960, 850);

  for (const name of ['Commandes', 'Courbes', 'Capteurs personnalisés']) {
    await main.getByRole('heading', { level: 2, name }).waitFor();
  }

  const frEditBtn = main.locator('.curve-card').first().getByRole('button', { name: 'Modifier', exact: true });
  await frEditBtn.click();
  const modal = page.locator('dialog.curve-dialog');
  await modal.waitFor({ state: 'visible' });
  assert(await modal.evaluate((el) => el.matches(':modal')), 'Narrow editor must open with showModal()');
  assert(await modal.getAttribute('role') === null, 'Native <dialog> must not set role="dialog"');
  assert(await modal.getAttribute('aria-modal') === null, 'Native <dialog> must not set aria-modal');

  await checkBounds('cooling-v2-narrow-960-fr-dark-dialog');
  await page.keyboard.press('Escape');
  await modal.waitFor({ state: 'hidden' });

  // 5. 480px narrow + Simulation drawer expanded + 200% text scale.
  await page.setViewportSize({ width: 480, height: 850 });
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await main.locator('.simulation-summary').click();
  await main.locator('.simulation-body').waitFor({ state: 'visible' });
  await checkBounds('cooling-v2-narrow-480-fr-dark-200');
  await page.evaluate(() => { document.documentElement.style.fontSize = ''; });


  // Native review captures (only when the host passes a captures directory).
  async function capture(tag, theme) {
    if (!captures) return;
    await page.evaluate((scheme) => {
      document.documentElement.style.backgroundColor = scheme === 'dark' ? '#202020' : '#F3F3F3';
    }, theme);
    try {
      await page.screenshot({ path: captures + '/' + tag + '.png', scale: 'css', animations: 'disabled', fullPage: true });
      screenshots.push(tag + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }

  async function captureCalibration(tag, theme) {
    if (!captures) return;
    const last = main.locator('.control-card').last();
    await last.getByRole('button', { name: /Actions for|Actions pour/ }).click();
    await last.locator('.pt-menu:popover-open').getByRole('menuitem', { name: /Calibrate channel|Calibrer/ }).click();
    const dialog = page.getByRole('dialog', { name: /Simulated calibration|Calibration simulée/ });
    await dialog.waitFor({ state: 'visible' });
    await capture(tag, theme);
    await dialog.getByRole('button', { name: /^(Cancel|Annuler)$/ }).click();
    await dialog.waitFor({ state: 'hidden' });
  }

  if (captures) {
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    for (const [lang, theme, width, height] of [
      ['en', 'light', 1440, 900], ['en', 'dark', 1440, 900], ['fr', 'light', 1440, 900], ['fr', 'dark', 1440, 900],
      ['en', 'dark', 960, 850], ['fr', 'light', 960, 850], ['en', 'light', 480, 850], ['fr', 'dark', 480, 850],
    ]) {
      await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
      await setLanguage(lang);
      await openCooling(width, height);
      await capture(`cooling-${lang}-${theme}-${width}`, theme);
      if (width === 1440 && theme === 'dark') await captureCalibration(`cooling-calibration-${lang}-${theme}-${width}`, theme);
      if (width === 960 && theme === 'light') await captureCalibration(`cooling-calibration-${lang}-${theme}-${width}`, theme);
    }
    await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' });
    await setLanguage('fr');
    await openCooling(480, 850);
    await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
    await capture('cooling-fr-dark-480-200', 'dark');
    await captureCalibration('cooling-calibration-fr-dark-480-200', 'dark');
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
  }

  return {
    status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap((report) => report.summary),
    reports,
    screenshots,
  };
}
