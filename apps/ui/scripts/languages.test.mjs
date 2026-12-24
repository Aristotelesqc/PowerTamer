import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { FluentBundle, FluentResource } from '@fluent/bundle';
import { Amount, canonicalTag, catalogSources, directionOf, EXACT, isolated, languageName, matchLanguage, orderLanguages } from '../src/languages.ts';
import { catalogs, languages } from './catalogs.mjs';
import { createLanguages } from './geometry/languages.mjs';

const root = fileURLToPath(new URL('../../..', import.meta.url));

test('the window picks a language as the core does', () => {
  const lines = readFileSync(new URL('../../../crates/powertamer-contracts/tests/language-cases.txt', import.meta.url), 'utf8')
    .split(/\r?\n/).filter((line) => line && !line.startsWith('#'));
  // In any order: the rule puts them in its own.
  const available = lines.shift().replace('catalogs: ', '').split(' ').reverse();
  assert.ok(lines.length > 25);
  for (const line of lines) {
    const [list, expected] = line.split(' = ');
    const picked = list.split(' ').map((tag) => matchLanguage(tag, available)).find(Boolean);
    assert.equal(picked ?? 'none', expected, list);
  }
});

test('the window formats numbers with a tag that Windows or a file writes with an underscore', () => {
  assert.equal(canonicalTag('fr_CA'), 'fr-CA');
  assert.equal(canonicalTag('fr-ca-u-hc-h23'), 'fr-CA-u-hc-h23');
  assert.equal(canonicalTag('fr-x-true'), 'fr');
  for (const text of ['', 'fr-12', 'fr-x', 'invalid!']) assert.equal(canonicalTag(text), undefined, text);
});

test('English is first, French is shipped, and every language has a name of its own', () => {
  assert.equal(languages[0], 'en');
  assert.ok(languages.includes('fr'));
  assert.equal(new Set(languages.map(languageName)).size, languages.length);
  assert.equal(languageName('en'), 'English');
  assert.equal(languageName('fr'), 'Français');
});

test('the direction of a language comes from its script', () => {
  for (const tag of languages) assert.equal(directionOf(tag), 'ltr', tag);
  assert.deepEqual(['ar', 'he', 'fa', 'ur', 'az-Arab', 'az', 'zh-Hant', 'ja'].map(directionOf),
    ['rtl', 'rtl', 'rtl', 'rtl', 'rtl', 'ltr', 'ltr', 'ltr']);
});

test('a plural form that English does not have is chosen from a number, not from its text', () => {
  const bundle = new FluentBundle('pl');
  assert.deepEqual(bundle.addResource(new FluentResource('m = { $n ->\n    [few] few\n   *[other] other\n}')), []);
  const { value } = bundle.getMessage('m');
  assert.equal(bundle.formatPattern(value, { n: 3 }), 'few');
  assert.equal(bundle.formatPattern(value, { n: '3' }), 'other');

  bundle.addResource(new FluentResource('p = { $n ->\n    [few] { $n } punkty\n   *[many] { $n } punktów\n}'));
  const points = bundle.getMessage('p').value;
  const shown = (value, text) => bundle.formatPattern(points, { n: new Amount(value, text, EXACT) }).replace(/[\u2068\u2069]/g, '');
  assert.equal(shown(1234, '1 234'), '1 234 punkty', 'the form from the number, the text as given');
  assert.equal(shown(5, '5'), '5 punktów');

  const english = new FluentBundle('en', { useIsolating: false });
  english.addResource(new FluentResource('p = { $n ->\n    [0] none\n    [one] { $n } point\n   *[other] { $n } points\n}'));
  for (const [value, expected] of [[0, 'none'], [1, '1 point'], [-1, '-1 point'], [1.0001, '1.0001 points'], [0.25, '0.25 points']]) {
    assert.equal(english.formatPattern(english.getMessage('p').value, { n: new Amount(value, String(value), EXACT) }), expected);
  }
});

test('a translated name inside a translated sentence is no defect of the pseudo-languages', () => {
  const samples = [['tiers', 'tiers-custom-summary', { preset: 'Balanced', duration: '5 min' }],
    ['ui', 'ui-draft-value', { value: 'On' }]];
  for (const { tag, transform, untranslated } of createLanguages().PSEUDO_LANGUAGES) {
    for (const [file, key, values] of samples) {
      const bundle = new FluentBundle('en', { transform });
      bundle.addResource(new FluentResource(readFileSync(new URL(`en/${file}.ftl`, catalogs), 'utf8')));
      const args = Object.fromEntries(Object.entries(values).map(([name, value]) => [name, /\d/.test(value) ? value : transform(value)]));
      const text = bundle.formatPattern(bundle.getMessage(key).value, args);
      assert.deepEqual(untranslated(text, ['5 min']), [], `${tag}: ${text}`);
    }
  }
});

test('a name inside other text stands between isolates', () => {
  assert.equal(isolated('0.1.0-dev'), '\u20680.1.0-dev\u2069');
});

test('catalog files are grouped by language', () => {
  assert.deepEqual(catalogSources({ '../locales/en/a.ftl': 'a', '../locales/en/b.ftl': 'b', '../locales/fr/a.ftl': 'c' }),
    { en: 'a\nb\n', fr: 'c\n' });
});

test('no code lists the languages: they come from the folders of locales/', () => {
  // Browser contracts and the workbench choose the languages they draw (#483, #492).
  const files = execFileSync('git', ['ls-files', 'crates', 'apps/ui/src', 'apps/ui/src-tauri/src', 'apps/ui/scripts'],
    { cwd: root, encoding: 'utf8' }).split('\n')
    .filter((file) => /\.(rs|ts|svelte)$|\.test\.mjs$/.test(file) && !file.includes('/fixtures/'));
  assert.ok(files.length > 100);
  // It finds lists, unions, match arms and catalog paths. It cannot see a comparison with one language,
  // an object with a key per language, or a list over several lines: review those.
  const list = /(['"])(?:en\1\s*[,|]\s*\1fr|fr\1\s*[,|]\s*\1en)\1|"fr"\s*=>|locales\/[a-z]{2,3}(?:-\w+)*\/[\w-]+\.ftl['"?]/;
  for (const line of ["for (const locale of ['en', 'fr', 'de']) {", "type Locale = 'en' | 'fr';", 'matches!(tag, "en" | "fr")',
    '"fr" => Self::French,', "import fr from '../../locales/fr/ui.ftl?raw';"]) assert.match(line, list);
  const found = files.filter((file) => file !== 'apps/ui/scripts/languages.test.mjs')
    .flatMap((file) => readFileSync(`${root}/${file}`, 'utf8').split('\n')
      .flatMap((line, index) => (list.test(line) ? [`${file}:${index + 1}`] : [])));
  assert.deepEqual(found, []);
});
