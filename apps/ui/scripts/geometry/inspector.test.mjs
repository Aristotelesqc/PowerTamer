import assert from 'node:assert/strict';
import test from 'node:test';
import { formatInspection } from './inspection.mjs';
import { originalPosition, parseDataUrlMap } from './sourcemap.mjs';

// "AAAA;AACA,CAAC;AAEA": line 0 -> (src 0, line 0, col 0); line 1: col 0 -> line 1, col 0 and col 1 -> line 1, col 1;
// line 2: col 0 -> line 3, col 1 (original columns carry over lines).
const map = { version: 3, sources: ['a.css'], mappings: 'AAAA;AACA,CAAC;AAEA' };

test('originalPosition maps generated lines and columns back to the source', () => {
  assert.deepEqual(originalPosition(map, 0, 0), { source: 'a.css', line: 0, column: 0 });
  assert.deepEqual(originalPosition(map, 1, 0), { source: 'a.css', line: 1, column: 0 });
  assert.deepEqual(originalPosition(map, 1, 5), { source: 'a.css', line: 1, column: 1 });
  assert.deepEqual(originalPosition(map, 2, 0), { source: 'a.css', line: 3, column: 1 });
  assert.equal(originalPosition(map, 9, 0), null);
});

test('parseDataUrlMap reads base64 and percent-encoded data URLs', () => {
  const json = JSON.stringify(map);
  assert.deepEqual(parseDataUrlMap(`data:application/json;base64,${Buffer.from(json).toString('base64')}`), map);
  assert.deepEqual(parseDataUrlMap(`data:application/json,${encodeURIComponent(json)}`), map);
  assert.equal(parseDataUrlMap('https://example.test/x.map'), null);
});

test('formatInspection lists the source, box and rules, marks overridden and token values', () => {
  const text = formatInspection({
    found: true, selector: '.pt-card', index: 0, matches: 3, tag: 'section', className: 'pt-card',
    rect: { x: 1, y: 2, width: 608, height: 100 },
    box: { padding: [16, 16, 16, 16], margin: [0, 0, 0, 0], border: [1, 1, 1, 1], gap: [8, 16] },
    computed: { display: 'grid', width: '608px', gap: 'normal' },
    source: { file: 'apps/ui/src/components/SettingsCard.svelte', line: 18 }, ancestors: [],
    rules: [{
      selector: '.pt-card', file: 'apps/ui/src/styles/components/settings-card.css', line: 1, layer: 'components',
      declarations: [
        { name: 'display', value: 'flex', important: false, overridden: true, token: null },
        { name: 'padding', value: 'var(--space-4)', important: false, overridden: false, token: '--space-4', tokenValue: '1rem' },
      ],
    }],
    note: null,
  });
  assert.match(text, /Rendered by: apps\/ui\/src\/components\/SettingsCard\.svelte:18/);
  assert.match(text, /padding 16; margin 0; border 1; gap 8 \/ 16/);
  assert.match(text, /settings-card\.css:1 {2}\.pt-card @layer components/);
  assert.match(text, /display: flex {3}\(overridden\)/);
  assert.match(text, /padding: var\(--space-4\) {2}\[--space-4 = 1rem\]/);
  assert.match(formatInspection({ found: false, selector: '.x', index: 0 }), /No element matches \.x/);
});

const { buildInspectionContext, contractsFor, INSPECTION_CONTEXT_SCHEMA, quoteArgument, reproduceCommand } = await import('./inspection-context.mjs');
const { componentLine } = await import('./inspection.mjs');

const sampleDescription = {
  tag: 'h2',
  component: {
    id: 'settings-card', version: 'v1', instance: { index: 3, count: 5, name: 'Power plan' }, enclosing: [],
    bounds: { x: 0, y: 228, width: 640, height: 72 },
  },
  rect: { x: 12.5, y: 240, width: 608, height: 24 },
  scroll: { x: 0, y: 120 },
  colorScheme: 'dark',
  box: { padding: [0, 0, 0, 0], margin: [0, 0, 0, 0], border: [0, 0, 0, 0], gap: [0, 0] },
  chain: [{ tag: 'h2', className: 'pt-card-title', file: 'src/components/settings-card/v1.svelte', line: 12, column: 4 }],
};
const sampleInput = {
  view: 'app',
  route: 'http://localhost:1420/scripts/fixtures/settings-pages.html?simulated=true&system=en&scenario=balanced',
  scenario: 'balanced', locale: 'en', previewTheme: 'dark', textScale: 150,
  viewport: { width: 960, height: 800 }, selector: 'main > section:nth-of-type(3) > h2',
  description: sampleDescription,
  contracts: [{ name: 'a', tags: [], anchors: ['settings-card'] }, { name: 'b', tags: ['settings-card'], anchors: ['select'] }],
  revision: { commit: '0123456789abcdef0123456789abcdef01234567', dirty: false }, platform: 'linux',
};

test('the inspection context has the documented, versioned shape', () => {
  const context = buildInspectionContext(sampleInput);
  assert.equal(context.schema, INSPECTION_CONTEXT_SCHEMA);
  assert.equal(context.platform, 'linux');
  assert.equal(buildInspectionContext({ ...sampleInput, platform: undefined }).platform, null, 'unknown is null');
  assert.deepEqual(Object.keys(context), [
    'schema', 'revision', 'platform', 'view', 'route', 'scenario', 'lab', 'locale', 'previewTheme', 'colorScheme', 'textScale',
    'viewport', 'scroll', 'component', 'element', 'bounds', 'box', 'source', 'command',
  ]);
  assert.deepEqual(Object.keys(context.component), ['id', 'version', 'instance', 'enclosing', 'bounds', 'contracts']);
  assert.equal(context.route, '/scripts/fixtures/settings-pages.html?simulated=true&system=en&scenario=balanced');
  assert.deepEqual(context.component.instance, { index: 3, count: 5, name: 'Power plan' });
  assert.deepEqual(context.component.contracts, ['a']);
  assert.deepEqual(context.source, { file: 'apps/ui/src/components/settings-card/v1.svelte', line: 12 });
  assert.equal(context.command,
    "node apps/ui/scripts/geometry/inspector.mjs '/scripts/fixtures/settings-pages.html?simulated=true&system=en&scenario=balanced' "
    + "'main > section:nth-of-type(3) > h2' --viewport 960x800 --theme dark --text-scale 150 --scroll 0,120");
  const lab = buildInspectionContext({ ...sampleInput, view: 'lab', route: '/harness/lab.html?lang=en', lab: { component: 'SettingsCard', props: { version: 'v2' } } });
  assert.equal(lab.command, null);
  assert.equal(lab.scenario, null);
  assert.deepEqual(lab.lab, { component: 'SettingsCard', view: 'interactive', state: null, scheme: null, props: { version: 'v2' } });
  const cell = buildInspectionContext({
    ...sampleInput, view: 'lab', route: '/harness/lab.html?lang=en',
    lab: { component: 'SettingsCard', view: 'matrix', state: 'v2-disabled', scheme: 'dark', props: { version: 'v2', disabled: true } },
  });
  assert.deepEqual(cell.lab, { component: 'SettingsCard', view: 'matrix', state: 'v2-disabled', scheme: 'dark', props: { version: 'v2', disabled: true } });
  assert.equal(cell.command, null);
  assert.equal(buildInspectionContext({ ...sampleInput, description: { ...sampleDescription, component: null } }).component, null);
});

test('the inspection context carries no machine-specific data', () => {
  const machine = [
    /[A-Za-z]:[\\/]/, /\/(?:home|Users|tmp|var|private)\//, /\\\\/, /https?:/, /localhost|127\.0\.0\.1/, /:\d{2,5}\//,
  ];
  const absolute = { ...sampleDescription, chain: [{ ...sampleDescription.chain[0], file: 'C:/Users/someone/PowerTamer/apps/ui/src/x.svelte' }] };
  const unix = { ...sampleDescription, chain: [{ ...sampleDescription.chain[0], file: '/home/someone/PowerTamer/apps/ui/src/x.svelte' }] };
  for (const description of [sampleDescription, absolute, unix]) {
    const text = JSON.stringify(buildInspectionContext({ ...sampleInput, description }));
    for (const pattern of machine) assert.doesNotMatch(text, pattern, `${pattern} in ${text}`);
  }
  assert.equal(buildInspectionContext({ ...sampleInput, description: absolute }).source, null);
});

test('the command quotes selectors for PowerShell, literally', () => {
  const selector = `a[title="it's \\"] > #\\$x\``;
  const command = reproduceCommand({ route: '/x.html', selector, viewport: { width: 600, height: 800 }, colorScheme: 'light', textScale: 100 });
  assert.equal(command, `node apps/ui/scripts/geometry/inspector.mjs '/x.html' 'a[title="it''s \\"] > #\\$x\`' --viewport 600x800 --theme light`);
  assert.equal(quoteArgument("'"), "''''");
});

test('contracts and the component line name the instance, or say there is none', () => {
  assert.deepEqual(contractsFor(null, sampleInput.contracts), []);
  assert.deepEqual(contractsFor('settings-card', sampleInput.contracts), ['a'], 'a tag alone does not count');
  assert.equal(componentLine(sampleDescription.component), 'settings-card · v1 · 3 of 5 "Power plan"');
  assert.equal(componentLine({ id: 'disclosure-panel', version: null, instance: { index: 1, count: 1, name: null }, enclosing: ['settings-card'] }),
    'disclosure-panel · unversioned · 1 of 1 · inside settings-card');
  assert.match(componentLine(null), /^none \(no data-ui-component anchor/);
});
