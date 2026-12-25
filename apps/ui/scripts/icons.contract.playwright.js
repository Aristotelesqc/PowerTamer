async (page, { artifactDir } = {}) => {
  // The shared icons (#537). Each symbol is drawn by the Windows font, on a host that has it. Under
  // the window's rule for images, each drawing gives the same picture as its SVG placed in the page,
  // at the size in use and at 100, 150 and 200 % display scale. From right to left, the icons that
  // show a direction are mirrored, and only those.
  // In each component that shows one, the icon has the size of its slot and the color of the text
  // around it, also under the pointer, disabled and in high contrast. With `artifactDir` it saves
  // screenshots.
  const icon = '[data-ui-component="icon"]';
  const url = new URL(page.url());
  const failures = [];
  const passes = [];
  const notes = [];
  const expect = (condition, line) => (condition ? passes : failures).push(line);

  await page.route((target) => target.pathname.endsWith('/harness/lab.html'), async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), 'content-security-policy': "img-src 'self'" } });
  });
  await page.goto(url.href);

  // Shows one lab entry, as the workbench does: the page is its own parent here.
  async function show(component, view, props = {}) {
    await page.evaluate((data) => window.postMessage(data, location.origin), { type: 'pt-lab', component, props, view });
    await page.locator(view === 'matrix' ? `table[data-lab-matrix="${component}"]` : 'main[data-lab-view="interactive"] > *').first().waitFor();
  }

  // 1. The symbols and the drawings.
  const { symbols, names, directional } = await page.evaluate(async () => {
    const { SYMBOLS, EXPLORATORY_SYMBOLS, EXPLORATORY_DRAWINGS, DIRECTIONAL_ICONS } = await import('/src/icons.ts');
    return { symbols: { ...SYMBOLS, ...EXPLORATORY_SYMBOLS }, names: [...EXPLORATORY_DRAWINGS], directional: [...DIRECTIONAL_ICONS] };
  });
  const all = [...Object.keys(symbols), ...names];
  await show('Icon', 'interactive', { name: 'all', size: 20 });
  const shown = await page.locator(`[data-lab-icon] ${icon}`).evaluateAll((nodes) => nodes.map((node) => node.textContent || node.style.getPropertyValue('--icon')));
  expect(JSON.stringify(shown) === JSON.stringify([...Object.values(symbols), ...names.map((name) => `var(--icon-${name})`)]), `the lab shows the ${all.length} icons`);

  const session = await page.context().newCDPSession(page);
  await session.send('DOM.enable');
  await session.send('CSS.enable');
  // The probe asks for the font without our stylesheet: it says whether this host has it.
  await page.evaluate(() => {
    const probe = document.createElement('span');
    probe.id = 'font-probe';
    probe.style.fontFamily = '"Segoe Fluent Icons"';
    probe.textContent = '\uE70D';
    document.body.append(probe);
  });
  const { root } = await session.send('DOM.getDocument');
  const nodesOf = async (selector) => (await session.send('DOM.querySelectorAll', { nodeId: root.nodeId, selector })).nodeIds;
  const fontOf = async (nodeId) => (await session.send('CSS.getPlatformFontsForNode', { nodeId })).fonts.map(({ familyName }) => familyName).join(' + ') || 'none';
  const probed = await fontOf((await nodesOf('#font-probe'))[0]);
  await page.evaluate(() => document.querySelector('#font-probe').remove());
  const nodeIds = await nodesOf('[data-lab-icon] .pt-symbol > span');
  const fonts = new Set();
  for (const nodeId of nodeIds) fonts.add(await fontOf(nodeId));
  const layers = Object.values(symbols).join('').length;
  if (probed === 'Segoe Fluent Icons') {
    expect(nodeIds.length === layers && fonts.size === 1 && fonts.has(probed), `the ${layers} characters are drawn by ${[...fonts].join(', ')}`);
  } else notes.push(`this host has no Segoe Fluent Icons (${probed}): the symbols are not judged here`);

  for (const dir of ['ltr', 'rtl']) {
    const mirrored = await page.evaluate((dir) => {
      const before = document.documentElement.dir;
      document.documentElement.dir = dir;
      const found = [...document.querySelectorAll('[data-lab-icon]')].filter((item) => getComputedStyle(item.querySelector('[data-ui-component="icon"]')).scale === '-1 1')
        .map((item) => item.dataset.labIcon);
      document.documentElement.dir = before;
      return found;
    }, dir);
    const wanted = dir === 'rtl' ? directional : [];
    expect(JSON.stringify(mirrored.toSorted()) === JSON.stringify(wanted.toSorted()), `${dir}: mirrored icons: ${mirrored.join(', ') || 'none'}`);
  }

  // Only the sizes in use count: at some others the browser smooths the edges of a mask and of an
  // inline SVG differently.
  const SIZES = {
    fan: [20], 'curve-graph': [16, 20], 'curve-mix': [20], 'sensor-mix': [20], 'sensor-average': [20],
  };
  expect(JSON.stringify(Object.keys(SIZES).toSorted()) === JSON.stringify(names.toSorted()), 'every drawing has its sizes');
  const sizes = [...new Set(Object.values(SIZES).flat())].toSorted((a, b) => a - b);
  const inUse = (name, size) => SIZES[name]?.includes(size);
  const CELL = 40;
  for (const scale of [1, 1.5, 2]) {
    await session.send('Emulation.setDeviceMetricsOverride', { width: 960, height: 800, deviceScaleFactor: scale, mobile: false });
    for (const size of sizes) {
      await page.evaluate(async ({ names, size, CELL }) => {
        document.querySelector('#icon-pairs')?.remove();
        const board = document.createElement('div');
        board.id = 'icon-pairs';
        board.style.cssText = `position: fixed; inset: 0 auto auto 0; inline-size: ${names.length * CELL}px; block-size: ${2 * CELL}px; background: white; color: black; z-index: 9`;
        const cell = (column, row, content) => {
          const box = document.createElement('div');
          box.style.cssText = `position: absolute; left: ${column * CELL}px; top: ${row * CELL}px; width: ${size}px; height: ${size}px`;
          box.append(content);
          board.append(box);
        };
        await Promise.all(names.map(async (name, column) => {
          const mask = document.createElement('span');
          mask.className = 'pt-icon';
          mask.style.setProperty('--icon', `var(--icon-${name})`);
          cell(column, 0, mask);
          const file = await (await fetch(`/src/icons/${name}.svg`)).text();
          const svg = document.importNode(new DOMParser().parseFromString(file, 'image/svg+xml').documentElement, true);
          svg.style.cssText = 'display: block; width: 100%; height: 100%';
          cell(column, 1, svg);
          const image = new Image();
          image.src = `/src/icons/${name}.svg`;
          await image.decode();
        }));
        document.body.append(board);
        await new Promise((done) => { requestAnimationFrame(() => requestAnimationFrame(done)); });
      }, { names, size, CELL });
      // Taken by the browser itself: page.screenshot keeps the scale the page was opened with.
      const { data: shot } = await session.send('Page.captureScreenshot', {
        format: 'png', clip: { x: 0, y: 0, width: names.length * CELL, height: 2 * CELL, scale: 1 },
      });
      const compared = await page.evaluate(async ({ png, names, CELL }) => {
        const bytes = Uint8Array.from(atob(png), (char) => char.charCodeAt(0));
        const bitmap = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
        context.drawImage(bitmap, 0, 0);
        const side = bitmap.height / 2;
        const ratio = side / CELL;
        const ink = (column, row) => context.getImageData(column * side, row * side, side, side).data.filter((_, index) => index % 4 === 0);
        return { ratio, icons: names.map((name, column) => {
          const [mask, svg] = [ink(column, 0), ink(column, 1)];
          let most = 0;
          let sum = 0;
          let drawn = 0;
          mask.forEach((value, index) => {
            const gap = Math.abs(value - svg[index]);
            most = Math.max(most, gap);
            sum += gap;
            drawn += 255 - svg[index];
          });
          return { name, most, share: drawn ? sum / drawn : Infinity };
        }) };
      }, { png: shot, names, CELL });
      const where = `${size} px at ${scale * 100} %`;
      expect(compared.ratio === scale, `${where}: the picture has the display scale (${compared.ratio})`);
      const judged = compared.icons.filter(({ name }) => inUse(name, size));
      for (const { name, most, share } of judged) {
        expect(most <= 16 && share <= 0.02, `${name}, ${where}: same drawing (largest gap ${most} of 255, ${(share * 100).toFixed(1)} % of the ink)`);
      }
      const worst = judged.toSorted((a, b) => b.most - a.most)[0];
      notes.push(`${where}: largest gap ${worst.most} of 255 (${worst.name})`);
    }
  }
  await session.send('Emulation.clearDeviceMetricsOverride');
  await page.evaluate(() => document.querySelector('#icon-pairs').remove());

  // 2. The sizes and the colors.
  const SLOTS = {
    Disclosure: { '.pt-disclosure-chevron': 12 },
    SettingsExpander: { '.pt-expander-chevron': 12, '.pt-expander-icon': 20 },
    PopupMenu: { '.pt-menu-chevron': 12 },
    NumberInput: { '.pt-number-chevron': 12 },
    InfoBar: { '.pt-infobar-icon': 16 },
    NavigationView: { '.pt-nav-icon': 16 },
    SettingsCard: { '.pt-card-icon': 20, '.pt-card-v2-icon': 20 },
  };
  const measure = async (scope, slot, size, line) => {
    const boxes = await page.locator(`${scope} ${slot} > ${icon}`).evaluateAll((nodes) => nodes.map((node) => {
      const { width, height } = node.getBoundingClientRect();
      // A character is as large as its slot, and centered in it.
      const layers = [...node.children].map((layer) => {
        const box = layer.getBoundingClientRect();
        const off = Math.max(Math.abs(box.x + box.width / 2 - (node.getBoundingClientRect().x + width / 2)), Math.abs(box.y + box.height / 2 - (node.getBoundingClientRect().y + height / 2)));
        return `${getComputedStyle(layer).fontSize}${off > 0.5 ? ` off by ${off}` : ''}`;
      });
      return [`${width} × ${height}`, ...layers].join(', ');
    }));
    const wrong = [...new Set(boxes)].filter((box) => box.split(', ').some((part, index) => part !== (index ? `${size}px` : `${size} × ${size}`)));
    expect(boxes.length > 0 && wrong.length === 0, `${line} ${slot}: ${boxes.length} icon(s) of ${size} px${wrong.length ? `, except ${wrong.join('; ')}` : ''}`);
  };
  const gaps = (scope) => page.locator(`${scope} ${icon}:visible`).evaluateAll((nodes) => ({
    count: nodes.length,
    wrong: nodes.flatMap((node) => {
      const text = getComputedStyle(node.parentElement).color;
      const [first, second] = node.children;
      const own = first ? getComputedStyle(first).color : getComputedStyle(node).backgroundColor;
      return [
        ...(own === text ? [] : [`${own} beside ${text}`]),
        // The symbol on a severity circle has to stand out from the circle.
        ...(second && getComputedStyle(second).color === own ? [`${own} on itself`] : []),
      ];
    }),
  }));
  // A control fades from one color to the next: the colors are read once it has settled.
  const settle = () => page.evaluate(async () => {
    const fades = document.getAnimations().filter((animation) => Number.isFinite(animation.effect.getComputedTiming().endTime));
    await Promise.allSettled(fades.map((animation) => animation.finished));
  });
  const judge = async (scope, line) => {
    await settle();
    const { count, wrong } = await gaps(scope);
    expect(count > 0 && wrong.length === 0, `${line}: ${count} icon(s) in the color of their text${wrong.length ? `, except ${[...new Set(wrong)].join('; ')}` : ''}`);
  };
  await page.setViewportSize({ width: 1400, height: 1000 });
  for (const colorScheme of ['light', 'dark']) {
    for (const forcedColors of ['none', 'active']) {
      const theme = `${colorScheme}${forcedColors === 'active' ? ', high contrast' : ''}`;
      await page.emulateMedia({ colorScheme, forcedColors, reducedMotion: 'reduce' });
      for (const [component, slots] of Object.entries(SLOTS)) {
        await show(component, 'matrix');
        for (const [slot, size] of Object.entries(slots)) await measure('table', slot, size, `${component}, ${theme},`);
        await judge('table', `${component}, ${theme}`);
        if (artifactDir) await page.screenshot({ path: `${artifactDir}/icons-${component}-${colorScheme}-${forcedColors}.png`, fullPage: true });
        const controls = page.locator(`table button:has(${icon}):visible`);
        for (let index = 0; index < await controls.count(); index += 1) {
          await controls.nth(index).hover({ force: true });
          await judge('table', `${component}, ${theme}, pointer on control ${index + 1}`);
        }
        await page.mouse.move(0, 0);
      }
      await show('PopupMenu', 'interactive', { variant: 'standard', disabled: false });
      await page.locator('.pt-menu-anchor button').first().click();
      const checked = page.locator('.pt-menu-item[aria-checked="true"]');
      await checked.waitFor();
      await measure('.pt-menu', '.pt-menu-mark', 12, `open menu, ${theme},`);
      await judge('.pt-menu', `open menu, ${theme}`);
      await checked.hover();
      await judge('.pt-menu', `open menu, ${theme}, pointer on the checked item`);
      if (artifactDir) await page.screenshot({ path: `${artifactDir}/icons-open-menu-${colorScheme}-${forcedColors}.png` });
      // The arrow goes from the button into the open menu.
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press((await checked.locator('.pt-menu-label').textContent()).trim()[0]);
      expect(await checked.evaluate((node) => node === document.activeElement), `open menu, ${theme}: the first letter of the checked item reaches it`);
      await page.keyboard.press('Escape');
    }
  }

  const status = failures.length ? 'fail' : 'pass';
  return {
    status, failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...notes.map((line) => `KNOWN ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
