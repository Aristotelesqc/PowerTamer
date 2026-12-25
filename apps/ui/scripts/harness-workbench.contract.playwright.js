async (page, { geometry, revision, command, artifactDir, site = false } = {}) => {
  // RenderRail workbench contract (#323). The chrome around the inspected render must
  // never move or resize it: opening or closing a panel, changing the tools theme or
  // switching an overlay layer keeps the viewport's size and every measured element of
  // the application where it was, while a window resize changes the fill size one pixel
  // for one. The toolbar fits common desktop widths in both languages; layers are
  // independent and all-off leaves nothing in the inspected document; the tools theme
  // never reaches the preview and the preview theme never reaches the chrome; every
  // toolbar control is reachable with Tab and exposes its name and state; Escape leaves
  // inspect mode from the chrome and from the preview, also after the preview reloads. Each
  // pseudo-language (#483) reaches every view with its direction, and never the chrome.
  // With `artifactDir` (run-contracts.mjs passes its output directory) it also saves
  // screenshots of representative workbench states for review. With `site: true`
  // (run-contracts.mjs --site, #455) it runs on the built browser preview, which must
  // show its permanent "Browser preview" mark; the dev server shows none.
  const { adapter } = geometry;
  const failures = [];
  const passes = [];
  const reports = [];
  const initialViewport = page.viewportSize();
  const control = (name) => page.locator(`[data-rr-control="${name}"]`);
  const preview = page.frameLocator('.rr-viewport iframe');
  const viewport = page.locator('.rr-viewport iframe');
  const toolbar = page.locator('.rr-toolbar');
  const scenarios = page.locator('.rr-panel-start .rr-list button');

  function expect(condition, message) {
    if (condition) passes.push(message);
    else failures.push(message);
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

  // Switches the layers, then waits until the preview's overlay shows exactly them.
  async function layers(grid, bounds, measure) {
    await setPressed('layer-grid', grid);
    await setPressed('layer-bounds', bounds);
    await setPressed('layer-measure', measure);
    await appFrame()?.waitForFunction(([g, b, m]) => {
      const described = window.__ptGeometryOverlay?.describe?.();
      if (!g && !b && !m) return !document.querySelector('[data-pt-geometry-overlay]');
      return !!described && (described.grid !== null) === g && (described.containers > 0) === b && described.measure === m;
    }, [grid, bounds, measure], { timeout: 5000 });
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

  // What the preview renders with, and the iframe element's own scheme.
  async function previewLook() {
    const inside = await appFrame()?.evaluate(() => ({
      prefersDark: matchMedia('(prefers-color-scheme: dark)').matches,
      background: getComputedStyle(document.body).backgroundColor,
      color: getComputedStyle(document.body).color,
    }));
    const frameScheme = await viewport.evaluate((node) => getComputedStyle(node).colorScheme);
    return JSON.stringify({ ...inside, frameScheme });
  }

  const chromeLook = () => toolbar.evaluate((bar) =>
    `${getComputedStyle(bar.closest('.rr-workbench')).colorScheme} ${getComputedStyle(bar).backgroundColor}`);

  async function shot(name) {
    if (!artifactDir) return;
    await page.screenshot({ path: `${artifactDir}/harness-workbench-${name}.png` });
  }

  // Waits until the preview shows the given application scenario and has fired `load`.
  async function waitForApplication(scenario = '') {
    await page.waitForFunction((id) => {
      const frame = document.querySelector('.rr-viewport iframe');
      const href = frame?.contentWindow?.location.href ?? '';
      return href.includes('settings-pages.html') && href.includes(`scenario=${id}`)
        && frame.contentDocument?.documentElement?.dataset.scenarioApplied === id;
    }, scenario);
    await preview.getByRole('main').getByRole('heading', { level: 1 }).waitFor();
  }

  async function altHover(locator) {
    await page.mouse.move(4, 4);
    await page.keyboard.down('Alt');
    await locator.hover();
    await page.keyboard.up('Alt');
  }

  // One run of the chrome states against a fixed set of measured subjects.
  async function exercise(scenario, baselineLook) {
    const main = preview.getByRole('main');
    const subjects = {
      viewport,
      toolbar,
      'chip-grid': control('layer-grid'),
      'chip-bounds': control('layer-bounds'),
      'chip-measure': control('layer-measure'),
      'chip-inspect': control('inspect'),
      'app-nav': preview.getByRole('navigation'),
      'app-main': main,
      'app-heading': main.getByRole('heading', { level: 1 }),
      'app-card': main.locator('[data-ui-component="settings-card"]').first(),
    };
    let darkLook;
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
            darkLook = await previewLook();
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
    expect(report.status === 'pass', `${scenario}: the chrome leaves the inspected render in place (${report.status})`);
    expect(darkTools === 'dark', `${scenario}: tools theme applies to the workbench (${darkTools})`);
    expect(darkLook === baselineLook, `${scenario}: tools theme does not reach the preview (${baselineLook} -> ${darkLook})`);
    const layer = (state) => described[state]?.described;
    expect(layer('grid')?.grid === 4 && layer('grid')?.containers === 0 && layer('grid')?.measure === false,
      `${scenario}: grid layer alone (${JSON.stringify(layer('grid'))})`);
    expect(layer('bounds')?.grid === null && layer('bounds')?.containers > 0 && layer('bounds')?.measure === false,
      `${scenario}: bounds layer alone (${JSON.stringify(layer('bounds'))})`);
    expect(layer('measure')?.grid === null && layer('measure')?.containers === 0 && layer('measure')?.measure === true,
      `${scenario}: measure layer alone (${JSON.stringify(layer('measure'))})`);
    expect(layer('all')?.grid === 4 && layer('all')?.containers > 0 && layer('all')?.measure === true,
      `${scenario}: all layers together (${JSON.stringify(layer('all'))})`);
    expect(described.off?.hosts === 0, `${scenario}: no overlay left in the preview with every layer off`);
  }

  try {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.locator('.rr-workbench').waitFor();
    const hostMark = page.locator('[data-rr-host="browser-preview"]');
    expect(await hostMark.count() === (site ? 1 : 0),
      site ? 'the browser preview shows its permanent host mark' : 'the dev server shows no browser-preview mark');
    if (site) {
      expect((await hostMark.getAttribute('title'))?.length > 0, 'the browser-preview mark explains itself');
    }
    await shot('overview');

    // The toolbar fits common desktop widths in both languages without scrolling.
    for (const language of ['en', 'fr']) {
      await control('tools-language').selectOption(language);
      for (const width of [1366, 1600, 1920]) {
        await page.setViewportSize({ width, height: 900 });
        const overflow = await toolbar.evaluate((bar) =>
          Math.max(0, ...[bar, ...bar.children].map((node) => node.scrollWidth - node.clientWidth)));
        expect(overflow <= 0, `toolbar fits ${width} px in ${language} (overflow ${overflow} px)`);
      }
    }
    await control('tools-language').selectOption('en');
    await page.setViewportSize({ width: 1600, height: 1000 });
    await control('mode-app').click();
    const firstScenario = (await scenarios.first().textContent()).trim();
    await waitForApplication(firstScenario);

    // Every toolbar control is reachable with Tab and exposes a name and its state.
    const stops = await adapter.tabSequence(page, { start: control('panel-start'), scope: toolbar });
    const focusable = await toolbar.locator('button, select, input').count();
    expect(stops.length === focusable, `Tab reaches ${stops.length} of ${focusable} toolbar controls`);
    const expected = [
      ['button', { name: 'navigation panel', expanded: true }],
      ['button', { name: 'tools panel', expanded: true }],
      ['button', { name: 'Application', pressed: true }],
      ...['Language', 'Theme', 'Width', 'Height', 'Text size', 'Tools language', 'Tools theme'].map((name) => ['combobox', { name: new RegExp(`^${name}`) }]),
      ...['Grid', 'Bounds', 'Measure', 'Inspect element'].map((name) => ['button', { name, pressed: false }]),
    ];
    for (const [role, options] of expected) {
      expect(await toolbar.getByRole(role, options).count() === 1, `toolbar exposes ${role} ${options.name} ${JSON.stringify(options)}`);
    }

    // A fixed width and the fill height, then the fill size in both directions.
    await control('width').selectOption('960');
    await control('height').selectOption('0');
    const baselineLook = await previewLook();
    await exercise('workbench-fixed-width', baselineLook);
    await control('width').selectOption('0');
    const spill = await page.locator('.rr-stage').evaluate((stage) => ({
      inline: stage.scrollWidth - stage.clientWidth, block: stage.scrollHeight - stage.clientHeight }));
    expect(spill.inline <= 0 && spill.block <= 0, `fill viewport fits the stage with both panels open (${JSON.stringify(spill)})`);
    await exercise('workbench-fill', baselineLook);
    // A window resize is a deliberate change: the fill size follows it, one pixel for one.
    const before = await viewport.boundingBox();
    await page.setViewportSize({ width: 1400, height: 900 });
    await page.waitForFunction((width) => Math.abs(
      document.querySelector('.rr-viewport iframe').getBoundingClientRect().width - width) >= 199, before.width);
    const after = await viewport.boundingBox();
    expect(Math.round(before.width - after.width) === 200 && Math.round(before.height - after.height) === 100,
      `fill size follows the window (${before.width}x${before.height} -> ${after.width}x${after.height})`);
    await page.setViewportSize({ width: 1600, height: 1000 });
    await control('width').selectOption('960');

    // The measure layer alone decides whether Alt-hover selects an element.
    const heading = preview.getByRole('main').getByRole('heading', { level: 1 });
    await layers(true, false, false);
    await altHover(heading);
    expect((await overlayState())?.described?.selected === null, 'Alt-hover measures nothing with the measure layer off');
    await layers(true, false, true);
    await altHover(heading);
    expect((await overlayState())?.described?.selected != null, 'Alt-hover measures with the measure layer on');
    await layers(false, false, false);

    // Escape leaves inspect mode, with focus in the chrome and in the preview, and
    // inspection keeps working after the preview loads another scenario.
    await control('inspect').click();
    expect(await control('inspect').getAttribute('aria-pressed') === 'true', 'inspect turns on');
    await page.keyboard.press('Escape');
    expect(await control('inspect').getAttribute('aria-pressed') === 'false', 'Escape in the chrome leaves inspect mode');
    await control('inspect').click();
    const secondScenario = (await scenarios.nth(1).textContent()).trim();
    await scenarios.nth(1).click();
    await waitForApplication(secondScenario);
    await page.waitForFunction(() => getComputedStyle(
      document.querySelector('.rr-viewport iframe').contentDocument.documentElement).cursor === 'crosshair');
    await preview.getByRole('main').getByRole('heading', { level: 1 }).click();
    expect(await page.locator('.rr-panel-end .rr-code').count() === 1, 'inspecting after a scenario change shows a diagnostic');
    await shot('inspecting');
    await page.keyboard.press('Escape');
    expect(await control('inspect').getAttribute('aria-pressed') === 'false', 'Escape in the preview leaves inspect mode');
    await scenarios.first().click();
    await waitForApplication(firstScenario);

    // Representative states for review, and the preview theme never reaches the chrome.
    await layers(true, true, true);
    await shot('application-all-layers');
    await setOpen('panel-start', false);
    await setOpen('panel-end', false);
    await control('tools-theme').selectOption('dark');
    await shot('application-panels-hidden-dark-tools');
    await reset();
    const chromeBefore = await chromeLook();
    await control('preview-theme').selectOption('dark');
    expect(await chromeLook() === chromeBefore, 'the preview theme does not change the chrome');
    await shot('application-dark-preview');
    await control('preview-theme').selectOption('system');
    await control('language').selectOption('fr');
    await control('tools-language').selectOption('fr');
    await control('mode-lab').click();
    // The lab opens on the state matrix (#456): review it in French, then the controls.
    await preview.locator('table[data-lab-matrix]').waitFor();
    await shot('lab-french');
    await control('lab-view-interactive').click();
    await page.locator('.rr-controls li').first().waitFor();
    await shot('lab-french-interactive');
    await page.setViewportSize({ width: 1366, height: 768 });
    await shot('lab-french-1366');

    await page.setViewportSize({ width: 1600, height: 1000 });
    await control('tools-language').selectOption('en');
    const chromeText = () => toolbar.evaluate((node) => `${node.closest('[lang]').lang} ${getComputedStyle(node).direction} ${node.innerText}`);
    for (const [mode, file] of [['lab', 'lab.html'], ['preview', 'primitives.html'], ['app', 'settings-pages.html']]) {
      await control(`mode-${mode}`).click();
      if (mode === 'lab') await control('lab-view-matrix').click();
      await control('language').selectOption('en');
      const chrome = await chromeText();
      for (const [language, direction, letters] of [['en-XA', 'ltr', '\\[\\p{L}'], ['ar-XB', 'rtl', '\\u202e'], ['ja-XC', 'ltr', '\\p{Script=Han}']]) {
        await control('language').selectOption(language);
        // The text of the view itself, once its own document shows it.
        const shown = await page.waitForFunction(([file, language, letters]) => {
          const inside = document.querySelector('.rr-viewport iframe')?.contentDocument;
          const url = inside?.location.href ?? '';
          const text = inside?.querySelector('main')?.innerText ?? '';
          return url.includes(file) && url.includes(language) && new RegExp(letters, 'u').test(text)
            && `${inside.documentElement.lang} ${inside.documentElement.dir}`;
        }, [file, language, letters], { timeout: 10000 }).then((handle) => handle.jsonValue(), () => 'no text of the pseudo-language');
        expect(shown === `${language} ${direction}`, `${mode} view shows ${language} from ${direction} (${shown})`);
        await shot(`${mode}-${language.toLowerCase()}`);
      }
      expect(await chromeText() === chrome, `${mode} view: a pseudo-language does not reach the chrome`);
    }
  } catch (error) {
    failures.push(`workbench contract stopped: ${error?.message ?? String(error)}`);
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
