async (page) => {
  await page.evaluate((d) => window.postMessage(d, location.origin), { type: 'pt-lab', component: 'PopupMenu', props: { variant: 'standard', disabled: false }, view: 'interactive' });
  const t = page.locator('.pt-menu-anchor button').first();
  await t.waitFor();
  await page.evaluate(() => {
    window.trace = [];
    const menu = document.querySelector('.pt-menu');
    const open = () => menu.matches(':popover-open');
    menu.addEventListener('beforetoggle', (e) => {
      if (e.newState !== 'open') return;
      window.trace.push(`beforetoggle open=${open()}`);
      queueMicrotask(() => window.trace.push(`microtask open=${open()}`));
    });
    menu.addEventListener('toggle', (e) => { if (e.newState === 'open') window.trace.push(`toggle open=${open()}`); });
  });
  const summary = [];
  const run = async (name, open) => {
    await page.evaluate(() => { window.trace.length = 0; });
    await open();
    await page.waitForTimeout(300);
    summary.push(`FAIL PROBE ${name}: ${await page.evaluate(() => `${window.trace.join(', ')} | focus on ${document.activeElement?.getAttribute('role') ?? document.activeElement?.tagName} "${document.activeElement?.textContent.trim().slice(0, 24)}" | menu open=${!!document.querySelector('.pt-menu:popover-open')}`)}`);
    await page.keyboard.press('Escape');
    await page.waitForTimeout(100);
    if (await page.evaluate(() => !!document.querySelector('.pt-menu:popover-open'))) summary.push(`FAIL PROBE ${name}: Escape left the menu open`);
    await page.evaluate(() => document.querySelector('.pt-menu').hidePopover());
    await t.focus();
  };
  await t.focus();
  await run('click', () => t.click());
  await run('Enter', () => page.keyboard.press('Enter'));
  await run('Space', () => page.keyboard.press(' '));
  await run('ArrowDown', () => page.keyboard.press('ArrowDown'));
  await run('ArrowUp', () => page.keyboard.press('ArrowUp'));
  await run('click then letter i', async () => { await t.click(); await page.waitForTimeout(100); await page.keyboard.press('i'); });
  return { status: 'fail', failures: summary, reports: [], summary };
}
