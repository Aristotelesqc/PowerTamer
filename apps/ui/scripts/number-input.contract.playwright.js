async (page, {
  geometry, revision, command,
  locales = ['en', 'fr'], widths = [960, 600], textScales = [1, 2],
} = {}) => {
  // NumberInput layout contract in the Tiers custom-limits editor (#202). Typing an
  // invalid draft (out of range, or not a number) and leaving it must not move any
  // number input, its unit, or the editor's header: validity feedback is shown
  // without reflowing the fields. Runs in the browser fixture (settings-pages.html)
  // and in the isolated WebView2 mock window (Capture-MockWindow.ps1 -GeometryTest).
  // The first and last inputs are measured; the draft is discarded with Escape and
  // the editor is left as found. Compose it first (README "Geometry harness").
  const { adapter } = geometry;
  const nav = page.getByRole('navigation');
  const main = page.getByRole('main');
  const heading = main.getByRole('heading', { level: 1 });
  const locale = page.locator('[data-setting="locale"]').getByRole('combobox');
  const initialViewport = page.viewportSize();
  const height = initialViewport?.height ?? 800;
  const reports = [];
  let initialLocale;

  async function go(index, width) {
    await page.setViewportSize({ width: Math.max(width, 960), height });
    await nav.getByRole('button').nth(index).click();
    await heading.waitFor();
    if (width < 960) await page.setViewportSize({ width, height });
  }

  async function setLocale(value) {
    await go(3, 960);
    if (await locale.inputValue() !== value) await locale.selectOption(value);
    await page.waitForFunction((value) => document.documentElement.lang === value, value);
  }

  async function setTextScale(scale) {
    await page.evaluate((scale) => {
      const style = document.documentElement.style;
      if (scale === 1) style.removeProperty('font-size');
      else style.setProperty('font-size', `${scale * 100}%`);
    }, scale);
  }

  try {
    await go(3, 960);
    initialLocale = await locale.inputValue();
    for (const lang of locales) {
      await setLocale(lang);
      for (const width of widths) {
        for (const scale of textScales) {
          await setTextScale(1);
          await go(1, width);
          await setTextScale(scale);
          const id = `${lang}-${width}${scale === 1 ? '' : `-text-${scale * 100}`}`;
          const expander = main.locator('.pt-expander').last();
          const header = expander.locator('.pt-expander-summary');
          const wasOpen = await header.getAttribute('aria-expanded') === 'true';
          if (!wasOpen) await header.click();
          await header.and(page.locator('[aria-expanded="true"]')).waitFor();
          const fields = expander.locator('input[type="number"]');
          const count = await fields.count();
          if (count < 2) {
            reports.push({ status: 'unavailable', summary: [`UNAVAILABLE number-input-${id}: fewer than two number inputs`] });
            if (!wasOpen) await header.click();
            await header.and(page.locator(`[aria-expanded="${wasOpen}"]`)).waitFor();
            continue;
          }
          const first = fields.first();
          const last = fields.last();
          const focusedLast = async () => { await last.focus(); };
          const original = await first.inputValue();
          const draft = (text) => async () => {
            await first.focus();
            await first.fill('');
            // Typed, not filled: a number input rejects a fill of non-numeric text.
            await first.pressSequentially(text);
          };
          const discard = async () => {
            await first.press('Escape');
            await last.focus();
          };
          reports.push(await adapter.run({
            page,
            scenario: `number-input-${id}`,
            component: 'NumberInput in the Tiers custom limits',
            subjects: {
              header,
              first,
              last,
              body: expander.locator('.pt-expander-content'),
              firstCell: first.locator('xpath=ancestor::*[contains(@class,"value-unit")][1]'),
              lastCell: last.locator('xpath=ancestor::*[contains(@class,"value-unit")][1]'),
              frames: adapter.all(expander.locator('.pt-number-frame')),
            },
            states: [
              { name: 'valid', apply: focusedLast },
              { name: 'out-of-range', apply: draft('99999') },
              { name: 'not-a-number', apply: draft('e') },
              { name: 'discarded', apply: discard },
            ],
            invariants: [
              {
                id: 'header-bounds-stable', kind: 'stable-bounds', subject: 'header',
                // Known remaining shift (#213): the header note appears and may wrap. Reserving
                // it widened the header and wrapped the title (native review of fe95091), so it
                // is declared, not hidden, until the header layout is redesigned.
                exceptions: [{ property: 'height', reason: 'The "Unsaved limits" note appears in the header and may wrap.' },
                  { property: 'y', reason: 'Content above the editor may change height.' }],
              },
              ...['first', 'last', 'firstCell', 'lastCell'].map((subject) => ({
                id: `${subject}-bounds-stable`, kind: 'stable-bounds', subject,
                exceptions: [{ property: 'y', reason: 'The header note may wrap and move the whole editor down (#213).' }],
              })),
              // Position relative to the editor body, which moves with the header: strict, so a
              // reserved error line that stops reserving enough shows here (#213).
              ...['first', 'last'].map((subject) => ({
                id: `${subject}-inset-in-body-stable`, kind: 'stable-inset', container: 'body', subject, edges: ['top'],
              })),
              { id: 'number-frames-min-height', kind: 'min-size', group: 'frames', height: 32 },
            ],
            revision,
            command,
          }));
          // Leave the editor as found; a failure here must surface, not hide a dirty state.
          await first.press('Escape');
          if (await first.inputValue() !== original) await first.fill(original);
          await last.focus();
          if (!wasOpen) await header.click();
          await header.and(page.locator(`[aria-expanded="${wasOpen}"]`)).waitFor();
        }
      }
    }
  } finally {
    await setTextScale(1);
    if (initialLocale !== undefined) await setLocale(initialLocale).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport);
  }
  const status = reports.length && reports.every(({ status }) => status === 'pass') ? 'pass'
    : reports.some(({ status }) => status === 'fail') ? 'fail' : 'unavailable';
  return { status, summary: reports.flatMap((report) => report.summary), reports };
}
