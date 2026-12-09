async (page) => {
  const origin = new URL(page.url()).origin;
  const group = page.getByRole('radiogroup');
  const radios = group.getByRole('radio');

  async function check(condition, message) {
    if (!await condition) throw new Error(message);
  }

  for (const locale of ['en', 'fr']) {
    await page.goto(`${origin}/?preview=primitives&lang=${locale}`);
    const first = radios.nth(0);
    const unavailable = radios.nth(1);
    const last = radios.nth(2);
    await check(first.isChecked(), 'Initial selection must be checked');
    await check(unavailable.isDisabled(), 'Unavailable option must be disabled');
    await check((await first.ariaSnapshot()).includes(locale === 'fr' ? 'Équilibrer' : 'Balance'),
      'Radio accessible name must be localized');
    const description = await first.getAttribute('aria-describedby');
    await check(page.locator(`[id="${description}"]`).isVisible(), 'Radio description must be visible');

    await first.focus();
    await first.press('ArrowDown');
    await check(last.isChecked(), 'Arrow navigation must skip the unavailable option');
    await check(last.evaluate((input) => input === document.activeElement && input.matches(':focus-visible')),
      'Keyboard selection must keep visible focus');
    await last.press('ArrowUp');
    await check(first.isChecked(), 'Arrow up must select the previous enabled option');
    await last.focus();
    await last.press('Space');
    await check(last.isChecked(), 'Space must select the focused option');
    await first.locator('..').click();
    await check(first.isChecked(), 'Clicking the label must select its radio');
    await first.press('Tab');
    await check(group.evaluate((fieldset) => !fieldset.contains(document.activeElement)),
      'Tab must leave the group');

    for (const colorScheme of ['light', 'dark']) {
      for (const forcedColors of ['none', 'active']) {
        await page.emulateMedia({ colorScheme, forcedColors, reducedMotion: 'reduce' });
        for (const width of [480, 600]) {
          await page.setViewportSize({ width, height: 900 });
          await group.evaluate((fieldset) => { fieldset.style.zoom = '2'; });
          await check(group.evaluate((fieldset) => fieldset.scrollWidth <= fieldset.clientWidth + 1
            && Array.from(fieldset.querySelectorAll('label')).every((label) =>
              label.scrollWidth <= label.clientWidth + 1 && label.scrollHeight <= label.clientHeight + 1)),
          `Radio title or description clipped at ${width}px, ${locale}, ${colorScheme}, ${forcedColors}`);
          const paints = await first.evaluate((input) => ({
            ring: getComputedStyle(input).backgroundColor,
            dot: getComputedStyle(input, '::before').backgroundColor,
            scale: getComputedStyle(input, '::before').scale,
            seconds: getComputedStyle(input, '::before').transitionDuration,
          }));
          await check(paints.ring !== paints.dot && paints.scale === '1' && paints.seconds === '0s',
            `Selected dot must remain distinct with motion reduced: ${JSON.stringify(paints)} (${locale}, ${colorScheme}, ${forcedColors})`);
        }
      }
    }
  }
  return 'RadioGroup passed EN/FR navigation, pointer and keyboard selection, disabled options, light/dark, forced colors, reduced motion, and wrapping at 200% and 480/600px.';
}
