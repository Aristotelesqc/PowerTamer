async (page, { geometry, revision, command, artifactDir } = {}) => {
  // RenderRail workbench contract (#323). The chrome around the inspected render must
  // never move or resize it: opening or closing a panel, changing the tools theme or
  // switching an overlay layer keeps the viewport's size and every measured element of
  // the application where it was. Layers are independent, all-off leaves nothing in the
  // inspected document, the tools theme never reaches the preview, every toolbar control
  // has a name, and Escape leaves inspect mode from the chrome and from the preview.
  // With `artifactDir` (run-contracts.mjs passes its output directory) it also saves
  // screenshots of representative workbench states for review.
  const { adapter } = geometry;
  const failures = [];
  const reports = [];
  const initialViewport = page.viewportSize();
  const control = (name) => page.locator(`[data-rr-control="${name}"]`);
  const preview = page.frameLocator('.rr-viewport iframe');
  const viewport = page.locator('.rr-viewport iframe');

  function expect(condition, message) {
    if (!condition) failures.push(message);
  }

  const appFrame = () => page.frames().find((frame) => frame.url().includes('settings-pages.html'));

  async function setPressed(name, pressed) {
    const button = control(name);
    if ((await button.getAttribute('aria-pressed')) !== String(pressed)) await button.click();
  }

  async function setOpen(name, open) {
    const button = control(name);
    if ((await button.getAttribute('aria-expanded')) !== String(open)) await button.click();
  }

  async function layers(grid, bounds, measure) {
    await setPressed('layer-grid', grid);
    await setPressed('layer-bounds', bounds);
    await setPressed('layer-measure', measure);
    await page.waitForTimeout(100); // the workbench installs the overlay asynchronously
  }

  async function reset() {
    await setOpen('panel-start', true);
    await setOpen('panel-end', true);
    await control('tools-theme').selectOption('system');
    await layers(false, false, false);
  }

  async function overlayState() {
    return appFrame()?.evaluate(() => ({
      hosts: document.querySelectorAll('[data-pt-geometry-overlay]').length,
      described: window.__ptGeometryOverlay?.describe?.() ?? null,
    }));
  }

  async function previewScheme() {
    return appFrame()?.evaluate(() => getComputedStyle(document.documentElement).colorScheme);
  }

  async function shot(name) {
    if (!artifactDir) return;
    await page.waitForTimeout(150);
    await page.screenshot({ path: `${artifactDir}/harness-workbench-${name}.png` });
  }

  async function openApplication() {
    await control('mode-app').click();
    await page.waitForFunction(() => document.querySelector('.rr-viewport iframe')?.contentWindow?.location.href.includes('settings-pages.html'));
    await preview.getByRole('main').getByRole('heading', { level: 1 }).waitFor();
  }

  // One run of the chrome states against a fixed set of measured subjects.
  async function exercise(scenario) {
    const main = preview.getByRole('main');
    const subjects = {
      viewport,
      toolbar: page.locator('.rr-toolbar'),
      'chip-grid': control('layer-grid'),
      'chip-bounds': control('layer-bounds'),
      'chip-measure': control('layer-measure'),
      'chip-inspect': control('inspect'),
      'app-nav': preview.getByRole('navigation'),
      'app-main': main,
      'app-heading': main.getByRole('heading', { level: 1 }),
      'app-card': main.locator('[data-ui-component="settings-card"]').first(),
    };
    let darkScheme;
    let darkTools;
    const described = {};
    const report = await adapter.run({
      page,
      scenario,
      component: 'renderrail workbench',
      subjects,
      states: [
        { name: 'baseline' },
        { name: 'start-panel-hidden', apply: async () => { await setOpen('panel-start', false); } },
        { name: 'both-panels-hidden', apply: async () => { await setOpen('panel-end', false); } },
        {
          name: 'tools-dark',
          apply: async () => {
            await control('tools-theme').selectOption('dark');
            darkScheme = await previewScheme();
            darkTools = await page.locator('.rr-workbench').evaluate((node) => getComputedStyle(node).colorScheme);
          },
        },
        { name: 'grid-layer', apply: async () => { await layers(true, false, false); described.grid = await overlayState(); } },
        { name: 'bounds-layer', apply: async () => { await layers(false, true, false); described.bounds = await overlayState(); } },
        { name: 'measure-layer', apply: async () => { await layers(false, false, true); described.measure = await overlayState(); } },
        { name: 'all-layers', apply: async () => { await layers(true, true, true); described.all = await overlayState(); } },
        { name: 'restored', apply: async () => { await reset(); described.off = await overlayState(); } },
      ],
      invariants: [
        { id: 'viewport-size-stable', kind: 'stable-bounds', subject: 'viewport', properties: ['width', 'height'] },
        { id: 'toolbar-height-stable', kind: 'stable-bounds', subject: 'toolbar', properties: ['height'] },
        ...['chip-grid', 'chip-bounds', 'chip-measure', 'chip-inspect'].map((subject) => (
          { id: `${subject}-unmoved`, kind: 'stable-bounds', subject })),
        ...['app-nav', 'app-main', 'app-heading', 'app-card'].map((subject) => (
          { id: `${subject}-unmoved`, kind: 'stable-bounds', subject })),
      ],
      revision,
      command,
    });
    reports.push(report);
    expect(report.status === 'pass', `${scenario}: the chrome moved or resized the inspected render (${report.status})`);
    expect(darkTools === 'dark', `${scenario}: tools theme did not apply to the workbench (${darkTools})`);
    expect(darkScheme === baselineScheme, `${scenario}: tools theme reached the preview (${baselineScheme} -> ${darkScheme})`);
    const layer = (state, name) => described[state]?.described;
    expect(layer('grid')?.grid === 4 && layer('grid')?.containers === 0 && layer('grid')?.measure === false,
      `${scenario}: grid layer is not alone (${JSON.stringify(layer('grid'))})`);
    expect(layer('bounds')?.grid === null && layer('bounds')?.containers > 0 && layer('bounds')?.measure === false,
      `${scenario}: bounds layer is not alone (${JSON.stringify(layer('bounds'))})`);
    expect(layer('measure')?.grid === null && layer('measure')?.containers === 0 && layer('measure')?.measure === true,
      `${scenario}: measure layer is not alone (${JSON.stringify(layer('measure'))})`);
    expect(layer('all')?.grid === 4 && layer('all')?.containers > 0 && layer('all')?.measure === true,
      `${scenario}: all layers not shown together (${JSON.stringify(layer('all'))})`);
    expect(described.off?.hosts === 0, `${scenario}: overlay left in the preview with every layer off`);
  }

  let baselineScheme;
  try {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.locator('.rr-workbench').waitFor();
    await shot('overview');
    await openApplication();
    baselineScheme = await previewScheme();

    // Every toolbar control has an accessible name, from its label, text or aria-label.
    const unnamed = await page.locator('.rr-toolbar').evaluate((toolbar) => [...toolbar.querySelectorAll('button, select, input')]
      .filter((node) => !(node.getAttribute('aria-label') || node.textContent.trim() || node.closest('label')?.textContent.trim()))
      .map((node) => node.dataset.rrControl ?? node.outerHTML.slice(0, 60)));
    expect(unnamed.length === 0, `unnamed toolbar controls: ${unnamed.join(', ')}`);

    // A fixed width and the fill height, then the fill size in both directions.
    await control('width').selectOption('960');
    await control('height').selectOption('0');
    await exercise('workbench-fixed-width');
    await control('width').selectOption('0');
    await exercise('workbench-fill');
    await control('width').selectOption('960');

    // Escape leaves inspect mode, with focus in the chrome and in the preview.
    await control('inspect').click();
    expect(await control('inspect').getAttribute('aria-pressed') === 'true', 'inspect did not turn on');
    await page.keyboard.press('Escape');
    expect(await control('inspect').getAttribute('aria-pressed') === 'false', 'Escape in the chrome did not leave inspect mode');
    await control('inspect').click();
    await preview.getByRole('main').getByRole('heading', { level: 1 }).click();
    expect(await page.locator('.rr-panel-end .rr-code').count() === 1, 'inspecting an element showed no diagnostic');
    await shot('inspecting');
    await page.keyboard.press('Escape');
    expect(await control('inspect').getAttribute('aria-pressed') === 'false', 'Escape in the preview did not leave inspect mode');

    // Representative states for review.
    await layers(true, true, true);
    await shot('application-all-layers');
    await setOpen('panel-start', false);
    await setOpen('panel-end', false);
    await control('tools-theme').selectOption('dark');
    await shot('application-panels-hidden-dark-tools');
    await reset();
    await control('preview-theme').selectOption('dark');
    await shot('application-dark-preview');
    await control('preview-theme').selectOption('system');
    await control('language').selectOption('fr');
    await control('mode-lab').click();
    await page.waitForTimeout(500);
    await shot('lab-french');
  } catch (error) {
    failures.push(`workbench contract stopped: ${error?.message ?? String(error)}`);
  } finally {
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = failures.length ? 'fail' : 'pass';
  return { status, failures, summary: [...failures.map((line) => `FAIL ${line}`), ...reports.flatMap((report) => report.summary)], reports };
}
