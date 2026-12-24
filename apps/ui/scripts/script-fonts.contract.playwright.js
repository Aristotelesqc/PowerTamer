async (page) => {
  // The interface font of each script (#488): the text of a language uses the Windows font chosen
  // for it, in the body and in a title, and Latin letters beside it stay in Segoe UI. A computer
  // without one of these fonts reports it, and does not pass the check for it.
  const CASES = [
    ['zh-Hans', '设置直', 'Microsoft YaHei UI'], ['zh-CN', '设置直', 'Microsoft YaHei UI'],
    ['zh-Hant', '設定直', 'Microsoft JhengHei UI'], ['zh-TW', '設定直', 'Microsoft JhengHei UI'],
    ['zh-HK', '設定直', 'Microsoft JhengHei UI'], ['zh-MO', '設定直', 'Microsoft JhengHei UI'],
    ['ja', '設定直かな', 'Yu Gothic UI'], ['ja-XC', '設定直かな', 'Yu Gothic UI'],
    ['ko', '설정', 'Malgun Gothic'], ['th', 'การตั้งค่า', 'Leelawadee UI'], ['hi', 'सेटिंग्स', 'Nirmala UI'],
    ['lo', 'ການຕັ້ງຄ່າ', 'Leelawadee UI'], ['km', 'ការកំណត់', 'Leelawadee UI'],
    ['ta', 'அமைப்புகள்', 'Nirmala UI'], ['bn', 'সেটিংস', 'Nirmala UI'],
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

  // No font at all proves nothing.
  const only = (fonts, family) => fonts.length > 0 && fonts.every((name) => name.startsWith(family));
  const named = (fonts) => fonts.join(', ') || 'no font';

  await page.evaluate(() => {
    const probe = document.createElement('div');
    for (const [id, text] of [['script-font', ''], ['script-font-title', ''], ['script-font-alone', ''], ['script-font-latin', 'DELL 45']]) {
      const line = document.createElement('p');
      line.id = id;
      line.textContent = text;
      probe.append(line);
    }
    document.body.append(probe);
    document.querySelector('#script-font-title').style.fontFamily = 'var(--font-display)';
  });
  for (const [tag, sample, family] of CASES) {
    const chosen = await page.evaluate(([tag, sample, family]) => {
      document.documentElement.lang = tag;
      const text = document.querySelector('#script-font');
      const alone = document.querySelector('#script-font-alone');
      text.textContent = sample;
      document.querySelector('#script-font-title').textContent = sample;
      alone.textContent = sample;
      alone.style.fontFamily = `"${family}"`;
      return getComputedStyle(text).fontFamily;
    }, [tag, sample, family]);
    if (!chosen.includes(`"${family}"`)) failures.push(`${tag}: ${family} is not in ${chosen}`);
    const latin = await drawnWith('script-font-latin');
    if (!only(latin, 'Segoe UI')) failures.push(`${tag}: Latin letters drawn with ${named(latin)}`);
    const installed = await drawnWith('script-font-alone');
    if (!installed.length) failures.push(`${tag}: ${family} not measured, nothing was drawn`);
    else if (!only(installed, family)) missing.push(`${tag}: ${family} is not installed here, drawn with ${named(installed)}`);
    else {
      const [drawn, title] = [await drawnWith('script-font'), await drawnWith('script-font-title')];
      if (only(drawn, family) && only(title, family)) passes.push(`${tag}: ${named(drawn)}`);
      else failures.push(`${tag}: drawn with ${named(drawn)}, and ${named(title)} in a title, expected ${family}`);
    }
  }
  if (!passes.some((line) => !line.includes(': Segoe UI'))) failures.push('no script font could be checked');
  const status = failures.length ? 'fail' : 'pass';
  return {
    status, failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...missing.map((line) => `KNOWN unavailable: ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
