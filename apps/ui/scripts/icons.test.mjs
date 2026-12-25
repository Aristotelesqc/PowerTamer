// The shared icons (#537): each symbol is in the pinned list of the Windows font, each drawing has
// one name and one variable, and only src/icons.ts holds code points. A stable build holds only the
// icons it shows, and no drawing enters a stylesheet as a data: URL, which the window's security
// policy would block.
import assert from 'node:assert/strict';
import { globSync, readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build, loadConfigFromFile } from 'vite';
import { ICON_NAMES } from '../harness/icon-names.ts';
import { DIRECTIONAL_ICONS, EXPLORATORY_DRAWINGS, EXPLORATORY_SYMBOLS, SYMBOLS } from '../src/icons.ts';

const ui = new URL('../', import.meta.url);
const read = (path) => readFileSync(new URL(path, ui), 'utf8');

test('every symbol is in the pinned list of the Windows font', () => {
  const pinned = new Set([...read('../../docs/references/winui3/windows-design-docs/iconography/segoe-fluent-icons-font.md')
    .matchAll(/\| ([0-9a-f]{4}) \| :::no-loc/g)].map(([, code]) => code));
  assert.ok(pinned.size > 1000, 'the list is read');
  const symbols = Object.entries({ ...SYMBOLS, ...EXPLORATORY_SYMBOLS });
  for (const [name, symbol] of symbols) {
    for (const layer of symbol) {
      const code = layer.codePointAt(0).toString(16);
      assert.ok(pinned.has(code), `${name}: ${code} is not in the list`);
      assert.doesNotMatch(code, /^e[0-5]/, `${name}: ${code} is deprecated (ADR 0017 §2)`);
    }
  }
  assert.equal(new Set(symbols.map(([, symbol]) => symbol)).size, symbols.length, 'a symbol has two names');
  assert.equal(new Set(ICON_NAMES).size, ICON_NAMES.length, 'a name is in one list only');
  for (const name of DIRECTIONAL_ICONS) {
    assert.ok(ICON_NAMES.includes(name), name);
    assert.ok(!(name in SYMBOLS), `${name}: Icon mirrors nothing in a stable build, remove its __PT_EXPLORATION__ guard first`);
  }
});

test('every drawing has one name, one variable and one file', () => {
  const listed = [...read('src/styles/exploratory-icons.css').matchAll(/^ {2}--icon-([a-z-]+): url\("\.\.\/icons\/([a-z-]+)\.svg"\);$/gm)];
  for (const [, name, file] of listed) assert.equal(file, name, `--icon-${name} shows its own drawing`);
  assert.deepEqual(listed.map(([, name]) => name), [...EXPLORATORY_DRAWINGS]);
  const files = readdirSync(new URL('src/icons/', ui));
  assert.deepEqual(files.toSorted(), EXPLORATORY_DRAWINGS.map((name) => `${name}.svg`).toSorted());
  assert.equal(new Set(files.map((file) => read(`src/icons/${file}`))).size, files.length, 'a drawing is there twice');
});

test('a component or a page shows a symbol by name, with <Icon>', () => {
  const files = globSync(['src/**/*.{css,svelte,ts}', 'harness/LabItem.svelte'], { cwd: fileURLToPath(ui) })
    .map((path) => path.replaceAll('\\', '/'));
  assert.ok(files.length > 50, 'the files are read');
  for (const path of files) {
    const source = read(path);
    if (path !== 'src/icons.ts') {
      assert.doesNotMatch(source, /[\uE000-\uF8FF]|(?:\\u\{?|&#x|0x|\\)0*(?:e[0-9a-f]|f[0-8])[0-9a-f]{2}(?![0-9a-f])|&#(?:5[789]|6[0-3])\d{3};/i, `${path} writes a symbol by hand`);
    }
    if (path !== 'src/styles/components/icon.css') assert.ok(!source.includes('var(--font-symbol)'), `${path} uses the symbol font`);
  }
});

test('the window allows images from its own origin only', () => {
  const { csp, devCsp } = JSON.parse(read('src-tauri/tauri.conf.json')).app.security;
  for (const policy of [csp, devCsp]) assert.match(policy, /(?:^|; )img-src 'self'(?:;|$)/);
});

test('each build ships its drawings as files, and stable only the icons it shows', { timeout: 120_000 }, async (t) => {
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
    ['stable', 'production', []], ['dev', 'production', [...EXPLORATORY_DRAWINGS]],
    ['dev', 'renderrail', [...EXPLORATORY_DRAWINGS]],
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
    // `Icon` shows nothing for an exploratory name in a stable build.
    const code = output.filter(({ type }) => type === 'chunk').map((chunk) => chunk.code).join('\n');
    for (const name of [...Object.keys(EXPLORATORY_SYMBOLS), ...EXPLORATORY_DRAWINGS]) {
      assert.ok(!new RegExp(`["'\`]${name}["'\`]`).test(code), `stable holds the string "${name}": if it is an icon, move it out of the exploratory lists; if not, use another string`);
    }
  }
});
