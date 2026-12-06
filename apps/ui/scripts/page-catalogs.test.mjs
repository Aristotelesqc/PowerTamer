import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { FluentBundle, FluentResource } from '@fluent/bundle';

const files = ['ui', 'status', 'general', 'keep-awake-settings', 'tiers'];

function signatures(locale) {
  const bundle = new FluentBundle(locale);
  const signatures = new Map();
  for (const file of files) {
    const source = readFileSync(new URL(`../../../locales/${locale}/${file}.ftl`, import.meta.url), 'utf8');
    const resource = new FluentResource(source);
    const ids = [...source.matchAll(/^([a-z][\w-]*)\s*=/gm)].map((match) => match[1]);
    assert.deepEqual(resource.body.map((message) => message.id), ids, `${locale}/${file} parse`);
    assert.deepEqual(bundle.addResource(resource), []);
    for (const id of ids) {
      // These page messages use simple text and named placeables.
      const pattern = bundle.getMessage(id).value;
      assert.ok(pattern, id);
      const variables = typeof pattern === 'string'
        ? []
        : pattern.filter((part) => part.type === 'var').map((part) => part.name).sort();
      const errors = [];
      bundle.formatPattern(pattern, Object.fromEntries(variables.map((name) => [name, 'example'])), errors);
      assert.deepEqual(errors, [], id);
      signatures.set(id, variables);
    }
  }
  return signatures;
}

test('page catalogs parse and have matching English and French message keys and arguments', () => {
  assert.deepEqual(signatures('fr'), signatures('en'));
});
