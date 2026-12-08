async (page, {
  out = 'target/live-window',
  scenario = 'default',
} = {}) => {
  // Playwright CLI run-code supplies only page and has no process or fs. For custom
  // LIVE_OUT/LIVE_SCENARIO, wrap this function in a temporary run-code file and pass
  // { out, scenario } as its second argument. Save the CLI --json result field as the report.
  if (!out || !/^[a-zA-Z0-9_-]+$/.test(scenario)) {
    throw new Error('Provide an output directory and a scenario using only letters, digits, underscores or hyphens.');
  }

  const report = {
    scenario,
    defaultViewport: null,
    screenshotBackdrop: 'Temporary WinUI SolidBackgroundFillColorBase on html for CDP captures of Mica (#F3F3F3 light, #202020 dark). Removed after each capture.',
    screenshots: [],
    passed: [],
    failed: [],
    consoleErrors: [],
  };
  const copy = {
    en: {
      headings: { status: 'Status', general: 'General', 'keep-awake': 'Keep-awake', tiers: 'Tiers' },
      navigation: 'Settings navigation', menu: 'Menu', closeMenu: 'Close menu', simulated: 'Simulated data',
      statusRows: ['Effective tier', 'Windows and device settings'],
      language: 'Language', tray: 'Show the PowerTamer tray icon', startup: 'Start with Windows',
      awake: 'Keep the PC awake', competitors: 'Other keep-awake tools', tiers: 'Use automatic tiers',
    },
    fr: {
      headings: { status: 'État', general: 'Général', 'keep-awake': 'Maintien en éveil', tiers: 'Paliers' },
      navigation: 'Navigation dans les paramètres', menu: 'Menu', closeMenu: 'Fermer le menu', simulated: 'Données simulées',
      statusRows: ['Palier en cours', 'Paramètres de Windows et des appareils'],
      language: 'Langue', tray: 'Afficher l’icône PowerTamer dans la zone de notification', startup: 'Démarrer avec Windows',
      awake: 'Garder le PC éveillé', competitors: 'Autres outils de maintien en éveil', tiers: 'Utiliser les paliers automatiques',
    },
  };
  const destinationOrder = ['status', 'tiers', 'keep-awake', 'general'];
  const timeout = 2500;
  const options = { timeout };
  const main = page.getByRole('main');
  const languageRow = page.locator('[data-setting="locale"]');
  const locale = languageRow.getByRole('combobox');
  const dwellRow = page.locator('[data-setting="drowsy_dwell_sec"]');
  const dwell = dwellRow.getByRole('spinbutton');
  const apply = dwellRow.getByRole('button', { name: /^Apply/ });
  const current = dwellRow.getByRole('status');
  let initialViewport;
  let initialLocale;
  let initialLocaleWasDefault;
  let initialPage;
  let initialLanguage;
  let position = { page: 'window', step: 'prepare' };

  function equal(actual, expected) {
    if (actual !== expected) {
      throw new Error(`Expected ${JSON.stringify(expected)}, received ${JSON.stringify(actual)}`);
    }
  }

  async function check(pageName, step, action, variant = {}) {
    position = { page: pageName, step, ...variant };
    try {
      await action();
      report.passed.push(position);
      return true;
    } catch (error) {
      report.failed.push({ ...position, message: error?.message ?? String(error) });
      return false;
    }
  }

  function onConsole(message) {
    if (message.type() === 'error') {
      report.consoleErrors.push({ ...position, kind: 'console', message: message.text(), location: message.location() });
    }
  }

  function onPageError(error) {
    report.consoleErrors.push({ ...position, kind: 'pageerror', message: error.message });
  }

  async function visible(locator) {
    await locator.waitFor({ state: 'visible', timeout });
  }

  async function focused(locator) {
    const node = await locator.elementHandle(options);
    try {
      await page.waitForFunction((node) => document.activeElement === node, node, options);
    } finally {
      await node.dispose();
    }
  }

  async function waitForValue(locator, property, expected) {
    const node = await locator.elementHandle(options);
    try {
      await page.waitForFunction(({ node, property, expected }) => node[property] === expected,
        { node, property, expected }, options);
    } finally {
      await node.dispose();
    }
  }

  function heading(id, lang) {
    return main.getByRole('heading', { level: 1, name: copy[lang].headings[id], exact: true });
  }

  function navigation(lang, root = page) {
    return root.getByRole('navigation', { name: copy[lang].navigation, exact: true });
  }

  function drawer(lang) {
    return page.getByRole('dialog', { name: copy[lang].navigation, exact: true });
  }

  function hamburger(lang) {
    return page.getByRole('button', { name: copy[lang].menu, exact: true, includeHidden: true });
  }

  function navButton(nav, id, lang) {
    return nav.getByRole('button', { name: copy[lang].headings[id], exact: true });
  }

  async function navigate(id, lang) {
    const menu = hamburger(lang);
    const narrow = await menu.isVisible();
    const panel = drawer(lang);
    if (narrow && !(await panel.isVisible())) await menu.click(options);
    const destination = navButton(navigation(lang, narrow ? panel : page), id, lang);
    await destination.click(options);
    if (narrow) await panel.waitFor({ state: 'hidden', timeout });
    await visible(heading(id, lang));
  }

  async function documentLanguage() {
    return page.locator('html').getAttribute('lang', options);
  }

  async function changeLanguage(value, expectedLanguage) {
    if (await locale.inputValue(options) !== value) await locale.selectOption(value, options);
    await visible(heading('general', expectedLanguage));
    await waitForValue(locale, 'value', value);
    equal(await documentLanguage(), expectedLanguage);
  }

  async function capture(id, lang, scheme, width, fullPage = true) {
    const filename = `${scenario}-${id}-${lang}-${scheme}-${width}.png`;
    const oldFill = await page.evaluate((color) => {
      const style = document.documentElement.style;
      const fill = [style.getPropertyValue('background-color'), style.getPropertyPriority('background-color')];
      style.setProperty('background-color', color);
      return fill;
    }, scheme === 'light' ? '#F3F3F3' : '#202020');
    try {
      await page.screenshot({ path: `${out}/${filename}`, fullPage, scale: 'css', animations: 'disabled', timeout: 5000 });
      report.screenshots.push(filename);
    } finally {
      await page.evaluate(([value, priority]) => {
        const style = document.documentElement.style;
        if (value) style.setProperty('background-color', value, priority);
        else style.removeProperty('background-color');
      }, oldFill);
    }
  }

  async function inspect(id, lang, variant) {
    const labels = copy[lang];
    await check(id, 'Heading', () => visible(heading(id, lang)), variant);
    await check(id, 'Simulated provenance', () => visible(main.getByText(labels.simulated, { exact: true })), variant);
    const controls = {
      status: labels.statusRows.map((name) => ['region', name]),
      general: [['combobox', labels.language], ['region', labels.tray], ['region', labels.startup]],
      'keep-awake': [['switch', labels.awake], ['region', labels.competitors]],
      tiers: [['switch', labels.tiers]],
    };
    for (const [role, name] of controls[id]) {
      await check(id, `${role} ${name}`, () => visible(main.getByRole(role, { name, exact: true })), variant);
    }
    if (id === 'tiers') {
      await check(id, 'Ten numeric editors', async () => equal(await main.getByRole('spinbutton').count(), 10), variant);
      await check(id, 'Ten Apply actions', async () => {
        equal(await main.getByRole('button', { name: /^(Apply|Appliquer)/ }).count(), 10);
      }, variant);
    }
    await check(id, 'Content fits viewport width', async () => {
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      equal(overflow, 0);
    }, variant);
  }

  async function matrix(lang) {
    for (const width of [report.defaultViewport.width, 600]) {
      const variant = { lang, width };
      const resized = await check('window', 'Set screenshot viewport', async () => {
        await page.setViewportSize({ width, height: report.defaultViewport.height });
        equal(await page.evaluate(() => innerWidth), width);
      }, variant);
      if (!resized) continue;
      for (const scheme of ['light', 'dark']) {
        const captureVariant = { ...variant, scheme };
        const emulated = await check('window', 'Emulate color scheme', async () => {
          await page.emulateMedia({ colorScheme: scheme });
          equal(await page.evaluate((scheme) => matchMedia(`(prefers-color-scheme: ${scheme})`).matches, scheme), true);
        }, captureVariant);
        if (!emulated) continue;
        await check('window', 'Navigation follows the settings page order', async () => {
          const narrow = width < 760;
          const menu = hamburger(lang);
          const panel = drawer(lang);
          equal(await menu.isVisible(), narrow);
          if (narrow) await menu.click(options);
          try {
            const nav = navigation(lang, narrow ? panel : page);
            const buttons = nav.getByRole('button');
            equal(await buttons.count(), destinationOrder.length);
            for (const [index, id] of destinationOrder.entries()) {
              await visible(buttons.nth(index).and(navButton(nav, id, lang)));
            }
          } finally {
            if (narrow) {
              await page.keyboard.press('Escape');
              await panel.waitFor({ state: 'hidden', timeout });
            }
          }
        }, captureVariant);
        for (const id of destinationOrder) {
          const arrived = await check(id, 'Navigate by click', () => navigate(id, lang), captureVariant);
          await inspect(id, lang, captureVariant);
          if (!arrived) continue;
          await check(id, 'Capture page', async () => {
            await page.evaluate(() => window.scrollTo(0, 0));
            await capture(id, lang, scheme, width);
          }, captureVariant);
        }
      }
    }
  }

  async function exerciseDrawer() {
    const panel = drawer('en');
    const menu = hamburger('en');
    const nav = navigation('en', panel);
    const status = navButton(nav, 'status', 'en');
    const variant = { lang: 'en', scheme: 'dark', width: 600 };
    const open = async () => {
      await menu.press('Enter', options);
      await visible(panel);
    };
    const closedWithFocus = async (target) => {
      await focused(target);
      await menu.and(page.locator('[aria-expanded="false"]')).waitFor({ state: 'attached', timeout });
      await panel.waitFor({ state: 'hidden', timeout });
    };
    await check('status', 'Open drawer with Enter and focus the current destination', async () => {
      await navigate('status', 'en');
      await open();
      equal(await menu.getAttribute('aria-expanded', options), 'true');
      await focused(status);
    }, variant);
    if (await panel.isVisible()) {
      await check('status', 'Capture open drawer', () => capture('status', 'en', 'dark', '600-drawer-open', false), variant);
    }
    const escaped = await check('status', 'Escape closes drawer and focuses the hamburger', async () => {
      await page.keyboard.press('Escape');
      await closedWithFocus(menu);
    }, variant);
    if (escaped) {
      await check('status', 'Capture focus after Escape',
        () => capture('status', 'en', 'dark', '600-drawer-escape-focus', false), variant);
    }
    await check('status', 'Backdrop dismissal closes drawer and focuses the hamburger', async () => {
      await open();
      const { width, height } = page.viewportSize();
      await page.mouse.click(width * 3 / 4, height / 2);
      await closedWithFocus(menu);
    }, variant);
    await check('status', 'Close button dismisses drawer and focuses the hamburger', async () => {
      await open();
      await panel.getByRole('button', { name: copy.en.closeMenu, exact: true }).click(options);
      await closedWithFocus(menu);
    }, variant);
    await check('status', 'Selecting the current page closes drawer and focuses the hamburger', async () => {
      await open();
      await status.click(options);
      await closedWithFocus(menu);
    }, variant);
    await check('status', 'Programmatic close recovers lost focus', async () => {
      await open();
      await panel.evaluate((dialog) => {
        dialog.close();
        document.activeElement.blur();
      });
      await closedWithFocus(menu);
    }, variant);
    await check('status', 'A queued close event preserves a reopened drawer', async () => {
      await open();
      await panel.evaluate((dialog) => new Promise((resolve) => {
        const button = document.querySelector(`button[aria-controls="${CSS.escape(dialog.id)}"]`);
        dialog.addEventListener('close', () => resolve(), { once: true });
        dialog.close();
        button.click();
      }));
      equal(await menu.getAttribute('aria-expanded', options), 'true');
      await focused(status);
      await page.keyboard.press('Escape');
      await closedWithFocus(menu);
    }, variant);
    await check('status', 'Crossing 760 px closes the drawer and keeps visible focus', async () => {
      const { width, height } = page.viewportSize();
      try {
        await page.setViewportSize({ width: 759, height });
        await open();
        await page.setViewportSize({ width: 760, height });
        await closedWithFocus(heading('status', 'en'));
        await visible(navigation('en'));
        equal(await menu.isVisible(), false);
      } finally {
        await page.setViewportSize({ width, height });
      }
    }, variant);
    await check('tiers', 'ArrowDown and Enter select Tiers and focus its heading', async () => {
      await open();
      await page.keyboard.press('ArrowDown');
      await focused(navButton(nav, 'tiers', 'en'));
      await page.keyboard.press('Enter');
      await closedWithFocus(heading('tiers', 'en'));
    }, variant);
  }

  async function exerciseGeneral() {
    const opened = await check('general', 'Open page for focus and capability checks', async () => {
      // Changing destinations moves focus to the heading. Reselecting the current
      // destination in the drawer returns focus to the hamburger.
      await navigate('status', 'en');
      await navigate('general', 'en');
    });
    if (!opened) return;
    const localeReset = languageRow.getByRole('button', { name: /^Reset/ });
    const order = [locale];
    if (await localeReset.isVisible()) order.push(localeReset);
    await check('general', 'Tab and Shift+Tab follow the settings order', async () => {
      await focused(heading('general', 'en'));
      for (const control of order) {
        await page.keyboard.press('Tab');
        await focused(control);
      }
      for (const control of order.slice(0, -1).reverse()) {
        await page.keyboard.press('Shift+Tab');
        await focused(control);
      }
    });

    await check('general', 'Show the unavailable tray setting without a write control', async () => {
      const tray = main.getByRole('region', { name: copy.en.tray, exact: true });
      await visible(tray.getByText('Changing tray icon visibility is unavailable.'));
      equal(await tray.getByRole('switch').count(), 0);
    });
  }

  async function exerciseTiers() {
    if (!(await check('tiers', 'Open page for numeric checks', () => navigate('tiers', 'en')))) return;
    let original;
    let next;
    let confirmedBefore;
    let clicked = false;
    const reset = dwellRow.getByRole('button', { name: /^Reset/ });
    const wasOverride = await reset.isVisible();
    const readable = await check('tiers', 'Read the confirmed numeric value', async () => {
      original = await dwell.inputValue(options);
      confirmedBefore = await current.textContent(options);
    });
    if (!readable) return;
    const drafted = await check('tiers', 'Enter produces a draft without changing the confirmed value', async () => {
      const max = Number(await dwell.getAttribute('max', options));
      next = String(Number(original) === max ? max - 1 : Number(original) + 1);
      await dwell.fill(next, options);
      await dwell.press('Enter', options);
      equal(await dwell.inputValue(options), next);
      equal(await current.textContent(options), confirmedBefore);
      equal(await apply.isEnabled(options), true);
    });
    if (drafted) {
      await check('tiers', 'Explicit Apply updates the confirmed value', async () => {
        await apply.click(options);
        clicked = true;
        const formatted = new Intl.NumberFormat('en', { style: 'unit', unit: 'second' }).format(Number(next));
        // Fluent can surround an interpolated value with bidi isolation marks.
        await visible(current.filter({ hasText: new RegExp(`Current value:\\s*\u2068?${formatted}\u2069?$`) }));
        equal(await current.textContent(options) === confirmedBefore, false);
      });
    }
    if (clicked) {
      await check('tiers', 'Restore the original numeric setting', async () => {
        if (!wasOverride && await reset.isVisible()) await reset.click(options);
        if (wasOverride && await current.textContent(options) !== confirmedBefore) {
          await dwell.fill(original, options);
          await dwell.press('Enter', options);
          await apply.click(options);
        }
        await waitForValue(current, 'textContent', confirmedBefore);
        await waitForValue(dwell, 'value', original);
      });
    }
    const validation = 'Enter a number within the range shown.';
    const announcement = dwellRow.locator('[aria-live="polite"][aria-atomic="true"]');
    const error = dwellRow.getByText(validation, { exact: true });
    let invalidEntered = false;
    await check('tiers', 'Out-of-bounds draft shows an associated inline error', async () => {
      const min = Number(await dwell.getAttribute('min', options));
      await dwell.fill(String(min - 1), options);
      invalidEntered = true;
      equal(await dwell.getAttribute('aria-invalid', options), 'true');
      await visible(error);
      const errorId = await error.getAttribute('id', options);
      equal((await dwell.getAttribute('aria-describedby', options)).split(' ').includes(errorId), true);
    });
    if (invalidEntered) {
      await check('tiers', 'Blur restores the confirmed number and clears inline error', async () => {
        await dwell.press('Tab', options);
        equal(await dwell.inputValue(options), original);
        equal(await dwell.getAttribute('aria-invalid', options), null);
        equal(await current.textContent(options), confirmedBefore);
      });
      await check('tiers', 'Rejected draft updates the polite live region on blur',
        () => visible(announcement.filter({ hasText: validation })));
    }
  }

  page.on('console', onConsole);
  page.on('pageerror', onPageError);
  try {
    const ready = await check('window', 'Read the live viewport and destination', async () => {
      initialViewport = page.viewportSize();
      report.defaultViewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
      await visible(main.getByRole('heading', { level: 1 }));
      initialLanguage = await documentLanguage();
      const initialHeading = (await main.getByRole('heading', { level: 1 }).textContent(options)).trim();
      const headings = copy[initialLanguage].headings;
      initialPage = Object.keys(headings).find((id) => headings[id] === initialHeading);
    });
    if (ready) {
      await check('window', 'Tauri bridge is present', async () => {
        equal(await page.evaluate(() => '__TAURI_INTERNALS__' in window), true);
      });
      await check('general', 'Read the original language preference', async () => {
        await navigate('general', initialLanguage);
        initialLocale = await locale.inputValue(options);
        initialLocaleWasDefault = !(await languageRow.getByRole('button', { name: /^(Reset|Rétablir)/ }).isVisible());
      });
      await check('general', 'Select and confirm English', () => changeLanguage('en', 'en'));
      if (await documentLanguage() === 'en') {
        await matrix('en');
        await exerciseDrawer();
        await exerciseGeneral();
        await exerciseTiers();
      }
      await check('general', 'Select French and confirm localized heading and document language', async () => {
        await navigate('general', await documentLanguage());
        await changeLanguage('fr', 'fr');
      });
      if (await documentLanguage() === 'fr') await matrix('fr');
      await check('general', 'Switch back to English and confirm', async () => {
        await navigate('general', await documentLanguage());
        await changeLanguage('en', 'en');
      });
    }
  } catch (error) {
    report.failed.push({ ...position, message: error?.message ?? String(error) });
  } finally {
    await check('window', 'Restore initial media and viewport', async () => {
      await page.emulateMedia({ colorScheme: null });
      if (initialViewport) {
        await page.setViewportSize(initialViewport);
      } else if (report.defaultViewport) {
        const cdp = await page.context().newCDPSession(page);
        try {
          await cdp.send('Emulation.clearDeviceMetricsOverride');
        } finally {
          await cdp.detach();
        }
      }
    });
    if (initialLocale !== undefined) {
      await check('general', 'Restore the original language preference', async () => {
        await navigate('general', await documentLanguage());
        if (await locale.inputValue(options) === initialLocale) return;
        if (initialLocaleWasDefault) {
          await languageRow.getByRole('button', { name: /^(Reset|Rétablir)/ }).click(options);
        } else {
          await locale.selectOption(initialLocale, options);
        }
        await waitForValue(locale, 'value', initialLocale);
        equal(await documentLanguage(), initialLanguage);
      });
    }
    if (initialPage) {
      await check(initialPage, 'Return to the original page', async () => navigate(initialPage, await documentLanguage()));
    }
    page.off('console', onConsole);
    page.off('pageerror', onPageError);
  }
  return report;
}
