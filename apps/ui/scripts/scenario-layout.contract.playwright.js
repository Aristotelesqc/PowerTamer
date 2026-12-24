async (page, {
  geometry, revision, command,
  scenarios, locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
} = {}) => {
  // Scenario laboratory contract (#202 V2, ADR 0022 section 4). Each named scenario of
  // scripts/fixtures/scenarios.js puts the simulated core in a state the pages must be
  // able to show (crowded competing tools, unavailable or read-only settings, degraded
  // status, extreme limits, a lost connection). On every destination that shows the
  // state, in EN and FR, at 960 and 600 px and 100 / 200 % text, with every expander
  // open: settings cards share their left and right edges, never overlap, never
  // overflow sideways, and every heading sits on the 4 px grid inside its card.
  // Browser fixture only: scenarios are fixture data. Native equivalents belong to the
  // exploratory mock profile. Compose it first (README "Geometry harness").
  const { adapter } = geometry;
  const nav = page.getByRole('navigation');
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;
  const reports = [];
  const base = new URL(page.url());
  const info = await page.evaluate(() => window.settingsFixture?.scenarioInfo);
  if (!info) throw new Error('This page has no scenarios: run it on scripts/fixtures/settings-pages.html');
  const chosen = scenarios ?? Object.keys(info);

  async function open(id, lang) {
    const url = new URL(base);
    url.searchParams.set('system', lang);
    url.searchParams.set('scenario', id);
    await page.setViewportSize({ width: 960, height });
    await page.goto(url.href);
    await page.waitForFunction((id) => document.documentElement.dataset.scenarioApplied === id, id, { timeout: 10_000 });
    await nav.waitFor();
  }

  async function go(route, width) {
    await page.setViewportSize({ width: Math.max(width, 960), height });
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
    await heading.waitFor();
    if (width < 960) await page.setViewportSize({ width, height });
  }

  async function setTextScale(scale) {
    await page.evaluate((scale) => {
      const style = document.documentElement.style;
      if (scale === 1) style.removeProperty('font-size');
      else style.setProperty('font-size', `${scale * 100}%`);
    }, scale);
  }

  try {
    for (const id of chosen) {
      if (!info[id]) throw new Error(`Unknown scenario ${id}. Known: ${Object.keys(info).join(', ')}`);
      for (const lang of locales) {
        await open(id, lang);
        for (const width of widths) {
          for (const scale of textScales) {
            for (const route of info[id].pages) {
              await setTextScale(1);
              await go(route, width);
              // Open every expander: the scenario's content is in them.
              const collapsed = main.locator('.pt-expander [aria-expanded="false"]:visible');
              while (await collapsed.count()) await collapsed.first().click();
              await setTextScale(scale);
              // The Monitors page draws its own layout (MonitorLayout's monitor tiles) instead of settings
              // cards; profiles-monitors and monitors-layout.test.mjs measure its geometry.
              if (await main.locator('[data-ui-component="monitor-layout"]').count()) continue;
              const cards = main.locator('[data-ui-component="settings-card"]:visible');
              const subjects = { cards: adapter.all(cards) };
              const invariants = [
                { id: 'cards-left-aligned', kind: 'aligned', group: 'cards', edge: 'left' },
                { id: 'cards-right-aligned', kind: 'aligned', group: 'cards', edge: 'right' },
                { id: 'cards-apart', kind: 'no-overlap', group: 'cards' },
              ];
              const count = await cards.count();
              for (let card = 0; card < count; card += 1) {
                subjects[`card-${card}`] = cards.nth(card);
                subjects[`card-${card}-heading`] = cards.nth(card).locator(':scope > [data-ui-slot="heading"]');
                invariants.push(
                  { id: `card-${card}-no-inline-overflow`, kind: 'no-overflow', subject: `card-${card}`, axis: 'inline' },
                  {
                    id: `card-${card}-heading-on-grid`, kind: 'on-grid', grid: 4, edges: ['left'],
                    container: `card-${card}`, subject: `card-${card}-heading`,
                  },
                );
              }
              reports.push(await adapter.run({
                page,
                scenario: `scenario-${id}-page-${route}-${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`,
                component: `Settings page ${route} in scenario ${id}`,
                subjects,
                states: [{ name: 'default' }],
                invariants,
                revision,
                command,
              }));
            }
          }
        }
      }
    }
    // Exercise the integrated controls through the browser fixture. No system operation runs here.
    if (chosen.includes('updates-staged')) {
      await open('updates-staged', 'en');
      await go('general', 960);
      const status = main.locator('[data-update-phase="staged"]');
      const install = status.getByRole('button', { name: 'Install and restart' });
      if (!await install.isDisabled()) throw new Error('The fixture blocked installation, but the button is active');
      await status.getByRole('button', { name: 'Check now' }).click();
      const manual = main.getByRole('radio', { name: /Manual/ });
      await manual.click();
      if (!await manual.isChecked()) throw new Error('Manual mode was not applied');
      await page.evaluate(() => window.settingsFixture.setUpdates({ phase: 'available', blocked_by: [] }));
      await main.locator('[data-update-phase="available"]').getByRole('button', { name: 'Install and restart' }).click();
      await page.getByRole('dialog').getByText(/download and verify/).waitFor();
      await page.getByRole('button', { name: 'Cancel' }).click();
      await page.evaluate(() => window.settingsFixture.setUpdates({ phase: 'staged' }));
      await install.click();
      const dialog = page.getByRole('dialog');
      const confirm = dialog.getByRole('button', { name: 'Install and restart' });
      await dialog.getByText(/v0.2.0-dev.42/).waitFor();
      const target = { version: '0.2.0-dev.43', label: 'v0.2.0-dev.43', channel: 'dev' };
      await page.evaluate((target) => window.settingsFixture.setUpdates({ target }), target);
      await dialog.getByRole('alert').waitFor();
      if (!await confirm.isDisabled()) throw new Error('A new target inherited confirmation');
      await page.keyboard.press('Escape');
      await install.click();
      await dialog.getByText(/v0.2.0-dev.43/).waitFor();
      await confirm.click();
      const calls = await page.evaluate(() => window.settingsFixture.requests);
      if (calls.length !== 3 || calls[0].action_id !== 'updates.check_now' ||
          calls[1].action_id !== 'updates.set_mode' || calls[1].params.update_mode !== 'manual' ||
          calls[2].action_id !== 'updates.install_and_restart' ||
          Object.keys(target).some((key) => calls[2].params.target[key] !== target[key])) {
        throw new Error('Wrong update action sequence or confirmation target');
      }
    }
  } finally {
    await setTextScale(1);
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = reports.length && reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
