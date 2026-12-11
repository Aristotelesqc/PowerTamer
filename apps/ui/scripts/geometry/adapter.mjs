// Thin Playwright adapter for the UI layout harness (#205).
//
// It settles states, extracts measurements from locators and hands plain data to
// the geometry core, which evaluates invariants and builds the report. It works on
// any Playwright page: a browser fixture, or the isolated WebView2 mock window
// attached over CDP by the existing review scripts.
//
// Like core.mjs, everything lives inside one factory so compose.mjs can inline it
// into a Playwright CLI run-code file. Do not import anything here.

export function createPlaywrightAdapter(core) {
  const SETTLE_TIMEOUT_MS = 2500;

  // Runs in the page. Waits until no finite animation or transition runs on the
  // element, its subtree or its ancestors, then for two animation frames. Infinite
  // animations (a busy spinner) are steady states: they are counted, not awaited.
  async function settleInPage(element, timeout) {
    const frame = () => new Promise((resolve) => requestAnimationFrame(() => resolve()));
    const related = (animation) => {
      const target = animation.effect?.target;
      if (!target) return false;
      return element.contains(target) || target.contains(element);
    };
    const finite = (animation) => animation.effect?.getComputedTiming().endTime !== Infinity;
    const busy = () => document.getAnimations()
      .filter((animation) => related(animation) && ['running', 'pending'].includes(animation.playState));
    const deadline = performance.now() + timeout;
    let running = busy().filter(finite);
    while (running.length) {
      if (performance.now() > deadline) {
        throw new Error(`state did not settle within ${timeout} ms: ${running.length} animation(s) still running`);
      }
      await Promise.race([
        Promise.allSettled(running.map((animation) => animation.finished)),
        new Promise((resolve) => setTimeout(resolve, 50)),
      ]);
      running = busy().filter(finite);
    }
    await frame();
    await frame();
    return { infiniteAnimations: busy().length };
  }

  // Runs in the page. Border box in CSS px, in scroll-content coordinates: the
  // viewport rect plus the scroll offsets of every ancestor (the document
  // included), so scrolling a control into view is not a displacement. The raw
  // viewport rect is kept too, with padding and the element's own scroll metrics.
  function measureInPage(element) {
    const box = element.getBoundingClientRect();
    const style = getComputedStyle(element);
    const px = (value) => Number.parseFloat(value) || 0;
    let scrollX = 0;
    let scrollY = 0;
    for (let node = element.parentElement; node; node = node.parentElement) {
      scrollX += node.scrollLeft;
      scrollY += node.scrollTop;
    }
    if (document.scrollingElement !== document.documentElement) {
      scrollX += window.scrollX;
      scrollY += window.scrollY;
    }
    return {
      rect: { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height },
      viewportRect: { x: box.x, y: box.y, width: box.width, height: box.height },
      padding: {
        top: px(style.paddingTop), right: px(style.paddingRight),
        bottom: px(style.paddingBottom), left: px(style.paddingLeft),
      },
      border: {
        top: px(style.borderTopWidth), right: px(style.borderRightWidth),
        bottom: px(style.borderBottomWidth), left: px(style.borderLeftWidth),
      },
      scroll: {
        scrollWidth: element.scrollWidth, clientWidth: element.clientWidth,
        scrollHeight: element.scrollHeight, clientHeight: element.clientHeight,
      },
    };
  }

  function environmentInPage() {
    const root = document.documentElement;
    const rootSize = Number.parseFloat(getComputedStyle(root).fontSize);
    return {
      viewport: { width: innerWidth, height: innerHeight },
      devicePixelRatio,
      // Root font size relative to the 16 px default; 2 for the 200 % text checks.
      textScale: Number.isFinite(rootSize) ? Math.round((rootSize / 16) * 1000) / 1000 : null,
      theme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light',
      locale: root.lang || null,
      runtime: globalThis.chrome?.webview ? 'webview2' : 'browser',
      userAgent: navigator.userAgent,
    };
  }

  async function prepare(page) {
    await page.emulateMedia({ reducedMotion: 'reduce' });
  }

  async function environment(page, extra = {}) {
    return { ...(await page.evaluate(environmentInPage)), ...extra };
  }

  async function count(locator) {
    try {
      return await locator.count();
    } catch (error) {
      return error;
    }
  }

  // Marks a locator as a group: every matching element that is rendered is
  // measured, in document order, for multi-subject invariants (aligned,
  // no-overlap, min-size). Elements that are not rendered (display: none, a
  // collapsed expander, an empty box) are skipped and counted in `hidden`.
  function all(locator) {
    return { group: locator };
  }

  async function measureGroup(result, name, locator, timeout) {
    let elements;
    try {
      elements = await locator.all();
    } catch (error) {
      result.unavailable[name] = `locator failed: ${error?.message ?? String(error)}`;
      return;
    }
    if (!elements.length) {
      result.unavailable[name] = 'group matched 0 elements';
      return;
    }
    const members = [];
    let hidden = 0;
    try {
      for (const element of elements) {
        if (!(await element.isVisible())) {
          hidden += 1;
          continue;
        }
        const settled = await element.evaluate(settleInPage, timeout);
        if (settled.infiniteAnimations) result.infiniteAnimations[name] = (result.infiniteAnimations[name] ?? 0) + settled.infiniteAnimations;
        members.push(await element.evaluate(measureInPage));
      }
      if (hidden) result.hidden[name] = hidden;
      if (!members.length) result.unavailable[name] = `group matched ${hidden} element(s), none rendered`;
      else result.groups[name] = members;
    } catch (error) {
      result.unavailable[name] = error?.message ?? String(error);
    }
  }

  // Settles and measures every subject for one state. A subject that is missing,
  // ambiguous or does not settle is recorded as unavailable with its reason.
  async function snapshot(state, subjects, { timeout = SETTLE_TIMEOUT_MS } = {}) {
    const result = { state, subjects: {}, groups: {}, hidden: {}, unavailable: {}, infiniteAnimations: {} };
    for (const [name, locator] of Object.entries(subjects)) {
      if (locator && typeof locator === 'object' && 'group' in locator && Object.keys(locator).length === 1) {
        await measureGroup(result, name, locator.group, timeout);
        continue;
      }
      const found = await count(locator);
      if (found !== 1) {
        result.unavailable[name] = found instanceof Error
          ? `locator failed: ${found.message}`
          : `locator matched ${found} elements, expected 1`;
        continue;
      }
      try {
        const settled = await locator.evaluate(settleInPage, timeout);
        if (settled.infiniteAnimations) result.infiniteAnimations[name] = settled.infiniteAnimations;
        result.subjects[name] = await locator.evaluate(measureInPage);
      } catch (error) {
        result.unavailable[name] = error?.message ?? String(error);
      }
    }
    if (!Object.keys(result.groups).length) delete result.groups;
    if (!Object.keys(result.hidden).length) delete result.hidden;
    if (!Object.keys(result.unavailable).length) delete result.unavailable;
    if (!Object.keys(result.infiniteAnimations).length) delete result.infiniteAnimations;
    return result;
  }

  // Applies each state in order, measures the subjects once it has settled, and
  // returns the core's report. `apply` must leave the page in that state; the
  // first state is the baseline and may omit `apply`.
  async function run({
    page, scenario, component, subjects, states, invariants, revision, command, timeout, notes,
  }) {
    await prepare(page);
    const snapshots = [];
    try {
      for (const { name, apply } of states) {
        try {
          if (apply) await apply();
        } catch (error) {
          // Later states cannot be trusted once a state change failed.
          const reason = `state change failed: ${error?.message ?? String(error)}`;
          snapshots.push({
            state: name, subjects: {}, unavailable: Object.fromEntries(Object.keys(subjects).map((key) => [key, reason])),
          });
          break;
        }
        snapshots.push(await snapshot(name, subjects, { timeout }));
      }
    } finally {
      await page.emulateMedia({ reducedMotion: null });
    }
    return core.buildReport({
      scenario,
      component,
      states: states.map(({ name }) => name),
      snapshots,
      invariants,
      environment: await environment(page, { revision }),
      command,
      notes,
    });
  }

  // Throws with the human summary and the JSON report unless every invariant passed.
  function assertPass(report) {
    if (report.status === 'pass') return report;
    const error = new Error(`${report.summary.filter((line) => !line.startsWith('PASS')).join('\n')}\n`
      + JSON.stringify(report, null, 2));
    error.report = report;
    throw error;
  }

  return { prepare, environment, all, snapshot, run, assertPass, settleInPage, measureInPage, environmentInPage };
}
