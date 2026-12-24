// Runs every browser geometry contract in one command (#202):
//
//   pnpm --dir apps/ui test:geometry [-- --only <name|tag>]... [--out-dir <dir>] [--url <dev server>] [--site <dir>]
//
// --site <dir> serves a built RenderRail browser preview (`pnpm build:renderrail`, #455)
// with `vite preview` instead of the dev server, and passes `site: true` to each host.
//
// It starts the Vite dev server (or uses --url), launches Chrome through
// playwright-core, composes each host test with the geometry core, adapter and
// overlay, runs it on its fixture page, and writes a consolidated
// `geometry-report.json` (all `ui-geometry-report/1` reports, readable with
// digest.mjs) plus `run-summary.json`. Exit code 1 if any contract fails or is
// unavailable, raises an uncaught page error, or if two reports share a scenario and
// invariant. Browser results measure geometry only: they are never visual
// evidence of the Windows app (see apps/ui/README.md).
//
// It runs on any system Chrome runs on. The reference is named in harness/hosts.mjs. On another
// system, a contract tagged as depending on the reference's fonts is ADVISORY (#457) unless its
// page was drawn with a measured stand-in for them (host-fonts.mjs), and one that checks what
// only the reference has always is. An advisory result is shown and never decides the exit
// code, unless the contract threw or its page raised an uncaught error.
//
// Chrome: `PT_CHROME=<path>` selects an executable; otherwise the installed Chrome
// (`channel: 'chrome'`, present on GitHub's runners) is used.

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { HOSTS } from '../../harness/hosts.mjs';
import { createPlaywrightAdapter } from './adapter.mjs';
import { composeRunCode } from './compose.mjs';
import { CONTRACTS, selectContracts } from './contracts.mjs';
import { digest, duplicateKeys, formatDigest } from './report-digest.mjs';
import { usedFonts } from './used-fonts.mjs';

const uiRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function parse(argv) {
  const args = { only: [], outDir: resolve(uiRoot, '../../target/geometry') };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--only') args.only.push(argv[++index]);
    else if (arg === '--out-dir') args.outDir = resolve(argv[++index]);
    else if (arg === '--url') args.url = argv[++index];
    else if (arg === '--site') args.site = resolve(argv[++index]);
    else if (arg === '--list') args.list = true;
    else if (arg !== '--') throw new Error(`Unknown argument: ${arg}`);
  }
  return args;
}

// The outcome of one contract run (#334). A contract passes only when its host says
// so, nothing threw and the page raised no uncaught error; the reports it measured are
// kept even when it threw midway (compose.mjs attaches them to the error).
export function settleRun(contract, { result, error, pageErrors = [] }) {
  const run = { name: contract.name, status: 'fail', invariants: 0 };
  let reports = [];
  if (error) {
    run.error = String(error?.message ?? error).slice(0, 800);
    reports = error?.reports ?? [];
  } else {
    run.status = result?.status ?? result?.selfTest ?? 'fail';
    run.invariants = result?.summary?.length ?? 0;
    // A run that passes still shows the defects its host accepts for now, each with its issue.
    const shown = (result?.summary ?? []).filter((line) => (run.status === 'pass' ? line.startsWith('KNOWN') : !line.startsWith('PASS')));
    if (run.status !== 'pass' || shown.length) run.summary = shown.slice(0, 20);
    reports = result?.reports ?? [];
  }
  if (pageErrors.length) {
    run.pageErrors = pageErrors.slice(0, 5);
    if (run.status === 'pass') {
      run.status = 'fail';
      run.summary = [`FAIL ${contract.name}: ${pageErrors.length} uncaught page error(s)`];
    }
  }
  return { run, reports: contract.selfTest ? [] : reports };
}

// Whether a run only advises, on another host than the reference: its contract checks what only
// the reference has, or depends on the reference's fonts and no stand-in for them drew the page
// (or the host could not say what did). A contract that threw did not measure the rest, and a page
// error is a defect on any host: both keep their verdict.
export function isAdvisory(run, { tags = [] }, platform, hosts = HOSTS) {
  if (platform === hosts.reference || run.pageErrors || run.error) return false;
  if (tags.includes(hosts.referenceOnlyTag)) return true;
  return tags.includes(hosts.advisoryTag) && !Object.values(hosts.fonts).some(({ family }) => run.fonts?.includes(family));
}

export const succeeded = (runs) => runs.every(({ status, advisory }) => advisory || status === 'pass');

export function runLine({ status, advisory, name, invariants, seconds, fonts }, platform, hosts = HOSTS) {
  const measured = `${name} (${invariants} checks, ${seconds}s)`;
  if (!advisory) return `${status === 'pass' ? 'PASS' : 'FAIL'} ${measured}`;
  return `ADVISORY ${measured}: ${status} on ${platform} with ${fonts?.[0] ?? 'an unknown font'}, judged on ${hosts.reference}`;
}

// One failing entry when two reports of the run share a scenario and invariant, since
// a comparison could not tell them apart.
export function duplicateRun(reports) {
  const duplicates = duplicateKeys(reports);
  if (!duplicates.length) return null;
  return {
    name: 'unique-report-ids', status: 'fail', invariants: duplicates.length, seconds: 0,
    summary: duplicates.slice(0, 20).map((key) => `FAIL two reports measure ${key}`),
  };
}

// The built browser preview under its Pages base, as GitHub Pages serves it.
async function startSite(outDir) {
  const { preview } = await import('vite');
  const server = await preview({
    root: uiRoot, mode: 'renderrail', logLevel: 'error',
    build: { outDir },
    preview: { port: 14300, strictPort: false, open: false },
  });
  return { url: server.resolvedUrls.local[0], close: () => server.close() };
}

async function startServer() {
  const { createServer } = await import('vite');
  const server = await createServer({
    root: uiRoot, logLevel: 'error', clearScreen: false,
    server: { port: 14200, strictPort: false, open: false },
  });
  await server.listen();
  return { url: server.resolvedUrls.local[0], close: () => server.close() };
}

export async function runContracts({ only = [], url, outDir, site }) {
  const contracts = selectContracts(CONTRACTS, only);
  const { chromium } = await import('playwright-core');
  const server = url ? { url, close: async () => {} } : site ? await startSite(site) : await startServer();
  const browser = await chromium.launch(process.env.PT_CHROME
    ? { executablePath: process.env.PT_CHROME }
    : { channel: 'chrome' });
  const base = server.url.endsWith('/') ? server.url : `${server.url}/`;
  const browserVersion = browser.version();
  const platform = createPlaywrightAdapter(null).platformName(process);
  const runs = [];
  const reports = [];
  try {
    for (const contract of contracts) {
      const started = Date.now();
      const context = await browser.newContext({ viewport: { width: 960, height: 800 } });
      const page = await context.newPage();
      const pageErrors = [];
      page.on('pageerror', (error) => pageErrors.push(error.message));
      const outcome = {};
      try {
        await page.goto(new URL(contract.url, base).href);
        await page.waitForLoadState('networkidle');
        const source = readFileSync(join(uiRoot, 'scripts', contract.host), 'utf8');
        const code = composeRunCode(source, {
          revision: 'local', command: `pnpm --dir apps/ui test:geometry -- --only ${contract.name}`, artifactDir: outDir, ...contract.options,
          ...(site ? { site: true } : {}),
        });
        outcome.result = await (0, eval)(`(${code})`)(page);
      } catch (error) {
        outcome.error = error;
      } finally {
        // After the contract, so on the page it measured and without disturbing it.
        const fonts = outcome.error ? null : await usedFonts(page);
        const { run, reports: measured } = settleRun(contract, { ...outcome, pageErrors });
        run.seconds = Math.round((Date.now() - started) / 100) / 10;
        run.fonts = fonts;
        if (isAdvisory(run, contract, platform)) run.advisory = true;
        runs.push(run);
        reports.push(...measured.map((report) => ({ ...report, contract: contract.name })));
        await context.close();
      }
    }
  } finally {
    await browser.close();
    await server.close();
  }
  const duplicates = duplicateRun(reports);
  if (duplicates) runs.push(duplicates);
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, 'geometry-report.json'), JSON.stringify({ reports }, null, 2));
  writeFileSync(join(outDir, 'run-summary.json'), JSON.stringify({ schema: 'ui-geometry-run/1', browser: browserVersion, platform, runs }, null, 2));
  return { runs, reports, browser: browserVersion, platform };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const args = parse(process.argv.slice(2));
  if (args.list) {
    for (const { name, tags, anchors = [] } of CONTRACTS) {
      process.stdout.write(`${name}\t${tags.join(',')}${anchors.length ? `\tanchors: ${anchors.join(',')}` : ''}\n`);
    }
  } else {
    const { runs, reports, browser, platform } = await runContracts(args);
    process.stdout.write(`Browser: Chrome ${browser} on ${platform}${platform === HOSTS.reference ? '' : ` (the reference is ${HOSTS.reference})`}\n`);
    for (const run of runs) {
      process.stdout.write(`${runLine(run, platform)}\n`);
      for (const line of run.summary ?? []) process.stdout.write(`  ${line}\n`);
      if (run.error) process.stdout.write(`  error: ${run.error}\n`);
      for (const message of run.pageErrors ?? []) process.stdout.write(`  page error: ${message}\n`);
    }
    if (reports.length) process.stdout.write(`\n${formatDigest(digest({ reports }))}\n`);
    process.stdout.write(`Reports: ${join(args.outDir, 'geometry-report.json')}\n`);
    process.exitCode = succeeded(runs) ? 0 : 1;
  }
}
