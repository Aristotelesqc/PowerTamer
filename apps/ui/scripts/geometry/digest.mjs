// Digest and comparison of geometry reports for agents and humans (#202).
//
// Node-side only (it reads files); it consumes the JSON that host tests and
// `Capture-MockWindow.ps1 -GeometryTest` write (`geometry-report.json`): a single
// `ui-geometry-report/1`, an array of them, or an object with `reports`.
//
//   node apps/ui/scripts/geometry/digest.mjs <report.json> [--json]
//   node apps/ui/scripts/geometry/digest.mjs --compare <a.json> <b.json> [--json] [--slack <px>]
//
// The digest lists only what needs attention, worst first, in a few lines per
// problem. The comparison pairs runs by scenario and invariant (for example the
// browser fixture against the native WebView2 window) and reports where status
// or measured values differ. Measured facts only: no cause is inferred.

import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { compare, digest, formatComparison, formatDigest, reportsOf } from './report-digest.mjs';

export { compare, digest, formatComparison, formatDigest, reportsOf };

function read(file) {
  return JSON.parse(readFileSync(file, 'utf8').replace(/^﻿/, ''));
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const args = process.argv.slice(2);
  const json = args.includes('--json');
  const slackAt = args.indexOf('--slack');
  const slack = slackAt >= 0 ? Number(args[slackAt + 1]) : undefined;
  const files = args.filter((arg, index) => !arg.startsWith('--') && args[index - 1] !== '--slack');
  let output;
  let ok;
  if (args.includes('--compare')) {
    if (files.length !== 2) throw new Error('Usage: digest.mjs --compare <a.json> <b.json> [--json] [--slack <px>]');
    output = compare(read(files[0]), read(files[1]), { slack });
    ok = output.status === 'comparable';
    process.stdout.write(`${json ? JSON.stringify(output, null, 2) : formatComparison(output)}\n`);
  } else {
    if (files.length !== 1) throw new Error('Usage: digest.mjs <report.json> [--json]');
    output = digest(read(files[0]));
    ok = output.status === 'pass';
    process.stdout.write(`${json ? JSON.stringify(output, null, 2) : formatDigest(output)}\n`);
  }
  process.exitCode = ok ? 0 : 1;
}
