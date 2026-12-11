async (page) => {
  const group = page.getByRole('radiogroup');
  const balanced = group.locator('input[value="balanced"]');
  const efficient = group.locator('input[value="efficient"]');
  const custom = group.locator('input[value="custom"]');
  const before = page.locator('#before');
  const after = page.locator('#after');
  const requests = () => page.evaluate(() => window.radioFixture.requests());
  const focus = (target) => target.and(page.locator(':focus')).waitFor({ timeout: 3000 });
  const checked = (target) => target.and(page.locator(':checked')).waitFor({ timeout: 3000 });
  const assert = (condition, label) => { if (!condition) throw new Error(label); };
  const settle = (accepted) => page.evaluate((value) => window.radioFixture.settle(value), accepted);

  await before.focus();
  await page.keyboard.press('Tab');
  await focus(balanced);
  await page.keyboard.press('ArrowUp');
  await focus(efficient);
  await checked(balanced);
  await group.and(page.locator('[aria-busy="true"]')).waitFor();
  await page.keyboard.press('Space');
  await balanced.click();
  await efficient.click();
  await page.keyboard.press('ArrowRight');
  assert((await requests()).join() === 'efficient', 'Only one request may be pending');
  await checked(balanced);

  await settle(false);
  await group.and(page.locator(':not([aria-busy])')).waitFor();
  await checked(balanced);
  await efficient.focus();
  await page.keyboard.press('Space');
  assert((await requests()).join() === 'efficient,efficient', 'Space retries after a rejection');
  await settle(true);
  await checked(efficient);
  await focus(efficient);
  await page.keyboard.press('Tab');
  await focus(after);
  await page.keyboard.press('Shift+Tab');
  await focus(efficient);
  await page.keyboard.press('Shift+Tab');
  await focus(before);

  await page.evaluate(() => window.radioFixture.busy(true));
  await balanced.click();
  await checked(efficient);
  assert((await requests()).length === 2, 'Parent busy blocks interaction');
  await page.evaluate(() => window.radioFixture.busy(false));

  await page.evaluate(() => window.radioFixture.setCustom());
  await checked(custom);
  assert(await custom.isDisabled(), 'Confirmed Custom stays checked and disabled');
  const customState = await custom.ariaSnapshot();
  assert(customState.includes('checked') && customState.includes('disabled'), 'AT sees the confirmed disabled option');
  await before.focus();
  await page.keyboard.press('Tab');
  await group.locator('input:enabled:focus').waitFor({ timeout: 3000 });
  await efficient.focus();
  await page.evaluate(() => window.radioFixture.setBalanced());
  await custom.waitFor({ state: 'detached' });
  await checked(balanced);
  await focus(efficient);

  await page.evaluate(() => window.radioFixture.removeEfficient());
  await efficient.waitFor({ state: 'detached' });
  await focus(balanced);
  assert((await requests()).length === 2, 'External option updates must never dispatch a request');
  return 'Delayed confirmation, rejection, busy, wrapping, Tab and Shift+Tab, disabled Custom, and focus after removal passed.';
}
