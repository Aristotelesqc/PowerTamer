async (page, { geometry, revision, command, captures } = {}) => {
  const { adapter } = geometry;
  const main = page.getByRole('main');
  const nav = page.getByRole('navigation').first();
  const reports = [];
  const screenshots = [];
  const language = main.locator('[data-setting="locale"]').getByRole('combobox');
  const selector = main.getByRole('combobox', { name: /^(Machine scenario|Scénario de la machine)$/ });
  let locale = 'en';

  async function visit(route, width = 960, scale = 100) {
    await page.evaluate(() => { document.documentElement.style.fontSize = ''; });
    await page.setViewportSize({ width: 960, height: 850 });
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
    await page.setViewportSize({ width, height: 850 });
    await page.evaluate((scale) => { document.documentElement.style.fontSize = scale === 200 ? '200%' : ''; }, scale);
  }

  async function choose(id) {
    await selector.selectOption(id);
    await page.waitForFunction((id) => [...document.querySelectorAll('main select')]
      .some((item) => item.value === id && !item.disabled), id);
  }

  async function measureLayout(scenario) {
    reports.push(await adapter.run({
      page, scenario, component: 'Monitor layout', revision, command,
      subjects: { root: page.locator('html'), screens: adapter.all(main.locator('[data-ui-slot="tile"] [data-ui-slot="screen"]')) },
      states: [{ name: 'visible' }],
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'screens-do-not-overlap', kind: 'no-overlap', group: 'screens' },
      ],
    }));
  }

  // The width of the portrait monitor relative to the landscape one: real size and Windows pixels differ.
  async function proportion() {
    const widths = await Promise.all(['Example 24', 'Example 27'].map(async (name) =>
      (await layout.locator('label', { hasText: name }).boundingBox()).width));
    return widths[0] / widths[1];
  }

  // The canvas keeps its height whatever the drawing: the commands and everything below stay put.
  async function canvasEdges() {
    return main.evaluate((element) => {
      const box = (selector) => element.querySelector(selector).getBoundingClientRect();
      return { stage: box('[data-ui-slot="stage"]').height, commands: box('[data-ui-slot="commands"]').top, header: box('.monitor-header').top };
    });
  }

  function expectSameEdges(before, after, moment) {
    for (const key of Object.keys(before)) {
      if (Math.abs(before[key] - after[key]) > 0.5) {
        throw new Error(`The ${key} moved ${moment}: ${before[key]} then ${after[key]}`);
      }
    }
  }

  // A monitor's name may wrap between words, never inside one: a line per word at most.
  async function expectWholeWords(moment) {
    const split = await main.locator('[data-ui-slot="diagram"] [data-ui-slot="panel"]').evaluateAll((panels) => panels.filter((panel) => {
      const range = document.createRange();
      range.selectNodeContents(panel);
      const lines = new Set([...range.getClientRects()].map(({ top }) => Math.round(top))).size;
      return lines > panel.textContent.trim().split(/\s+/).length;
    }).map((panel) => panel.textContent.trim()));
    if (split.length) throw new Error(`Monitor names split inside a word ${moment}: ${split.join(', ')}`);
  }

  // RadioButtonsTopHeaderMargin: 8 px between the group's header and its first option.
  async function expectLegendSpacing() {
    const gap = await main.locator('[data-ui-component="disclosure-panel"] .pt-radio-group').evaluate((group) =>
      group.querySelector('.pt-radio-row').getBoundingClientRect().top -
      group.querySelector('.pt-radio-legend').getBoundingClientRect().bottom);
    if (gap < 7.5) throw new Error(`The first option is glued to the legend: ${gap}px`);
  }

  async function expectWidth(width) {
    const box = await main.boundingBox();
    if (box.width !== width) throw new Error(`Main width changed from ${width} to ${box.width}`);
    if (await page.evaluate(() => getComputedStyle(document.documentElement).scrollbarGutter !== 'stable')) {
      throw new Error('The document must reserve its scrollbar across settings routes');
    }
  }

  // The Monitors page has no cards: its blocks are the layout, the chosen monitor's header and its details.
  async function measure(scenario, theme, blocks = main.locator('[data-ui-component="settings-card"]')) {
    reports.push(await adapter.run({
      page, scenario, component: 'Exploratory profiles and the Monitors page', revision, command,
      subjects: { root: page.locator('html'), main, cards: adapter.all(blocks) },
      states: [{ name: 'visible' }],
      invariants: [
        { id: 'no-window-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
        { id: 'no-page-overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' },
        { id: 'cards-do-not-overlap', kind: 'no-overlap', group: 'cards' },
      ],
    }));
    if (!captures) return;
    await page.evaluate((theme) => {
      document.documentElement.style.backgroundColor = theme === 'dark' ? '#202020' : '#F3F3F3';
      window.scrollTo(0, 0);
    }, theme);
    try {
      await page.screenshot({ path: captures + '/' + scenario + '.png', fullPage: true, scale: 'css', animations: 'disabled' });
      screenshots.push(scenario + '.png');
    } finally {
      await page.evaluate(() => { document.documentElement.style.backgroundColor = ''; });
    }
  }

  locale = (await page.locator('html').getAttribute('lang')) === 'fr' ? 'fr' : 'en';
  await visit('general');
  if (await language.inputValue() !== 'en') await language.selectOption('en');
  await page.waitForFunction(() => document.documentElement.lang === 'en');
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });

  await visit('profiles');
  const installed = main.getByRole('region', { name: 'Profile in this scenario' });
  const profile = main.getByRole('combobox', { name: 'Profile to preview' });
  await choose('hybrid');
  await installed.getByText('Balanced', { exact: true }).waitFor();
  await profile.selectOption('quiet');
  await main.getByText('Preview has omissions', { exact: true }).waitFor();
  await main.getByText(/Skipped.*This revision is not confirmed active/).waitFor();
  await installed.getByText('Balanced', { exact: true }).waitFor();
  await measure('profiles-optional-en-light', 'light');

  await choose('sensor-gaps');
  await main.getByText(/Skipped.*Cooling control requires permission/).waitFor();
  await choose('multi-gpu');
  await profile.selectOption('responsive');
  await main.getByText('Prerequisite satisfied in this scenario', { exact: true }).waitFor();
  await main.getByText('Sample plan ready', { exact: true }).waitFor();

  await page.evaluate(async () => {
    const invoke = (method, options) => window.__TAURI_INTERNALS__.invoke(method, options);
    const admission = await invoke('exploration_admission', {});
    if (!admission.eligible || admission.profile !== 'exploratory' || !admission.connection_epoch) {
      throw new Error('The contract needs a verified exploratory session');
    }
    await invoke('exploration_set', { connectionEpoch: admission.connection_epoch, key: 'module.graphics', value: 'off' });
  });
  await visit('status');
  await visit('profiles');
  await main.getByText(/Skipped.*Module disabled in Settings/).waitFor();

  await visit('status');
  const homeWidth = (await main.boundingBox()).width;
  // The integrated Monitors page draws the core's monitors; the scenario selector does not apply to it.
  await visit('monitors');
  const layout = main.getByRole('radiogroup', { name: 'Monitor layout' });
  const monitorTitle = (name) => main.getByRole('heading', { level: 2, name, exact: true });
  // Keyboard order follows the drawing: the portrait monitor on the left comes first and starts selected.
  await monitorTitle('Example 24').waitFor();
  await expectWidth(homeWidth);
  // Fluent isolates placeables with invisible marks, so values match by pattern.
  const monitorBlocks = main.locator('.layout, .monitor-header, .pt-expander');
  const summary = main.locator('.monitor-summary');
  const details = main.getByRole('button', { name: /^(Details|Détails)$/ });
  const facts = main.locator('.facts');
  await summary.filter({ hasText: /^\W*24\W+in\W+·\W+1080\W+×\W+1920\W+·\W+60\W+Hz\W+·\W+Portrait\W*$/ }).waitFor();
  // The details are folded by default, open from the keyboard and list only known facts.
  if (await details.getAttribute('aria-expanded') !== 'false' || await facts.isVisible()) {
    throw new Error('The details are collapsed by default');
  }
  await details.focus();
  await page.keyboard.press('Enter');
  await facts.waitFor();
  await expectWidth(homeWidth);
  if (await details.getAttribute('aria-expanded') !== 'true') throw new Error('Enter opens the details');
  await facts.getByText('Physical size', { exact: true }).waitFor();
  await facts.getByText(/^\W*531\W+×\W+299\W+mm\W*$/).waitFor();
  await facts.getByText(/^\W*-1080\W*,\W+-240\W*$/).waitFor();
  await facts.getByText('Windows output', { exact: true }).waitFor();
  // What the monitor could do better is said beside what is in use, and a Windows default is not shown.
  await facts.getByText(/^\W*60\W+Hz\W+the monitor supports up to\W+75\W+Hz\W*$/).waitFor();
  await facts.getByText('Not supported', { exact: true }).waitFor();
  if (await facts.getByText('Peak brightness', { exact: true }).count()) throw new Error('A Windows default is not a fact');
  await measure('monitors-details-en-light', 'light', monitorBlocks);
  await page.keyboard.press('Space');
  await facts.waitFor({ state: 'hidden' });
  if (await main.locator('[data-ui-component="settings-card"]', { hasText: 'Graphics adapter' }).count()) {
    throw new Error('Facts are not cards');
  }
  await layout.getByRole('radio', { name: 'Example 24' }).focus();
  await page.keyboard.press('ArrowRight');
  await monitorTitle('Example 27').waitFor();
  await summary.filter({ hasText: /^\W*27\W+in\W+·\W+2560\W+×\W+1440\W+·\W+144\W+Hz\W+·\W+HDR\W*$/ }).waitFor();
  if (/Portrait|Landscape/.test(await summary.innerText())) throw new Error('A native orientation is not worth a word');
  await layout.locator('label', { hasText: 'Example 24' }).click();
  await monitorTitle('Example 24').waitFor();
  if (await selector.count()) throw new Error('The integrated Monitors page has no machine scenario');
  const customize = main.getByRole('button', { name: 'Customize diagram' });
  const physical = main.getByRole('radio', { name: 'Physical dimensions', exact: true });
  const windows = main.getByRole('radio', { name: 'Resolution', exact: true });
  if (await physical.isVisible()) throw new Error('Preferences start collapsed');
  const disclosure = main.locator('[data-ui-component="disclosure-panel"]');
  // The preferences unfold like the shared expander, and the canvas is measured once they have.
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await customize.press('Enter');
  await physical.and(page.locator(':checked')).waitFor();
  await disclosure.evaluate(async (panel) => {
    const unfolding = panel.getAnimations().filter(({ transitionProperty }) => ['block-size', 'height'].includes(transitionProperty));
    if (!unfolding.length) throw new Error('The preferences must unfold');
    await Promise.all(panel.getAnimations().map(animation => animation.finished));
  });
  await expectLegendSpacing();
  const edges = await canvasEdges();
  if (await main.getByRole('combobox', { name: 'Reference for offset monitors' }).count()) {
    throw new Error('The example monitors already share a centre line');
  }
  const real = await proportion();
  await measureLayout('monitors-layout-real-en-light');
  await expectWholeWords('in the physical drawing');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await windows.click();
  await windows.and(page.locator(':checked')).waitFor();
  await layout.evaluate(async group => {
    const transitions = group.getAnimations({ subtree: true });
    if (!transitions.some(animation => animation.effect.target.matches('[data-ui-slot="tile"]'))) throw new Error('Missing tile transition');
  });
  expectSameEdges(edges, await canvasEdges(), 'during the animation');
  await layout.evaluate(async (group) => {
    await Promise.all(group.getAnimations({ subtree: true }).map(animation => animation.finished));
  });
  expectSameEdges(edges, await canvasEdges(), 'after switching drawings');
  const pixels = await proportion();
  if (Math.abs(real - pixels) < 0.02) throw new Error(`Switching the scale must change the tile proportions: ${real} and ${pixels}`);
  await measureLayout('monitors-layout-windows-en-light');
  await expectWholeWords('in the resolution drawing');
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await physical.click();
  await physical.and(page.locator(':checked')).waitFor();
  if (await layout.evaluate(group => group.getAnimations({ subtree: true }).length)) throw new Error('Reduced motion');
  await customize.click();
  await physical.waitFor({ state: 'hidden' });
  if (await disclosure.evaluate(panel => panel.getAnimations().length)) throw new Error('Reduced motion folds at once');
  await measureLayout('monitors-layout-en-light');
  await measure('monitors-en-light', 'light', monitorBlocks);

  await visit('general');
  await language.selectOption('fr');
  await page.waitForFunction(() => document.documentElement.lang === 'fr');
  await page.emulateMedia({ colorScheme: 'dark', forcedColors: captures ? 'none' : 'active', reducedMotion: 'reduce' });

  await visit('profiles', 480, 200);
  await choose('external-control');
  await main.getByText('Plan d’exemple bloqué', { exact: true }).waitFor();
  await main.getByText(/Bloquée.*Un autre outil contrôle cette ressource/).waitFor();
  if (await main.getByText('Incluse dans le plan d’exemple', { exact: true }).count()) {
    throw new Error('A blocked plan must not show an applicable contribution');
  }
  await measure('profiles-blocked-fr-dark-480-200', 'dark');

  await visit('monitors', 480, 200);
  await main.getByRole('radiogroup', { name: 'Disposition des écrans' }).locator('label', { hasText: 'Example 27' }).click();
  await main.getByRole('heading', { level: 2, name: 'Example 27', exact: true }).waitFor();
  await main.locator('.monitor-summary').filter({ hasText: /^\W*27\W+po\W+·\W+2560\W+×\W+1440\W+·\W+144\W+Hz\W+·\W+HDR\W*$/ }).waitFor();
  await main.getByRole('button', { name: 'Détails', exact: true }).click();
  await main.locator('.facts').getByText('Fréquence de rafraîchissement', { exact: true }).waitFor();
  await main.locator('.facts').getByText('Position sur le bureau', { exact: true }).waitFor();
  await main.getByRole('button', { name: 'Personnaliser le schéma' }).click();
  await main.getByRole('radio', { name: 'Leurs dimensions physiques', checked: true }).waitFor();
  await main.getByRole('radio', { name: 'Leur résolution', exact: true }).waitFor();
  await main.getByRole('button', { name: 'Personnaliser le schéma' }).click();
  // Choosing another monitor keeps the page where it is, so two monitors' details can be compared.
  const portrait = main.getByRole('radiogroup', { name: 'Disposition des écrans' }).locator('label', { hasText: 'Example 24' });
  await portrait.evaluate((tile) => {
    tile.scrollIntoView({ block: 'start' });
    window.scrollBy(0, tile.getBoundingClientRect().height / 2);
  });
  const scrolled = () => page.evaluate(() => [window.scrollY, document.querySelector('main').scrollTop]);
  const before = await scrolled();
  const tile = await portrait.boundingBox();
  await portrait.click({ position: { x: tile.width / 2, y: tile.height - 8 } });
  await main.getByRole('heading', { level: 2, name: 'Example 24', exact: true }).waitFor();
  const after = await scrolled();
  if (after.some((value, index) => value !== before[index])) {
    throw new Error(`Choosing a monitor must not scroll the page: ${before} then ${after}`);
  }
  if (!await page.evaluate(() => document.activeElement?.matches('main input[type="radio"]:checked'))) {
    throw new Error('The chosen monitor keeps keyboard focus');
  }
  // The choice and the open details survive a visit to another page.
  await visit('status', 480, 200);
  await visit('monitors', 480, 200);
  await main.getByRole('heading', { level: 2, name: 'Example 24', exact: true }).waitFor();
  if (await main.getByRole('button', { name: 'Détails', exact: true }).getAttribute('aria-expanded') !== 'true') {
    throw new Error('The details stay open when the page is visited again');
  }
  await measureLayout('monitors-layout-fr-dark-480-200');
  await measure('monitors-fr-dark-480-200', 'dark', monitorBlocks);
  // Large text in a wide window: the navigation stays, so the card is narrow and each value goes under its label.
  const stacked = () => facts.locator('.fact').evaluateAll((rows) => rows.map((row) => {
    const [name, value] = [...row.children].map((cell) => cell.getBoundingClientRect());
    return value.top >= name.bottom - 1;
  }));
  await visit('monitors', 960, 200);
  await facts.waitFor();
  const large = await stacked();
  if (!large.length || large.includes(false)) throw new Error('With large text, each value goes under its label');
  await measureLayout('monitors-layout-fr-dark-960-200');
  await visit('monitors', 960);
  if ((await stacked()).includes(true)) throw new Error('With normal text, each value sits beside its label');

  return { status: reports.every(({ status }) => status === 'pass') ? 'pass' : 'fail',
    summary: reports.flatMap(({ summary }) => summary), reports, screenshots };
}
