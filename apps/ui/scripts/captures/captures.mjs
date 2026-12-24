// Takes captures of the settings pages in Chrome, from the browser fixture (#509):
//
//   UI_CAPTURES_REQUEST='{"pages":"monitors","languages":"en,fr"}' \
//     node apps/ui/scripts/captures/captures.mjs --ui-root <checkout>/apps/ui --out-dir <dir>
//
// The pages come from the checkout of --ui-root, with its own dependencies, so that one version of
// this script serves any pull request. It writes one PNG per combination and `captures.json`.
// The images show simulated data in Chrome, never the real window (apps/ui/README.md).
//
// Chrome: `PT_CHROME=<path>` selects an executable; otherwise the installed Chrome is used.

import { mkdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const DEFAULTS = {
  pages: 'monitors', languages: 'en,fr', schemes: 'light,dark', widths: '960', text: '100',
  state: 'default', click: '', expand: 'true', profile: '', scenario: '',
};
const MAX_SHOTS = 40;

function list(name, value, pattern) {
  const items = [...new Set(value.split(',').map((item) => item.trim()).filter(Boolean))];
  if (items.length === 0) throw new Error(`${name} is empty`);
  for (const item of items) {
    if (!pattern.test(item)) throw new Error(`${name}: ${JSON.stringify(item)} is not valid`);
  }
  return items;
}

/** Every value is text, as a workflow input gives it. An empty or missing one takes its default. */
export function readRequest(request) {
  const asked = Object.fromEntries(Object.entries(DEFAULTS).map(([name, initial]) => {
    const value = String(request[name] ?? '').trim();
    return [name, value === '' ? initial : value];
  }));
  // One word, so that a file name reads back in one way only.
  const [state, ...others] = list('state', asked.state, /^[a-z0-9]+$/);
  if (others.length) throw new Error('state is one word');
  // Otherwise these captures would take the names, and the place, of the plain ones.
  if (state === 'default' && (asked.click || asked.profile || asked.scenario || asked.expand === 'false')) {
    throw new Error('click, expand, profile and scenario change what is shown: name it with state');
  }
  const pages = list('pages', asked.pages, /^[a-zA-Z]+$/);
  const languages = list('languages', asked.languages, /^[a-zA-Z]{2,3}(-[a-zA-Z0-9]{2,8})*$/);
  const schemes = list('schemes', asked.schemes, /^(light|dark)$/);
  const widths = list('widths', asked.widths, /^\d{3,4}$/).map(Number);
  const texts = list('text', asked.text, /^(100|125|150|175|200|225)$/).map(Number);
  if (widths.some((width) => width < 320 || width > 3840)) throw new Error('widths go from 320 to 3840');
  if (asked.profile && asked.profile !== 'exploratory') throw new Error('The only profile is exploratory');
  if (asked.scenario && !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(asked.scenario)) throw new Error('scenario is not valid');
  const shots = pages.flatMap((page) => languages.flatMap((language) => schemes.flatMap((scheme) =>
    widths.flatMap((width) => texts.map((text) => ({
      file: `chrome-${state}-${page}-${language}-${scheme}-${width}${text === 100 ? '' : `-text${text}`}.png`,
      state, page, language, scheme, width, text,
    }))))));
  if (shots.length > MAX_SHOTS) throw new Error(`${shots.length} captures asked for, ${MAX_SHOTS} at most`);
  return {
    shots,
    click: asked.click.split('|').map((text) => text.trim()).filter(Boolean),
    expand: asked.expand !== 'false',
    profile: asked.profile,
    scenario: asked.scenario,
  };
}

async function take(browser, base, request, shot, path) {
  const context = await browser.newContext({
    viewport: { width: 960, height: 850 }, colorScheme: shot.scheme, reducedMotion: 'reduce',
  });
  const errors = [];
  try {
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    const url = new URL('scripts/fixtures/settings-pages.html', base);
    url.search = new URLSearchParams({
      simulated: 'true', system: shot.language,
      ...(request.profile && { profile: request.profile }), ...(request.scenario && { scenario: request.scenario }),
    }).toString();
    await page.goto(url.href);
    await page.locator('html[data-scenario-applied]').waitFor({ state: 'attached' });
    // The fixture shows English for a language that the branch does not have.
    const shown = await page.evaluate(() => document.documentElement.lang);
    if (shown.toLowerCase() !== shot.language.toLowerCase()) throw new Error(`The page shows ${shown}, not ${shot.language}`);
    const main = page.getByRole('main');
    // The navigation is a drawer on a narrow page, so the page is opened first and narrowed next.
    const route = page.getByRole('navigation').first().locator(`[data-route-id="${shot.page}"]`);
    if (await route.count() === 0) throw new Error(`There is no page ${shot.page}`);
    await route.click();
    await page.locator(`[data-route-id="${shot.page}"][aria-current="page"]`).first().waitFor({ state: 'attached' });
    await page.setViewportSize({ width: shot.width, height: 850 });
    await page.evaluate((text) => { document.documentElement.style.fontSize = text === 100 ? '' : `${text}%`; }, shot.text);
    // Some controls hold a hidden copy of their text, to keep their width.
    for (const text of request.click) await main.getByText(text, { exact: true }).filter({ visible: true }).first().click();
    if (request.expand) {
      // Unfolding one can show others inside it.
      const folded = main.locator('.pt-expander-summary[aria-expanded="false"]:not([aria-disabled="true"], :disabled):visible');
      for (let clicks = 0; await folded.count() > 0; clicks += 1) {
        if (clicks === 50) throw new Error('An expander does not stay unfolded');
        await folded.first().click();
      }
    }
    // The window has Mica behind the page: WinUI's SolidBackgroundFillColorBase stands in for it.
    await page.evaluate(async (scheme) => {
      document.documentElement.style.backgroundColor = scheme === 'dark' ? '#202020' : '#F3F3F3';
      document.activeElement?.blur();
      window.scrollTo(0, 0);
      await document.fonts.ready;
    }, shot.scheme);
    await page.mouse.move(0, 0);
    await page.screenshot({ path, fullPage: true, scale: 'css', animations: 'disabled' });
    if (errors.length) throw new Error('An error came up');
  } catch (error) {
    throw errors.length ? new Error(`The page raised an error: ${errors[0]}`, { cause: error }) : error;
  } finally {
    await context.close();
  }
}

export async function capture({ uiRoot, outDir, request }) {
  const load = createRequire(join(uiRoot, 'package.json'));
  const { chromium } = load('playwright-core');
  const { createServer } = load('vite');
  mkdirSync(outDir, { recursive: true });
  const server = await createServer({
    root: uiRoot, configFile: join(uiRoot, 'vite.config.ts'), logLevel: 'error', clearScreen: false,
    server: { port: 14200, strictPort: false, open: false },
  });
  await server.listen();
  let browser;
  try {
    browser = await chromium.launch(process.env.PT_CHROME ? { executablePath: process.env.PT_CHROME } : { channel: 'chrome' });
    for (const shot of request.shots) {
      await take(browser, server.resolvedUrls.local[0], request, shot, join(outDir, shot.file))
        .catch((error) => { throw new Error(`${shot.file}: ${error.message}`, { cause: error }); });
      process.stdout.write(`${shot.file}\n`);
    }
    writeFileSync(join(outDir, 'captures.json'), `${JSON.stringify({
      schema: 'ui-captures/1', browser: browser.version(), shots: request.shots,
    }, null, 2)}\n`);
  } finally {
    await browser?.close();
    await server.close();
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const option = (name) => {
    const index = process.argv.indexOf(name);
    if (index < 0 || !process.argv[index + 1]) throw new Error(`${name} is missing`);
    return resolve(process.argv[index + 1]);
  };
  await capture({
    uiRoot: option('--ui-root'), outDir: option('--out-dir'),
    request: readRequest(JSON.parse(process.env.UI_CAPTURES_REQUEST || '{}') ?? {}),
  });
}
