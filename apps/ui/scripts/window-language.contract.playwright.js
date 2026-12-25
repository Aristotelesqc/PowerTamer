async (page) => {
  // The window speaks the language of its tag and formats with its region, however the tag is
  // written (#506). The rule itself is in languages.test.mjs; this is its use in the window.
  const failures = [];
  const passes = [];
  const expect = (condition, text) => (condition ? passes : failures).push(text);
  const show = (tag) => page.evaluate(async (tag) => {
    const { formatNumber, setLocale } = await import('/src/i18n.svelte.ts');
    if (tag) setLocale(tag);
    return `${document.documentElement.lang} ${formatNumber(1.5)}`;
  }, tag);

  // The page opens with ?system=fr_CA.
  await page.getByRole('main').getByRole('heading', { level: 1 }).waitFor();
  expect(await show() === 'fr 1,5', 'the Windows language fr_CA opens the window in French');
  for (const [tag, expected] of [['en-US', 'en 1.5'], ['fr-CA-u-hc-h23', 'fr 1,5'], ['de-DE', 'en 1,5'], ['fr-12', 'en 1.5']]) {
    const shown = await show(tag);
    expect(shown === expected, `${tag} shows ${expected} (${shown})`);
  }
  const counted = await page.evaluate(async () => {
    const { amount, setLocale } = await import('/src/i18n.svelte.ts');
    setLocale('en');
    const number = amount(1.0001);
    return `${number} ${number.opts.maximumSignificantDigits}`;
  });
  expect(counted === '1.0001 21', `a counted number keeps its digits for its plural form (${counted})`);
  const list = await page.evaluate(async () => {
    const { formatList, setLocale } = await import('/src/i18n.svelte.ts');
    setLocale('en');
    return formatList(['A (1)', 'B']);
  });
  expect(list === '\u2068A (1)\u2069, \u2068B\u2069', `each name of a list is isolated (${list})`);
  // An English text in a French page, where a message is missing, is no text of the pseudo-language.
  const fallback = await page.evaluate(async () => {
    const { createBundle, resolve, setLocale, setPseudoLanguage } = await import('/src/i18n.svelte.ts');
    const english = createBundle('en', 'message = Text');
    setPseudoLanguage({ tag: 'ar-XB', direction: 'rtl', transform: (text) => `<${text}>` });
    const shown = ['en', 'fr', 'en'].map((tag) => {
      setLocale(tag);
      return `${document.documentElement.lang} ${document.documentElement.dir} ${resolve(english, 'message')}`;
    });
    setPseudoLanguage(undefined);
    return shown.join(', ');
  });
  expect(fallback === 'ar-XB rtl <Text>, fr ltr Text, ar-XB rtl <Text>',
    `a pseudo-language stays out of a page in French (${fallback})`);
  const status = failures.length ? 'fail' : 'pass';
  return {
    status, failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
