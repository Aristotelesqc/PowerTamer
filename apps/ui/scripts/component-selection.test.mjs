import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build, loadConfigFromFile } from 'vite';

const ui = new URL('../', import.meta.url);
const root = fileURLToPath(ui);
const configFile = fileURLToPath(new URL('vite.config.ts', ui));

test('a stable bundle contains only the selected card implementation and styles', async () => {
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

  const original = await bundle(config.resolve.alias);
  assert.ok(original.javascript.includes('pt-card-control'), 'v1 markup must be present');
  assert.ok(!original.javascript.includes('pt-card-v2-footer'), 'v2 markup must be excluded');
  assert.match(original.css, /\.pt-card-control\b/);
  assert.doesNotMatch(original.css, /\.pt-card-v2-footer\b/);

  const alternative = await bundle({
    ...config.resolve.alias,
    'pt-selected-settings-card': fileURLToPath(new URL('src/components/settings-card/v2.svelte', ui)),
    'pt-selected-settings-card-style': fileURLToPath(new URL('src/styles/components/settings-card-v2.css', ui)),
  });
  assert.ok(alternative.javascript.includes('pt-card-v2-footer'), 'v2 markup must be present');
  assert.ok(!alternative.javascript.includes('pt-card-control'), 'v1 markup must be excluded');
  assert.match(alternative.css, /\.pt-card-v2-footer\b/);
  assert.doesNotMatch(alternative.css, /\.pt-card-control\b/);
});
