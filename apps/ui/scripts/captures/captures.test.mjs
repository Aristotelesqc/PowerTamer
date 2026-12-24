// Run: node --test apps/ui/scripts/captures/captures.test.mjs
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readRequest } from './captures.mjs';

test('an empty request takes the Monitors page in both languages and both schemes', () => {
  const { shots, click, expand } = readRequest({ pages: '', click: ' ' });
  assert.deepEqual(shots.map(({ file }) => file), [
    'chrome-default-monitors-en-light-960.png', 'chrome-default-monitors-en-dark-960.png',
    'chrome-default-monitors-fr-light-960.png', 'chrome-default-monitors-fr-dark-960.png',
  ]);
  assert.deepEqual([click, expand], [[], true]);
});

test('a request names its state, its clicks and any language of the fixture', () => {
  const { shots, click, expand } = readRequest({
    pages: 'keepAwake', languages: 'ar-XB', schemes: 'dark', widths: '480, 480', text: '200', state: 'hdr',
    click: 'Example 27 | Details', expand: 'false',
  });
  assert.deepEqual(shots, [{
    file: 'chrome-hdr-keepAwake-ar-XB-dark-480-text200.png',
    state: 'hdr', page: 'keepAwake', language: 'ar-XB', scheme: 'dark', width: 480, text: 200,
  }]);
  assert.deepEqual([click, expand], [['Example 27', 'Details'], false]);
});

test('a value that could reach a path, an address or a selector is refused', () => {
  for (const request of [
    { pages: '../monitors' }, { pages: 'monitors"]' }, { pages: ',' }, { languages: 'en&page=x' }, { languages: 'e' },
    { schemes: 'blue' }, { widths: '96' }, { widths: '9999' }, { widths: '1e3' }, { text: '300' },
    { state: 'a/b' }, { state: 'A' }, { state: 'a-b' }, { state: 'a,b' },
    { state: 'x', profile: 'explore' }, { state: 'x', scenario: '../x' },
  ]) assert.throws(() => readRequest(request), JSON.stringify(request));
});

test('a view that is not the plain one needs a name', () => {
  for (const view of [{ click: 'Details' }, { profile: 'exploratory' }, { scenario: 'disconnected' }, { expand: false }]) {
    assert.throws(() => readRequest(view), /name it with state/);
    assert.equal(readRequest({ ...view, state: 'named' }).shots.length, 4);
  }
});

test('the number of captures is bounded', () => {
  assert.throws(() => readRequest({ pages: 'a,b,c,d,e', widths: '480,960,1440' }), /60 captures/);
});
