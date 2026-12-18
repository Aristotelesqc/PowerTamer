// Element inspector over CDP (#202): from a selector, the component that renders it,
// its computed box and the CSS rules that decide its layout, each with the source
// file and line and the design token it uses. It reuses the browser's own style
// engine (CSS.getMatchedStylesForNode) and source maps instead of a CSS analysis of
// ours. Works on any Playwright page: the browser fixture, the dev server or the
// isolated WebView2 mock window attached over CDP.
//
// What is available depends on the build. A dev build (Vite dev server) carries
// Svelte's `__svelte_meta` (component file and line) and CSS source maps
// (`css.devSourcemap`), so rules resolve to `file:line`. A production bundle, such
// as the Tauri release window, has neither: the inspection still reports the box,
// the computed layout and the selectors, with `source: null` and the stylesheet
// position instead of a file. Nothing is inferred: missing facts are null.
//
//   node apps/ui/scripts/geometry/inspector.mjs <url> <selector> [--index <n>] [--json]
//     [--viewport <width>x<height>] [--theme light|dark] [--text-scale <percent>] [--scroll <x>,<y>]
//   node apps/ui/scripts/geometry/inspector.mjs --cdp http://127.0.0.1:9222 <selector>
//
// A <url> that starts with "/" is resolved against $PT_DEV_URL (default
// http://localhost:1420, the dev server): RenderRail's "Copy context" gives such a
// command. --theme sets the color scheme the page sees (prefers-color-scheme and its
// root), --text-scale its root text size and --scroll the document scroll offset, as the
// workbench's preview had them. They need a page this script opens, not --cdp.

import { relative, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { describeInPage, formatInspection, LAYOUT_PROPERTIES } from './inspection.mjs';
import { originalPosition, parseDataUrlMap } from './sourcemap.mjs';

const repoRoot = fileURLToPath(new URL('../../../../', import.meta.url));

// Svelte reports paths relative to the Vite root (apps/ui).
const fromViteRoot = (file) => (file && !/^(?:[A-Za-z]:)?[\\/]/.test(file) ? `apps/ui/${file}` : file);

function toRepoPath(file) {
  if (!file) return null;
  const path = file.startsWith('file:') ? fileURLToPath(file) : file;
  if (!/^(?:[A-Za-z]:)?[\\/]/.test(path)) return path.replaceAll('\\', '/');
  const relativePath = relative(repoRoot, path);
  return (relativePath.startsWith('..') ? path : relativePath).split(sep).join('/');
}

export async function inspect(page, selector, { index = 0 } = {}) {
  const description = await page.evaluate(describeInPage, { selector, index, properties: LAYOUT_PROPERTIES });
  if (!description) return { schema: 'ui-inspection/1', selector, index, found: false };
  const session = await page.context().newCDPSession(page);
  try {
    const headers = new Map();
    session.on('CSS.styleSheetAdded', ({ header }) => headers.set(header.styleSheetId, header));
    await session.send('DOM.enable');
    await session.send('CSS.enable');
    const { root } = await session.send('DOM.getDocument', { depth: 0 });
    const { nodeIds } = await session.send('DOM.querySelectorAll', { nodeId: root.nodeId, selector });
    const matched = await session.send('CSS.getMatchedStylesForNode', { nodeId: nodeIds[index] });
    const maps = new Map();
    const locate = (styleSheetId, range) => {
      const header = headers.get(styleSheetId);
      if (!header) return { file: null, line: null };
      if (!range) return { file: toRepoPath(header.sourceURL) || null, line: null };
      if (!maps.has(styleSheetId)) {
        try { maps.set(styleSheetId, header.sourceMapURL ? parseDataUrlMap(header.sourceMapURL) : null); } catch { maps.set(styleSheetId, null); }
      }
      const map = maps.get(styleSheetId);
      const original = map ? originalPosition(map, range.startLine, range.startColumn) : null;
      if (original) return { file: toRepoPath(new URL(original.source, pathToFileURL(`${repoRoot}x`)).href), line: original.line + 1 };
      return { file: toRepoPath(header.sourceURL) || null, line: range.startLine + 1, generated: true };
    };
    const rules = [];
    for (const { rule } of matched.matchedCSSRules) {
      if (rule.origin !== 'regular') continue;
      const declarations = rule.style.cssProperties
        .filter(({ name, text, disabled }) => text !== undefined && !disabled && LAYOUT_PROPERTIES.some((property) => name === property || name.startsWith(`${property}-`)))
        .map(({ name, value, important }) => ({
          name, value, important: Boolean(important),
          token: /var\((--[\w-]+)/.exec(value)?.[1] ?? null,
        }));
      if (!declarations.length) continue;
      rules.push({
        selector: rule.selectorList.text,
        ...locate(rule.style.styleSheetId, rule.selectorList.selectors[0]?.range ?? rule.style.range),
        layer: (rule.layers ?? []).map(({ text }) => text).join(', ') || null,
        declarations,
      });
    }
    if (matched.inlineStyle?.cssProperties?.length) {
      const declarations = matched.inlineStyle.cssProperties
        .filter(({ name, text }) => text !== undefined && LAYOUT_PROPERTIES.some((property) => name === property || name.startsWith(`${property}-`)))
        .map(({ name, value }) => ({ name, value, important: false, token: /var\((--[\w-]+)/.exec(value)?.[1] ?? null }));
      if (declarations.length) rules.push({ selector: 'style attribute', file: null, line: null, layer: null, declarations });
    }
    // CDP lists rules in cascade order, the winner last. Mark declarations a later rule overrides.
    const winner = new Map();
    rules.forEach((rule, ruleIndex) => rule.declarations.forEach((declaration, declarationIndex) => {
      const previous = winner.get(declaration.name);
      if (!previous || declaration.important || !previous.important) winner.set(declaration.name, { important: declaration.important, ruleIndex, declarationIndex });
    }));
    rules.forEach((rule, ruleIndex) => rule.declarations.forEach((declaration, declarationIndex) => {
      const won = winner.get(declaration.name);
      declaration.overridden = !(won.ruleIndex === ruleIndex && won.declarationIndex === declarationIndex);
      if (declaration.token) declaration.tokenValue = description.tokens[declaration.token] ?? null;
    }));
    const { tokens, chain, ...rest } = description;
    return {
      schema: 'ui-inspection/1',
      selector, index, found: true,
      ...rest,
      source: chain[0] ? { ...chain[0], file: fromViteRoot(chain[0].file) } : null,
      ancestors: chain.slice(1).map((entry) => ({ ...entry, file: fromViteRoot(entry.file) })),
      rules,
      note: chain.length ? null : 'No Svelte source information: this is a production bundle, or the page is not served by the dev server.',
    };
  } finally {
    await session.detach();
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const args = process.argv.slice(2);
  const json = args.includes('--json');
  const cdp = args.includes('--cdp') ? args[args.indexOf('--cdp') + 1] : null;
  const valued = ['--cdp', '--index', '--viewport', '--theme', '--text-scale', '--scroll'];
  const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
  const positional = args.filter((arg, position) => !arg.startsWith('--') && !valued.includes(args[position - 1]));
  const [target, selector] = cdp ? [null, positional[0]] : positional;
  const url = target?.startsWith('/') ? new URL(target, process.env.PT_DEV_URL ?? 'http://localhost:1420').href : target;
  const index = option('--index') ? Number(option('--index')) : 0;
  const [width, height] = (option('--viewport') ?? '960x800').split('x').map(Number);
  const theme = option('--theme');
  const textScale = option('--text-scale') ? Number(option('--text-scale')) : 100;
  const [scrollX, scrollY] = (option('--scroll') ?? '0,0').split(',').map(Number);
  const pageOptions = ['--viewport', '--theme', '--text-scale', '--scroll'].filter((name) => args.includes(name));
  if (!selector || !width || !height || (theme && !['light', 'dark'].includes(theme)) || !textScale
    || !Number.isFinite(scrollX) || !Number.isFinite(scrollY) || (cdp && pageOptions.length)) {
    throw new Error('usage: inspector.mjs <url> <selector> [--index n] [--json] [--viewport WxH] [--theme light|dark] [--text-scale percent] [--scroll x,y]'
      + ' | --cdp <endpoint> <selector> [--index n] [--json] (an attached window keeps its own size, scheme, text size and scroll)');
  }
  const { chromium } = await import('playwright-core');
  const browser = cdp
    ? await chromium.connectOverCDP(cdp)
    : await chromium.launch(process.env.PT_CHROME ? { executablePath: process.env.PT_CHROME } : { channel: 'chrome' });
  try {
    const page = cdp ? browser.contexts()[0].pages()[0]
      : await browser.newPage({ viewport: { width, height }, colorScheme: theme ?? 'light' });
    if (!cdp) {
      await page.goto(url);
      await page.waitForLoadState('networkidle');
      // The settings fixture applies ?scenario= after `load`; it marks the page once done.
      if (new URL(url).pathname.endsWith('/scripts/fixtures/settings-pages.html')) {
        await page.waitForFunction(() => document.documentElement.dataset.scenarioApplied !== undefined, null, { timeout: 10_000 });
      }
      await page.evaluate(({ theme: scheme, textScale: percent, x, y }) => {
        if (scheme) document.documentElement.style.colorScheme = scheme;
        if (percent !== 100) document.documentElement.style.setProperty('font-size', `${percent}%`);
        scrollTo(x, y);
      }, { theme, textScale, x: scrollX, y: scrollY });
    }
    const result = await inspect(page, selector, { index });
    process.stdout.write(`${json ? JSON.stringify(result, null, 2) : formatInspection(result)}\n`);
    process.exitCode = result.found ? 0 : 1;
  } finally {
    await browser.close();
  }
}
