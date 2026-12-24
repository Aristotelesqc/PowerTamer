async (page, { geometry, artifactDir, known = [] } = {}) => {
  // Every catalogued component in the languages nobody has translated yet (#483), text at
  // 200 %: in each pseudo-language no text is cut, crossed by another or left in English, and
  // in English the layout from right to left is the reflection of the layout from left to
  // right. A drawing of physical space, the monitors or a plotted curve, keeps its sides.
  //
  // `known` lists the defects that have their issue: { component, check, pattern, issue },
  // where the check is a language tag or `mirroring` and the pattern fits every defect of it.
  // They are reported and do not fail. An entry whose defect is gone fails, and so does one that
  // names no component or check, or repeats another: the list only shrinks. With `artifactDir` it saves screenshots.
  const { languages: { PSEUDO_LANGUAGES }, languageChecks } = geometry;
  const PHYSICAL = '[data-ui-slot="diagram"], [data-ui-slot="screen"], [data-ui-component="curve-preview"] svg';
  // The title of a notice stands beside its message on the same line: two messages, no sentence.
  const SEPARATE = '.pt-infobar-title';
  const url = new URL(page.url());
  const passes = [];
  const failing = new Map(); // component -> its lines, so that a report names every component
  const accepted = [];
  const judged = new Set();
  const pair = ({ component, check }) => `${component} ${check}`;

  async function open(tag) {
    url.searchParams.set('lang', tag);
    await page.goto(url.href);
    await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  }

  // Shows one lab entry and gives the regions to check: a cell per state, or the open dialog.
  async function show(tag, { id, matrix, props }) {
    if (!matrix) await open(tag); // a modal dialog stays open over the next one
    // The page is its own parent here, so it accepts the message as the workbench's.
    await page.evaluate((data) => window.postMessage(data, location.origin),
      { type: 'pt-lab', component: id, props, view: matrix ? 'matrix' : 'interactive' });
    await page.locator(matrix ? `table[data-lab-matrix="${id}"]` : 'dialog[open]').waitFor();
    return matrix ? 'td.lab-cell[data-lab-scheme="light"]' : 'dialog[open]';
  }

  const fail = (component, line) => failing.set(component, [...(failing.get(component) ?? []), line]);

  async function judge(component, check, measure) {
    judged.add(pair({ component, check }));
    let defects;
    try {
      defects = await measure();
    } catch (error) {
      fail(component, `${check}: not measured, ${error?.message ?? error}`);
      return;
    }
    const entry = known.find((item) => pair(item) === pair({ component, check }));
    const issue = entry?.issue;
    if (!defects.length) {
      if (issue) fail(component, `${check}: ${issue} is fixed here, remove it from the known defects`);
      else passes.push(`${component} ${check}`);
      return;
    }
    const distinct = [...new Set(defects)];
    const line = `${check}: ${distinct.slice(0, 6).join('; ')}${distinct.length > 6 ? `; and ${distinct.length - 6} more` : ''}`;
    if (issue && distinct.every((defect) => new RegExp(entry.pattern).test(defect))) accepted.push(`${component} ${line} (known, ${issue})`);
    else fail(component, line);
  }

  await page.setViewportSize({ width: 1760, height: 1000 });
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
  const entries = await page.evaluate(async () => (await import('/harness/lab-components.ts')).LAB_COMPONENTS
    .map(({ id, states, controls }) => ({
      id, matrix: states.length > 0, props: Object.fromEntries(controls.map(({ name, value }) => [name, value])),
    })));

  for (const { tag, untranslated } of PSEUDO_LANGUAGES) {
    await open(tag);
    for (const entry of entries) {
      await judge(entry.id, tag, async () => languageChecks.textDefects(page, { selector: await show(tag, entry), untranslated, separate: SEPARATE }));
      if (artifactDir) await page.screenshot({ path: `${artifactDir}/component-languages-${entry.id}-${tag}.png`, fullPage: true });
    }
  }
  await open('en');
  for (const entry of entries) {
    await judge(entry.id, 'mirroring', async () => languageChecks.mirroringDefects(page, { selector: await show('en', entry), physical: PHYSICAL }));
  }

  known.forEach((entry, index) => {
    if (!judged.has(pair(entry))) fail(entry.component, `${entry.check}: a known defect of ${entry.issue}, but nothing has this name`);
    if (known.findIndex((other) => pair(other) === pair(entry)) !== index) fail(entry.component, `${entry.check}: known twice`);
  });

  const failures = [...failing].map(([component, lines]) => `${component} ${lines.join(' | ')}`);
  const status = failures.length ? 'fail' : 'pass';
  return {
    status, failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...accepted.map((line) => `KNOWN ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
