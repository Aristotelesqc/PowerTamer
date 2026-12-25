async (page, { geometry, revision, command, artifactDir } = {}) => {
  // RenderRail inspection contract (#324). Inspecting identifies what was clicked
  // without moving anything: with inspect on, a click on one card in a list of identical
  // settings cards names that card (component, version, its place among the others, its
  // title), and turning inspect on, clicking, copying the context and turning inspect off
  // leave the viewport and the measured application exactly where they were. An element
  // outside any component anchor is reported as such. "Copy context" puts the documented
  // `renderrail.inspection-context/1` JSON on the clipboard, with nothing specific to the
  // machine in it, and "Open in lab" shows the same component and version in the lab,
  // where the copied context has no reproduction command. With `artifactDir` it saves
  // screenshots of the facts sheet for review.
  const { adapter } = geometry;
  const failures = [];
  const passes = [];
  const reports = [];
  const initialViewport = page.viewportSize();
  const control = (name) => page.locator(`[data-rr-control="${name}"]`);
  const preview = page.frameLocator('.rr-viewport iframe');
  const viewport = page.locator('.rr-viewport iframe');
  const fact = (name) => page.locator(`[data-rr-inspection] [data-rr-fact="${name}"]`);
  const cardSelector = '[data-ui-component="settings-card"]';
  // Anything a context could leak about the machine that produced it, tested on the
  // parsed string values (the serialized JSON escapes quotes with backslashes).
  const machineData = [/[A-Za-z]:[\\/]/, /\/(home|Users|tmp|var|private)\//, /https?:/, /localhost|127\.0\.0\.1/, /:\d{2,5}\//];
  const strings = (value) => (typeof value === 'string' ? [value]
    : value && typeof value === 'object' ? Object.values(value).flatMap(strings) : []);

  function expect(condition, message) {
    if (condition) passes.push(message);
    else failures.push(message);
  }

  async function setPressed(name, pressed) {
    const button = control(name);
    if ((await button.getAttribute('aria-pressed')) !== String(pressed)) await button.click();
  }

  async function shot(name) {
    if (!artifactDir) return;
    await page.screenshot({ path: `${artifactDir}/harness-inspection-${name}.png` });
  }

  // Waits until the preview shows the given document and has fired `load`; the
  // application view also waits until its scenario has been applied.
  async function waitForPreview(part) {
    await page.waitForFunction((needle) => {
      const frame = document.querySelector('.rr-viewport iframe');
      const href = frame?.contentWindow?.location.href ?? '';
      const root = frame?.contentDocument?.documentElement;
      return href.includes(needle) && frame.contentDocument?.readyState === 'complete'
        && (!needle.includes('settings-pages') || root?.dataset.scenarioApplied !== undefined);
    }, part);
  }

  // Inspect mode is armed once the preview document shows the crosshair.
  async function inspecting(on) {
    await setPressed('inspect', on);
    await page.waitForFunction((armed) => getComputedStyle(
      document.querySelector('.rr-viewport iframe').contentDocument.documentElement).cursor === (armed ? 'crosshair' : 'auto'), on);
  }

  // The button is marked copied once the clipboard holds the context; showing "Copied"
  // must not resize it.
  async function copiedContext() {
    const before = await control('copy-context').boundingBox();
    await control('copy-context').click();
    await page.locator('[data-rr-control="copy-context"][data-rr-copied]').waitFor();
    const after = await control('copy-context').boundingBox();
    expect(before?.width === after?.width && before?.x === after?.x,
      `"Copied" keeps the copy button's box (${before?.width} -> ${after?.width})`);
    const text = await page.evaluate(() => navigator.clipboard.readText());
    try {
      return { text, context: JSON.parse(text) };
    } catch {
      return { text, context: null };
    }
  }

  try {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.locator('.rr-workbench').waitFor();
    await control('mode-app').click();
    await waitForPreview('settings-pages.html');
    await control('width').selectOption('960');
    await control('height').selectOption('0');
    const main = preview.getByRole('main');
    await main.getByRole('heading', { level: 1 }).waitFor();

    // The card to inspect: the second of a list of identical cards when there is one.
    const cards = main.locator(`${cardSelector}:visible`);
    const count = await cards.count();
    expect(count >= 2, `the inspected page lists several settings cards (${count})`);
    const index = Math.min(2, count);
    const target = cards.nth(index - 1);
    const title = target.locator('.pt-card-title');
    const name = (await title.textContent()).replace(/\s+/g, ' ').trim();

    let clickedFacts;
    let copied;
    const report = await adapter.run({
      page,
      scenario: 'inspection-card-list',
      component: 'renderrail inspection',
      subjects: {
        viewport,
        'app-nav': preview.getByRole('navigation'),
        'app-main': main,
        'app-heading': main.getByRole('heading', { level: 1 }),
        'first-card': cards.first(),
        'inspected-card': target,
      },
      states: [
        { name: 'baseline' },
        { name: 'inspect-on', apply: async () => { await inspecting(true); } },
        {
          name: 'card-clicked',
          apply: async () => {
            await title.click();
            await fact('component').waitFor();
            clickedFacts = {
              component: (await fact('component').textContent()).trim(),
              version: (await fact('version').textContent()).trim(),
              instance: (await fact('instance').textContent()).replace(/\s+/g, ' ').trim(),
              componentBounds: await fact('component-bounds').count(),
              contracts: await fact('contracts').locator('li').allTextContents(),
            };
          },
        },
        { name: 'context-copied', apply: async () => { copied = await copiedContext(); } },
        { name: 'inspect-off', apply: async () => { await inspecting(false); } },
      ],
      invariants: ['viewport', 'app-nav', 'app-main', 'app-heading', 'first-card', 'inspected-card'].map((subject) => (
        { id: `${subject}-unmoved`, kind: 'stable-bounds', subject })),
      revision,
      command,
    });
    reports.push(report);
    expect(report.status === 'pass', `inspecting, clicking and copying leave the render in place (${report.status})`);

    // The facts sheet names the clicked card among the others.
    const total = count;
    expect(clickedFacts?.component === 'settings-card', `the facts name the component (${clickedFacts?.component})`);
    expect(/^v\d+$/.test(clickedFacts?.version ?? ''), `the facts give the card's version (${clickedFacts?.version})`);
    expect(clickedFacts?.instance === `${index} of ${total} ${name}`,
      `the facts name the clicked card, ${index} of ${total} "${name}" (${clickedFacts?.instance})`);
    expect(clickedFacts?.contracts.includes('harness-inspection'),
      `the facts list the contracts that locate the card (${clickedFacts?.contracts?.join(', ')})`);
    expect(clickedFacts?.componentBounds === 1, 'the facts give the card\'s own bounds');
    await shot('card-facts');

    // The copied context is the documented shape, for the card that was clicked.
    const context = copied?.context;
    expect(context?.schema === 'renderrail.inspection-context/1', `the context declares its schema (${context?.schema})`);
    expect(['windows', 'linux', 'macos'].includes(context?.platform), `the context names the system that rendered it (${context?.platform})`);
    expect(context?.view === 'app' && context?.command?.startsWith("node apps/ui/scripts/geometry/inspector.mjs '/")
      && /--theme (light|dark)/.test(context?.command ?? ''),
      `the application context reproduces with a relative route (${context?.command})`);
    expect(context?.component?.id === 'settings-card' && context?.component?.instance?.index === index &&
      context?.component?.instance?.count === total && context?.component?.instance?.name === name,
      `the context names the same card (${JSON.stringify(context?.component?.instance)})`);
    expect(context?.viewport?.width === 960, `the context records the preview size (${JSON.stringify(context?.viewport)})`);
    const cardBox = await target.boundingBox();
    const frameBox = await viewport.boundingBox();
    const own = context?.component?.bounds;
    expect(own && cardBox && frameBox && Math.abs(own.width - cardBox.width) < 1 && Math.abs(own.y - (cardBox.y - frameBox.y)) < 1.5,
      `the context gives the card's own bounds (${JSON.stringify(own)})`);
    const leaks = machineData.filter((pattern) => strings(context).some((value) => pattern.test(value)));
    expect(copied?.context && leaks.length === 0, `the context holds nothing specific to the machine (${leaks.join(', ') || 'none'})`);

    // An element outside every component anchor is reported as such.
    await inspecting(true);
    await main.getByRole('heading', { level: 1 }).click();
    await page.waitForFunction(() => !document.querySelector('[data-rr-fact="version"]'));
    const outside = (await fact('component').textContent()).trim();
    expect(!/settings-card/.test(outside) && (await fact('version').count()) === 0,
      `a click outside every component reports none (${outside})`);
    expect((await control('open-in-lab').count()) === 0, 'Open in lab is offered only for a component the lab shows');
    const outsideCopy = await copiedContext();
    expect(outsideCopy.context?.component === null, 'the context of an element outside every component has no component');

    // The application view keeps the open page in its address, so the copied route and
    // command reopen the page that was inspected rather than Home.
    await inspecting(false);
    await preview.locator('[data-route-id="monitors"]:visible').click();
    await preview.locator('[data-route-id="monitors"][aria-current="page"]:visible').waitFor();
    const monitorsHeading = (await main.getByRole('heading', { level: 1 }).textContent()).trim();
    await inspecting(true);
    await main.getByRole('heading', { level: 1 }).click();
    await page.waitForFunction(() => !document.querySelector('[data-rr-fact="version"]'));
    const onMonitors = await copiedContext();
    const pageRoute = onMonitors.context?.route ?? '';
    expect(new URL(pageRoute, 'http://renderrail.invalid').searchParams.get('page') === 'monitors'
      && (onMonitors.context?.command ?? '').includes(pageRoute),
      `the route and the command name the open page (${pageRoute})`);
    const reopened = await page.context().newPage();
    try {
      // The route is relative to the dev server root; the browser preview serves it under
      // its Pages base, which is the folder above the workbench page.
      await reopened.goto(new URL(pageRoute.replace(/^\//, ''), new URL('..', page.url())).href);
      await reopened.waitForFunction(() => document.documentElement.dataset.scenarioApplied !== undefined);
      const heading = reopened.getByRole('main').getByRole('heading', { level: 1 });
      await heading.waitFor();
      const reopenedHeading = (await heading.textContent()).trim();
      expect(reopenedHeading === monitorsHeading && await reopened.locator('[data-route-id="monitors"][aria-current="page"]:visible').count() === 1,
        `the copied route reopens the inspected page (${reopenedHeading})`);
    } finally {
      await reopened.close();
    }
    await inspecting(false);
    await preview.locator('[data-route-id="status"]:visible').click();
    await preview.locator('[data-route-id="status"][aria-current="page"]:visible').waitFor();
    expect(!(await viewport.evaluate((frame) => frame.contentWindow.location.search)).includes('page='),
      'Home leaves the page out of the address');
    await inspecting(true);

    // Open in lab shows the same component and version.
    await title.click();
    await fact('version').waitFor();
    const version = (await fact('version').textContent()).trim();
    await control('open-in-lab').click();
    await waitForPreview('lab.html');
    expect(await control('mode-lab').getAttribute('aria-pressed') === 'true', 'Open in lab switches to the lab');
    expect(await page.evaluate(() => (document.activeElement?.closest('.rr-panel-start .rr-list') ? document.activeElement.textContent.trim() : null)) === 'SettingsCard',
      'Open in lab moves focus to the selected lab component');
    expect((await page.locator('.rr-panel-start .rr-list button[aria-current="true"]').textContent()).trim() === 'SettingsCard',
      'Open in lab selects the inspected component');
    const versionSelect = page.locator('.rr-panel-end .rr-controls select').first();
    expect(await versionSelect.inputValue() === version, `Open in lab shows the inspected version (${await versionSelect.inputValue()})`);
    await shot('open-in-lab');

    // In the lab view the context records the lab settings and has no command.
    await inspecting(true);
    const labCard = preview.locator(cardSelector).first();
    await labCard.waitFor();
    await labCard.locator('.pt-card-title, .pt-card-v2-title').first().click();
    await fact('component').waitFor();
    const lab = await copiedContext();
    expect(lab.context?.view === 'lab' && lab.context?.command === null && lab.context?.lab?.component === 'SettingsCard',
      `the lab context names the lab component and has no command (${JSON.stringify({ view: lab.context?.view, command: lab.context?.command, lab: lab.context?.lab })})`);
    expect(lab.context?.component?.id === 'settings-card', `the lab context names the inspected component (${lab.context?.component?.id})`);
    expect(lab.context?.lab?.view === 'interactive' && lab.context?.lab?.state === null,
      `the interactive lab context records the interactive view (${JSON.stringify(lab.context?.lab)})`);
    await inspecting(false);
    await shot('lab-facts');

    // In the state matrix the context records the inspected cell's state and theme (#456).
    await control('lab-view-matrix').click();
    await preview.locator('table[data-lab-matrix="SettingsCard"]').waitFor();
    const darkCell = preview.locator('tr[data-lab-state] td.lab-cell[data-lab-scheme="dark"]').nth(1);
    const cellState = await darkCell.evaluate((cell) => cell.closest('tr').dataset.labState);
    await inspecting(true);
    await darkCell.locator('.pt-card-title, .pt-card-v2-title').first().click();
    await fact('component').waitFor();
    const matrix = await copiedContext();
    expect(matrix.context?.lab?.view === 'matrix' && matrix.context?.lab?.state === cellState && matrix.context?.lab?.scheme === 'dark',
      `the matrix context records the inspected cell's state and theme (${JSON.stringify(matrix.context?.lab)}, expected ${cellState}/dark)`);
    await inspecting(false);
  } catch (error) {
    failures.push(`inspection contract stopped: ${error?.message ?? String(error)}`);
  } finally {
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = failures.length ? 'fail' : 'pass';
  return {
    status,
    failures,
    summary: [...failures.map((line) => `FAIL ${line}`), ...passes.map((line) => `PASS ${line}`), ...reports.flatMap((report) => report.summary)],
    reports,
  };
}
