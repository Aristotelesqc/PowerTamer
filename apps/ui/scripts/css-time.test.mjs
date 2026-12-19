import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cssTimeMs } from '../src/css-time.ts';

test('reads milliseconds as written in tokens.css', () => {
  assert.equal(cssTimeMs('600ms'), 600);
  assert.equal(cssTimeMs(' 200ms '), 200);
  assert.equal(cssTimeMs('0ms'), 0);
});

test('reads the seconds the release minifier writes', () => {
  assert.equal(cssTimeMs('.6s'), 600);
  assert.equal(cssTimeMs('.2s'), 200);
  assert.equal(cssTimeMs('.25s'), 250);
  assert.equal(cssTimeMs('1.5S'), 1500);
});

test('rejects values that are not a single CSS time', () => {
  for (const value of ['', '600', 'auto', '600 ms', 'calc(1s)', '1s 2s']) {
    assert.ok(Number.isNaN(cssTimeMs(value)), value);
  }
});
