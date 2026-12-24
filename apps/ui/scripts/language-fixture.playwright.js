async (page, { geometry } = {}) => {
  // Self-test of the language checks (#483) on scripts/fixtures/languages.html, a page with no
  // host: the sound region passes in every pseudo-language and turns from right to left, and
  // each broken region fails on the defect it is named after.
  const { languages: { PSEUDO_LANGUAGES }, languageChecks } = geometry;
  const url = new URL(page.url());
  const failures = [];
  const region = (name) => `[data-region="${name}"]`;

  function expect(what, defects, pattern) {
    const right = pattern ? defects.some((defect) => pattern.test(defect)) : !defects.length;
    if (!right) failures.push(`${what}: expected ${pattern ?? 'no defect'}, received ${JSON.stringify(defects)}`);
  }

  async function open(tag) {
    url.searchParams.set('lang', tag);
    await page.goto(url.href);
    await page.locator('html[data-ready]').waitFor();
  }

  for (const { tag, untranslated } of PSEUDO_LANGUAGES) {
    await open(tag);
    const defects = (name) => languageChecks.textDefects(page, { selector: region(name), untranslated, data: ['DELL U2720Q'] });
    expect(`${tag} sound`, await defects('sound'));
    expect(`${tag} undeclared data`, await languageChecks.textDefects(page, { selector: region('sound'), untranslated }), /not translated.*DELL/);
    expect(`${tag} hard-coded`, await defects('hard-coded'), /not translated.*Restart now/);
    expect(`${tag} inline`, await defects('inline'));
    expect(`${tag} hard-coded inline`, await defects('hard-coded-inline'), /^not translated in p: now$/);
    expect(`${tag} hard-coded name`, await defects('hard-coded-name'), /not translated in button aria-label: Close/);
    if (tag !== 'en-XA') continue;
    expect(`${tag} cut`, await defects('cut'), /^cut by p\.one-line/);
    expect(`${tag} squeezed`, await defects('squeezed'), /^cut by p\.squeezed/);
    expect(`${tag} spilled`, await defects('spilled'), /^cut by span\.button/);
    expect(`${tag} scrolled`, await defects('scrolled'));
    expect(`${tag} scrolled cut`, await defects('scrolled-cut'), /^cut by p\.one-line/);
    expect(`${tag} crossed`, await defects('crossed'), /^crossed/);
    expect(`${tag} stacked symbols`, await defects('stacked-symbols'));
    expect(`${tag} crossed symbols`, await defects('crossed-symbols'), /^crossed/);
    expect(`${tag} glued`, await defects('glued'), /not translated/);
    expect(`${tag} glued elements`, await defects('glued-elements'), /not translated in p/);
    expect(`${tag} title and message`, await defects('title-and-message'), /not translated in p/);
    expect(`${tag} separate title`, await languageChecks.textDefects(page, { selector: region('title-and-message'), untranslated, separate: 'strong' }));
  }

  await open('he');
  if (await page.evaluate(() => document.documentElement.dir) !== 'rtl') failures.push('he: the direction of a declared language does not come from its script');
  await open('en');
  const mirroring = (name) => languageChecks.mirroringDefects(page, { selector: region(name), physical: '[data-physical]' });
  expect('mirroring sound', await mirroring('sound'));
  expect('mirroring unmirrored', await mirroring('unmirrored'), /^does not turn: 0 p\.indented/);
  expect('mirroring left-aligned', await mirroring('left-aligned'), /^does not turn: 1 text of p, line 1/);
  expect('mirroring left-aligned inline', await mirroring('left-aligned-inline'), /^does not turn: 1 text of p, line 1/);
  expect('mirroring beside a tall box', await mirroring('beside-a-box'), /^does not turn: \d+ text of div, line 1/);
  expect('mirroring last line', await mirroring('last-line'), /^does not turn: \d+ text of p, line [2-9]/);
  if (await page.evaluate(() => document.documentElement.dir) !== 'ltr') failures.push('mirroring leaves the page in another direction');
  expect('mirroring curve', await mirroring('curve'));
  expect('mirroring turning curve', await mirroring('turning-curve'), /^moves: 0 rect/);
  expect('mirroring drawing', await mirroring('drawing'));
  expect('mirroring turning drawing', await mirroring('turning-drawing'), /^moves: 1 i/);

  const status = failures.length ? 'fail' : 'pass';
  return { status, failures, summary: failures.length ? failures.map((line) => `FAIL ${line}`) : ['PASS the language checks find each defect of the fixture'], reports: [] };
}
