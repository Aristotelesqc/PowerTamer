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
