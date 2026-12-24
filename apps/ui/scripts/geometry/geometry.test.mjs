import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import vm from 'node:vm';
import { languages } from '../catalogs.mjs';
import { createPlaywrightAdapter } from './adapter.mjs';
import { composeRunCode } from './compose.mjs';
import { createGeometryCore } from './core.mjs';
import { createLanguages } from './languages.mjs';
import { createOverlayController } from './overlay.mjs';

const core = createGeometryCore();
const source = (name) => readFileSync(new URL(name, import.meta.url), 'utf8');

function snap(state, subjects, extra = {}) {
  return { state, subjects, ...extra };
}

function box(x, y, width, height) {
  return { rect: { x, y, width, height } };
}

function report(invariants, snapshots, environment = {}) {
  return core.buildReport({
    scenario: 'unit', component: 'unit', snapshots, invariants, environment, command: 'node --test',
  });
}

test('the factories that run in the browser import nothing', () => {
  for (const name of ['core.mjs', 'adapter.mjs', 'overlay.mjs', 'languages.mjs', 'language-checks.mjs']) {
    const code = source(name).replace(/\/\/.*$/gm, '').replace(/\/\*[\s\S]*?\*\//g, '');
    assert.doesNotMatch(code, /^\s*import\b/m, `${name} has a static import`);
    assert.doesNotMatch(code, /\bimport\s*\(/, `${name} has a dynamic import`);
    assert.doesNotMatch(code, /\brequire\s*\(/, `${name} calls require`);
  }
});

test('the core references no Playwright, DOM, PowerTamer or framework code', () => {
  const code = source('core.mjs').replace(/\/\/.*$/gm, '');
  for (const word of [
    'playwright', 'page', 'locator', 'document', 'window', 'svelte', 'tauri', 'vite', 'powertamer', '../',
  ]) {
    assert.doesNotMatch(code, new RegExp(`\\b${word.replace(/[./]/g, '\\$&')}`, 'i'), `core mentions ${word}`);
  }
});

test('the overlay knows no PowerTamer selectors', () => {
  const code = source('overlay.mjs').replace(/\/\/.*$/gm, '');
  assert.doesNotMatch(code, /\.pt-[a-z]|powertamer/i);
});

test('the factories run isolated, as playwright-cli run-code inlines them', () => {
  const isolated = vm.runInNewContext(`(${createGeometryCore})()`, {});
  assert.equal(isolated.DEFAULT_TOLERANCE_PX, 0.5);
  const adapter = vm.runInNewContext(`(${createPlaywrightAdapter})(core)`, { core: isolated });
  assert.equal(typeof adapter.run, 'function');
  const overlay = vm.runInNewContext(`(${createOverlayController})()`, {});
  assert.equal(typeof overlay.install, 'function');
});

test('the application never loads the harness or the overlay', () => {
  // The bundle is built from index.html and src/ only; none of it may reach the harness.
  const root = new URL('../../', import.meta.url);
  const files = [new URL('index.html', root), ...readdirSync(new URL('src/', root), { recursive: true })
    .filter((name) => /\.(svelte|ts|js|mjs|css|html)$/.test(name)).map((name) => new URL(`src/${name}`, root))];
  assert.ok(files.length > 10);
  for (const file of files) {
    const code = readFileSync(file, 'utf8');
    assert.doesNotMatch(code, /scripts\/geometry|geometry\/(?:core|adapter|overlay|compose|digest|report-digest)|harness\/|__ptGeometryOverlay|data-pt-geometry-overlay/,
      `${file.pathname} references the geometry harness`);
  }
});

test('a production build contains no harness, gallery or overlay code', () => {
  // Real `vite build`, then look for the harness markers in every emitted file.
  const out = mkdtempSync(join(tmpdir(), 'pt-build-'));
  try {
    execFileSync('pnpm', ['exec', 'vite', 'build', '--outDir', out, '--emptyOutDir'], {
      cwd: fileURLToPath(new URL('../../', import.meta.url)), stdio: 'pipe', shell: process.platform === 'win32',
    });
    const emitted = readdirSync(out, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
    assert.ok(emitted.length > 0);
    for (const entry of emitted) {
      const code = readFileSync(join(entry.parentPath, entry.name), 'utf8');
      assert.doesNotMatch(code, /__ptGeometryOverlay|data-pt-geometry-overlay|ui-geometry-report|preview-harness-|preview-catalogue-|preview-lab-|data-lab-matrix|lab-cell|harness\/Gallery|rr-workbench|--rr-|data-rr-|__renderrail|renderrail\.inspection-context|en-XA|ar-XB|ja-XC/,
        `${entry.name} contains harness code`);
    }
    assert.ok(!emitted.some((entry) => /^harness/.test(entry.name)), 'no harness page is emitted');
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
});

test('the RenderRail browser preview builds the development pages under the Pages base (#455)', () => {
  const out = mkdtempSync(join(tmpdir(), 'pt-site-'));
  try {
    execFileSync('pnpm', ['exec', 'vite', 'build', '--mode', 'renderrail', '--outDir', out, '--emptyOutDir'], {
      cwd: fileURLToPath(new URL('../../', import.meta.url)), stdio: 'pipe', shell: process.platform === 'win32',
      env: { ...process.env, PT_RENDERRAIL_BASE: '/PowerTamer/', GITHUB_SHA: '0123456789abcdef0123456789abcdef01234567' },
    });
    for (const page of ['harness/index.html', 'harness/lab.html', 'harness/primitives.html', 'scripts/fixtures/settings-pages.html']) {
      const html = readFileSync(join(out, page), 'utf8');
      assert.match(html, /src="\/PowerTamer\/assets\//, `${page} loads its script under the Pages base`);
      assert.doesNotMatch(html, /(src|href)="https?:/, `${page} loads nothing from another origin`);
    }
    assert.match(readFileSync(join(out, 'index.html'), 'utf8'), /url=harness\//, 'the site root sends visitors to the workbench');
    assert.ok(readdirSync(out).includes('.nojekyll'), 'GitHub Pages serves the files as built');
    const scripts = readdirSync(join(out, 'assets')).filter((name) => name.endsWith('.js'))
      .map((name) => readFileSync(join(out, 'assets', name), 'utf8')).join('\n');
    assert.match(scripts, /0123456789abcdef0123456789abcdef01234567/, 'the copied context names the commit the site was built from');
    assert.doesNotMatch(scripts, /__renderrail\/revision/, 'the static site does not ask a dev server for its revision');
    assert.ok(!readdirSync(out, { recursive: true }).some((name) => String(name).endsWith('.map')), 'no source maps');
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
});

test('the workbench Components page renders like the application page', () => {
  // The workbench frames harness/primitives.html on every host (#455): it needs the
  // application page's solid window surface and its text-scale opt-in.
  const app = readFileSync(new URL('../../index.html', import.meta.url), 'utf8');
  const page = readFileSync(new URL('../../harness/primitives.html', import.meta.url), 'utf8');
  for (const marker of ['data-backdrop="solid"', '<meta name="text-scale" content="scale" />']) {
    assert.ok(app.includes(marker), `index.html still has ${marker}`);
    assert.ok(page.includes(marker), `harness/primitives.html has ${marker}`);
  }
});

test('the browser preview base must be an absolute folder path', async () => {
  const { siteBase } = await import('../../harness/site.ts');
  assert.equal(siteBase({}), '/PowerTamer/');
  assert.equal(siteBase({ PT_RENDERRAIL_BASE: '/' }), '/');
  for (const bad of ['PowerTamer/', '/PowerTamer', 'https://example.com/', '/a b/', '//evil/']) {
    assert.throws(() => siteBase({ PT_RENDERRAIL_BASE: bad }), /PT_RENDERRAIL_BASE/, bad);
  }
});

test('every workbench message exists in every preview catalog', () => {
  // The workbench falls back to the key itself when a message is missing, which a
  // reviewer would only notice on screen; check the literal keys it uses instead.
  const gallery = source('../../harness/Gallery.svelte');
  const used = new Set(gallery.match(/preview-harness-[a-z-]*[a-z]/g));
  for (const theme of ['system', 'light', 'dark']) used.add(`preview-harness-theme-${theme}`);
  for (const { tag } of createLanguages().PSEUDO_LANGUAGES) used.add(`preview-harness-pseudo-${tag.toLowerCase()}`);
  assert.ok(used.size > 20);
  for (const locale of languages) {
    const catalog = readFileSync(new URL(`../../../../locales/${locale}/ui-preview.ftl`, import.meta.url), 'utf8');
    const defined = new Set([...catalog.matchAll(/^(preview-harness-[a-z-]+) = \S/gm)].map(([, key]) => key));
    for (const key of used) assert.ok(defined.has(key), `${locale}: ${key}`);
  }
});

test('composed run-code is one function expression that injects geometry and options', async () => {
  const code = composeRunCode('async (page, { geometry, scenario }) => ({ scenario, tolerance: geometry.core.DEFAULT_TOLERANCE_PX, '
    + 'overlay: typeof geometry.overlay.install, page });\n', { scenario: 'demo' });
  const run = vm.runInNewContext(`(${code})`, {});
  assert.deepEqual(JSON.parse(JSON.stringify(await run('page'))),
    { scenario: 'demo', tolerance: 0.5, overlay: 'function', page: 'page' });
  assert.throws(() => composeRunCode('const x = 1;'), /single async function/);
});

test('a composed host that throws midway hands over the reports it already built (#334)', async () => {
  const input = JSON.stringify({
    scenario: 'measured-before-throw', component: 'unit', command: 'node --test', environment: {},
    snapshots: [{ state: 'off', subjects: { s: { rect: { x: 0, y: 0, width: 10, height: 10 } } } }, { state: 'on', subjects: { s: { rect: { x: 0, y: 0, width: 10, height: 10 } } } }],
    invariants: [{ id: 'stable', kind: 'stable-bounds', subject: 's' }],
  });
  const code = composeRunCode(`async (page, { geometry }) => { geometry.core.buildReport(${input}); throw new Error('step timed out'); }`);
  const run = vm.runInNewContext(`(${code})`, {});
  const error = await run('page').then(() => null, (thrown) => thrown);
  assert.equal(error?.message, 'step timed out');
  assert.deepEqual(Array.from(error.reports, ({ scenario }) => scenario), ['measured-before-throw']);
});

test('stable bounds pass within 0.5 px and fail at a structural shift', () => {
  const ok = report([{ id: 'stable', kind: 'stable-bounds', subject: 's' }], [
    snap('off', { s: box(10, 10, 40, 20) }),
    snap('on', { s: box(10.4, 9.6, 40.5, 20) }),
  ]);
  assert.equal(ok.status, 'pass');
  assert.equal(ok.results[0].tolerance, 0.5);

  const shifted = report([{ id: 'stable', kind: 'stable-bounds', subject: 's' }], [
    snap('off', { s: box(10, 10, 40, 20) }),
    snap('busy', { s: box(10, 10, 40, 20) }),
    snap('on', { s: box(22, 10, 40, 20) }),
  ]);
  assert.equal(shifted.status, 'fail');
  const failure = shifted.results[0].observations.find(({ status }) => status === 'fail');
  assert.deepEqual(
    { state: failure.state, baselineState: failure.baselineState, property: failure.property,
      expected: failure.expected, observed: failure.observed, delta: failure.delta, structural: failure.structural },
    { state: 'on', baselineState: 'off', property: 'x', expected: 10, observed: 22, delta: 12, structural: true },
  );
  assert.deepEqual(failure.bounds.before, { x: 10, y: 10, width: 40, height: 20 });
  assert.deepEqual(failure.bounds.after, { x: 22, y: 10, width: 40, height: 20 });
  assert.equal(failure.displacement, 12);
  assert.match(shifted.summary[0], /^FAIL unit stable: s\.x expected 10, observed 22 \(\+12 px\) from "off" to "on"/);
});

test('a sub-pixel shift above a custom tolerance fails and the tolerance is reported', () => {
  const result = report([{ id: 'tight', kind: 'stable-bounds', subject: 's', properties: ['x'], tolerance: 0.1 }], [
    snap('a', { s: box(0, 0, 1, 1) }),
    snap('b', { s: box(0.3, 0, 1, 1) }),
  ]);
  assert.equal(result.status, 'fail');
  assert.equal(result.results[0].tolerance, 0.1);
  assert.equal(result.results[0].observations[0].structural, false);
  assert.match(result.summary[0], /tolerance 0\.1 px/);
});

test('declared exceptions are reported, never silently tolerated', () => {
  const result = report([{
    id: 'reflow', kind: 'stable-bounds', subject: 's',
    exceptions: [{ property: 'height', reason: 'Text wraps at 600 px by design.' }],
  }], [snap('a', { s: box(0, 0, 10, 10) }), snap('b', { s: box(0, 0, 10, 30) })]);
  assert.equal(result.status, 'pass');
  const excepted = result.results[0].observations.find(({ property }) => property === 'height');
  assert.equal(excepted.status, 'excepted');
  assert.equal(excepted.exception, 'Text wraps at 600 px by design.');
  assert.deepEqual(result.results[0].exceptions, [{ property: 'height', reason: 'Text wraps at 600 px by design.' }]);
  assert.throws(() => report([{ id: 'x', kind: 'stable-bounds', subject: 's', exceptions: [{ property: 'x' }] }],
    [snap('a', { s: box(0, 0, 1, 1) }), snap('b', { s: box(0, 0, 1, 1) })]), /must state a reason/);
});

test('stable inset detects padding that depends on the state', () => {
  const card = (padding) => ({ card: box(0, 0, 400, 60), select: box(padding, 12, 400 - 2 * padding, 36) });
  const result = report([{ id: 'inset', kind: 'stable-inset', container: 'card', subject: 'select' }], [
    snap('short', card(16)),
    snap('long', card(24)),
  ]);
  assert.equal(result.status, 'fail');
  const sides = Object.fromEntries(result.results[0].observations.map(({ property, delta }) => [property, delta]));
  assert.deepEqual(sides, { top: 0, right: 8, bottom: 0, left: 8 });
});

test('no-overflow and contained report the excess in px', () => {
  const scroll = { scrollWidth: 760, clientWidth: 600, scrollHeight: 400, clientHeight: 400 };
  const overflow = report([{ id: 'overflow', kind: 'no-overflow', subject: 'main', axis: 'inline' }],
    [snap('default', { main: { ...box(0, 0, 600, 400), scroll } })]);
  assert.equal(overflow.status, 'fail');
  assert.equal(overflow.results[0].observations[0].observed, 160);

  const outside = report([{ id: 'inside', kind: 'contained', container: 'row', subject: 'switch' }],
    [snap('on', { row: box(0, 0, 300, 40), switch: box(280, 10, 40, 20) })]);
  assert.equal(outside.status, 'fail');
  const right = outside.results[0].observations.find(({ property }) => property === 'right');
  assert.equal(right.observed, -20);
});

test('missing data is unavailable, with its reason, not a pass', () => {
  const result = report([{ id: 'stable', kind: 'stable-bounds', subject: 's' }], [
    snap('off', { s: box(0, 0, 1, 1) }),
    snap('on', {}, { unavailable: { s: 'locator matched 0 elements, expected 1' } }),
  ]);
  assert.equal(result.status, 'unavailable');
  assert.equal(result.results[0].observations[0].reason, 'locator matched 0 elements, expected 1');
  assert.match(result.summary[0], /^UNAVAILABLE .*locator matched 0 elements/);
});

test('the report carries the environment, policy and reproduce command', () => {
  const result = report([{ id: 'stable', kind: 'stable-bounds', subject: 's' }],
    [snap('a', { s: box(0, 0, 1, 1) }), snap('b', { s: box(0, 0, 1, 1) })],
    { viewport: { width: 600, height: 800 }, devicePixelRatio: 1.25, textScale: 2, theme: 'dark', locale: 'fr', runtime: 'webview2' });
  assert.equal(result.schema, 'ui-geometry-report/1');
  assert.equal(result.environment.devicePixelRatio, 1.25);
  assert.equal(result.environment.revision, 'unavailable');
  assert.equal(result.policy.defaultTolerancePx, 0.5);
  assert.equal(result.policy.structuralShiftPx, 1);
  assert.equal(result.command, 'node --test');
  assert.match(result.summary[0], /dpr 1\.25, text 2, 600x800, fr, dark, webview2/);
  assert.doesNotThrow(() => JSON.parse(JSON.stringify(result)));
});

test('the report names the operating system it was measured on, when known (#457)', () => {
  const specs = [{ id: 'stable', kind: 'stable-bounds', subject: 's' }];
  const states = [snap('a', { s: box(0, 0, 1, 1) }), snap('b', { s: box(0, 0, 1, 1) })];
  const linux = report(specs, states, { runtime: 'browser', platform: 'linux' });
  assert.equal(linux.environment.platform, 'linux');
  assert.match(linux.summary[0], /, browser on linux\)$/);
  const older = report(specs, states, { runtime: 'browser' });
  assert.equal(older.environment.platform, 'unavailable');
  assert.match(older.summary[0], /, browser\)$/);
});

test('malformed measurements and specs are rejected', () => {
  assert.throws(() => core.rect({ x: 0, y: 0, width: Number.NaN, height: 1 }), /finite number/);
  assert.throws(() => core.rect({ x: 0, y: 0, width: -1, height: 1 }), /negative size/);
  assert.throws(() => core.evaluate({ id: 'k', kind: 'nope', subject: 's' }, [snap('a', {})]), /unknown invariant kind/);
  assert.throws(() => core.evaluate({ id: 'k', kind: 'stable-bounds', subject: 's' }, [snap('a', {})]), /at least two states/);
});

test('aligned compares every group member with the first, per state', () => {
  const group = (...xs) => xs.map((x) => ({ rect: { x, y: 0, width: 40, height: 20 } }));
  const ok = report([{ id: 'right-edge', kind: 'aligned', group: 'switches', edge: 'right' }],
    [snap('a', {}, { groups: { switches: group(100, 100.3, 99.8) } })]);
  assert.equal(ok.status, 'pass');
  assert.equal(ok.results[0].observations.length, 2);

  const ragged = report([{ id: 'right-edge', kind: 'aligned', group: 'switches', edge: 'right' }],
    [snap('a', {}, { groups: { switches: group(100, 100, 76) } })]);
  assert.equal(ragged.status, 'fail');
  const failure = ragged.results[0].observations.find(({ status }) => status === 'fail');
  assert.deepEqual({ subject: failure.subject, reference: failure.reference, expected: failure.expected, observed: failure.observed },
    { subject: 'switches[2]', reference: 'switches[0]', expected: 140, observed: 116 });
  assert.match(ragged.summary[0], /switches\[2\]\.right expected 140, observed 116 \(-24 px\)/);

  const named = report([{ id: 'centre', kind: 'aligned', subjects: ['a', 'b'], edge: 'center-y' }],
    [snap('a', { a: box(0, 0, 10, 20), b: box(50, 5, 10, 10) })]);
  assert.equal(named.status, 'pass');
});

test('multi-subject invariants need at least two members to prove anything', () => {
  const single = report([{ id: 'lonely', kind: 'aligned', group: 'g', edge: 'left' }],
    [snap('a', {}, { groups: { g: [box(0, 0, 1, 1)] } })]);
  assert.equal(single.status, 'unavailable');
  assert.match(single.results[0].observations[0].reason, /1 member\(s\) measured, at least 2 needed/);
  const absent = report([{ id: 'none', kind: 'no-overlap', group: 'g' }],
    [snap('a', {}, { unavailable: { g: 'group matched 0 elements' } })]);
  assert.equal(absent.status, 'unavailable');
  assert.equal(absent.results[0].observations[0].reason, 'group matched 0 elements');
});

test('no-overlap reports the intersection depth of each pair', () => {
  const result = report([{ id: 'apart', kind: 'no-overlap', subjects: ['label', 'reset', 'switch'] }], [
    snap('off', { label: box(0, 0, 100, 20), reset: box(110, 0, 30, 20), switch: box(150, 0, 40, 20) }),
    snap('on', { label: box(0, 0, 100, 20), reset: box(110, 0, 30, 20), switch: box(130, 0, 40, 20) }),
  ]);
  assert.equal(result.status, 'fail');
  assert.equal(result.results[0].observations.length, 6);
  const failure = result.results[0].observations.find(({ status }) => status === 'fail');
  assert.deepEqual({ state: failure.state, subject: failure.subject, other: failure.other, observed: failure.observed },
    { state: 'on', subject: 'reset', other: 'switch', observed: 10 });
  assert.match(result.summary[0], /reset and switch\.overlap expected 0, observed 10/);
  const touching = report([{ id: 'touch', kind: 'no-overlap', subjects: ['a', 'b'] }],
    [snap('a', { a: box(0, 0, 10, 10), b: box(10, 0, 10, 10) })]);
  assert.equal(touching.status, 'pass');
});

test('on-grid measures the distance to the nearest grid line', () => {
  const card = { ...box(0, 0, 400, 80), border: { top: 1, right: 1, bottom: 1, left: 1 } };
  const result = report([{ id: 'grid', kind: 'on-grid', container: 'card', subject: 'title', grid: 4, edges: ['left', 'top'] }], [
    snap('a', { card, title: box(17, 13, 200, 20) }),
    snap('b', { card, title: box(18, 13.3, 200, 20) }),
  ]);
  assert.equal(result.status, 'fail');
  const values = result.results[0].observations.map(({ state, property, delta, status }) => `${state}.${property} ${delta} ${status}`);
  assert.deepEqual(values, ['a.left 0 pass', 'a.top 0 pass', 'b.left 1 fail', 'b.top 0.3 pass']);
  assert.equal(result.results[0].observations[0].grid, 4);
  const outer = report([{ id: 'grid', kind: 'on-grid', container: 'card', subject: 'title', grid: 4, edges: ['left'], from: 'border' }],
    [snap('a', { card, title: box(17, 13, 200, 20) })]);
  assert.equal(outer.results[0].observations[0].delta, 1);
  const unmeasured = report([{ id: 'grid', kind: 'on-grid', container: 'card', subject: 'title', grid: 4 }],
    [snap('a', { card: box(0, 0, 400, 80), title: box(16, 12, 200, 20) })]);
  assert.equal(unmeasured.status, 'unavailable');
  assert.throws(() => core.evaluate({ id: 'g', kind: 'on-grid', container: 'c', subject: 's', grid: 0 },
    [snap('a', { c: box(0, 0, 1, 1), s: box(0, 0, 1, 1) })]), /grid must be positive/);
});

test('min-size flags a collapsed control and a too-small hit target', () => {
  const result = report([{ id: 'targets', kind: 'min-size', group: 'buttons', width: 32, height: 32 }],
    [snap('a', {}, { groups: { buttons: [box(0, 0, 32, 32), box(40, 0, 24, 32)] } })]);
  assert.equal(result.status, 'fail');
  const failure = result.results[0].observations.find(({ status }) => status === 'fail');
  assert.deepEqual({ subject: failure.subject, property: failure.property, observed: failure.observed, delta: failure.delta },
    { subject: 'buttons[1]', property: 'width', observed: 24, delta: -8 });
  const one = report([{ id: 'one', kind: 'min-size', subject: 's', height: 32 }], [snap('a', { s: box(0, 0, 1, 32) })]);
  assert.equal(one.status, 'pass');
  assert.throws(() => core.evaluate({ id: 'm', kind: 'min-size', subject: 's' }, [snap('a', { s: box(0, 0, 1, 1) })]),
    /needs width, height or both/);
});

test('the catalogue lists every kind and specs with unknown parameters are rejected', () => {
  assert.deepEqual(core.CATALOG.map(({ kind }) => kind),
    ['stable-bounds', 'stable-inset', 'no-overflow', 'contained', 'mirrored', 'aligned', 'no-overlap', 'on-grid', 'min-size', 'focus-order']);
  for (const entry of core.CATALOG) assert.ok(entry.description.length > 20, entry.kind);
  const two = [snap('a', { s: box(0, 0, 1, 1) }), snap('b', { s: box(0, 0, 1, 1) })];
  assert.throws(() => core.evaluate({ id: 't', kind: 'stable-bounds', subject: 's', tolerence: 2 }, two),
    /unknown parameter tolerence/);
  assert.throws(() => core.evaluate({ id: 't', kind: 'stable-inset', subject: 's' }, two), /needs container/);
  assert.throws(() => core.evaluate({ id: 't', kind: 'aligned', edge: 'left', group: 'g', subjects: ['s'] }, two),
    /exactly one of subjects, group/);
  assert.throws(() => core.evaluate({ id: 't', kind: 'aligned', edge: 'middle', subjects: ['s', 's'] }, two), /edge must be one of/);
});

test('focus-order flags a Tab stop that jumps back up or left on its row', () => {
  const stop = (label, x, y) => ({ label, rect: { x, y, width: 80, height: 32 } });
  const run = (sequence) => report([{ id: 'order', kind: 'focus-order', sequence: 'tab' }],
    [snap('default', {}, { sequences: { tab: sequence } })]);
  const ok = run([stop('a', 0, 0), stop('b', 100, 0), stop('c', 0, 40), stop('d', 100, 40.2)]);
  assert.equal(ok.status, 'pass');
  assert.equal(ok.results[0].observations.length, 3);

  const up = run([stop('a', 0, 100), stop('b', 0, 40), stop('c', 0, 140)]);
  assert.equal(up.status, 'fail');
  const failure = up.results[0].observations.find(({ status }) => status === 'fail');
  assert.deepEqual({ subject: failure.subject, previous: failure.previous, property: failure.property, delta: failure.delta },
    { subject: 'b', previous: 'a', property: 'block', delta: -60 });
  assert.match(up.summary[0], /FAIL unit order: b\.block expected >= 0, observed -60/);

  const left = run([stop('a', 200, 0), stop('b', 100, 0)]);
  assert.equal(left.results[0].observations[0].property, 'inline');
  assert.equal(left.status, 'fail');
  assert.equal(run([stop('a', 0, 0)]).status, 'unavailable');
  assert.equal(report([{ id: 'order', kind: 'focus-order', sequence: 'tab' }], [snap('default', {})]).status, 'unavailable');
  for (const rowOverlap of [0, 1.5, Number.NaN, '0.5']) {
    assert.throws(() => run([stop('a', 0, 0), stop('b', 100, 0)]) && report([{ id: 'order', kind: 'focus-order', sequence: 'tab', rowOverlap }],
      [snap('default', {}, { sequences: { tab: [stop('a', 0, 0), stop('b', 100, 0)] } })]), /rowOverlap/);
  }
});

test('the adapter fails a Tab sequence that stalls on one element or never ends', async () => {
  const adapter = createPlaywrightAdapter(core);
  // A fake page: Tab keeps the focus where it is (a trap), or walks through ever new stops.
  const fake = (next) => {
    let at = 0;
    const handle = { evaluate: async (fn) => (fn === adapter.describeFocusInPage ? { label: `stop-${at}` } : { rect: { x: at, y: 0, width: 10, height: 10 } }), dispose: async () => {} };
    return {
      evaluate: async () => {},
      evaluateHandle: async () => handle,
      keyboard: { press: async () => { at = next(at); } },
    };
  };
  await assert.rejects(adapter.tabSequence(fake((at) => (at < 2 ? at + 1 : at)), { max: 10 }), /focus trap/);
  await assert.rejects(adapter.tabSequence(fake((at) => at + 1), { max: 5 }), /not finished after 5 presses/);
});
