import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { compare, digest, formatComparison, formatDigest, reportsOf } from './digest.mjs';
import { duplicateKeys } from './report-digest.mjs';
import { createGeometryCore } from './core.mjs';

const core = createGeometryCore();
const box = (x, y, width, height) => ({ rect: { x, y, width, height } });

function run(scenario, runtime, shift) {
  return core.buildReport({
    scenario,
    component: 'unit',
    command: `repro ${scenario}`,
    environment: { runtime, devicePixelRatio: 1, viewport: { width: 960, height: 800 }, textScale: 1, theme: 'light', locale: 'en' },
    snapshots: [
      { state: 'off', subjects: { s: box(10, 0, 40, 20), c: box(0, 0, 100, 20) } },
      { state: 'on', subjects: { s: box(10 + shift, 0, 40, 20), c: box(0, 0, 100, 20) } },
    ],
    invariants: [
      { id: 'bounds', kind: 'stable-bounds', subject: 's' },
      { id: 'inset', kind: 'stable-inset', container: 'c', subject: 's' },
    ],
  });
}

test('digest lists only problems, worst first, with the reproduce command', () => {
  const value = digest({ reports: [run('good', 'browser', 0), run('bad-small', 'browser', 3), run('bad-large', 'browser', 20)] });
  assert.equal(value.status, 'fail');
  assert.deepEqual(value.totals, { scenarios: 3, invariants: 6, pass: 2, fail: 4, unavailable: 0, excepted: 0 });
  assert.deepEqual(value.problems.map(({ scenario, invariant }) => `${scenario} ${invariant}`),
    ['bad-large bounds', 'bad-large inset', 'bad-small bounds', 'bad-small inset']);
  assert.equal(value.problems[0].worst.delta, 20);
  const text = formatDigest(value);
  assert.match(text, /^FAIL: 6 invariants in 3 scenarios \(2 pass, 4 fail/);
  assert.match(text, /FAIL bad-large bounds: s\.x expected 10, observed 30 \(\+20 px\)/);
  assert.match(text, /Reproduce: repro bad-large/);
  assert.doesNotMatch(text, /good/);
});

test('digest of a passing run says so, and unavailable is not a pass', () => {
  assert.equal(digest(run('ok', 'browser', 0)).status, 'pass');
  const gap = core.buildReport({
    scenario: 'gap', snapshots: [{ state: 'a', subjects: { s: box(0, 0, 1, 1) } }, { state: 'b', subjects: {}, unavailable: { s: 'locator matched 0 elements, expected 1' } }],
    invariants: [{ id: 'bounds', kind: 'stable-bounds', subject: 's' }],
  });
  const value = digest(gap);
  assert.equal(value.status, 'unavailable');
  assert.match(formatDigest(value), /UNAVAILABLE gap bounds: s rect unavailable in "b": locator matched 0 elements/);
});

test('reports of another schema are rejected', () => {
  assert.throws(() => reportsOf({ schema: 'something/1' }), /not a ui-geometry-report\/1 report/);
});

test('compare pairs runs and flags status and measurement differences between runtimes', () => {
  const browser = [run('same', 'browser', 0), run('moves', 'browser', 0), run('drifts', 'browser', 4), run('only-browser', 'browser', 0)];
  const native = [run('same', 'webview2', 0.2), run('moves', 'webview2', 12), run('drifts', 'webview2', 9), run('only-native', 'webview2', 0)];
  const value = compare(browser, native);
  assert.equal(value.status, 'different');
  assert.equal(value.matched, 6);
  const found = Object.fromEntries(value.differences.map((d) => [`${d.scenario} ${d.invariant}`, d.difference]));
  assert.deepEqual(found, {
    'moves bounds': 'status', 'moves inset': 'status',
    'drifts bounds': 'measurement', 'drifts inset': 'measurement',
    'only-browser bounds': 'missing-in-right', 'only-browser inset': 'missing-in-right',
    'only-native bounds': 'missing-in-left', 'only-native inset': 'missing-in-left',
  });
  assert.match(formatComparison(value), /moves bounds: browser pass, webview2 fail/);
  assert.match(formatComparison(value), /drifts bounds: worst shift 4 px \(browser\) vs 9 px \(webview2\), gap 5 px > 0\.5 px/);
  assert.equal(compare(browser.slice(0, 1), native.slice(0, 1)).status, 'comparable');
  assert.equal(compare(browser.slice(2, 3), native.slice(2, 3), { slack: 6 }).status, 'comparable');
  assert.equal(compare([], []).status, 'unavailable');
});

test('compare names the operating system of each run when the reports record it (#457)', () => {
  const on = (platform, shift) => {
    const value = run('text-wrap', 'browser', shift);
    value.environment.platform = platform;
    return value;
  };
  const text = formatComparison(compare([on('windows', 0)], [on('linux', 12)]));
  assert.match(text, /text-wrap bounds: browser on windows pass, browser on linux fail/);
});

test('two reports with the same scenario and invariant are an error, not a silent overwrite (#334)', () => {
  const first = run('same-id', 'browser', 0);
  const second = run('same-id', 'browser', 4);
  assert.deepEqual(duplicateKeys([first, second]), ['same-id / bounds', 'same-id / inset']);
  assert.deepEqual(duplicateKeys([first, run('other-id', 'browser', 0)]), []);
  assert.throws(() => compare([first, second], [first]), /duplicate scenario \/ invariant: same-id \/ bounds/);
});

test('the command line exits non-zero on failure and prints JSON on request', () => {
  const dir = mkdtempSync(join(tmpdir(), 'geometry-digest-'));
  const good = join(dir, 'good.json');
  const bad = join(dir, 'bad.json');
  writeFileSync(good, JSON.stringify({ reports: [run('good', 'browser', 0)] }));
  writeFileSync(bad, `﻿${JSON.stringify(run('bad', 'webview2', 9))}`);
  const script = fileURLToPath(new URL('./digest.mjs', import.meta.url));
  assert.match(execFileSync('node', [script, good], { encoding: 'utf8' }), /^PASS: 2 invariants/);
  const failed = spawnSync('node', [script, bad, '--json'], { encoding: 'utf8' });
  assert.equal(failed.status, 1);
  assert.equal(JSON.parse(failed.stdout).problems[0].scenario, 'bad');
  const different = spawnSync('node', [script, '--compare', good, bad], { encoding: 'utf8' });
  assert.equal(different.status, 1);
  assert.match(different.stdout, /^DIFFERENT/);
});

test('compare sees measurement drift between two passing runs (tolerance wider than the drift)', () => {
  const loose = (runtime, shift) => core.buildReport({
    scenario: 'loose', component: 'unit', command: 'repro loose',
    environment: { runtime, devicePixelRatio: 1, viewport: { width: 960, height: 800 }, textScale: 1, theme: 'light', locale: 'en' },
    snapshots: [
      { state: 'off', subjects: { s: box(10, 0, 40, 20) } },
      { state: 'on', subjects: { s: box(10 + shift, 0, 40, 20) } },
    ],
    invariants: [{ id: 'bounds', kind: 'stable-bounds', subject: 's', tolerance: 17 }],
  });
  const browser = loose('browser', 0);
  const native = loose('webview2', 15);
  assert.equal(browser.results[0].status, 'pass');
  assert.equal(native.results[0].status, 'pass');
  const value = compare(browser, native, { slack: 1 });
  assert.equal(value.status, 'different');
  assert.equal(value.differences[0].difference, 'measurement');
  assert.equal(compare(browser, loose('webview2', 0), { slack: 1 }).status, 'comparable');
});

test('digest attaches the summary line of the exact invariant, not one that shares its prefix', () => {
  const report = run('prefix', 'browser', 5);
  report.results = report.results.map((result) => (result.invariant === 'inset' ? { ...result, invariant: 'bounds-extra' } : result));
  report.summary = report.summary.map((line) => line.replace(' inset', ' bounds-extra'));
  const problems = digest(report).problems;
  const plain = problems.find(({ invariant }) => invariant === 'bounds');
  assert.match(plain.summary, /^FAIL prefix bounds: /);
});
