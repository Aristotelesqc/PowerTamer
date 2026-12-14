import { advance, calculate, sensors, removeRule, defaults, evaluate, recipe, restore, target } from '../src/views/exploration/hardware/fan-model.ts';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { FluentBundle, FluentResource } from '@fluent/bundle';
import { explorationAllowed } from '../channel.ts';
import { integratedRoutes, resolveRoutes } from '../src/routes.ts';
import { browserScenarios, exploratoryScenarios, scenarioCatalogue } from '../src/scenario-catalogue.ts';

const root = fileURLToPath(new URL('..', import.meta.url));
const locales = (code, section = 'exploration') => readFileSync(join(root, '../../locales', code, `${section}.ftl`), 'utf8');

function build(channel, debug = false) {
  const out = mkdtempSync(join(tmpdir(), 'pt-ui-'));
  const env = { ...process.env, POWERTAMER_BUILD_CHANNEL: channel };
  delete env.POWERTAMER_RELEASE_TAG;
  delete env.TAURI_ENV_DEBUG;
  if (debug) env.TAURI_ENV_DEBUG = 'true';
  execFileSync(process.execPath, [join(root, 'node_modules/vite/bin/vite.js'), 'build', '--outDir', out,
    '--emptyOutDir', '--logLevel', 'error'], { cwd: root, env, stdio: 'pipe' });
  const files = readdirSync(out, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
  const text = files.map((entry) => readFileSync(join(entry.parentPath, entry.name), 'utf8')).join('\n');
  rmSync(out, { recursive: true, force: true });
  return { text, hasSourceMaps: files.some((entry) => entry.name.endsWith('.map')) };
}

test('real and conformance windows list only integrated routes', () => {
  assert.deepEqual(integratedRoutes.map(({ id }) => id), ['status', 'tiers', 'keepAwake', 'general']);
  assert.equal(resolveRoutes().every(({ kind }) => kind === 'integrated'), true);
  assert.equal(resolveRoutes().every(({ group }) => group === undefined), true);
});

test('exploratory tree keeps every integrated page once and marks the rest', () => {
  const routes = resolveRoutes({
    tree: [
      { kind: 'integrated', id: 'status', title: 'home' },
      { kind: 'exploratory', id: 'cooling', title: 'cooling', icon: 'x', group: 'hardware' },
      { kind: 'integrated', id: 'general' },
    ],
  });
  assert.deepEqual(routes.map(({ id, kind }) => `${id}:${kind}`), [
    'status:integrated', 'cooling:exploratory', 'general:integrated',
  ]);
  assert.equal(routes[0].title, 'home');
  assert.equal(routes[2].title, 'general-title');
});

test('exploration catalogs define the same messages in both languages', () => {
  const ids = (source) => {
    const bundle = new FluentBundle('en');
    assert.deepEqual(bundle.addResource(new FluentResource(source)), []);
    return [...bundle._messages.keys()].sort();
  };
  assert.deepEqual(ids(locales('fr')), ids(locales('en')));
});

test('one catalogue partitions scenario IDs and defines their applicability', () => {
  const { ids, defaultId, pages } = exploratoryScenarios;
  const browserIds = Object.keys(browserScenarios);
  const allIds = [...browserIds, ...ids];
  assert.equal(new Set(allIds).size, allIds.length);
  assert.deepEqual([...allIds].sort(), Object.keys(scenarioCatalogue).sort());
  assert.ok(ids.includes(defaultId));
  const routeSource = readFileSync(join(root, 'src/exploration/index.ts'), 'utf8');
  const routeIds = [...routeSource.matchAll(/kind: '(?:integrated|exploratory)', id: '(\w+)'/g)].map((match) => match[1]);
  for (const page of pages) assert.ok(routeIds.includes(page), page);
  assert.ok(pages.includes('status'), 'Home route');
  assert.ok(pages.includes('activity'), 'Activity route');
  for (const id of ids) {
    assert.equal(scenarioCatalogue[id].adapter, 'exploratory');
    assert.deepEqual(scenarioCatalogue[id].pages, pages, `${id} applies to all machine views`);
  }
  for (const id of browserIds) assert.equal(scenarioCatalogue[id].adapter, 'browser');
});

test('the gallery and machine selector can resolve all scenario messages in both languages', () => {
  const galleryKeys = ['preview-harness-scenarios-exploratory-only',
    ...Object.values(scenarioCatalogue).map(({ description }) => description)];
  assert.equal(new Set(galleryKeys).size, galleryKeys.length);
  for (const locale of ['en', 'fr']) {
    const bundle = new FluentBundle(locale);
    assert.deepEqual(bundle.addResource(new FluentResource(locales(locale, 'ui-preview'))), []);
    assert.deepEqual(bundle.addResource(new FluentResource(locales(locale))), []);
    for (const key of [...galleryKeys, ...exploratoryScenarios.ids.map((id) => `exploration-scenario-${id}`)]) {
      const message = bundle.getMessage(key);
      assert.ok(message?.value, `${locale}: ${key}`);
      const errors = [];
      assert.ok(bundle.formatPattern(message.value, undefined, errors).trim(), `${locale}: ${key}`);
      assert.deepEqual(errors, [], `${locale}: ${key}`);
    }
  }
});

test('monitor resolution dimensions are ungrouped in both languages', () => {
  for (const locale of ['en', 'fr']) {
    const bundle = new FluentBundle(locale, { useIsolating: false });
    assert.deepEqual(bundle.addResource(new FluentResource(locales(locale))), []);
    const message = bundle.getMessage('monitor-inspect-dimensions');
    const errors = [];
    assert.equal(bundle.formatPattern(message.value, { width: 2560, height: 1440 }, errors),
      `2560 × 1440`, locale);
    assert.deepEqual(errors, []);
  }
});

test('the frontend resolves the build channel like the Rust build', () => {
  const allowed = (env) => explorationAllowed(env);
  for (const channel of ['local', 'pr', 'dev']) assert.equal(allowed({ POWERTAMER_BUILD_CHANNEL: channel }), true);
  assert.equal(allowed({}), true);
  assert.equal(allowed({ POWERTAMER_BUILD_CHANNEL: 'stable' }), false);
  assert.equal(allowed({ POWERTAMER_RELEASE_TAG: 'v1.0.0' }), false);
  assert.equal(allowed({ POWERTAMER_RELEASE_TAG: '' }), false);
  assert.throws(() => allowed({ POWERTAMER_BUILD_CHANNEL: '' }));
  assert.throws(() => allowed({ POWERTAMER_BUILD_CHANNEL: 'nightly' }));
});

test('every exploratory destination has its title and summary messages', async () => {
  const { readFileSync } = await import('node:fs');
  const source = readFileSync(join(root, 'src/exploration/index.ts'), 'utf8');
  const ids = [...source.matchAll(/kind: 'exploratory', id: '([a-z]+)'/g)].map((match) => match[1]);
  assert.equal(ids.length, 10);
  for (const code of ['en', 'fr']) {
    for (const id of ids) {
      assert.match(locales(code), new RegExp(`^exploration-nav-${id} =`, 'm'), `${code} nav ${id}`);
      assert.match(locales(code), new RegExp(`^exploration-summary-${id} =`, 'm'), `${code} summary ${id}`);
    }
  }
});

test('stable bundles contain no exploratory content; mock-capable bundles do', { timeout: 120_000 }, () => {
  const mockIdentity = ['ui-window-title-simulated', 'ui-mock-disconnected-message', 'ui-simulated-message',
    'PowerTamer (Simulated)', 'Données simulées'];
  const markers = ['exploration-nav-cooling', 'exploration-summary-cooling', 'Who controls what', 'exploration-scenario-title',
    'scenario.selected', 'profile-preview-select', 'monitor-inspect-diagnostic', 'hardware-curve-save', 'fans-workspace', 'hardware.fans.',
    'pt-metric-bar', 'pt-sensor-card', 'pt-fan-control-card', 'pt-calibration-dialog', 'pt-curve-preview', 'pt-curve-editor', 'pt-load-meter-track',
    'hardware.curve.', 'observation-title', 'activity.observation', 'dashboard-title', 'dashboard.layout',
    ...exploratoryScenarios.ids.flatMap((id) => [`exploration-scenario-${id}`, scenarioCatalogue[id].description]), 'exploration-updates-retained', 'settings.updates', ...mockIdentity];
  for (const debug of [false, true]) {
    const stable = build('stable', debug);
    assert.equal(stable.hasSourceMaps, false, 'stable bundle includes source maps');
    for (const marker of markers) assert.equal(stable.text.includes(marker), false, `stable bundle contains ${marker}`);
    for (const { description } of Object.values(browserScenarios)) {
      assert.equal(stable.text.includes(description), false, `stable bundle contains browser fixture metadata: ${description}`);
    }
  }
  const { text: dev } = build('dev');
  for (const marker of mockIdentity) assert.ok(dev.includes(marker), `mock-capable bundle lacks ${marker}`);
  assert.equal(dev.includes('exploration-nav-cooling'), true, 'dev bundle lacks the exploration module');
  assert.equal(dev.includes('exploration-updates-retained'), true, 'dev bundle lacks the Settings module');
  assert.ok(dev.includes('exploration-scenario-title'), 'dev bundle lacks the scenario selector');
  for (const component of ['metric-bar', 'sensor-card', 'fan-control-card', 'calibration-dialog', 'curve-preview', 'curve-editor']) {
    assert.ok(dev.includes('pt-' + component), 'Missing selected fan style ' + component);
  }
  assert.ok(dev.includes('hardware-curve-save'), 'dev bundle lacks the hardware spaces');
  assert.ok(dev.includes('activity.observation'), 'dev bundle lacks Observation');
  assert.ok(dev.includes('dashboard-title'), 'dev bundle lacks the dashboard');
  assert.equal(dev.includes('Who controls what'), true, 'dev bundle lacks the exploration catalog');
  for (const id of Object.keys(browserScenarios)) {
    const description = browserScenarios[id].description;
    assert.equal(dev.includes(description), false, `dev bundle contains browser fixture metadata for ${id}`);
  }
});

test('fan examples interpolate, combine, limit rates and retain independent controls', () => {
  const state = defaults();
  const [radiator, intake] = state.fans;
  state.curves[0].source = 'cpu';
  state.cpu = 45;
  state.gpu = 95;
  assert.deepEqual(evaluate(state).map(v => v.demand), [38, 100]);
  assert.equal(target(intake, state), 100);
  state.combine = 'minimum';
  assert.equal(target(intake, state), 38);
  radiator.enabled = false;
  intake.fall = 1;
  advance(state);
  assert.equal(radiator.speed, 40);
  assert.equal(intake.speed, 39);
  state.combine = 'maximum';
  advance(state);
  assert.equal(intake.speed, 49);
  state.rules[1].seconds = 2;
  state.cpu = 75;
  assert.equal(calculate([...state.history, state], state.rules[1]), 60);
  intake.mode = 'manual';
  intake.manual = 18;
  intake.speed = 0;
  assert.equal(target(intake, state), 0);
  intake.manual = 85;
  intake.maximum = 70;
  assert.equal(target(intake, state), 70);
  const restored = restore(JSON.stringify(state));
  assert.deepEqual(restored, state);
  restored.curves[0].points = [20, 90, 30];
  assert.throws(() => restore(JSON.stringify(restored)));
  assert.throws(() => restore('null'));
});

test('sensor order distinguishes peaks on different channels', () => {
  const inputs = [{ cpu: 20, gpu: 80, board: 35, psu: 40, time: 0 }, { cpu: 80, gpu: 20, board: 35, psu: 40, time: 1 }];
  const rule = { ...recipe('peaks'), group: 'both' };
  assert.equal(calculate(inputs, rule), 80);
  rule.timeFirst = false;
  assert.equal(calculate(inputs, rule), 50);
  const hot = recipe('peaks');
  const frames = Array.from({ length: 5 }, (_, time) => ({ cpu: 60, gpu: 30, time }));
  assert.equal(calculate(frames, hot), 67.3);
});

test('sensor mixes can read earlier slots and refuse cycles', () => {
  const s = defaults();
  const rule = { ...recipe('hotter'), group: 'mix', inputs: [0, 'psu'], across: 'difference' };
  s.rules.push(rule);
  assert.equal(sensors(s)[2], 11);
  s.gpu = 75;
  assert.equal(sensors(s)[2], 37);
  assert.deepEqual(restore(JSON.stringify(s)), s);
  rule.inputs = [2, 'cpu'];
  assert.throws(() => restore(JSON.stringify(s)));
});

test('deletion protects consumers and preserves later links', () => {
  const s = defaults();
  s.rules.push({ ...recipe('hotter'), group: 'mix', inputs: [0, 'board'] });
  s.curves[1].source = 2;
  assert.equal(removeRule(s, 0), false);
  assert.equal(removeRule(s, 2), false);
  assert.equal(removeRule(s, 1), true);
  assert.equal(s.curves[1].source, 1);
  assert.deepEqual(restore(JSON.stringify(s)), s);
});
