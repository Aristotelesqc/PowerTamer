async (page, { routes = ['general', 'keepAwake', 'status'] } = {}) => {
  // Navigation motion contract (#338). With reduced motion off: the first render plays
  // no entrance; a navigation pane selection moves the selection pill (one Web Animation
  // on the new item's ::before) and slides the page header and rows in; a quick A -> B -> A
  // leaves only the animations of the item selected now. With reduced motion turned on
  // mid-move, every scripted animation settles at once and the pill rests on the selected
  // item; with reduced motion on, a selection plays nothing. Effective durations follow the
  // tokens, also when they are written in seconds as the release minifier writes them
  // (`.6s`), which the dev server never serves. The geometry adapter forces
  // reduced motion, so this contract drives the media feature itself and returns its own
  // checks instead of geometry reports. Browser timing only: never visual evidence of the
  // Windows app.
  const nav = page.getByRole('navigation').first();
  const heading = page.getByRole('main').getByRole('heading', { level: 1 });
  const initialViewport = page.viewportSize();
  const summary = [];
  const check = (ok, line) => summary.push(`${ok ? 'PASS' : 'FAIL'} ${line}`);
  const [first, second, third] = routes;

  // Scripted animations only: CSS transitions and animations are left out.
  const running = () => page.evaluate(() => document.getAnimations()
    .filter((animation) => !(animation instanceof CSSTransition) && !(animation instanceof CSSAnimation))
    .filter((animation) => animation.playState === 'running')
    .map((animation) => ({
      route: animation.effect?.target?.dataset?.routeId ?? null,
      part: animation.effect?.target?.classList?.contains('rows') ? 'rows'
        : animation.effect?.target?.classList?.contains('page-header') ? 'page-header' : null,
      pseudo: animation.effect?.pseudoElement ?? null,
    })));
  // Effective durations of the running scripted animations, in ms.
  const durations = () => page.evaluate(() => {
    const scripted = document.getAnimations()
      .filter((animation) => !(animation instanceof CSSTransition) && !(animation instanceof CSSAnimation))
      .filter((animation) => animation.playState === 'running');
    const timing = (list) => list.map((animation) => animation.effect.getComputedTiming().duration);
    return {
      pill: timing(scripted.filter((animation) => animation.effect?.pseudoElement === '::before')),
      page: timing(scripted.filter((animation) => !animation.effect?.pseudoElement)),
    };
  });
  const all = (list, ms) => list.length > 0 && list.every((value) => Math.abs(value - ms) < 0.5);
  const pills = (list) => list.filter(({ pseudo }) => pseudo === '::before');
  const pageParts = (list) => list.filter(({ part }) => part !== null);
  const settled = (timeout) => page.waitForFunction(() => !document.getAnimations()
    .some((animation) => !(animation instanceof CSSTransition) && !(animation instanceof CSSAnimation)
      && animation.playState === 'running'), null, { timeout }).then(() => true, () => false);
  const select = async (route) => {
    await nav.locator(`[data-route-id="${route}"]`).click();
    await nav.locator(`[data-route-id="${route}"][aria-current="page"]`).waitFor();
    await heading.waitFor();
  };
  const started = () => page.waitForFunction(() => document.getAnimations()
    .some((animation) => animation.effect?.pseudoElement === '::before' && animation.playState === 'running'),
  null, { timeout: 500 }).then(() => true, () => false);

  try {
    await page.setViewportSize({ width: 1024, height: 800 });
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await page.reload();
    await heading.waitFor();
    check((await running()).length === 0, 'first render plays no scripted animation');

    await select(second);
    const moved = await started();
    const ordinary = await running();
    const asWritten = await durations();
    check(moved && pills(ordinary).length === 1 && pills(ordinary)[0].route === second,
      `selecting ${second} moves the pill once, on ${second}`);
    check(pageParts(ordinary).length === 2, `selecting ${second} slides the page header and rows in`);
    check(all(asWritten.pill, 600) && all(asWritten.page, 250),
      `the pill runs 600 ms and the page 250 ms (got ${JSON.stringify(asWritten)})`);
    check(await settled(2000), 'the ordinary selection settles');

    // The release bundle's minified CSS writes the tokens in seconds.
    const tokens = { '--motion-duration-indicator': '.6s', '--motion-duration-indicator-stretch': '.2s',
      '--motion-duration-slow': '.25s' };
    await page.evaluate((values) => {
      for (const [name, value] of Object.entries(values)) document.documentElement.style.setProperty(name, value);
    }, tokens);
    await select(first);
    await started();
    const minified = await durations();
    await page.evaluate((names) => {
      for (const name of names) document.documentElement.style.removeProperty(name);
    }, Object.keys(tokens));
    check(all(minified.pill, 600) && all(minified.page, 250),
      `with the tokens in seconds (.6s, .25s) the durations stay 600 ms and 250 ms (got ${JSON.stringify(minified)})`);
    check(await settled(2000), 'the selection with tokens in seconds settles');
    await select(second);
    check(await settled(2000), 'the return selection settles');

    await select(third);
    await select(second);
    const back = await running();
    check(pills(back).length <= 1 && pills(back).every(({ route }) => route === second),
      `a quick ${second} -> ${third} -> ${second} leaves only the pill of ${second}`);
    check(pageParts(back).length <= 2, 'a quick A -> B -> A leaves one entrance per page part');
    check(await settled(2000), 'the quick A -> B -> A settles');

    await select(first);
    const midway = await started();
    await page.emulateMedia({ reducedMotion: 'reduce' });
    check(midway && await settled(300), 'turning on reduced motion mid-move settles every scripted animation at once');
    const rest = await page.evaluate((route) => {
      const item = document.querySelector(`nav [data-route-id="${route}"][aria-current="page"]`);
      if (!item) return null;
      const style = getComputedStyle(item, '::before');
      return { translate: style.translate, scale: style.scale };
    }, first);
    check(rest !== null && rest.translate === 'none' && rest.scale === 'none',
      `the pill rests on ${first} after reduced motion settles it`);

    await select(second);
    check((await running()).length === 0, 'with reduced motion on, a selection plays no scripted animation');
  } catch (error) {
    check(false, `motion contract error: ${String(error?.message ?? error).slice(0, 300)}`);
  } finally {
    await page.emulateMedia({ reducedMotion: null }).catch(() => {});
    if (initialViewport) await page.setViewportSize(initialViewport).catch(() => {});
  }
  const status = summary.length && summary.every((line) => line.startsWith('PASS')) ? 'pass' : 'fail';
  return { status, summary, reports: [] };
}
