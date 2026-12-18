async (page, { geometry, revision, command } = {}) => {
  // Navigation shell of the exploratory mock profile (#226 slice 3): the proposed tree in three
  // labelled groups, exploratory destinations marked as such, integrated pages unchanged, keyboard
  // and drawer behaviour intact. Runs in the browser fixture with ?profile=exploratory.
  const { adapter } = geometry;
  const reports = [];
  const root = page.locator('html');
  const nav = page.getByRole('navigation', { name: 'Navigation' });
  const itemInvariants = (prefix) => [
    { id: `${prefix}-items-min-height`, kind: 'min-size', group: 'items', height: 36 },
    { id: `${prefix}-items-left-aligned`, kind: 'aligned', group: 'items', edge: 'left' },
    { id: `${prefix}-items-apart`, kind: 'no-overlap', group: 'items' },
  ];
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const buttons = nav.getByRole('button');
  const groups = ['Automation', 'Hardware', 'Insight'];
  const names = [
    'Home', 'Power tiers', 'Profiles', 'Keep-awake', 'Processes', 'Monitors', 'Processor', 'Graphics', 'Cooling',
    'Lighting', 'Activity', 'Who controls what', 'Alerts', 'Settings',
  ];

  function equal(actual, expected, description) {
    if (JSON.stringify(actual) !== JSON.stringify(expected)) {
      throw new Error(`${description}: expected ${JSON.stringify(expected)}, received ${JSON.stringify(actual)}`);
    }
  }

  await page.setViewportSize({ width: 960, height: 900 });
  await nav.waitFor();
  equal(await page.title(), 'PowerTamer (Exploration)', 'Window title names the exploratory profile');
  equal(await nav.getByRole('list').count(), 5, 'Home, three labelled groups and the footer list');
  for (const group of groups) await nav.getByRole('list', { name: group }).waitFor();
  const labels = (await buttons.allInnerTexts()).map((text) => text.replace(/[\uE000-\uF8FF]/gu, '').replace(/\s*Exploration$/u, '').trim());
  equal(labels, names, 'Destinations follow the proposed tree');
  equal(await nav.locator('.pt-nav-badge').count(), 9, 'Every exploratory destination is marked');
  equal(await nav.getByRole('list', { name: 'Hardware' }).getByRole('button').count(), 5, 'Hardware group size');

  // The integrated pages still render their real content, with the Home title for Status.
  equal(await heading.innerText(), 'Home', 'Status opens as Home');
  await main.getByRole('region', { name: 'Effective power tier' }).waitFor();

  // An exploratory destination is labelled in its header and shows no real data.
  await nav.locator('[data-route-id="cooling"]').click();
  await nav.locator('[data-route-id="cooling"][aria-current="page"]').waitFor();
  await heading.filter({ hasText: 'Cooling' }).waitFor();
  await main.getByText('This page is an illustrative proposal').waitFor();
  equal(await main.getByRole('heading', { level: 1 }).count(), 1, 'One page heading');

  reports.push(await adapter.run({
    page, scenario: 'exploration-nav-960', component: 'NavigationView (grouped)',
    subjects: { root, viewport: adapter.viewport(page), items: adapter.all(nav.locator('.pt-nav-item')) },
    states: [{ name: 'default' }], invariants: itemInvariants('nav'), revision, command,
  }));

  // Arrow keys cross group boundaries; Home and End reach the first and last destination.
  await nav.getByRole('button', { name: 'Cooling' }).focus();
  await page.keyboard.press('ArrowDown');
  await nav.getByRole('button', { name: 'Lighting' }).and(page.locator(':focus')).waitFor();
  await page.keyboard.press('ArrowDown');
  await nav.getByRole('button', { name: 'Activity' }).and(page.locator(':focus')).waitFor();
  await page.keyboard.press('End');
  await nav.getByRole('button', { name: 'Settings' }).and(page.locator(':focus')).waitFor();

  // Returning to an integrated page restores its content.
  await nav.locator('[data-route-id="keepAwake"]').click();
  await nav.locator('[data-route-id="keepAwake"][aria-current="page"]').waitFor();
  await heading.filter({ hasText: 'Keep-awake' }).waitFor();

  // Narrow window: the drawer carries the same groups and reaches every destination.
  await page.setViewportSize({ width: 600, height: 900 });
  await page.getByRole('button', { name: 'Menu', exact: true }).click();
  const drawer = page.getByRole('dialog', { name: 'Navigation' });
  await drawer.getByRole('list', { name: 'Insight' }).waitFor();
  reports.push(await adapter.run({
    page, scenario: 'exploration-drawer-600', component: 'NavigationView drawer (grouped)',
    subjects: { root, viewport: adapter.viewport(page), items: adapter.all(drawer.locator('.pt-nav-item')) },
    states: [{ name: 'open' }], invariants: itemInvariants('drawer'), revision, command,
  }));
  await drawer.locator('[data-route-id="alerts"]').click();
  await heading.filter({ hasText: 'Alerts' }).waitFor();
  await drawer.waitFor({ state: 'hidden' });

  // No horizontal overflow at either width.
  for (const width of [960, 600]) {
    await page.setViewportSize({ width, height: 900 });
    equal(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true,
      `No horizontal overflow at ${width} px`);
  }
  const status = reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
