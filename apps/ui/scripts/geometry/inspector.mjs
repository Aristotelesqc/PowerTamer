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
//   node apps/ui/scripts/geometry/inspector.mjs --cdp http://127.0.0.1:9222 <selector>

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
  const positional = args.filter((arg, position) => !arg.startsWith('--') && args[position - 1] !== '--cdp' && args[position - 1] !== '--index');
  const [url, selector] = cdp ? [null, positional[0]] : positional;
  const index = args.includes('--index') ? Number(args[args.indexOf('--index') + 1]) : 0;
  if (!selector) throw new Error('usage: inspector.mjs <url> <selector> [--index n] [--json] | --cdp <endpoint> <selector>');
  const { chromium } = await import('playwright-core');
  const browser = cdp
    ? await chromium.connectOverCDP(cdp)
    : await chromium.launch(process.env.PT_CHROME ? { executablePath: process.env.PT_CHROME } : { channel: 'chrome' });
  try {
    const page = cdp ? browser.contexts()[0].pages()[0] : await browser.newPage({ viewport: { width: 960, height: 800 } });
    if (!cdp) {
      await page.goto(url);
      await page.waitForLoadState('networkidle');
    }
    const result = await inspect(page, selector, { index });
    process.stdout.write(`${json ? JSON.stringify(result, null, 2) : formatInspection(result)}\n`);
    process.exitCode = result.found ? 0 : 1;
  } finally {
    await browser.close();
  }
}
