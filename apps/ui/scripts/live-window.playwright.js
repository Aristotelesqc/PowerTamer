async (page, {
  out = 'target/live-window',
  scenario = 'default',
  extras = false,
} = {}) => {
  // Playwright CLI run-code supplies only page and has no process or fs. For custom
  // LIVE_OUT/LIVE_SCENARIO, wrap this function in a temporary run-code file and pass
  // { out, scenario, extras: true } as its second argument for additional Tiers
  // captures. Save the CLI --json result field as the report.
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
      headings: { status: 'Home', general: 'Settings', 'keep-awake': 'Keep-awake', tiers: 'Power tiers' },
      navigation: 'Navigation', menu: 'Menu', closeMenu: 'Close menu', simulated: 'Simulated data',
      statusTier: 'Effective power tier', signals: 'System signals', tierOverview: 'How the three tiers work',
      language: 'Language', tray: 'Show the PowerTamer tray icon', startup: 'Start with Windows',
      awake: 'Keep the PC awake', competitors: 'Other keep-awake tools', tiers: 'Automatic power tiers',
      awayIdle: 'Switch to Away after', followWindows: 'Match display turn-off timeout',
      drowsyPreset: 'Drowsy sensitivity', customLimits: 'Custom Drowsy limits',
      dwell: 'Low load needed for', confirm: 'Exit confirmation delay',
      pairs: ['Busiest core', 'Total CPU load', 'Busy cores'],
      busyCoresExample: 'Sum of loads from cores above the floor (e.g., 2 cores at 15% = 0.3).',
      save: 'Save custom Drowsy limits', resetBalanced: 'Reset to Balanced profile',
      columns: ['Enter when below', 'Leave when at or above'], directions: ['Enter', 'Leave'],
      obsoleteTiers: /Manual test lasts|Current value:|Source:/,
    },
    fr: {
      headings: { status: 'Accueil', general: 'Paramètres', 'keep-awake': 'Maintien en éveil', tiers: 'Paliers d’alimentation' },
      navigation: 'Navigation', menu: 'Menu', closeMenu: 'Fermer le menu', simulated: 'Données simulées',
      statusTier: 'Palier d’alimentation en cours', signals: 'Signaux système', tierOverview: 'Fonctionnement des trois paliers',
      language: 'Langue', tray: 'Afficher l’icône PowerTamer dans la zone de notification', startup: 'Démarrer avec Windows',
      awake: 'Garder le PC éveillé', competitors: 'Autres outils de maintien en éveil', tiers: 'Paliers d’alimentation automatiques',
      awayIdle: 'Passer en Absence après', followWindows: 'Selon le délai d’extinction de l’écran',
      drowsyPreset: 'Sensibilité de la somnolence', customLimits: 'Limites personnalisées de Somnolence',
      dwell: 'Faible charge pendant', confirm: 'Délai de confirmation avant la sortie',
      pairs: ['Cœur le plus chargé', 'Charge CPU globale', 'Cœurs occupés'],
      busyCoresExample: 'Somme de la charge des cœurs actifs au-delà du seuil (ex. 2 cœurs à 15 % = 0,3).',
      save: 'Enregistrer les limites personnalisées de Somnolence', resetBalanced: 'Rétablir le profil Équilibré',
      columns: ['Entrer sous', 'Quitter à partir de'], directions: ['Entrer', 'Quitter'],
      obsoleteTiers: /Durée d’un test manuel|Valeur actuelle|Source\s*:/,
    },
  };
  const destinationOrder = ['status', 'tiers', 'keep-awake', 'general'];
  const timeout = 2500;
  const options = { timeout };
  const main = page.getByRole('main');
  const languageRow = page.locator('[data-setting="locale"]');
  const locale = languageRow.getByRole('combobox');
  const dwellRow = page.locator('[data-setting="drowsy_dwell_sec"]');
  let initialViewport;
  let initialLocale;
  let initialPage;
  let exploratory = false;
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
      report.failed.push({ ...position, message: error?.message ?? error?.error_code ?? String(error) });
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

  function readTiers() {
    return page.evaluate(async () => {
      try {
        return await window.__TAURI_INTERNALS__.invoke('section_get', { params: { section: 'tiers' } });
      } catch (error) {
        throw new Error(error?.error_code ?? error?.message ?? String(error));
      }
    });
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
      status: [['region', labels.statusTier], ['switch', labels.awake], ['button', labels.signals]],
      general: [['combobox', labels.language], ['region', labels.tray], ['region', labels.startup]],
      'keep-awake': [['switch', labels.awake], ['region', labels.competitors]],
      tiers: [
        ['switch', labels.tiers], ['combobox', labels.awayIdle], ['radiogroup', labels.drowsyPreset],
        ['button', labels.customLimits],
      ],
    };
    for (const [role, name] of controls[id]) {
      await check(id, `${role} ${name}`, () => visible(main.getByRole(role, { name, exact: true })), variant);
    }
    if (id === 'tiers') {
      await check(id, 'Cards and expander show decorative Segoe Fluent glyphs', async () => {
        for (const [role, name, codepoint] of [
          ['region', labels.tiers, 0xE7E8], ['region', labels.awayIdle, 0xE917],
          ['region', labels.tierOverview, 0xE946], ['button', labels.customLimits, 0xE713],
        ]) {
          const item = main.getByRole(role, { name, exact: true });
          const glyphHost = role === 'region'
            ? item.and(main.locator('[data-ui-component="settings-card"]')).locator(':scope > [data-ui-slot="heading"]')
            : item;
          const glyph = glyphHost.locator('[aria-hidden="true"] > .pt-card-glyph');
          await visible(glyph);
          equal((await glyph.textContent(options)).codePointAt(0), codepoint);
          equal(await glyph.evaluate((node) => getComputedStyle(node).fontFamily.includes('Segoe Fluent Icons')), true);
        }
      }, variant);
      await check(id, 'Tiers shows no manual test, current value, or source line', async () => {
        equal(await main.getByText(labels.obsoleteTiers).count(), 0);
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
            if (exploratory) {
              // The integrated pages keep their relative order inside the larger tree.
              const names = await buttons.allTextContents();
              const positions = destinationOrder.map((id) => names.findIndex((name) => name.includes(copy[lang].headings[id])));
              equal(positions.every((position) => position >= 0), true);
              equal(positions.every((position, index) => index === 0 || position > positions[index - 1]), true);
            } else {
              equal(await buttons.count(), destinationOrder.length);
              for (const [index, id] of destinationOrder.entries()) {
                await visible(buttons.nth(index).and(navButton(nav, id, lang)));
              }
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
          if (extras && id === 'status' && ((lang === 'en' && scheme === 'light' && width >= 760) ||
              (lang === 'fr' && scheme === 'dark' && width === 600))) {
            await check('status', 'Capture expanded system signals', async () => {
              const signals = main.getByRole('button', { name: copy[lang].signals, exact: true });
              await signals.click(options);
              try {
                equal(await signals.getAttribute('aria-expanded', options), 'true');
                await capture('status-signals', lang, scheme, width);
              } finally {
                await signals.click(options);
              }
            }, captureVariant);
          }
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
    const order = [locale, main.getByRole('radio', { checked: true }), main.getByRole('button', { name: 'Build and diagnostics', exact: true })];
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

    await check('general', 'Explicit Windows language and inherited language use distinct provenance', async () => {
      const read = () => page.evaluate(async () => {
        const snapshot = await window.__TAURI_INTERNALS__.invoke('section_get', { params: { section: 'general' } });
        return snapshot.desired_settings.values.locale;
      });
      try {
        await locale.selectOption('system', options);
        await waitForValue(locale, 'value', 'system');
        equal((await read()).source_profile_id, 'baseline');
        equal((await read()).value, 'system');
        await locale.selectOption(':inherit', options);
        await waitForValue(locale, 'value', ':inherit');
        equal((await read()).source_profile_id, 'defaults');
      } finally {
        await changeLanguage('en', 'en');
      }
    });

    await check('general', 'Show the unavailable tray setting without a write control', async () => {
      const tray = main.getByRole('region', { name: copy.en.tray, exact: true });
      await visible(tray.getByText('Changing tray icon visibility is unavailable.'));
      equal(await tray.getByRole('switch').count(), 0);
    });
  }

  async function exerciseTiers() {
    const labels = copy.en;
    const control = (role, name) => main.getByRole(role, { name, exact: true });
    const enabled = control('switch', labels.tiers);
    const away = control('combobox', labels.awayIdle);
    const preset = control('radiogroup', labels.drowsyPreset);
    const presetRadio = (value) => preset.locator(`input[value="${value}"]`);
    const waitForPreset = (value) => presetRadio(value).and(page.locator(':checked')).waitFor(options);
    const selectPreset = async (value) => {
      await presetRadio(value).click(options);
      await waitForPreset(value);
    };
    const expander = control('button', labels.customLimits);
    const dwell = control('combobox', labels.dwell);
    const confirm = control('combobox', labels.confirm);
    const save = control('button', labels.save);
    const reset = control('button', labels.resetBalanced);
    const busiest = control('group', labels.pairs[0]);
    const enter = busiest.getByRole('spinbutton', { name: 'Single-core load limit for entering Drowsy' });
    const exit = busiest.getByRole('spinbutton', { name: 'Single-core load threshold for leaving Drowsy' });
    const announcement = main.locator('[aria-live="polite"]');
    const editedFields = [
      'away_idle_override_sec', 'drowsy_dwell_sec', 'load_exit_confirm_samples', 'drowsy_enter_core_pct',
      'drowsy_exit_core_pct', 'drowsy_enter_total_pct', 'drowsy_exit_total_pct', 'drowsy_enter_busy_cores',
      'drowsy_exit_busy_cores',
    ];
    let original;
    let originalExpanded;
    let originalPreset;
    let originalAway;
    const restore = async () => {
      // Restore through the bridge so unlisted values and inherited fields can
      // be reinstated even when there is no UI option for them.
      await page.evaluate(async (settings) => {
        const section = 'tiers';
        const invoke = (command, params) => window.__TAURI_INTERNALS__.invoke(command, { params });
        const before = await invoke('section_get', { section });
        const patches = {};
        for (const [field, saved] of Object.entries(settings)) {
          const current = before.desired_settings.values[field];
          if (current.value === saved.value && current.source_profile_id === saved.source_profile_id) continue;
          patches[field] = saved.source_profile_id === 'defaults'
            ? { op: 'inherit' }
            : { op: 'override', value: saved.value };
        }
        if (Object.keys(patches).length) {
          await invoke('section_patch', {
            section, connection_epoch: before.connection_epoch, expected_revision: before.revision, patches,
          });
        }
      }, original);
      const restored = (await readTiers()).desired_settings.values;
      for (const [field, saved] of Object.entries(original)) {
        equal(restored[field].value, saved.value);
        equal(restored[field].source_profile_id, saved.source_profile_id);
      }
    };

    async function select(locator, value) {
      await locator.selectOption(value, options);
      await waitForValue(locator, 'value', value);
    }

    async function inlineError(message, detail, field) {
      const plain = (text) => text.replace(/[\u2068\u2069]/g, '').trim();
      // The message slot also holds hidden sizers of every possible message (DESIGN.md rule 13):
      // read the shown text, and the id on its slot.
      const error = busiest.locator('.pair-error-text', { hasText: detail });
      await visible(error);
      equal(await field.getAttribute('aria-invalid', options), 'true');
      const id = await error.locator('xpath=..').getAttribute('id', options);
      equal((await field.getAttribute('aria-describedby', options)).split(' ').includes(id), true);
      await announcement.filter({ hasText: detail }).waitFor({ state: 'attached', timeout });
      equal(plain(await error.textContent(options)), message);
      equal(plain(await announcement.textContent(options)), message);
    }

    const ready = await check('tiers', 'Read original Tiers settings and inheritance', async () => {
      await navigate('tiers', 'en');
      const snapshot = await readTiers();
      equal(snapshot.capability.simulated, true);
      equal(snapshot.capability.write_role, 'authorized_writer');
      originalExpanded = await expander.getAttribute('aria-expanded', options);
      originalPreset = await preset.locator('input:checked').inputValue(options);
      originalAway = await away.inputValue(options);
      original = Object.fromEntries(editedFields.map((field) => [field, snapshot.desired_settings.values[field]]));
    });
    if (!ready) return;

    try {
      await check('tiers', 'Away writes keep the tier controls enabled and the trigger width stable', async () => {
        await select(away, 'inherit');
        equal((await readTiers()).desired_settings.values.away_idle_override_sec.value, null);
        equal(await away.locator('option:checked').textContent(options), labels.followWindows);
        const width = (await away.boundingBox(options)).width;
        const nodes = await Promise.all([enabled, away, preset, expander].map((locator) => locator.elementHandle(options)));
        const observer = await page.evaluateHandle((nodes) => {
          const records = [];
          const observer = new MutationObserver((mutations) => records.push(...mutations));
          for (const node of nodes) {
            observer.observe(node, { attributeFilter: ['disabled', 'aria-disabled'] });
          }
          return {
            stop() {
              const count = records.length + observer.takeRecords().length;
              observer.disconnect();
              return count;
            },
          };
        }, nodes);
        let mutations;
        try {
          await select(away, '600');
          equal((await readTiers()).desired_settings.values.away_idle_override_sec.value, 600);
          equal((await away.boundingBox(options)).width, width);
        } finally {
          mutations = await observer.evaluate((watch) => watch.stop());
          await observer.dispose();
          await Promise.all(nodes.map((node) => node.dispose()));
        }
        equal(mutations, 0);
      });

      const cautious = await check('tiers', 'Choose Cautious and see the core-confirmed preset', async () => {
        if (originalPreset === 'cautious') await selectPreset('balanced');
        await selectPreset('cautious');
        await visible(expander.getByText(/Cautious.* · after .*5 min/));
        equal((await readTiers()).desired_settings.values.drowsy_dwell_sec.value, 300);
        equal(await presetRadio('custom').count(), 0);
      });
      if (!cautious) return;

      const opened = await check('tiers', 'Open custom limits and check the three paired input rows', async () => {
        if (originalExpanded === 'false') await expander.click(options);
        for (const name of labels.pairs) {
          const inputs = control('group', name).getByRole('spinbutton');
          equal(await inputs.count(), 2);
          for (const input of await inputs.all()) await visible(input);
        }
        const busyCores = control('group', labels.pairs[2]);
        const busyCoresHelp = busyCores.locator('small').filter({ hasText: labels.busyCoresExample });
        await visible(busyCoresHelp);
        const busyCoresHelpId = await busyCoresHelp.getAttribute('id');
        for (const input of await busyCores.getByRole('spinbutton').all()) {
          const describedBy = (await input.getAttribute('aria-describedby')) ?? '';
          equal(describedBy.split(/\s+/).includes(busyCoresHelpId), true);
        }
        await visible(dwell);
        await visible(confirm);
        equal(await announcement.count(), 1);
      });
      if (!opened) return;
      if (extras) {
        await check('tiers', 'Capture the open custom limits', () =>
          capture('tiers', 'en', 'dark', `${page.viewportSize().width}-limits-open`));
      }

      const before = await readTiers();
      await check('tiers', 'An out-of-range blur describes the inline error and announces it', async () => {
        await enter.fill('51', options);
        await enter.press('Tab', options);
        await inlineError('Single-core load limit for entering Drowsy: enter a number from 5 to 50.',
          'enter a number from', enter);
        equal(await enter.inputValue(options), '15');
        equal((await readTiers()).revision, before.revision);
      });

      const gap = await check('tiers', 'Save focuses the gap error without committing', async () => {
        await enter.fill('45', options);
        await enter.press('Tab', options);
        await exit.fill('50', options);
        await save.click(options);
        await inlineError('Busiest core: Leave must be at least 10 percentage points higher than Enter.',
          'percentage points higher than Enter', exit);
        await focused(exit);
        equal((await readTiers()).revision, before.revision);
      });
      if (gap && extras) {
        await check('tiers', 'Capture the inline gap error', () =>
          capture('tiers', 'en', 'dark', `${page.viewportSize().width}-limits-gap`));
      }

      await check('tiers', 'Save custom limits in one core revision', async () => {
        await select(dwell, '600');
        await enter.fill('30', options);
        await enter.press('Tab', options);
        await exit.fill('55', options);
        await save.click(options);
        await waitForPreset('custom');
        await visible(expander.getByText('Modified', { exact: true }));
        const after = await readTiers();
        equal(after.revision, before.revision + 1);
        equal(after.desired_settings.values.drowsy_dwell_sec.value, 600);
        equal(after.desired_settings.values.drowsy_enter_core_pct.value, 30);
        equal(after.desired_settings.values.drowsy_exit_core_pct.value, 55);
      });

      if (extras) {
        await check('tiers', 'Capture the checked and disabled Custom preset and expanded limits', async () => {
          await waitForPreset('custom');
          equal(await presetRadio('custom').isDisabled(options), true);
          await capture('tiers-custom', 'en', 'dark', page.viewportSize().width);
        });
      }

      await check('tiers', 'Reset to inherited Balanced and clear the Modified note', async () => {
        await reset.click(options);
        await waitForPreset('balanced');
        await visible(expander.getByText(/Balanced.* · after .*2 min/));
        equal(await expander.getByText('Modified', { exact: true }).count(), 0);
        const { values } = (await readTiers()).desired_settings;
        equal(values.drowsy_dwell_sec.value, 120);
        for (const field of editedFields.slice(1)) equal(values[field].source_profile_id, 'defaults');
        equal(await reset.isDisabled(options), true);
      });
    } finally {
      if (await save.isVisible() && await save.isEnabled(options)) {
        await check('tiers', 'Clear an uncommitted draft before restoration', async () => {
          await reset.click(options);
          await waitForPreset('balanced');
        });
      }
      await check('tiers', 'Restore original Tiers values and inheritance', async () => {
        await restore();
        await waitForValue(away, 'value', originalAway);
        await waitForPreset(originalPreset);
      });
      await check('tiers', 'Restore original custom limits expansion', async () => {
        if (await expander.getAttribute('aria-expanded', options) !== originalExpanded) await expander.click(options);
        equal(await expander.getAttribute('aria-expanded', options), originalExpanded);
      });
    }
  }

  async function captureScaledFrenchTiers() {
    const labels = copy.fr;
    await check('tiers', 'Capture French custom limits at 600 and 480 px with 200% text', async () => {
      await navigate('tiers', 'fr');
      const expander = main.getByRole('button', { name: labels.customLimits, exact: true });
      const wasOpen = await expander.getAttribute('aria-expanded', options) === 'true';
      const font = await page.evaluate(() => {
        const style = document.documentElement.style;
        const old = [style.getPropertyValue('font-size'), style.getPropertyPriority('font-size')];
        style.setProperty('font-size', '200%');
        return old;
      });
      try {
        if (!wasOpen) await expander.click(options);
        for (const width of [600, 480]) {
          await page.setViewportSize({ width, height: report.defaultViewport.height });
          for (const label of labels.columns) {
            await main.getByText(label, { exact: true }).waitFor({ state: 'hidden', timeout });
          }
          for (const name of labels.pairs) {
            const pair = main.getByRole('group', { name, exact: true });
            for (const label of labels.directions) await visible(pair.getByText(label, { exact: true }));
          }
          await visible(main.locator('small').filter({ hasText: labels.busyCoresExample }));
          await visible(main.getByRole('combobox', { name: labels.confirm, exact: true }));
          await visible(main.getByRole('button', { name: labels.resetBalanced, exact: true }));
          equal(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth), true);
          await capture('tiers', 'fr', 'dark', `${width}-limits-text-200`);
        }
      } finally {
        await page.evaluate(([value, priority]) => {
          document.documentElement.style.setProperty('font-size', value, priority);
        }, font);
        if (!wasOpen && await expander.getAttribute('aria-expanded', options) === 'true') await expander.click(options);
      }
    }, { lang: 'fr', scheme: 'dark', textScale: '200%' });
  }

  page.on('console', onConsole);
  page.on('pageerror', onPageError);
  try {
    const ready = await check('window', 'Read the live viewport and destination', async () => {
      initialViewport = page.viewportSize();
      report.defaultViewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
      await visible(main.getByRole('heading', { level: 1 }));
      // The exploratory mock profile shows the whole navigation tree (src/exploration/index.ts) and
      // names the integrated Status and General pages Home and Settings. Only the integrated pages
      // are inspected here; the others are illustrative placeholders.
      exploratory = (await page.title()).includes('(Exploration)');
      if (exploratory) {
        copy.en.headings.status = 'Home';
        copy.en.headings.general = 'Settings';
        copy.fr.headings.status = 'Accueil';
        copy.fr.headings.general = 'Paramètres';
      }
      report.profile = exploratory ? 'exploratory' : 'conformance';
      initialLanguage = await documentLanguage();
      const initialHeading = (await main.getByRole('heading', { level: 1 }).textContent(options)).trim();
      const headings = copy[initialLanguage].headings;
      initialPage = Object.keys(headings).find((id) => headings[id] === initialHeading);
    });
    if (ready) {
      const mockReady = await check('window', 'Tauri bridge connects to the simulated mock core', async () => {
        equal(await page.evaluate(() => '__TAURI_INTERNALS__' in window), true);
        const snapshot = await readTiers();
        equal(snapshot.capability.simulated, true);
      });
      if (!mockReady) return report;
      await check('general', 'Read the original language preference', async () => {
        await navigate('general', initialLanguage);
        initialLocale = await locale.inputValue(options);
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
      if (await documentLanguage() === 'fr') {
        await matrix('fr');
        if (extras) await captureScaledFrenchTiers();
      }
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
        await locale.selectOption(initialLocale, options);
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
