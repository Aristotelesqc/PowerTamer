async (page, {
  geometry, revision, command, destinations = ['status', 'tiers', 'keepAwake', 'lighting', 'general'], widths = [960, 600], csp = false,
} = {}) => {
  // Geometry overlay contract (#205). Installing, selecting and removing the
  // CDP-injected overlay must not move any measured element, must leave it out of
  // flow and passive, and must render (grid, container bounds, selection readout).
  // With csp: true (scripts/fixtures/overlay-csp.html) it also renders under the
  // window's strict CSP and Trusted Types without a violation. Otherwise it runs on
  // the settings shell: browser fixture (settings-pages.html) or the isolated
  // WebView2 mock window (Capture-MockWindow.ps1 -GeometryTest). Compose it first
  // (README "Geometry harness").
  const { adapter, overlay: controller } = geometry;
  // PowerTamer's containers; the overlay itself knows no project selectors.
  const cardSelector = '[data-ui-component="settings-card"]';
  const controlSelector = `${cardSelector} > [data-ui-slot="control"]`;
  const containers = ['nav', 'main', cardSelector, `${cardSelector} > [data-ui-slot="heading"]`, controlSelector, '.pt-expander'];
  const overlay = {
    install: (page, options = {}) => controller.install(page, { containers, ...options }),
    remove: (page) => controller.remove(page),
  };
  const failures = [];
  const reports = [];
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;

  function expect(condition, message) {
    if (!condition) failures.push(message);
  }

  async function exercise(scenario, subjects, select) {
    let described;
    const report = await adapter.run({
      page,
      scenario,
      component: 'geometry overlay',
      subjects: { ...subjects, root: page.locator('html') },
      states: [
        { name: 'overlay-off' },
        { name: 'overlay-on', apply: async () => { await overlay.install(page); } },
        { name: 'overlay-selected', apply: async () => { described = await overlay.install(page, { select }); } },
        { name: 'overlay-removed', apply: async () => { expect(await overlay.remove(page), `${scenario}: remove`); } },
      ],
      invariants: [
        ...Object.keys(subjects).map((name) => ({ id: `${name}-unmoved`, kind: 'stable-bounds', subject: name })),
        { id: 'root-no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
      ],
      revision,
      command,
    });
    reports.push(report);
    expect(report.status === 'pass', `${scenario}: overlay moved a measured element (${report.status})`);
    expect(described?.grid === 4, `${scenario}: grid not shown`);
    expect(described?.containers > 0, `${scenario}: no container bounds drawn`);
    expect(described?.selected?.rect?.width > 0, `${scenario}: no selection readout for ${select}`);
    expect(await page.locator('[data-pt-geometry-overlay]').count() === 0, `${scenario}: overlay left in the page`);
    return described;
  }

  async function hostStyle() {
    await overlay.install(page);
    const style = await page.locator('[data-pt-geometry-overlay]').evaluate((node) => {
      const computed = getComputedStyle(node);
      return { position: computed.position, pointerEvents: computed.pointerEvents, parent: node.parentElement.tagName };
    });
    await overlay.remove(page);
    expect(style.position === 'fixed', `overlay host position is ${style.position}`);
    expect(style.pointerEvents === 'none', `overlay host pointer-events is ${style.pointerEvents}`);
    expect(style.parent === 'HTML', `overlay host parent is ${style.parent}, expected HTML (outside body)`);
  }

  try {
    if (csp) {
      await page.evaluate(() => {
        window.__cspViolations = [];
        document.addEventListener('securitypolicyviolation', (event) => {
          window.__cspViolations.push(`${event.violatedDirective}: ${event.blockedURI || event.sample}`);
        });
      });
      await hostStyle();
      await exercise('overlay-csp', { card: page.locator(cardSelector), control: page.locator(controlSelector) },
        controlSelector);
      const violations = await page.evaluate(() => window.__cspViolations);
      expect(violations.length === 0, `CSP violations: ${violations.join('; ')}`);
    } else {
      const nav = page.getByRole('navigation');
      const main = page.getByRole('main');
      await hostStyle();
      for (const width of widths) {
        for (const route of destinations) {
          await page.setViewportSize({ width: 960, height });
          await nav.locator(`[data-route-id="${route}"]`).click();
          await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
          await main.getByRole('heading', { level: 1 }).waitFor();
          await page.setViewportSize({ width, height });
          const cards = main.locator(cardSelector);
          const count = await cards.count();
          const subjects = { main };
          if (width >= 760) subjects.nav = nav;
          for (let card = 0; card < Math.min(count, 6); card += 1) subjects[`card-${card + 1}`] = cards.nth(card);
          await exercise(`overlay-destination-${route}-${width}`, subjects, `main ${controlSelector}`);
        }
      }
    }
  } finally {
    await overlay.remove(page).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = failures.length ? 'fail' : 'pass';
  return { status, failures, summary: [...failures.map((line) => `FAIL ${line}`), ...reports.flatMap((report) => report.summary)], reports };
}
