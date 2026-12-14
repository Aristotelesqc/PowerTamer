import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import test from 'node:test';
import { CONTRACTS, selectContracts } from './contracts.mjs';

const scripts = new URL('../', import.meta.url);

test('the SettingsCard comparison preserves failed, unavailable and empty measurements', async () => {
  const source = readFileSync(new URL('settings-card-versions.contract.playwright.js', scripts), 'utf8');
  const run = (0, eval)(`(${source})`);
  let hasDescription = false;
  const locator = {
    and: () => locator,
    locator: () => locator,
    getByRole: () => locator,
    evaluate: async () => hasDescription,
  };
  const page = {
    url: () => 'http://localhost/harness/lab.html',
    locator: () => locator,
    goto: async () => {},
    setViewportSize: async () => {},
    emulateMedia: async () => {},
    evaluate: async (_callback, props) => { hasDescription = props?.description; },
    waitForFunction: async () => {},
  };
  for (const [statuses, expected] of [
    [[], 'unavailable'],
    [['pass', 'pass', 'pass', 'pass'], 'pass'],
    [['pass', 'unavailable', 'pass', 'pass'], 'unavailable'],
    [['pass', 'unavailable', 'fail', 'pass'], 'fail'],
  ]) {
    const reports = statuses.map((status) => ({ status, summary: [status] }));
    let measured = 0;
    const adapter = { all: (group) => ({ group }), run: async () => reports[measured++] };
    const result = await run(page, { geometry: { adapter }, locales: statuses.length ? ['en'] : [] });
    assert.deepEqual(result, { status: expected, summary: statuses, reports });
  }
});

test('every manifest entry points at an existing host test and has unique name and tags', () => {
  const names = new Set();
  for (const { name, host, url, tags } of CONTRACTS) {
    assert.ok(!names.has(name), `duplicate ${name}`);
    names.add(name);
    assert.ok(existsSync(new URL(host, scripts)), `${host} exists`);
    assert.match(url, /^(?:scripts\/fixtures|harness)\/[\w-]+\.html/);
    assert.ok(existsSync(new URL('../' + url.split('?')[0], scripts)), `${url} fixture exists`);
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

test('every scenario has a description and the destinations that show it', async () => {
  const { SCENARIOS, SCENARIO_INFO } = await import('../fixtures/scenarios.js');
  assert.ok(Object.keys(SCENARIOS).length >= 10);
  for (const [id, info] of Object.entries(SCENARIO_INFO)) {
    assert.match(id, /^[a-z-]+$/);
    assert.ok(info.description.length > 10, `${id} has a description`);
    assert.ok(info.pages.length > 0 && info.pages.every((page) => [0, 1, 2, 3].includes(page)), `${id} pages`);
    assert.equal(typeof SCENARIOS[id].apply, 'function');
  }
});
