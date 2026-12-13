import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build, loadConfigFromFile } from 'vite';
import { componentManifest } from '../components.manifest.ts';

const ui = new URL('../', import.meta.url);
const root = fileURLToPath(ui);
const configFile = fileURLToPath(new URL('vite.config.ts', ui));
const versions = {
  v1: { style: 'settings-card.css', markup: 'pt-card-control', css: /\.pt-card(?![\w-])|\.pt-card-control\b/ },
  v2: { style: 'settings-card-v2.css', markup: 'pt-card-v2-footer', css: /\.pt-card-v2(?![\w-])|\.pt-card-v2-footer\b/ },
};

function selectionAliases(version) {
  return {
    'pt-selected-settings-card': fileURLToPath(new URL(`src/components/settings-card/${version}.svelte`, ui)),
    'pt-selected-settings-card-style': fileURLToPath(new URL(`src/styles/components/${versions[version].style}`, ui)),
  };
}

test('a stable bundle contains only the selected card implementation and styles', async (t) => {
  const keys = ['POWERTAMER_BUILD_CHANNEL', 'POWERTAMER_RELEASE_TAG'];
  const previous = keys.map((key) => process.env[key]);
  t.after(() => {
    for (const [index, key] of keys.entries()) {
      if (previous[index] === undefined) delete process.env[key];
      else process.env[key] = previous[index];
    }
  });
  process.env.POWERTAMER_BUILD_CHANNEL = 'stable';
  delete process.env.POWERTAMER_RELEASE_TAG;
  const loaded = await loadConfigFromFile({ command: 'build', mode: 'production' }, configFile);
  assert.ok(loaded);
  const config = loaded.config;

  async function bundle(alias) {
    const result = await build({
      ...config, root, configFile: false, logLevel: 'error',
      build: { ...config.build, write: false },
      resolve: { ...config.resolve, alias },
    });
    const chunks = (Array.isArray(result) ? result : [result]).flatMap((entry) => entry.output);
    return {
      javascript: chunks.filter(({ type }) => type === 'chunk').map(({ code }) => code).join('\n'),
      css: chunks.filter(({ fileName }) => fileName.endsWith('.css')).map(({ source }) => String(source)).join('\n'),
    };
  }

  function assertOnlyVersion(output, selected) {
    const excluded = selected === 'v1' ? 'v2' : 'v1';
    assert.ok(output.javascript.includes(versions[selected].markup), `${selected} markup must be present`);
    assert.ok(!output.javascript.includes(versions[excluded].markup), `${excluded} markup must be excluded`);
    assert.match(output.css, versions[selected].css, `${selected} CSS must be present`);
    assert.doesNotMatch(output.css, versions[excluded].css, `${excluded} CSS must be excluded`);
  }

  await t.test('manifest selection', async () => {
    const selected = componentManifest['settings-card'];
    for (const [key, path] of Object.entries(selectionAliases(selected))) {
      assert.equal(config.resolve.alias[key], path);
    }
    assertOnlyVersion(await bundle(config.resolve.alias), selected);
  });
  for (const version of Object.keys(versions)) {
    await t.test(`forced ${version}`, async () => {
      assertOnlyVersion(await bundle({ ...config.resolve.alias, ...selectionAliases(version) }), version);
    });
  }
});
