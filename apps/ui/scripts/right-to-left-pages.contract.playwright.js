async (page, { geometry, revision, command, artifactDir } = {}) => {
  // The whole pages from right to left (#486), which component-languages does not open: each one
  // opens without overflow, the axis of the curve editor keeps its numbers outside the plot, and
  // the arrow of a closed section points to its title. With `artifactDir` it saves screenshots.
  const { adapter } = geometry;
  const nav = page.getByRole('navigation').first();
  const main = page.getByRole('main');
  const root = page.locator('html');
  const failures = [];
  const passes = [];
  const reports = [];
  const expect = (condition, text) => (condition ? passes : failures).push(text);
  const shot = async (name) => {
    if (artifactDir) await page.screenshot({ path: `${artifactDir}/right-to-left-${name}.png`, fullPage: true });
  };
  const open = async (route) => {
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
    await main.getByRole('heading', { level: 1 }).waitFor();
  };

  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 1440, height: 900 });
  await main.getByRole('heading', { level: 1 }).waitFor();
  expect(await root.getAttribute('dir') === 'rtl', 'the page is laid out from right to left');

  const routes = await nav.locator('[data-route-id]:visible').evaluateAll((items) => items.map(({ dataset }) => dataset.routeId));
  expect(routes.includes('monitors') && routes.includes('cooling'), `the pages are found (${routes.join(', ')})`);
  const check = async (route) => {
    reports.push(await adapter.run({
      page, scenario: `right-to-left-${route}`, component: 'settings-window', states: [{ name: 'visible' }], subjects: { main, root }, revision, command,
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'no-page-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
      ],
    }));
    await shot(route);
  };
  for (const route of routes) {
    await open(route);
    await check(route);
  }
  // The pages inside Settings have their links in the General page.
  await open('general');
  const settings = main.getByRole('navigation');
  const inner = await settings.locator('[data-route-id]').evaluateAll((items) => items.map(({ dataset }) => dataset.routeId));
  expect(inner.includes('settings-about'), `the settings pages are found (${inner.join(', ')})`);
  for (const route of inner.filter((id) => id !== 'general')) {
    await settings.locator(`[data-route-id="${route}"]`).click();
    await settings.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
    await check(route);
  }

  await open('cooling');
  // Each measurement above gave the motion preference back to the system. With animations on, an arrow
  // read right after the click has not turned yet.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  // A chevron drawn downwards points left, to its title, after a quarter turn clockwise.
  for (const [name, section] of [['tuning', main.locator('.tuning-details').first()], ['summary', main.locator('.simulation-drawer')]]) {
    const turn = () => section.locator(`.${name}-chevron`).evaluate((node) => getComputedStyle(node).rotate);
    const closed = await turn();
    expect(closed === '90deg', `the closed ${name} arrow points to its title (${closed})`);
    await section.locator('summary').click();
    const opened = await turn();
    expect(['0deg', 'none'].includes(opened), `the open ${name} arrow points down (${opened})`);
  }
  // The pseudo-language turns every sample name, so a long Latin one is written here.
  const names = await main.locator('.member-name').evaluateAll((nodes) => nodes.map((node) => {
    const range = document.createRange();
    node.textContent = 'CPU';
    const row = getComputedStyle(node.parentElement);
    const start = node.parentElement.getBoundingClientRect().right - parseFloat(row.paddingRight) - parseFloat(row.borderRightWidth);
    // The text, not its box: a box as wide as its column holds a Latin name at the wrong end.
    range.selectNodeContents(node);
    const placed = Math.abs(range.getBoundingClientRect().right - start) < 1;
    node.textContent = 'A long Latin name of a curve '.repeat(6);
    range.setStart(node.firstChild, 0);
    range.setEnd(node.firstChild, 1);
    const kept = node.scrollWidth > node.clientWidth && range.getBoundingClientRect().left >= node.getBoundingClientRect().left - 1;
    return { placed, kept, card: node.closest('article').className };
  }));
  for (const card of ['curve-card', 'sensor-card']) {
    expect(names.some((name) => name.card.includes(card)), `a ${card} lists names`);
  }
  expect(names.every(({ placed }) => placed), 'a short Latin name stays at the start of its row');
  expect(names.every(({ kept }) => kept), 'a long Latin name keeps its beginning');
  await main.locator('.sparkline-button').first().click();
  const plot = page.locator('.plot-svg');
  await plot.waitFor();
  const { ticks, frame } = await plot.evaluate((svg) => ({
    ticks: [...svg.querySelectorAll('.plot-tick-y')].map((tick) => tick.getBoundingClientRect().right),
    frame: svg.querySelector('.plot-frame').getBoundingClientRect().left,
  }));
  expect(ticks.length > 1 && ticks.every((right) => right <= frame), `the numbers of the axis end before the plot (${ticks.map(Math.round).join(', ')} and ${Math.round(frame)})`);
  await shot('curve-editor');

  const status = failures.length || reports.some((report) => report.status !== 'pass') ? 'fail' : 'pass';
  return {
    status, failures, reports,
    summary: [...failures.map((line) => `FAIL ${line}`), ...passes.map((line) => `PASS ${line}`), ...reports.flatMap((report) => report.summary)],
  };
}
