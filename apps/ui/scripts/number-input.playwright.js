async (page) => {
  const field = page.getByRole('spinbutton');
  const announcement = page.locator('[aria-live="polite"]');
  const requests = page.locator('#requests');
  const steppers = page.locator('.pt-number-step');
  const up = steppers.nth(0);
  const down = steppers.nth(1);
  const passed = [];

  function equal(actual, expected, description) {
    if (actual !== expected) {
      throw new Error(`${description}: expected ${JSON.stringify(expected)}, received ${JSON.stringify(actual)}`);
    }
  }

  async function restored(value = '30') {
    equal(await field.inputValue(), value, 'Confirmed value');
    equal(await field.getAttribute('aria-invalid'), null, 'Invalid state cleared');
    equal(await field.getAttribute('aria-describedby'), 'number-help', 'Help remains linked');
    equal(await field.evaluate((input) => input.validity.valid), true, 'Native validity');
  }

  async function outcome(message, values = '') {
    equal(await announcement.textContent(), message, 'Polite announcement');
    equal(await requests.textContent(), values, 'Requested values');
  }

  await restored();
  equal(await announcement.getAttribute('aria-atomic'), 'true', 'Atomic announcement');
  await field.fill('125');
  equal(await field.getAttribute('aria-invalid'), 'true', 'Invalid draft flagged');
  const errorId = `${await field.getAttribute('id')}-error`;
  equal(await field.getAttribute('aria-describedby'), `number-help ${errorId}`, 'Draft error linked');
  equal(await page.locator(`#${errorId}`).textContent(), 'Enter a number from 10 to 120.', 'Inline bounds error');
  await outcome('');
  await field.press('Tab');
  await restored();
  equal(await page.locator(`#${errorId}`).textContent(), '', 'Inline error cleared on blur');
  equal(await page.locator('#confirm').evaluate((button) => document.activeElement === button), true, 'Tab advances focus');
  await outcome('The edit was discarded because the value must be between 10 and 120.');
  passed.push('Invalid blur restores the value and announces the rejection');

  await field.fill('32');
  await outcome('');
  await field.press('Enter');
  await restored();
  equal(await field.evaluate((input) => document.activeElement === input), true, 'Enter preserves focus');
  await outcome('The edit was discarded because the value must be a multiple of 5.');
  await field.press('Tab');
  await outcome('The edit was discarded because the value must be a multiple of 5.');
  passed.push('Invalid Enter clears inline state and reports a step rejection');

  await field.fill('');
  equal(await field.getAttribute('aria-invalid'), 'true', 'Missing number flagged');
  await field.press('Escape');
  await restored();
  await field.press('Tab');
  await outcome('');
  passed.push('Escape discards an invalid draft without emitting a request');

  await field.fill('5');
  equal(await field.getAttribute('aria-invalid'), 'true', 'Draft invalid before external update');
  await page.locator('#confirm').evaluate((button) => button.click());
  await restored('45');
  equal(await field.evaluate((input) => document.activeElement === input), true, 'External update preserves focus');
  await field.press('Tab');
  await outcome('');
  passed.push('External confirmation supersedes an active draft');

  await field.fill('50');
  await field.press('Tab');
  await restored('45');
  await outcome('', '50');
  await field.fill('55');
  await field.press('Enter');
  await field.press('Tab');
  await restored('45');
  await outcome('', '50, 55');
  passed.push('Valid blur and Enter each report one request and await confirmation');

  await field.fill('');
  await field.press('Enter');
  await outcome('The edit was discarded because the value must be a number.', '50, 55');
  await page.locator('#french').evaluate((button) => button.click());
  await restored('45');
  await outcome('La saisie a été annulée, car la valeur doit être un nombre.', '50, 55');
  passed.push('Rejection text follows the active catalog');

  await field.press('ArrowUp');
  await field.press('ArrowDown');
  await restored('45');
  await outcome('', '50, 55, 50, 40');
  passed.push('Arrow keys step from the confirmed value and clear the rejection');

  equal(await steppers.count(), 2, 'Inline spin buttons');
  for (const button of [up, down]) {
    equal(await button.getAttribute('aria-hidden'), 'true', 'Stepper excluded from the accessibility tree');
    equal(await button.getAttribute('tabindex'), '-1', 'Stepper excluded from tab order');
  }
  await field.evaluate((input) => {
    input.addEventListener('blur', () => { input.dataset.blurred = 'true'; }, { once: true });
  });
  await field.fill('60');
  await up.click();
  await restored('45');
  await outcome('', '50, 55, 50, 40, 50');
  await field.fill('125');
  await down.click();
  await restored('45');
  equal(await field.evaluate((input) => document.activeElement === input), true, 'Clicking steppers preserves focus');
  equal(await field.getAttribute('data-blurred'), null, 'Stepper clicks never blur the input');
  await field.press('Tab');
  equal(await page.locator('#confirm').evaluate((button) => document.activeElement === button), true, 'Tab skips the steppers');
  await outcome('', '50, 55, 50, 40, 50, 40');
  passed.push('Inline spin buttons step once from the confirmed value without blurring or double committing');

  return passed;
}
