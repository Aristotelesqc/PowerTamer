import assert from 'node:assert/strict';
import { test } from 'node:test';
import { defaultLayout, moveWidget, packWidgets, savedLayout } from '../src/views/exploration/dashboard/layout.ts';

const entries = [
  { id: 'graphics', size: 'compact' },
  { id: 'processor', size: 'large' },
  { id: 'memory', size: 'wide' },
];

test('a wrapped row preserves compact choices and clamps oversized widgets', () => {
  assert.deepEqual(packWidgets(entries, 2), [1, 2, 2]);
  assert.deepEqual(packWidgets(entries, 3), [1, 3, 2]);
  assert.deepEqual(packWidgets(entries, 4), [1, 3, 2]);
  assert.deepEqual(packWidgets([], 3), []);
});

test('moving a widget preserves the other entries and the original order on cancel', () => {
  assert.deepEqual(moveWidget(entries, 'graphics', 2), [entries[1], entries[2], entries[0]]);
  assert.deepEqual(moveWidget(entries, 'graphics', -1), entries);
  assert.equal(entries[0].id, 'graphics');
});

test('restore distinguishes intentionally empty layouts from invalid data', () => {
  for (const source of [null, 'bad JSON', '{}', '[null]', '[{"id":"graphics","size":"large"}]']) {
    assert.deepEqual(savedLayout(source), defaultLayout());
  }
  assert.deepEqual(savedLayout('[]'), []);
  assert.deepEqual(savedLayout(JSON.stringify([{}, ...entries, entries[0]])), entries);
});
