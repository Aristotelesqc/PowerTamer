import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { FluentBundle, FluentResource } from '@fluent/bundle';
import { integratedRoutes, resolveRoutes } from '../src/routes.ts';

const root = fileURLToPath(new URL('..', import.meta.url));
const locales = (code) => readFileSync(join(root, '../../locales', code, 'exploration.ftl'), 'utf8');

function build(channel) {
  const out = mkdtempSync(join(tmpdir(), 'pt-ui-'));
  const env = { ...process.env, POWERTAMER_BUILD_CHANNEL: channel };
  delete env.POWERTAMER_RELEASE_TAG;
  execFileSync(process.execPath, [join(root, 'node_modules/vite/bin/vite.js'), 'build', '--outDir', out,
    '--emptyOutDir', '--logLevel', 'error'], { cwd: root, env, stdio: 'pipe' });
  const files = readdirSync(out, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
  const text = files.map((entry) => readFileSync(join(entry.parentPath, entry.name), 'utf8')).join('\n');
  rmSync(out, { recursive: true, force: true });
  return text;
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

test('stable bundles contain no exploratory content; mock-capable bundles do', { timeout: 120_000 }, () => {
  const markers = ['exploration-nav-cooling', 'exploration-summary-cooling', 'Who controls what'];
  const stable = build('stable');
  for (const marker of markers) assert.equal(stable.includes(marker), false, `stable bundle contains ${marker}`);
  const dev = build('dev');
  assert.equal(dev.includes('exploration-nav-cooling'), true, 'dev bundle lacks the exploration module');
  assert.equal(dev.includes('Who controls what'), true, 'dev bundle lacks the exploration catalog');
});
