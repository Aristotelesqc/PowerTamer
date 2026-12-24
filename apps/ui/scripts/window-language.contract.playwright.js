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
  const status = failures.length ? 'fail' : 'pass';
  return {
    status, failures, reports: [],
    summary: [...failures.map((line) => `FAIL ${line}`), ...passes.map((line) => `PASS ${line}`)],
  };
}
