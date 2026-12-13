import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import test from 'node:test';
import { CONTRACTS, selectContracts } from './contracts.mjs';
import { integratedRoutes } from '../../src/routes.ts';
import { browserScenarios } from '../../src/scenario-catalogue.ts';

const scripts = new URL('../', import.meta.url);

test('every manifest entry points at an existing host test and has unique name and tags', () => {
  const names = new Set();
  for (const { name, host, url, tags } of CONTRACTS) {
    assert.ok(!names.has(name), `duplicate ${name}`);
    names.add(name);
    assert.ok(existsSync(new URL(host, scripts)), `${host} exists`);
    assert.match(url, /^scripts\/fixtures\/[\w-]+\.html/);
    assert.ok(existsSync(new URL(url.split('?')[0].replace('scripts/', ''), scripts)), `${url} fixture exists`);
    assert.ok(tags.length > 0, `${name} has tags`);
  }
});

test('every contract host test is in the manifest', async () => {
  const { readdirSync } = await import('node:fs');
  const hosts = new Set(CONTRACTS.map(({ host }) => host));
  for (const file of readdirSync(scripts).filter((name) => /\.contract\.playwright\.js$/.test(name))) {
    assert.ok(hosts.has(file), `${file} is not run by test:geometry`);
  }
});

test('selectContracts filters by name or tag and rejects unknown words', () => {
  assert.equal(selectContracts(CONTRACTS).length, CONTRACTS.length);
  assert.deepEqual(selectContracts(CONTRACTS, ['toggle-switch']).map(({ name }) => name), ['toggle-switch']);
  const tiers = selectContracts(CONTRACTS, ['tiers']).map(({ name }) => name);
  assert.ok(tiers.includes('number-input') && tiers.includes('radio-expander') && !tiers.includes('dialog-nav'));
  assert.throws(() => selectContracts(CONTRACTS, ['nonsense']), /Unknown contract or tag: nonsense/);
});

test('browser scenario discovery maps each catalogue entry to its operation and destinations', async () => {
  const { SCENARIO_IDS, SCENARIO_INFO, scenarioOperations } = await import('../fixtures/scenarios.js');
  assert.deepEqual(SCENARIO_IDS, Object.keys(browserScenarios));
  assert.deepEqual(Object.keys(SCENARIO_INFO), SCENARIO_IDS);
  assert.deepEqual(Object.keys(scenarioOperations).sort(), [...SCENARIO_IDS].sort());
  assert.ok(SCENARIO_IDS.length >= 10);
  for (const [id, { description, pages }] of Object.entries(browserScenarios)) {
    assert.match(id, /^[a-z-]+$/);
    assert.ok(description.length > 10, `${id} has a description`);
    assert.ok(pages.length > 0, `${id} has destinations`);
    assert.equal(SCENARIO_INFO[id].description, description);
    assert.deepEqual(SCENARIO_INFO[id].pages.map((index) => integratedRoutes[index]?.id), pages, `${id} pages`);
    assert.equal(typeof scenarioOperations[id], 'function');
  }
});
