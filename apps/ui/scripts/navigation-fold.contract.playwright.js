async (page, {
  pages = ['monitors', 'general'], locales = ['en', 'fr'], widths = [960, 1280, 1600], textScales = [1, 1.25, 1.5, 2],
} = {}) => {
  // The menu folds into the drawer when the room left for the page is too narrow for its text (#511).
  // While the menu is open, the page keeps at least 29 rem, whatever the text size, and nothing
  // overflows. With text at 100 % the menu folds under 760 px of window. When the menu comes back,
  // after a change of the window or of the text size, the open drawer closes and the focus goes to the
  // page title. A focus that is already in the page stays there. Runs in the browser fixture
  // (settings-pages.html), and once from right to left.
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = page.locator('[data-setting="locale"]').getByRole('combobox');
  const menu = page.locator('.pt-hamburger').first();
  const drawer = page.locator('dialog.pt-nav-drawer');
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;
  const failures = [];
  const passes = [];
  const expect = (condition, text) => (condition ? passes : failures).push(text);

  const setText = (scale) => page.evaluate((scale) => {
    document.documentElement.style.fontSize = scale === 1 ? '' : `${scale * 100}%`;
  }, scale);
  const open = async (route) => {
    await setText(1);
    await page.setViewportSize({ width: 960, height });
    const item = page.getByRole('navigation').first().locator(`[data-route-id="${route}"]`);
    await item.click();
    await item.and(page.locator('[aria-current="page"]')).waitFor();
    await heading.waitFor();
  };
  // The window is drawn once before it changes again, as for a person.
  const drawn = () => page.evaluate(() => new Promise((done) => {
    requestAnimationFrame(() => requestAnimationFrame(done));
  }));
  const measure = () => main.evaluate((element) => {
    const shell = element.closest('[data-settings-shell]');
    const pane = shell.querySelector('.navigation').getBoundingClientRect();
    const root = document.documentElement;
    const rem = parseFloat(getComputedStyle(root).fontSize);
    const box = element.getBoundingClientRect();
    return {
      open: pane.width > 0, folded: shell.querySelector('.top-bar').getBoundingClientRect().width > 0,
      room: (shell.clientWidth - pane.width) / rem,
      first: getComputedStyle(root).direction === 'rtl' ? pane.left >= box.right - 1 : pane.right <= box.left + 1,
      overflow: root.scrollWidth - root.clientWidth,
    };
  });

  try {
    for (const lang of locales) {
      if (await page.evaluate(() => document.documentElement.lang) !== lang) {
        await open('general');
        await locale.selectOption(lang);
        await page.waitForFunction((lang) => document.documentElement.lang === lang, lang);
      }
      for (const route of pages) {
        await open(route);
        for (const width of widths) {
          for (const scale of textScales) {
            await page.setViewportSize({ width, height });
            await setText(scale);
            const { open: shown, folded, room, first, overflow } = await measure();
            const name = `${route}, ${lang}, ${width} px, text at ${scale * 100} %`;
            const due = width >= 760 * scale;
            expect(shown === due && folded === !due, `${name}: the menu is ${due ? 'open' : 'folded'}`);
            if (shown) {
              expect(room >= 29, `${name}: the page keeps at least 29 rem (${room.toFixed(1)})`);
              expect(first, `${name}: the menu is before the page`);
            }
            expect(overflow <= 0, `${name}: nothing overflows (${overflow} px)`);
          }
        }
      }

      // With text at 100 %, the menu folds between 760 and 759 px.
      await open(pages[0]);
      for (const [width, due] of [[760, true], [759, false]]) {
        await page.setViewportSize({ width, height });
        expect((await measure()).open === due, `${lang}: at ${width} px the menu is ${due ? 'open' : 'folded'}`);
      }

      // The menu comes back while the drawer is open, or while its button has the focus.
      const wider = () => page.setViewportSize({ width: 760, height });
      const smaller = () => setText(1);
      for (const [cause, narrow, widen] of [
        ['the window gets wider', () => page.setViewportSize({ width: 759, height }), wider],
        ['the text gets smaller', () => setText(2), smaller],
      ]) {
        for (const opened of [true, false]) {
          await open(pages[0]);
          await narrow();
          const name = `${lang}, ${cause}, ${opened ? 'drawer open' : 'focus on the menu button'}`;
          if (!await menu.isVisible()) {
            expect(false, `${name}: the menu button is shown first`);
            continue;
          }
          if (opened) {
            await menu.click();
            await drawer.waitFor();
          } else await menu.focus();
          await drawn();
          await widen();
          const settled = await page.waitForFunction(() => {
            const focus = document.activeElement;
            return !document.querySelector('dialog.pt-nav-drawer[open]') && focus?.matches('main h1') && focus.checkVisibility();
          }, undefined, { timeout: 3000 }).then(() => true, () => false);
          expect(settled, `${name}: the drawer is closed and the page title has the focus`);
          expect(await menu.getAttribute('aria-expanded') === 'false', `${name}: the button says that the drawer is closed`);

          // The next time that the menu folds and comes back, the focus is in the page.
          await main.getByRole('button').filter({ visible: true }).first().focus();
          for (const change of [narrow, widen]) {
            await change();
            await drawn();
          }
          await drawn();
          expect(await page.evaluate(() => document.activeElement?.matches('main button')), `${name}: later, the focus stays in the page`);
        }
      }
    }
  } finally {
    await setText(1).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport).catch(() => {});
  }
  return {
    status: failures.length ? 'fail' : 'pass', failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
