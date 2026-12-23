async (page) => {
  // The interface font of each script (#488): the text of a language uses the Windows font chosen
  // for it, Latin letters beside it stay in Segoe UI, and no character is left without a glyph.
  // A computer without one of these optional fonts reports it, and does not pass the check for it.
  const CASES = [
    ['zh-Hans', '设置直', 'Microsoft YaHei UI'], ['zh-CN', '设置直', 'Microsoft YaHei UI'],
    ['zh-Hant', '設定直', 'Microsoft JhengHei UI'], ['zh-TW', '設定直', 'Microsoft JhengHei UI'],
    ['ja', '設定直かな', 'Yu Gothic UI'], ['ja-XC', '設定直かな', 'Yu Gothic UI'],
    ['ko', '설정', 'Malgun Gothic'], ['th', 'การตั้งค่า', 'Leelawadee UI'], ['hi', 'सेटिंग्स', 'Nirmala UI'],
    ['ar', 'الإعدادات', 'Segoe UI'], ['he', 'הגדרות', 'Segoe UI'], ['ru', 'Настройки', 'Segoe UI'],
  ];
  const failures = [];
  const passes = [];
  const missing = [];
  const session = await page.context().newCDPSession(page);
  await session.send('DOM.enable');
  await session.send('CSS.enable');

  // The fonts that really drew an element, as Chrome reports them.
  async function drawnWith(id) {
    const { root } = await session.send('DOM.getDocument', { depth: 0 });
    const { nodeId } = await session.send('DOM.querySelector', { nodeId: root.nodeId, selector: `#${id}` });
    return (await session.send('CSS.getPlatformFontsForNode', { nodeId })).fonts.map(({ familyName }) => familyName);
  }

  await page.evaluate(() => {
    const probe = document.createElement('div');
    probe.innerHTML = '<p id="script-font"></p><p id="script-font-alone"></p><p id="script-font-latin">DELL 45</p>';
    document.body.append(probe);
  });
  for (const [tag, sample, family] of CASES) {
    const chosen = await page.evaluate(([tag, sample, family]) => {
      document.documentElement.lang = tag;
      const text = document.querySelector('#script-font');
      const alone = document.querySelector('#script-font-alone');
      text.textContent = sample;
      alone.textContent = sample;
      alone.style.fontFamily = `"${family}"`;
      return getComputedStyle(text).fontFamily;
    }, [tag, sample, family]);
    if (!chosen.includes(`"${family}"`)) failures.push(`${tag}: ${family} is not in ${chosen}`);
    const installed = await drawnWith('script-font-alone');
    if (!installed.every((name) => name.startsWith(family))) {
      missing.push(`${tag}: ${family} is not installed here, drawn with ${installed.join(', ')}`);
      continue;
    }
    const drawn = await drawnWith('script-font');
    if (drawn.length && drawn.every((name) => name.startsWith(family))) passes.push(`${tag}: ${drawn.join(', ')}`);
    else failures.push(`${tag}: drawn with ${drawn.join(', ') || 'no font'}, expected ${family}`);
    const latin = await drawnWith('script-font-latin');
    if (!latin.every((name) => name.startsWith('Segoe UI'))) failures.push(`${tag}: Latin letters drawn with ${latin.join(', ')}`);
  }
  if (!passes.length) failures.push('no script font could be checked');
  const status = failures.length ? 'fail' : 'pass';
  return {
    status, failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...missing.map((line) => `KNOWN unavailable: ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
