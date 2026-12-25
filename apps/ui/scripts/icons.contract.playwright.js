async (page) => {
  await page.evaluate((d) => window.postMessage(d, location.origin), { type: 'pt-lab', component: 'PopupMenu', props: { variant: 'standard', disabled: false }, view: 'interactive' });
  const t = page.locator('.pt-menu-anchor button').first();
  await t.waitFor();
  const at = () => page.evaluate(() => `${document.activeElement?.className} / ${document.activeElement?.querySelector?.('.pt-menu-label')?.textContent.slice(0, 30)} open=${!!document.querySelector(':popover-open')}`);
  const log = async (w) => console.log('AT', w, await at());
  await page.evaluate(() => document.addEventListener('keydown', (e) => console.log('KEY', e.key, e.defaultPrevented, e.shiftKey)));
  page.on('console', (m) => { if (m.text().startsWith('KEY')) console.log('AT', m.text()); });
  await t.click(); await log('click'); await page.waitForTimeout(300); await log('click+300');
  await page.keyboard.press('Home'); await log('Home');
  await page.keyboard.press('I'); await log('I');
  await page.keyboard.press('i'); await log('i');
  await page.keyboard.press('ArrowDown'); await log('down');
  await page.keyboard.press('Escape'); await log('esc');
  await page.keyboard.press('Enter'); await log('enter');
  await page.keyboard.press('i'); await log('i');
  await page.keyboard.press('Escape');
  await page.keyboard.press('ArrowDown'); await log('arrow open'); await page.keyboard.press('i'); await log('i');
  return { status: 'pass', failures: [], reports: [], summary: ['PASS probe'] };
}
