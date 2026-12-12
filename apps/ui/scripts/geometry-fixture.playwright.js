async (page, { geometry, revision, command } = {}) => {
  // Self-test of the geometry harness (#205) on scripts/fixtures/geometry.html.
  // Compose it first (see README "Geometry harness"); it needs the injected
  // `geometry` option. The stable fixtures must pass, the deliberately broken ones
  // must fail on the expected invariant, and a missing subject must be unavailable.
  const { adapter } = geometry;
  const origin = new URL(page.url()).origin;
  const fixture = page.url().split('?')[0];
  const reports = [];
  const failures = [];

  function expect(report, status, invariant) {
    if (!reports.includes(report)) reports.push(report);
    const result = invariant ? report.results.find((entry) => entry.invariant === invariant) : report;
    if (result?.status !== status) {
      failures.push(`${report.scenario}${invariant ? ` ${invariant}` : ''}: expected ${status}, received ${result?.status}`);
    }
  }

  async function toggle(id, variant) {
    const row = page.getByTestId(`row-${variant}`);
    const set = (state) => () => page.evaluate(([variant, state]) => window.setToggle(variant, state), [variant, state]);
    return adapter.run({
      page,
      scenario: `fixture-toggle-${variant}-${id}`,
      component: 'fixture toggle row',
      subjects: { row, switch: row.getByRole('switch'), knob: row.locator('.knob') },
      states: [
        { name: 'off', apply: set('off') },
        { name: 'busy', apply: set('busy') },
        { name: 'on', apply: set('on') },
        { name: 'off-again', apply: set('off') },
      ],
      invariants: [
        { id: 'switch-bounds-stable', kind: 'stable-bounds', subject: 'switch' },
        { id: 'switch-inset-stable', kind: 'stable-inset', container: 'row', subject: 'switch' },
        { id: 'switch-inside-row', kind: 'contained', container: 'row', subject: 'switch' },
        {
          id: 'knob-travel', kind: 'stable-bounds', subject: 'knob', properties: ['x', 'y'],
          exceptions: [{ property: 'x', reason: 'The knob travels to the On side by design.' }],
        },
      ],
      revision,
      command,
    });
  }

  async function card(id, variant) {
    const box = page.getByTestId(`card-${variant}`);
    const select = box.getByRole('combobox');
    return adapter.run({
      page,
      scenario: `fixture-card-${variant}-${id}`,
      component: 'fixture card with select',
      subjects: { card: box, select },
      states: [
        { name: 'short', apply: () => select.selectOption('short') },
        { name: 'long', apply: () => select.selectOption('long') },
      ],
      invariants: [
        { id: 'select-inset-stable', kind: 'stable-inset', container: 'card', subject: 'select' },
        { id: 'card-no-overflow', kind: 'no-overflow', subject: 'card', axis: 'inline' },
      ],
      revision,
      command,
    });
  }

  // The knob's 300 ms transition must have finished when "on" is measured: its
  // observed travel is the full 1.25 rem, which proves the settled-state wait.
  function expectSettledKnob(report, textScale) {
    const travel = report.results.find((entry) => entry.invariant === 'knob-travel')
      ?.observations.find((entry) => entry.state === 'on' && entry.property === 'x');
    const expected = 1.25 * 16 * textScale;
    if (travel?.status !== 'excepted' || Math.abs(travel.delta - expected) > 0.5) {
      failures.push(`${report.scenario} knob-travel: expected a settled ${expected} px travel, received ${travel?.delta}`);
    }
  }

  const variants = [
    ...['en', 'fr'].flatMap((lang) => [960, 600].map((width) => ({ lang, width, text: 1 }))),
    { lang: 'fr', width: 600, text: 2 },
  ];
  for (const { lang, width, text } of variants) {
    const id = `${lang}-${width}${text === 1 ? '' : `-text-${text * 100}`}`;
    await page.setViewportSize({ width, height: 800 });
    await page.goto(`${fixture}?lang=${lang}`);
    await page.getByTestId('row-stable').waitFor();
    if (text !== 1) await page.evaluate((text) => { document.documentElement.style.fontSize = `${text * 100}%`; }, text);
    const stable = await toggle(id, 'stable');
    expect(stable, 'pass');
    expectSettledKnob(stable, text);
    const broken = await toggle(id, 'broken');
    expect(broken, 'fail', 'switch-bounds-stable');
    expect(broken, 'fail', 'switch-inset-stable');
    expect(broken, 'pass', 'switch-inside-row');
    expect(await card(id, 'stable'), 'pass');
    expect(await card(id, 'broken'), 'fail', 'select-inset-stable');
  }

  // Invariant catalogue: group measurement with aligned, no-overlap, on-grid and min-size.
  await page.setViewportSize({ width: 960, height: 800 });
  await page.goto(fixture);
  await page.getByTestId('column-stable').waitFor();
  for (const variant of ['stable', 'broken']) {
    const column = page.getByTestId(`column-${variant}`);
    const report = await adapter.run({
      page,
      scenario: `fixture-column-${variant}`,
      component: 'fixture chip column',
      subjects: { column, first: column.locator('.chip').first(), chips: adapter.all(column.locator('.chip')) },
      states: [{ name: 'default' }],
      invariants: [
        { id: 'chips-right-aligned', kind: 'aligned', group: 'chips', edge: 'right' },
        { id: 'chips-apart', kind: 'no-overlap', group: 'chips' },
        { id: 'first-chip-on-grid', kind: 'on-grid', container: 'column', subject: 'first', grid: 4 },
        { id: 'chips-min-height', kind: 'min-size', group: 'chips', height: 32 },
      ],
      revision,
      command,
    });
    if (variant === 'stable') expect(report, 'pass');
    else for (const id of ['chips-right-aligned', 'chips-apart', 'first-chip-on-grid', 'chips-min-height']) expect(report, 'fail', id);
  }

  // Focus order: DOM order is the Tab order, so a CSS `order` that reshuffles a column
  // visually puts the Tab sequence out of reading order.
  for (const variant of ['stable', 'broken']) {
    const tabs = page.getByTestId(`tabs-${variant}`);
    const report = await adapter.run({
      page,
      scenario: `fixture-tabs-${variant}`,
      component: 'fixture button column',
      subjects: { tabs },
      sequences: { tab: () => adapter.tabSequence(page, { start: page.getByTestId('tabs-' + variant).locator('button').first(), scope: tabs }) },
      states: [{ name: 'default' }],
      invariants: [{ id: 'tab-order-follows-reading-order', kind: 'focus-order', sequence: 'tab' }],
      revision,
      command,
    });
    expect(report, variant === 'stable' ? 'pass' : 'fail');
  }

  const overflow = await adapter.run({
    page,
    scenario: 'fixture-overflow',
    component: 'fixture card with wide content',
    subjects: { card: page.getByTestId('card-overflow') },
    states: [{ name: 'default' }],
    invariants: [{ id: 'card-no-overflow', kind: 'no-overflow', subject: 'card', axis: 'inline' }],
    revision,
    command,
  });
  expect(overflow, 'fail');

  const missing = await adapter.run({
    page,
    scenario: 'fixture-missing-subject',
    component: 'fixture toggle row',
    subjects: { row: page.getByTestId('row-stable'), switch: page.getByTestId('no-such-switch') },
    states: [{ name: 'off' }, { name: 'on', apply: () => page.evaluate(() => window.setToggle('stable', 'on')) }],
    invariants: [{ id: 'switch-bounds-stable', kind: 'stable-bounds', subject: 'switch' }],
    revision,
    command,
  });
  expect(missing, 'unavailable');

  const outcome = {
    origin,
    selfTest: failures.length ? 'fail' : 'pass',
    failures,
    reports,
    summary: reports.flatMap((report) => report.summary),
  };
  if (failures.length) {
    throw new Error(`Geometry harness self-test failed:\n${failures.join('\n')}\n${JSON.stringify(outcome, null, 2)}`);
  }
  return outcome;
}
