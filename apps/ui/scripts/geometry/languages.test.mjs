import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createGeometryCore } from './core.mjs';
import { createLanguageChecks } from './language-checks.mjs';
import { createLanguages } from './languages.mjs';

// Rebuilt from its source, as a run-code file does: the factory needs nothing around it.
const { declareLanguages, directionOf, PSEUDO_LANGUAGES } = Function(`return (${createLanguages})()`)();

const language = (tag) => PSEUDO_LANGUAGES.find((entry) => entry.tag === tag);
const samples = ['OK', 'Settings', 'Restore defaults', 'Choose the theme of this window.', 'Wait {seconds} s before <b>turning off</b>.',
  '&Quit', 'Save &amp; close', ' at least ', 'Résumé de l’état', 'Wait %s now', 'Move %1$s to %2$s'];

test('every pseudo-language is stable and keeps placeholders, markup, entities and access keys', () => {
  for (const { tag, transform } of PSEUDO_LANGUAGES) {
    for (const text of samples) {
      const result = transform(text);
      assert.notEqual(result, text, `${tag}: ${text}`);
      assert.equal(transform(text), result, `${tag}: ${text} is stable`);
      for (const kept of text.match(/<[^>]*>|\{[^}]*\}|&amp;|&Q|%(?:\d\$)?s/g) ?? []) assert.ok(result.includes(kept), `${tag}: ${result} keeps ${kept}`);
      assert.equal(/^\s*/.exec(result)[0], /^\s*/.exec(text)[0], `${tag}: leading space`);
      assert.equal(/\s*$/.exec(result)[0], /\s*$/.exec(text)[0], `${tag}: trailing space`);
    }
    for (const text of ['', ' ', '12 %', ' · ', '×', '{count}', '{count} %', '%s', '&nbsp;', '<b></b>']) assert.equal(transform(text), text, `${tag}: nothing to translate in "${text}"`);
  }
});

test('en-XA is at least 40 % longer, twice as long for one or two words, and shows both ends', () => {
  const { transform } = language('en-XA');
  for (const text of samples.map((sample) => sample.trim())) {
    const result = transform(text);
    const factor = text.split(/\s+/).length <= 2 ? 2 : 1.4;
    assert.ok([...result].length >= [...text].length * factor, `${text} -> ${result}`);
    assert.match(result, /^\[.*\]$/u);
  }
  assert.match(transform('Settings'), /\p{L}{10}/u, 'a word grows, not only the number of words');
  const linked = transform('Read <a href="https://example.com/a/long/address">the whole guide</a>.');
  assert.ok(linked.replace(/<[^>]*>/g, '').length < 2 * 'Read the whole guide.'.length, 'a tag takes no room');
});

test('ar-XB shows the same letters from right to left', () => {
  assert.equal(language('ar-XB').transform('Settings'), '\u202eSettings\u202c');
  assert.equal(language('ar-XB').direction, 'rtl');
});

test('ja-XC has no Latin letter and no space between words', () => {
  const result = language('ja-XC').transform('Choose the theme of this window.');
  assert.doesNotMatch(result, /[A-Za-z ]/);
  assert.match(result, /\p{Script=Han}.*\p{Script=Hiragana}/u);
  assert.match(result, /\p{Script=Hangul}/u);
  assert.ok(result.endsWith('。'));
  assert.match(language('ja-XC').transform('Runs at 2.5 GHz'), /2\.5/);
  assert.notEqual(language('ja-XC').transform('Light'), language('ja-XC').transform('Tiers'));
});

test('a text written in code or glued to a message is found; declared data is not', () => {
  for (const { tag, transform, untranslated } of PSEUDO_LANGUAGES) {
    const shown = transform('Monitor');
    assert.deepEqual(untranslated(shown), [], tag);
    assert.deepEqual(untranslated(`${shown} 60 %`), [], tag);
    assert.deepEqual(untranslated('Monitor'), ['Monitor'], tag);
    assert.deepEqual(untranslated(`${shown} off`), ['off'], tag);
    assert.deepEqual(untranslated(`${shown} DELL U2720Q`, ['DELL U2720Q']), [], tag);
    assert.deepEqual(untranslated(transform('Press [Ctrl]+[C]')), [], tag);
    assert.deepEqual(untranslated(transform('&Quit')), [], `${tag}: an access key keeps its letter`);
    assert.deepEqual(untranslated(`${shown} off`, ['']), ['off'], `${tag}: an empty name is no data`);
  }
  const { transform, untranslated } = language('en-XA');
  const [start, end] = ['Sleep in ', 'five minutes'].map(transform);
  assert.equal(untranslated(start + end).length, 1, 'two messages glued together');
  assert.equal(untranslated(`${start}: ${end}`).length, 1, 'two messages glued by a sign');
  assert.deepEqual(untranslated(`${start}5${end}`), [], 'one message around a value');
  assert.deepEqual(untranslated(`${start} · ${end} | ${end}`), [], 'separate items in a row');
  assert.deepEqual(untranslated(`${start}DELL${end}`, ['DELL']), [], 'one message around a name');
  const inner = transform('Balanced');
  assert.deepEqual(untranslated(`\u2068${inner}\u2069${start}\u2068${inner}\u2069`), [], 'one message around another');
  assert.equal(untranslated(`\u2068${inner}\u2069${start}${end}`).length, 1, 'glued beside a message that is a value');
  assert.deepEqual(untranslated(`${start}${end} off`), ['] [', 'off'], 'the glue does not hide the word');
});

test('a host declares its languages; the harness adds the pseudo-languages', () => {
  const all = declareLanguages({ source: 'de', languages: ['de', 'he', 'zh-Hant', { tag: 'az', direction: 'ltr' }] });
  assert.deepEqual(all.map(({ tag, direction }) => `${tag} ${direction}`),
    ['de ltr', 'he rtl', 'zh-Hant ltr', 'az ltr', 'en-XA ltr', 'ar-XB rtl', 'ja-XC ltr']);
  assert.equal(directionOf('ur-PK'), 'rtl');
  assert.equal(declareLanguages({ source: 'DE', languages: ['de'] })[0].tag, 'de');
  assert.throws(() => declareLanguages({ source: 'en', languages: ['de'] }), /source language en/);
  assert.throws(() => declareLanguages({ source: 'de', languages: ['de', 'de'] }), /declared twice/);
  assert.throws(() => declareLanguages({ source: 'de', languages: ['de', 'DE'] }), /declared twice/);
  assert.throws(() => declareLanguages({ source: 'de', languages: ['de', 'en-xa'] }), /pseudo-language of the harness/);
  assert.throws(() => declareLanguages({ source: 'de', languages: [{ tag: 'de', direction: 'right' }] }), /must be ltr or rtl/);
});

const core = createGeometryCore();
const at = (x, width, y = 0) => ({ rect: { x, y, width, height: 20 } });
const row = (state, direction, order) => ({
  state,
  subjects: { box: at(0, 100) },
  groups: { items: direction === 'rtl' ? [at(70, 30), at(10, 50)] : [at(0, 30), at(40, 50)] },
  sequences: { tab: order },
});

test('mirrored: a right-to-left layout is the reflection of the left-to-right one', () => {
  const spec = { id: 'm', kind: 'mirrored', group: 'items', container: 'box' };
  assert.equal(core.evaluate(spec, [row('ltr', 'ltr'), row('rtl', 'rtl')]).status, 'pass');
  const kept = core.evaluate(spec, [row('ltr', 'ltr'), row('rtl', 'ltr')]);
  assert.equal(kept.status, 'fail', 'a layout that did not turn fails');
  assert.deepEqual(kept.observations.filter(({ status }) => status === 'fail').map(({ subject, property }) => `${subject}.${property}`),
    ['items[0].right', 'items[0].left', 'items[1].right', 'items[1].left']);
  const lower = row('rtl', 'rtl');
  lower.groups.items = [at(70, 30, 8), at(10, 50, 8)];
  assert.equal(core.evaluate(spec, [row('ltr', 'ltr'), lower]).status, 'fail', 'a reflection does not move down');
  const excused = { ...spec, exceptions: ['left', 'right'].map((property) => ({ property, reason: 'known' })) };
  assert.equal(core.evaluate(excused, [row('ltr', 'ltr'), row('rtl', 'ltr')]).status, 'pass');
  const fewer = row('rtl', 'rtl');
  fewer.groups.items.pop();
  assert.equal(core.evaluate(spec, [row('ltr', 'ltr'), fewer]).status, 'unavailable', 'members that cannot be paired prove nothing');
  assert.equal(core.evaluate({ id: 's', kind: 'mirrored', subject: 'box', container: 'box' }, [row('ltr', 'ltr'), row('rtl', 'rtl')]).status, 'pass');
});

test('focus-order follows the direction of the page', () => {
  const ltr = [at(0, 30), at(40, 50)];
  const rtl = [at(70, 30), at(10, 50)];
  const status = (stops, direction) => core.evaluate({ id: 'f', kind: 'focus-order', sequence: 'tab', ...(direction ? { direction } : {}) },
    [row('page', 'ltr', stops)]).status;
  assert.equal(status(ltr), 'pass');
  assert.equal(status(rtl), 'fail');
  assert.equal(status(rtl, 'rtl'), 'pass');
  assert.equal(status(ltr, 'rtl'), 'fail');
  assert.equal(status([at(20, 80), at(50, 50)], 'rtl'), 'pass', 'the right edges decide');
  assert.throws(() => status(ltr, 'up'), /direction must be ltr or rtl/);
});

test('the language checks name each defect of a region', async () => {
  const checks = Function('core', `return (${createLanguageChecks})(core)`)(createGeometryCore());
  const { transform, untranslated } = language('en-XA');
  const region = { cut: [{ text: 'Save', in: 'p.label', px: 12 }], crossed: [{ text: 'a', with: 'b' }], texts: [
    { in: 'h2', text: transform('Theme') }, { in: 'p', text: 'Restart now' }, { in: 'span', text: 'DELL U2720Q' }, { in: 'span', text: '45 %' },
  ] };
  const page = (value) => ({ evaluate: async (_read, options) => {
    if (!options?.selector) return null; // the direction of the page, read then put back
    return typeof value === 'function' ? value(options) : value;
  } });
  assert.deepEqual(await checks.textDefects(page([region]), { selector: 'td', untranslated, data: ['DELL U2720Q'] }),
    ['not translated in p: Restart now', 'cut by p.label, 12 px out: Save', 'crossed: a / b']);
  await assert.rejects(checks.textDefects(page([]), { selector: 'td', untranslated }), /no region matches td/);
  await assert.rejects(checks.textDefects(page([{ ...region, texts: [] }]), { selector: 'td', untranslated }), /no text and no name/);

  // A 100 px region: an icon that turns, a label that does not, and a drawing whose content must not move.
  const at = (x, width) => ({ x, y: 0, width, height: 10 });
  const layout = (icon, label, dot) => [{ rect: at(0, 100), members: [
    { name: '0 icon', rect: at(icon, 10), region: null }, { name: '1 label', rect: at(label, 30), region: null },
    { name: '2 dot', rect: at(dot, 5), region: at(40, 20) },
  ] }];
  const turn = (rtl) => page(({ direction }) => (direction === 'ltr' ? layout(0, 10, 42) : rtl));
  assert.deepEqual(await checks.mirroringDefects(turn(layout(90, 60, 42)), { selector: 'td' }), []);
  assert.deepEqual(await checks.mirroringDefects(turn(layout(90, 10, 53)), { selector: 'td' }),
    ['does not turn: 1 label (right 60 instead of 10, left 10 instead of 60)', 'moves: 2 dot (right 2 instead of 13, left 13 instead of 2)']);
  const turned = layout(90, 60, 42);
  assert.deepEqual(await checks.mirroringDefects(turn([...turned, ...turned]), { selector: 'td' }),
    ['1 regions from left to right, 2 from right to left']);
  turned[0].members[1].name = '1 other';
  assert.deepEqual(await checks.mirroringDefects(turn(turned), { selector: 'td' }), ['the two directions do not show the same elements']);
  assert.deepEqual(await checks.mirroringDefects(page([{ rect: at(0, 100), members: [] }]), { selector: 'td' }), ['no element to compare']);
});

test('a known defect is accepted once, by its exact name, and only for what it describes', async () => {
  const host = Function(`return (${readFileSync(new URL('../component-languages.contract.playwright.js', import.meta.url), 'utf8')})`)();
  const page = {
    url: () => 'http://localhost/lab.html', goto: async () => {}, setViewportSize: async () => {}, emulateMedia: async () => {},
    evaluate: async () => [{ id: 'Card', matrix: true, props: {} }], locator: () => ({ waitFor: async () => {} }),
  };
  const run = async (known, moved) => {
    const { status, failures } = await host(page, { known, geometry: {
      languages: { PSEUDO_LANGUAGES }, languageChecks: { textDefects: async () => [], mirroringDefects: async () => moved },
    } });
    return [status, ...failures].join(' | ');
  };
  const entry = { component: 'Card', check: 'mirroring', pattern: '^moves: ', issue: '#1' };
  const moved = ['moves: 1 dot (left 1 instead of 2)'];
  assert.equal(await run([], []), 'pass');
  assert.equal(await run([entry], moved), 'pass');
  assert.match(await run([], moved), /^fail .*Card mirroring: moves/);
  assert.match(await run([entry], [...moved, 'does not turn: 2 label']), /^fail .*does not turn/);
  assert.match(await run([entry], []), /^fail .*#1 is fixed here/);
  assert.match(await run([entry, { ...entry, component: 'Crad' }], moved), /^fail .*Crad mirroring: a known defect of #1, but nothing/);
  assert.match(await run([entry, entry], moved), /^fail .*known twice/);
});

test('the generic part names no host, message format or shipped language', () => {
  for (const file of ['languages.mjs', 'language-checks.mjs', 'core.mjs', 'adapter.mjs']) {
    const code = readFileSync(new URL(file, import.meta.url), 'utf8').replace(/\/\/.*$/gm, '').replace(/\/\*[\s\S]*?\*\//g, '');
    assert.doesNotMatch(code, /\bimport\b|fluent|locales\/|powertamer|['"](?:en|fr)['"]/i, file);
  }
});
