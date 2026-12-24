import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { FluentBundle, FluentResource } from '@fluent/bundle';
import { languages } from './catalogs.mjs';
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
  assert.deepEqual(integratedRoutes.map(({ id }) => id), ['status', 'tiers', 'keepAwake', 'monitors', 'lighting', 'general']);
  assert.equal(resolveRoutes().every(({ kind }) => kind === 'integrated'), true);
  assert.deepEqual(resolveRoutes().map(({ title, group }) => `${title}:${group ?? ''}`), [
    'ui-nav-home:', 'tiers-title:ui-nav-group-automation', 'keep-awake-title:ui-nav-group-automation',
    'ui-nav-monitors:ui-nav-group-hardware', 'lighting-title:ui-nav-group-hardware', 'ui-nav-settings:',
  ]);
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
  assert.equal(routes[2].title, 'ui-nav-settings');
});

test('exploration catalogs define the same messages in every language', () => {
  const ids = (source) => {
    const bundle = new FluentBundle('en');
    assert.deepEqual(bundle.addResource(new FluentResource(source)), []);
    return [...bundle._messages.keys()].sort();
  };
  for (const locale of languages) assert.deepEqual(ids(locales(locale)), ids(locales('en')), locale);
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

test('the gallery and machine selector can resolve all scenario messages in every language', () => {
  const galleryKeys = ['preview-harness-scenarios-exploratory-only',
    ...Object.values(scenarioCatalogue).map(({ description }) => description)];
  assert.equal(new Set(galleryKeys).size, galleryKeys.length);
  for (const locale of languages) {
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

test('monitor resolution dimensions are ungrouped in every language, as in Windows', async () => {
  const { readFileSync } = await import('node:fs');
  for (const locale of languages) {
    const bundle = new FluentBundle(locale, { useIsolating: false });
    const source = readFileSync(join(root, `../../locales/${locale}/monitors.ftl`), 'utf8');
    assert.deepEqual(bundle.addResource(new FluentResource(source)), []);
    const message = bundle.getMessage('monitors-dimensions');
    const errors = [];
    // The page passes the numbers as text, so Fluent applies no grouping.
    assert.equal(bundle.formatPattern(message.value, { width: '2560', height: '1440' }, errors),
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
  assert.equal(ids.length, 9);
  for (const code of languages) {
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
    'scenario.selected', 'profile-preview-select', 'hardware-curve-save', 'pt-load-meter-track',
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
  assert.ok(dev.includes('hardware-curve-save'), 'dev bundle lacks the hardware spaces');
  assert.ok(dev.includes('activity.observation'), 'dev bundle lacks Observation');
  assert.ok(dev.includes('dashboard-title'), 'dev bundle lacks the dashboard');
  assert.equal(dev.includes('Who controls what'), true, 'dev bundle lacks the exploration catalog');
  for (const id of Object.keys(browserScenarios)) {
    const description = browserScenarios[id].description;
    assert.equal(dev.includes(description), false, `dev bundle contains browser fixture metadata for ${id}`);
  }
});
