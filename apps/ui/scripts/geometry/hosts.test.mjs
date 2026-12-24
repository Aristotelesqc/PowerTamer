import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { HOSTS } from '../../harness/hosts.mjs';
import { createPlaywrightAdapter } from './adapter.mjs';
import { CONTRACTS } from './contracts.mjs';
import { createGeometryCore } from './core.mjs';
import { compareBoxes, formatGap, gap, pageGap } from './host-gap.mjs';
import { fontConfiguration, verified } from './host-fonts.mjs';
import { isAdvisory, runLine, succeeded } from './run-contracts.mjs';
import { textElements } from './used-fonts.mjs';

// Other hosts than the reference (#457): what they may decide, their fonts and their gap.

const hosts = { reference: 'windows', advisoryTag: 'windows-fonts', referenceOnlyTag: 'windows-only', fonts: { stand: { family: 'Stand-in' } } };

test('one name per operating system, from a browser or from Node', () => {
  const { platformName } = createPlaywrightAdapter(null);
  assert.equal(platformName({ userAgentData: { platform: 'Windows' }, platform: 'Win32' }), 'windows');
  assert.equal(platformName({ platform: 'win32' }), 'windows');
  assert.equal(platformName({ userAgentData: {}, platform: 'Linux x86_64' }), 'linux');
  assert.equal(platformName({ platform: 'darwin' }), 'macos');
  assert.equal(platformName({ userAgentData: { platform: 'macOS' } }), 'macos');
  assert.equal(platformName({}), null);
});

test('a contract that depends on the reference fonts only advises on another host', () => {
  const tagged = { tags: ['layout', 'windows-fonts'] };
  assert.equal(isAdvisory({ status: 'fail' }, tagged, 'linux', hosts), true);
  assert.equal(isAdvisory({ status: 'pass', fonts: ['Other'] }, tagged, 'linux', hosts), true, 'its pass is not a pass either');
  assert.equal(isAdvisory({ status: 'fail', fonts: null }, tagged, 'linux', hosts), true, 'an unknown font is not a stand-in');
  assert.equal(isAdvisory({ status: 'fail', fonts: ['Other', 'Stand-in'] }, tagged, 'linux', hosts), false, 'a stand-in font gives a verdict');
  assert.equal(isAdvisory({ status: 'fail' }, tagged, 'windows', hosts), false);
  assert.equal(isAdvisory({ status: 'fail' }, { tags: ['layout'] }, 'linux', hosts), false);
  assert.equal(isAdvisory({ status: 'fail', pageErrors: ['boom'] }, tagged, 'linux', hosts), false, 'a page error is a defect anywhere');
  assert.equal(isAdvisory({ status: 'fail', error: 'timed out' }, tagged, 'linux', hosts), false, 'so is a contract that threw');
});

test('a contract that checks what only the reference has advises elsewhere, whatever the font', () => {
  const only = { tags: ['languages', 'windows-only'] };
  assert.equal(isAdvisory({ status: 'fail', fonts: ['Stand-in'] }, only, 'linux', hosts), true);
  assert.equal(isAdvisory({ status: 'fail', fonts: ['Stand-in'] }, only, 'windows', hosts), false);
  assert.equal(isAdvisory({ status: 'fail', error: 'timed out' }, only, 'linux', hosts), false, 'a crash is a defect anywhere');
});

test('an advisory result is never printed as a pass and never fails the run', () => {
  const run = { name: 'demo', status: 'pass', advisory: true, invariants: 3, seconds: 1, fonts: ['Other'] };
  assert.equal(runLine(run, 'linux', hosts), 'ADVISORY demo (3 checks, 1s): pass on linux with Other, judged on windows');
  assert.equal(runLine({ ...run, advisory: undefined }, 'windows', hosts), 'PASS demo (3 checks, 1s)');
  assert.equal(succeeded([{ status: 'pass' }, { status: 'fail', advisory: true }]), true);
  assert.equal(succeeded([{ status: 'unavailable' }]), false);
});

test('the project names a reference, readable page patterns and the families its tokens ask for', () => {
  const tokens = readFileSync(new URL('../../src/styles/tokens.css', import.meta.url), 'utf8');
  const asked = [...tokens.matchAll(/--font-(?:text|display): ([^;]+);/g)].flatMap(([, list]) => [...list.matchAll(/"([^"]+)"/g)].map(([, name]) => name));
  assert.ok(asked.length > 0);
  for (const [name, font] of Object.entries(HOSTS.fonts)) {
    assert.match(font.url, /^https:\/\//);
    assert.match(font.sha256, /^[0-9a-f]{64}$/);
    for (const family of asked) assert.ok(font.replaces.includes(family), `${name} replaces ${family}`);
  }
  for (const pattern of Object.values(HOSTS.pages)) assert.doesNotThrow(() => new RegExp(pattern));
  assert.ok(['windows', 'linux', 'macos'].includes(HOSTS.reference));
  for (const { name, tags } of CONTRACTS) {
    for (const tag of tags.filter((tag) => tag.startsWith(`${HOSTS.reference}-`))) {
      assert.ok([HOSTS.advisoryTag, HOSTS.referenceOnlyTag].includes(tag), `${name} has a tag nobody reads: ${tag}`);
    }
  }
});

test('a font archive is checked before use, and its substitution is strong and escaped', () => {
  const bytes = Buffer.from('font');
  assert.throws(() => verified(bytes, '0'.repeat(64)), /expected 0{64}/);
  const conf = fontConfiguration({ family: 'A & B', replaces: ['Wanted', 'Other'] }, '/tmp/x<y');
  assert.equal(conf.match(/binding="strong"/g).length, 2);
  assert.match(conf, /<string>A &#38; B<\/string>/);
  assert.match(conf, /<dir>.*x&#60;y.*fonts<\/dir>/);
});

test('fonts are read from the elements that hold text, frames included', () => {
  const text = (nodeValue) => ({ nodeType: 3, nodeName: '#text', nodeValue });
  const element = (nodeId, nodeName, children, more = {}) => ({ nodeType: 1, nodeId, nodeName, children, ...more });
  const frame = { nodeType: 9, nodeId: 8, nodeName: '#document', children: [element(9, 'P', [text('inside')])] };
  const root = { nodeType: 9, nodeId: 1, nodeName: '#document', children: [
    element(2, 'STYLE', [text('p {}')]),
    element(3, 'DIV', [text('  \n'), element(4, 'P', [text('one'), text('two')]), element(5, 'IFRAME', [], { contentDocument: frame })]),
  ] };
  assert.deepEqual(textElements(root), [4, 9]);
});

const core = createGeometryCore();
const report = (contract, scenario, { width = 100, height = 20, floor = 10 } = {}) => ({
  contract, ...core.buildReport({
    scenario, component: 'unit', command: 'node --test', environment: {},
    snapshots: [{ state: 'default', subjects: { a: { rect: { x: 0, y: 0, width, height } } }, groups: { g: [{ rect: { x: 0, y: 0, width: 10, height: 10 } }] } }],
    invariants: [{ id: 'tall', kind: 'min-size', subject: 'a', height: floor }],
  }),
});
const run = (name, reports, runs) => ({ name, platform: name, browser: '1', reports, runs: runs.map((one) => ({ seconds: 1, fonts: [`${name} font`], ...one })) });

test('the gap separates a verdict that differs from an element of another size', () => {
  const windows = run('windows', [report('kept', 'page-one'), report('lost', 'page-two', { height: 40, floor: 30 })],
    [{ name: 'kept', status: 'pass' }, { name: 'lost', status: 'pass' }, { name: 'silent', status: 'pass' }]);
  const linux = run('linux', [report('kept', 'page-one', { width: 104.4 }), report('lost', 'page-two', { height: 20, floor: 30 })],
    [{ name: 'kept', status: 'pass' }, { name: 'lost', status: 'fail', summary: ['FAIL too low'] }, { name: 'silent', status: 'fail', error: 'timed out' }]);
  const [kept, lost, silent] = gap(windows, linux);
  assert.equal(kept.agrees, true, 'a text that is wider breaks nothing');
  assert.deepEqual(kept.boxes, { paired: 2, unpaired: 0, width: { differ: 1, max: 4.4 }, height: { differ: 0, max: 0 }, same: 1, reflowed: [] });
  assert.equal(lost.agrees, false);
  assert.deepEqual(lost.failure.host, ['FAIL too low']);
  assert.equal(lost.boxes.height.max, 20);
  assert.equal(silent.agrees, false, 'a contract without reports is compared on its verdict');
  const [page] = pageGap(windows, linux, { Two: '^page-two' });
  assert.deepEqual([page.scenarios, page.differences], [1, 1]);
  const text = formatGap(windows, [linux], { Two: '^page-two' });
  assert.match(text, /\| linux \| linux \| 1 \| linux font \| 1 of 3 \| 2 of 4 \(50 %\) \|/);
  assert.match(text, /- linux: timed out/);
  assert.match(text, /- page-two \/ default \/ a: 40, then 20 px/);
  assert.match(text, /- windows font: kept, lost, silent/);
});

test('an element measured on one host only is counted apart, and the report says so', () => {
  const result = compareBoxes([report('a', 'one')], [report('a', 'two')]);
  assert.deepEqual([result.paired, result.unpaired], [0, 4]);
  const whole = run('windows', [report('a', 'one'), report('a', 'two')], [{ name: 'a', status: 'pass' }]);
  const cut = run('linux', [report('a', 'one')], [{ name: 'a', status: 'fail', error: 'crashed' }]);
  assert.match(formatGap(whole, [cut], {}), /2 of 2 \(100 %\), 2 on one host only/);
});

test('groups of different lengths are not paired by position', () => {
  const group = (widths) => [{ scenario: 's', snapshots: [{ state: 'default', groups: { g: widths.map((width) => ({ rect: { x: 0, y: 0, width, height: 10 } })) } }] }];
  const result = compareBoxes(group([10, 20, 30]), group([5, 10, 20, 30]));
  assert.deepEqual([result.paired, result.unpaired, result.width.differ], [0, 7, 0]);
});

test('two contracts that crash on both hosts do not agree', () => {
  const crash = (name, error) => run(name, [], [{ name: 'a', status: 'fail', error }]);
  const [row] = gap(crash('windows', 'no page'), crash('linux', 'timed out'));
  assert.equal(row.agrees, false);
  assert.deepEqual([row.failure.reference, row.failure.host], [['no page'], ['timed out']]);
});
