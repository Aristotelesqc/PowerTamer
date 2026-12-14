async (page, { geometry, revision, command, locales = ['en', 'fr'] } = {}) => {
  const { adapter } = geometry;
  const reports = [];
  const cards = page.locator('[data-ui-component="settings-card"]');
  const variants = ['v1', 'v2'];
  const url = new URL(page.url());
  for (const lang of locales) {
    url.searchParams.set('lang', lang);
    await page.goto(url.href);
    for (const [width, scale, forcedColors] of [[960, 100, 'none'], [480, 200, 'active']]) {
      await page.setViewportSize({ width, height: 800 });
      // The matrix pairs EN with light and FR with dark. Dark EN and light FR are unmeasured.
      await page.emulateMedia({ colorScheme: lang === 'fr' ? 'dark' : 'light', reducedMotion: 'reduce', forcedColors });
      await page.evaluate((scale) => { document.documentElement.style.fontSize = scale + '%'; }, scale);
      const show = async ({ description, stacked }) => {
        await page.evaluate((props) => {
          // The contract opens the lab directly, so window.parent === window and
          // the message satisfies the lab's parent-source check.
          window.postMessage({ type: 'pt-lab', component: 'SettingsCard', props }, location.origin);
        }, { version: 'compare', icon: true, description, stacked });
        await page.waitForFunction((stacked) => {
          const cards = [...document.querySelectorAll('[data-ui-component="settings-card"]')];
          return cards.length === 2 && cards.every((card) => card.hasAttribute('data-variant') === stacked);
        }, stacked);
      };
      for (const [description, stacked] of [[true, false], [false, true]]) {
        await show({ description, stacked });
        const subjects = { root: page.locator('html'), cards: adapter.all(cards) };
        const invariants = [
          { id: 'no-inline-overflow', kind: 'no-overflow', subject: 'root', axis: 'inline' },
          { id: 'versions-do-not-overlap', kind: 'no-overlap', group: 'cards' },
        ];
        for (const version of variants) {
          const region = cards.and(page.locator(`[data-ui-version="${version}"]`));
          const heading = region.locator(':scope > [data-ui-slot="heading"]');
          const control = region.locator(':scope > [data-ui-slot="control"]');
          const action = control.getByRole('button');
          subjects[version] = region;
          subjects[`${version}Heading`] = heading;
          subjects[`${version}Control`] = control;
          subjects[`${version}Action`] = action;
          invariants.push(
            { id: `${version}-slots-apart`, kind: 'no-overlap', subjects: [`${version}Heading`, `${version}Control`] },
            { id: `${version}-action-contained`, kind: 'contained', subject: `${version}Action`, container: version },
          );

          const hasDescription = await action.evaluate((button) => {
            const id = button.getAttribute('aria-describedby');
            return !!id && !!document.getElementById(id)?.textContent?.trim();
          });
          if (hasDescription !== description) throw new Error(version + ': incorrect accessible description');
        }
        reports.push(await adapter.run({
          page, scenario: ['settings-card-versions', lang, width, scale, stacked ? 'stacked' : 'inline'].join('-'),
          component: 'settings-card', subjects, states: [{ name: 'comparison' }], invariants, revision, command,
        }));
      }
    }
  }
  const status = reports.length && reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
