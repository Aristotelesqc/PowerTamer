import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { CONTRACTS } from './contracts.mjs';
import { createGeometryCore } from './core.mjs';
import { duplicateRun, settleRun } from './run-contracts.mjs';

// The runner's verdict on one contract (#334): a green run cannot hide a page error,
// a thrown contract keeps what it measured, and two reports never share an id.

const core = createGeometryCore();
const measured = (scenario) => core.buildReport({
  scenario, component: 'unit', command: 'node --test', environment: {},
  snapshots: [{ state: 'off', subjects: { s: { rect: { x: 0, y: 0, width: 10, height: 10 } } } }, { state: 'on', subjects: { s: { rect: { x: 0, y: 0, width: 10, height: 10 } } } }],
  invariants: [{ id: 'stable', kind: 'stable-bounds', subject: 's' }],
});
const passing = (reports) => ({ status: 'pass', summary: ['PASS one'], reports });

test('an uncaught page error fails a contract whose host passed', () => {
  const { run, reports } = settleRun({ name: 'demo' }, { result: passing([measured('a')]), pageErrors: ['boom'] });
  assert.equal(run.status, 'fail');
  assert.deepEqual(run.pageErrors, ['boom']);
  assert.deepEqual(run.summary, ['FAIL demo: 1 uncaught page error(s)']);
  assert.equal(reports.length, 1, 'the measurements are still reported');
});

test('a contract without page errors keeps its host verdict', () => {
  assert.equal(settleRun({ name: 'demo' }, { result: passing([]) }).run.status, 'pass');
  assert.equal(settleRun({ name: 'demo' }, { result: { status: 'fail', summary: ['FAIL x', 'PASS y'] } }).run.summary.length, 1);
});

test('a green run still shows the known defects it accepts, and nothing else', () => {
  const { run } = settleRun({ name: 'demo' }, { result: { status: 'pass', summary: ['KNOWN x (known, #1)', 'PASS y'] } });
  assert.deepEqual([run.status, run.summary], ['pass', ['KNOWN x (known, #1)']]);
});

test('a contract that throws keeps the reports it measured before the error', () => {
  const error = Object.assign(new Error('go() timed out'), { reports: [measured('before'), measured('also-before')] });
  const { run, reports } = settleRun({ name: 'demo' }, { error });
  assert.equal(run.status, 'fail');
  assert.equal(run.error, 'go() timed out');
  assert.deepEqual(reports.map(({ scenario }) => scenario), ['before', 'also-before']);
});

test('a self-test contract contributes no reports', () => {
  assert.deepEqual(settleRun({ name: 'self', selfTest: true }, { result: { selfTest: 'pass', reports: [measured('x')] } }).reports, []);
});

test('two reports of one run that share a scenario and invariant fail the run', () => {
  assert.equal(duplicateRun([measured('a'), measured('b')]), null);
  const run = duplicateRun([measured('a'), measured('a')]);
  assert.equal(run.status, 'fail');
  assert.deepEqual(run.summary, ['FAIL two reports measure a / stable']);
});

const scripts = new URL('../', import.meta.url);
// Every host the runner composes, not only the *.contract.playwright.js files.
const hosts = [...new Set(CONTRACTS.map(({ host }) => host))]
  .map((name) => ({ name, code: readFileSync(new URL(name, scripts), 'utf8') }));

test('the settings fixture marks a scenario applied only once it has been applied', () => {
  const fixture = readFileSync(new URL('fixtures/settings-pages.js', scripts), 'utf8');
  const applied = fixture.indexOf('dataset.scenarioApplied =');
  const apply = fixture.indexOf('await window.settingsFixture.applyScenario(requestedScenario)');
  assert.ok(apply > 0 && applied > apply, 'data-scenario-applied is set after applyScenario() resolves');
  for (const name of ['scenario-layout.contract.playwright.js', 'harness-workbench.contract.playwright.js', 'harness-inspection.contract.playwright.js']) {
    assert.match(hosts.find((host) => host.name === name).code, /scenarioApplied/, `${name} waits for the applied scenario`);
  }
});

test('contracts open destinations by route id and wait until that route is current', () => {
  for (const { name, code } of hosts) {
    assert.doesNotMatch(code, /(nav|drawer)\.getByRole\('button', \{ name[^}]*\}\)\.click\(\)/, `${name} clicks a destination by its label`);
    assert.doesNotMatch(code, /getByRole\('button'\)\.nth\([^)]*\)\.click\(\)/, `${name} clicks a destination by its position`);
    const clicks = [...code.matchAll(/(\w+)\.locator\(([`'])\[data-route-id="([^"]+)"\](?::visible)?\2\)\.click\([^)]*\);\r?\n(.*)\r?\n/g)];
    const routeClicks = code.match(/\[data-route-id="[^"]+"\](?::visible)?[`']\)\.click\(/g) ?? [];
    assert.equal(clicks.length, routeClicks.length, `${name}: a route click is written in a form this check cannot read`);
    for (const [, scope, , route, next] of clicks) {
      if (scope === 'drawer') continue; // the drawer closes on selection; the heading proves the page
      assert.ok(next.includes(`[data-route-id="${route}"][aria-current="page"]`), `${name}: a click on ${route} waits until it is current`);
    }
  }
});
