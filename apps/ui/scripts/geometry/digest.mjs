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

const SCHEMA = 'ui-geometry-report/1';

export function reportsOf(input) {
  const list = Array.isArray(input) ? input : Array.isArray(input?.reports) ? input.reports : [input];
  for (const report of list) {
    if (report?.schema !== SCHEMA) throw new TypeError(`not a ${SCHEMA} report`);
  }
  return list;
}

function worstOf(result) {
  const failing = result.observations.filter(({ status }) => status === 'fail');
  if (failing.length) {
    return failing.reduce((a, b) => (Math.abs(b.delta) > Math.abs(a.delta) ? b : a));
  }
  return result.observations.find(({ status }) => status === 'unavailable') ?? null;
}

// One entry per failing or unavailable invariant, largest shift first.
export function digest(input) {
  const reports = reportsOf(input);
  const totals = { scenarios: reports.length, invariants: 0, pass: 0, fail: 0, unavailable: 0, excepted: 0 };
  const problems = [];
  for (const report of reports) {
    for (const result of report.results) {
      totals.invariants += 1;
      totals[result.status] += 1;
      totals.excepted += result.observations.filter(({ status }) => status === 'excepted').length;
      if (result.status === 'pass') continue;
      const worst = worstOf(result);
      problems.push({
        status: result.status,
        scenario: report.scenario,
        invariant: result.invariant,
        kind: result.kind,
        subject: result.subject,
        tolerance: result.tolerance,
        failingObservations: result.observations.filter(({ status }) => status === 'fail').length,
        worst,
        environment: report.environment,
        command: report.command,
        summary: report.summary.find((line) => line.includes(` ${report.scenario} ${result.invariant}`)),
      });
    }
  }
  const magnitude = (problem) => (problem.worst?.status === 'fail' ? Math.abs(problem.worst.delta) : -1);
  problems.sort((a, b) => (a.status === b.status ? magnitude(b) - magnitude(a) : a.status === 'fail' ? -1 : 1));
  const status = totals.fail ? 'fail' : totals.unavailable ? 'unavailable' : 'pass';
  return { schema: 'ui-geometry-digest/1', status, totals, problems };
}

export function formatDigest(value) {
  const { totals } = value;
  const lines = [
    `${value.status.toUpperCase()}: ${totals.invariants} invariants in ${totals.scenarios} scenarios `
    + `(${totals.pass} pass, ${totals.fail} fail, ${totals.unavailable} unavailable, ${totals.excepted} excepted observations)`,
  ];
  for (const problem of value.problems) lines.push(`- ${problem.summary ?? `${problem.status} ${problem.scenario} ${problem.invariant}`}`);
  const commands = [...new Set(value.problems.map(({ command }) => command).filter((command) => command && command !== 'unavailable'))];
  for (const command of commands) lines.push(`Reproduce: ${command}`);
  return lines.join('\n');
}

function indexOf(input) {
  const map = new Map();
  for (const report of reportsOf(input)) {
    for (const result of report.results) map.set(`${report.scenario}\u0000${result.invariant}`, { report, result });
  }
  return map;
}

// Pairs the two runs by scenario and invariant. `slack` (CSS px) is how far the
// worst measured shifts of two runs may differ before they are called different;
// it defaults to the larger of the two tolerances.
export function compare(left, right, { slack } = {}) {
  const a = indexOf(left);
  const b = indexOf(right);
  const matched = [];
  const differences = [];
  for (const [key, one] of a) {
    const [scenario, invariant] = key.split('\u0000');
    const two = b.get(key);
    if (!two) {
      differences.push({ scenario, invariant, difference: 'missing-in-right', left: one.result.status });
      continue;
    }
    const first = worstOf(one.result);
    const second = worstOf(two.result);
    const gap = Math.abs(Math.abs(first?.delta ?? 0) - Math.abs(second?.delta ?? 0));
    const allowed = slack ?? Math.max(one.result.tolerance, two.result.tolerance);
    matched.push({ scenario, invariant });
    if (one.result.status !== two.result.status) {
      differences.push({
        scenario, invariant, difference: 'status', left: one.result.status, right: two.result.status,
        leftWorst: first, rightWorst: second,
        leftRuntime: one.report.environment.runtime, rightRuntime: two.report.environment.runtime,
      });
    } else if (gap > allowed) {
      differences.push({
        scenario, invariant, difference: 'measurement', left: one.result.status, right: two.result.status,
        leftDelta: first?.delta ?? 0, rightDelta: second?.delta ?? 0, gap: Math.round(gap * 1000) / 1000, allowed,
        leftRuntime: one.report.environment.runtime, rightRuntime: two.report.environment.runtime,
      });
    }
  }
  for (const key of b.keys()) {
    if (a.has(key)) continue;
    const [scenario, invariant] = key.split('\u0000');
    differences.push({ scenario, invariant, difference: 'missing-in-left', right: b.get(key).result.status });
  }
  const status = differences.length ? 'different' : matched.length ? 'comparable' : 'unavailable';
  return { schema: 'ui-geometry-comparison/1', status, matched: matched.length, differences };
}

export function formatComparison(value) {
  const lines = [`${value.status.toUpperCase()}: ${value.matched} paired invariants, ${value.differences.length} difference(s)`];
  for (const d of value.differences) {
    const where = `${d.scenario} ${d.invariant}`;
    if (d.difference === 'status') lines.push(`- ${where}: ${d.leftRuntime} ${d.left}, ${d.rightRuntime} ${d.right}`);
    else if (d.difference === 'measurement') {
      lines.push(`- ${where}: worst shift ${d.leftDelta} px (${d.leftRuntime}) vs ${d.rightDelta} px (${d.rightRuntime}), gap ${d.gap} px > ${d.allowed} px`);
    } else lines.push(`- ${where}: ${d.difference}`);
  }
  return lines.join('\n');
}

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
