// The shared icons (#537): every name has one drawing and one variable, a stable build holds only
// the icons it shows, and no drawing enters a stylesheet as a data: URL, which the window's
// security policy would block.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build, loadConfigFromFile } from 'vite';
import { DIRECTIONAL_ICONS, EXPLORATORY_ICONS, ICONS } from '../src/icons.ts';

const ui = new URL('../', import.meta.url);
const read = (path) => readFileSync(new URL(path, ui), 'utf8');
const listed = (path) => [...read(path).matchAll(/^ {2}--icon-([a-z-]+): url\("\.\.\/icons\/([a-z-]+)\.svg"\);$/gm)]
  .map(([, name, file]) => {
    assert.equal(file, name, `${path}: --icon-${name} shows its own drawing`);
    return name;
  });

test('every icon has one name, one variable and one drawing', () => {
  assert.deepEqual(listed('src/styles/icons.css'), [...ICONS]);
  assert.deepEqual(listed('src/styles/exploratory-icons.css'), [...EXPLORATORY_ICONS]);
  const all = [...ICONS, ...EXPLORATORY_ICONS];
  assert.equal(new Set(all).size, all.length, 'a name is in one list only');
  const files = readdirSync(new URL('src/icons/', ui));
  assert.deepEqual(files.toSorted(), all.map((name) => `${name}.svg`).toSorted());
  const drawings = files.map((file) => read(`src/icons/${file}`));
  assert.equal(new Set(drawings).size, drawings.length, 'a drawing is there twice');
  for (const name of DIRECTIONAL_ICONS) assert.ok(all.includes(name), name);
});

test('the window allows images from its own origin only', () => {
  const { csp, devCsp } = JSON.parse(read('src-tauri/tauri.conf.json')).app.security;
  for (const policy of [csp, devCsp]) assert.match(policy, /(?:^|; )img-src 'self'(?:;|$)/);
});

test('each build ships its icons as files, and stable only those it shows', { timeout: 120_000 }, async (t) => {
  const keys = ['POWERTAMER_BUILD_CHANNEL', 'POWERTAMER_RELEASE_TAG'];
  const previous = keys.map((key) => process.env[key]);
  t.after(() => {
    for (const [index, key] of keys.entries()) {
      if (previous[index] === undefined) delete process.env[key];
      else process.env[key] = previous[index];
    }
  });
  delete process.env.POWERTAMER_RELEASE_TAG;
  for (const [channel, mode, expected] of [
    ['stable', 'production', ICONS], ['dev', 'production', [...ICONS, ...EXPLORATORY_ICONS]],
    ['dev', 'renderrail', [...ICONS, ...EXPLORATORY_ICONS]],
  ]) {
    process.env.POWERTAMER_BUILD_CHANNEL = channel;
    const { config } = await loadConfigFromFile({ command: 'build', mode }, fileURLToPath(new URL('vite.config.ts', ui)));
    const result = await build({
      ...config, mode, root: fileURLToPath(ui), configFile: false, logLevel: 'error', build: { ...config.build, write: false },
    });
    const output = (Array.isArray(result) ? result : [result]).flatMap((entry) => entry.output);
    const css = output.filter(({ fileName }) => fileName.endsWith('.css')).map(({ source }) => String(source)).join('\n');
    const shipped = output.map(({ fileName }) => /([^/]+)-[\w-]{8}\.svg$/.exec(fileName)?.[1]).filter(Boolean);
    assert.deepEqual(shipped.toSorted(), expected.toSorted(), `${channel} ${mode}: files`);
    assert.doesNotMatch(css, /url\(\s*["']?data:/i, `${channel} ${mode}: an image in the stylesheet`);
    const variables = new Set([...css.matchAll(/--icon-([a-z-]+):\s*url\(/g)].map(([, name]) => name));
    assert.deepEqual([...variables].toSorted(), expected.toSorted(), `${channel} ${mode}: variables`);
    if (channel !== 'stable') continue;
    // An icon without its drawing shows as a solid square.
    const code = output.filter(({ type }) => type === 'chunk').map((chunk) => chunk.code).join('\n');
    for (const name of EXPLORATORY_ICONS) {
      assert.ok(!new RegExp(`["'\`]${name}["'\`]`).test(code), `stable holds the string "${name}": if it is an icon, move it to ICONS; if not, use another string`);
    }
  }
});
