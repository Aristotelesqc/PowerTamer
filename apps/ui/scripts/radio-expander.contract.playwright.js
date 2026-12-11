async (page, {
  geometry, revision, command,
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
} = {}) => {
  // RadioGroup and SettingsExpander layout contract on the Tiers page (#202).
  // Selecting any preset leaves the radio group, each option row, and the position
  // of every radio input where they were; the Custom-limits expander keeps its
  // header and chevron in place when the selected preset changes its summary and
  // when it is expanded and collapsed (its body growing is intended and is not
  // measured; the header's one-stroke height change is a declared exception). Runs in the browser fixture (settings-pages.html) and in the
  // isolated WebView2 mock window (Capture-MockWindow.ps1 -GeometryTest).
  // Compose it first (README "Geometry harness").
  const { adapter } = geometry;
  const nav = page.getByRole('navigation');
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = page.locator('[data-setting="locale"]').getByRole('combobox');
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;
  const reports = [];
  let initialLocale;

  async function go(index, width) {
    await page.setViewportSize({ width: Math.max(width, 960), height });
    await nav.getByRole('button').nth(index).click();
    await heading.waitFor();
    if (width < 960) await page.setViewportSize({ width, height });
  }

  async function setLocale(value) {
    await go(3, 960);
    if (await locale.inputValue() !== value) await locale.selectOption(value);
    await page.waitForFunction((value) => document.documentElement.lang === value, value);
  }

  async function setTextScale(scale) {
    await page.evaluate((scale) => {
      const style = document.documentElement.style;
      if (scale === 1) style.removeProperty('font-size');
      else style.setProperty('font-size', `${scale * 100}%`);
    }, scale);
  }

  try {
    await go(3, 960);
    initialLocale = await locale.inputValue();
    for (const lang of locales) {
      await setLocale(lang);
      for (const width of widths) {
        for (const scale of textScales) {
          await setTextScale(1);
          await go(1, width);
          await setTextScale(scale);
          const id = `${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`;
          const group = main.getByRole('radiogroup');
          const radios = group.getByRole('radio');
          const enabled = await radios.evaluateAll((nodes) => nodes.flatMap((node, index) => (node.disabled ? [] : [index])));
          const checked = await radios.evaluateAll((nodes) => nodes.findIndex((node) => node.checked));
          if (enabled.length < 2) {
            reports.push({ status: 'unavailable', summary: [`UNAVAILABLE radio-group-${id}: fewer than two enabled options`] });
            continue;
          }
          const start = enabled.includes(checked) ? checked : enabled[0];
          const order = [start, ...enabled.filter((index) => index !== start), start];
          const expander = main.locator('.pt-expander').filter({ has: page.locator('.pt-expander-summary') }).last();
          const header = expander.locator('.pt-expander-summary');
          const subjects = { group, expander: header, chevron: expander.locator('.pt-expander-chevron') };
          const invariants = [
            { id: 'group-bounds-stable', kind: 'stable-bounds', subject: 'group' },
            {
              id: 'expander-header-bounds-stable', kind: 'stable-bounds', subject: 'expander',
              // The summary changes with the preset and may wrap differently (#213); declared,
              // not hidden, because reserving it widened the header and wrapped its title.
              exceptions: [{ property: 'height', reason: 'The header summary changes with the preset and may wrap.' },
                { property: 'y', reason: 'Content above the header may change height.' }],
            },
            {
              id: 'expander-chevron-stable', kind: 'stable-bounds', subject: 'chevron',
              exceptions: [{ property: 'y', reason: 'The header may change height when its summary wraps (#213).' }],
            },
          ];
          for (const index of enabled.concat(enabled.includes(0) ? [] : [0])) {
            subjects[`row-${index}`] = radios.nth(index).locator('xpath=ancestor::label[1]');
            subjects[`radio-${index}`] = radios.nth(index);
            invariants.push({ id: `row-${index}-bounds-stable`, kind: 'stable-bounds', subject: `row-${index}` });
            invariants.push({ id: `radio-${index}-bounds-stable`, kind: 'stable-bounds', subject: `radio-${index}` });
          }
          // The group is controlled: a click is confirmed by the core before the radio stays
          // checked, so wait for the checked state instead of using check(), which verifies
          // it immediately and fails intermittently.
          const select = (index) => async () => {
            await radios.nth(index).click();
            await radios.nth(index).and(page.locator(':checked')).waitFor();
          };
          const states = order.map((index, position) => ({
            name: position === 0 ? `preset-${index}` : position === order.length - 1 ? `preset-${index}-again` : `preset-${index}`,
            apply: position === 0 ? undefined : select(index),
          }));
          reports.push(await adapter.run({
            page, scenario: `radio-group-${id}`, component: 'RadioGroup and SettingsExpander on Tiers',
            subjects, states, invariants, revision, command,
          }));

          const toggle = (open) => async () => {
            if ((await header.getAttribute('aria-expanded') === 'true') !== open) await header.click();
            await header.and(page.locator(`[aria-expanded="${open}"]`)).waitFor();
          };
          const wasOpen = await header.getAttribute('aria-expanded') === 'true';
          reports.push(await adapter.run({
            page, scenario: `expander-${id}`, component: 'SettingsExpander on Tiers',
            subjects: { header, chevron: subjects.chevron },
            states: [
              { name: 'collapsed', apply: toggle(false) },
              { name: 'expanded', apply: toggle(true) },
              { name: 'collapsed-again', apply: toggle(false) },
            ],
            invariants: [
              {
                id: 'expander-header-bounds-stable', kind: 'stable-bounds', subject: 'header',
                // Expanded, the header drops its bottom border so it joins the body, whose own
                // border draws the line; the header box is one stroke shorter by design.
                // Visible only when the header is taller than its minimum block size.
                exceptions: [{ property: 'height', reason: 'The expanded header gives its bottom border to the body (settings-expander.css).' }],
                tolerance: 0.5,
              },
              { id: 'expander-chevron-stable', kind: 'stable-bounds', subject: 'chevron' },
            ],
            revision, command,
          }));
          // Leave the page as found; a failure here must surface, not hide a dirty state.
          await toggle(wasOpen)();
          await select(start)();
        }
      }
    }
  } finally {
    await setTextScale(1);
    if (initialLocale !== undefined) await setLocale(initialLocale).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = reports.length && reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
