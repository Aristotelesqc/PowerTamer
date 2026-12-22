async (page, { geometry, revision, command, artifactDir } = {}) => {
  // RenderRail component showcase contract (#456). In the lab, every entry opens on its
  // state matrix when it has one (its states side by side, in light and dark): every cell
  // is drawn, no cell overlaps another, no component overflows its cell or the lab page,
  // and the dark column really renders in the dark theme. An entry without a matrix (a
  // modal dialog) disables the matrix switch and shows the interactive view. The guide
  // names the catalogued components the entry shows. Picking an entry from the list
  // always opens its matrix, even after the interactive view was chosen. Switching
  // between the matrix and the interactive view never moves or resizes the inspected
  // viewport or the toolbar. With
  // `artifactDir` it saves screenshots of representative matrices for review.
  const { adapter } = geometry;
  const failures = [];
  const passes = [];
  const reports = [];
  const initialViewport = page.viewportSize();
  const control = (name) => page.locator(`[data-rr-control="${name}"]`);
  const preview = page.frameLocator('.rr-viewport iframe');
  const viewport = page.locator('.rr-viewport iframe');
  const entries = page.locator('.rr-panel-start .rr-list button');

  function expect(condition, message) {
    if (condition) passes.push(message);
    else failures.push(message);
  }

  async function shot(name) {
    if (!artifactDir) return;
    await page.screenshot({ path: `${artifactDir}/harness-showcase-${name}.png` });
  }

  // The lab document's own measurements of the matrix it shows.
  function measureMatrix() {
    const cells = [...document.querySelectorAll('td.lab-cell')];
    const boxes = cells.map((cell) => cell.getBoundingClientRect());
    let overlaps = 0;
    for (let a = 0; a < boxes.length; a += 1) {
      for (let b = a + 1; b < boxes.length; b += 1) {
        const [p, q] = [boxes[a], boxes[b]];
        if (Math.min(p.right, q.right) - Math.max(p.left, q.left) > 0.5 && Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) > 0.5) overlaps += 1;
      }
    }
    const overflowing = cells.filter((cell) => cell.scrollWidth > cell.clientWidth + 1)
      .map((cell) => `${cell.closest('tr')?.dataset.labState}/${cell.dataset.labScheme}`);
    const pair = (scheme) => getComputedStyle(document.querySelector(`td.lab-cell[data-lab-scheme="${scheme}"]`)).backgroundColor;
    // The component's own ink, not only the cell's background, follows the cell's scheme.
    const ink = (scheme) => {
      const first = document.querySelector(`td.lab-cell[data-lab-scheme="${scheme}"]`)?.firstElementChild;
      return first ? getComputedStyle(first).color : '';
    };
    return {
      rows: document.querySelectorAll('tr[data-lab-state]').length,
      cells: cells.length,
      empty: cells.filter((cell) => !cell.firstElementChild).length,
      overlaps,
      overflowing,
      pageOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      themed: cells.length > 0 && pair('light') !== pair('dark') && ink('light') !== ink('dark'),
    };
  }

  try {
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.locator('.rr-workbench').waitFor();
    await control('mode-lab').click();
    await page.waitForFunction(() => document.querySelector('.rr-viewport iframe')?.contentWindow?.location.href.includes('lab.html'));
    const count = await entries.count();
    expect(count >= 18, `the lab lists every showcase entry (${count})`);

    for (let index = 0; index < count; index += 1) {
      const button = entries.nth(index);
      const id = (await button.textContent()).trim();
      await button.click();
      await page.locator(`[data-rr-guide="${id}"]`).waitFor();
      const guided = await page.locator(`[data-rr-guide="${id}"] [data-rr-guide-entry]`).count();
      expect(guided >= 1, `${id}: the guide names the components it shows (${guided})`);
      const raw = await page.locator(`[data-rr-guide="${id}"] dd`).evaluateAll((items) => items.filter((item) => item.textContent.trim().startsWith('preview-')).length);
      expect(raw === 0, `${id}: every guide text is resolved (${raw} bare keys)`);
      const matrixButton = control('lab-view-matrix');
      if (await matrixButton.isDisabled()) {
        expect(await control('lab-view-interactive').getAttribute('aria-pressed') === 'true', `${id}: without a matrix, the interactive view is shown`);
        // CalibrationDialog follows Dialog, whose modal may still be open: tell them apart.
        await preview.locator(id === 'CalibrationDialog'
          ? 'main[data-lab-view="interactive"] dialog[open] [data-ui-component="calibration-dialog"]'
          : 'main[data-lab-view="interactive"] dialog[open]:not(:has([data-ui-component="calibration-dialog"]))').waitFor();
        continue;
      }
      expect(await matrixButton.getAttribute('aria-pressed') === 'true', `${id}: the matrix is the default view`);
      await preview.locator(`table[data-lab-matrix="${id}"]`).waitFor();
      const frame = page.frames().find((candidate) => candidate.url().includes('lab.html'));
      const measured = await frame.evaluate(measureMatrix);
      expect(measured.rows > 0 && measured.cells === measured.rows * 2 && measured.empty === 0,
        `${id}: every state is drawn in light and dark (${measured.rows} states, ${measured.cells} cells, ${measured.empty} empty)`);
      expect(measured.overlaps === 0, `${id}: no matrix cell overlaps another (${measured.overlaps})`);
      expect(measured.overflowing.length === 0, `${id}: no component overflows its cell (${measured.overflowing.join(', ') || 'none'})`);
      expect(measured.pageOverflow <= 0, `${id}: the matrix fits the lab page (overflow ${measured.pageOverflow} px)`);
      expect(measured.themed, `${id}: the dark column renders in the dark theme`);
      if (['Button', 'SettingsCard', 'InfoBar', 'MonitorLayout'].includes(id)) await shot(`matrix-${id}`);
    }

    // Switching views leaves the inspected viewport and the toolbar in place.
    await entries.filter({ hasText: /^SettingsCard$/ }).click();
    await preview.locator('table[data-lab-matrix="SettingsCard"]').waitFor();
    const report = await adapter.run({
      page,
      scenario: 'showcase-view-switch',
      component: 'renderrail showcase',
      subjects: { viewport, toolbar: page.locator('.rr-toolbar') },
      states: [
        { name: 'matrix' },
        { name: 'interactive', apply: async () => { await control('lab-view-interactive').click(); await preview.locator('main[data-lab-view="interactive"]').waitFor(); } },
        { name: 'matrix-again', apply: async () => { await control('lab-view-matrix').click(); await preview.locator('table[data-lab-matrix="SettingsCard"]').waitFor(); } },
      ],
      invariants: ['viewport', 'toolbar'].map((subject) => ({ id: `${subject}-unmoved`, kind: 'stable-bounds', subject })),
      revision,
      command,
    });
    reports.push(report);
    expect(report.status === 'pass', `switching between the matrix and the interactive view moves nothing (${report.status})`);
    await control('lab-view-interactive').click();
    await shot('interactive-SettingsCard');
    // Picking another entry from the list goes back to its matrix.
    await entries.filter({ hasText: /^Button$/ }).click();
    await preview.locator('table[data-lab-matrix="Button"]').waitFor();
    expect(await control('lab-view-matrix').getAttribute('aria-pressed') === 'true', 'picking an entry from the list opens its matrix');
  } catch (error) {
    failures.push(`showcase contract stopped: ${error?.message ?? String(error)}`);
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
