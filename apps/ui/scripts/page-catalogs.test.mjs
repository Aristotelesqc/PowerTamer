import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { FluentBundle, FluentResource } from '@fluent/bundle';

const files = ['ui', 'status', 'general', 'keep-awake-settings', 'tiers'];

const tiersSignatures = {
  'tiers-title': [],
  'tiers-enabled': [],
  'tiers-enabled-description': [],
  'tiers-group-away': [],
  'tiers-away-idle': [],
  'tiers-away-description': [],
  'tiers-follow-windows': [],
  'tiers-group-drowsy': [],
  'tiers-drowsy-preset': [],
  'tiers-drowsy-preset-description': [],
  'tiers-preset-cautious': [],
  'tiers-preset-balanced': [],
  'tiers-preset-saver': [],
  'tiers-preset-custom': [],
  'tiers-custom-limits': [],
  'tiers-custom-summary': ['duration', 'preset'],
  'tiers-modified': [],
  'tiers-drowsy-dwell': [],
  'tiers-column-enter': [],
  'tiers-column-leave': [],
  'tiers-label-enter': [],
  'tiers-label-leave': [],
  'tiers-metric-busiest-core': [],
  'tiers-metric-all-cores': [],
  'tiers-metric-busy-cores': [],
  'tiers-busy-cores-help': ['floor'],
  'tiers-enter-core': [],
  'tiers-exit-core': [],
  'tiers-enter-total': [],
  'tiers-exit-total': [],
  'tiers-enter-busy-cores': [],
  'tiers-exit-busy-cores': [],
  'tiers-confirm-leave': [],
  'tiers-gap-rule': [],
  'tiers-reset-balanced': [],
  'tiers-save': [],
  'tiers-save-limits': [],
  'tiers-review-limits': [],
  'tiers-number-range-error': ['max', 'min', 'setting'],
  'tiers-pair-gap': ['gap', 'metric'],
  'tiers-pair-gap-points': ['gap', 'metric'],
  'tiers-percent-symbol': [],
  'tiers-override-duration': [],
  'tiers-range': ['max', 'min'],
  'tiers-invalid-number': [],
  'tiers-exit-gap': ['gap'],
  'tiers-exit-gap-points': ['gap'],
  'tiers-patch-gap': [],
};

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
      const args = Object.fromEntries(variables.map((name) => [name, 'example']));
      const formatted = bundle.formatPattern(pattern, args, errors);
      assert.deepEqual(errors, [], id);
      assert.doesNotMatch(formatted, /\\u00a0/i, `${locale}/${file}/${id} contains a literal no-break space escape`);
      signatures.set(id, variables);
    }
    if (file === 'tiers') {
      const tiers = Object.fromEntries(ids.map((id) => [id, signatures.get(id)]));
      assert.deepEqual(tiers, tiersSignatures, `${locale}/${file} message signatures`);
    }
  }
  return signatures;
}

test('page catalogs parse and have matching English and French message keys and arguments', () => {
  assert.deepEqual(signatures('fr'), signatures('en'));
});
