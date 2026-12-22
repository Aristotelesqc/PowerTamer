// Builds a self-contained Playwright CLI run-code file from a host test.
//
// `playwright-cli run-code` accepts one function expression and offers no import,
// require or process, so the geometry core and the adapter are inlined from their
// factories. The host test is a function expression `async (page, options) => …`;
// it receives `options.geometry = { core, adapter, overlay, languages, languageChecks }` plus the JSON
// options given here.
// If it throws, the error carries the reports it had built as `error.reports`.
//
//   node apps/ui/scripts/geometry/compose.mjs <host.playwright.js> [--options <json> | --options-file <file>] [--out <file>]

import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { createPlaywrightAdapter } from './adapter.mjs';
import { createGeometryCore } from './core.mjs';
import { createLanguageChecks } from './language-checks.mjs';
import { createLanguages } from './languages.mjs';
import { createOverlayController } from './overlay.mjs';

export function composeRunCode(hostSource, options = {}) {
  const host = hostSource.trim().replace(/;$/, '');
  if (!/^async\s*(\(|[A-Za-z_$])/.test(host)) {
    throw new Error('The host test must be a single async function expression.');
  }
  return [
    'async (page) => {',
    `  const core = (${createGeometryCore.toString()})();`,
    `  const adapter = (${createPlaywrightAdapter.toString()})(core);`,
    `  const overlay = (${createOverlayController.toString()})();`,
    `  const languages = (${createLanguages.toString()})();`,
    `  const languageChecks = (${createLanguageChecks.toString()})(core);`,
    `  const options = ${JSON.stringify(options)};`,
    // Every report the host builds is kept, so a host that throws midway still hands
    // the runner what it measured (the error carries them as error.reports).
    '  const measured = [];',
    '  const buildReport = core.buildReport;',
    '  core.buildReport = (input) => { const report = buildReport(input); measured.push(report); return report; };',
    '  try {',
    `    return await (${host})(page, { ...options, geometry: { core, adapter, overlay, languages, languageChecks } });`,
    '  } catch (error) {',
    "    if (error && typeof error === 'object' && !error.reports) error.reports = measured;",
    '    throw error;',
    '  }',
    '}',
    '',
  ].join('\n');
}

function parse(argv) {
  const args = { options: {} };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--options') args.options = JSON.parse(argv[++index]);
    else if (arg === '--options-file') args.options = JSON.parse(readFileSync(argv[++index], 'utf8').replace(/^\uFEFF/, ''));
    else if (arg === '--out') args.out = argv[++index];
    else if (!args.host) args.host = arg;
    else throw new Error(`Unexpected argument ${arg}`);
  }
  if (!args.host) throw new Error('Usage: compose.mjs <host.playwright.js> [--options <json> | --options-file <file>] [--out <file>]');
  return args;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const { host, options, out } = parse(process.argv.slice(2));
  const code = composeRunCode(readFileSync(host, 'utf8'), options);
  if (out) writeFileSync(out, code);
  else process.stdout.write(code);
}
