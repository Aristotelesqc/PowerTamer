import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkFile } from './check-css-architecture.mjs';

const utilityFile = 'src/styles/utilities.css';
const utilityCss = `
  .u-stack {
    @media (width > 20rem) {
      &:focus-within { display: grid }
      gap: var(--space-2);
    }
    display: flex;
  }
  .u-cluster { flex-wrap: wrap }
  .u-sr-only { border: 0 !important }
  .u-tabular { font-variant-numeric: tabular-nums }
  .u-truncate { text-overflow: ellipsis }
  .u-scroll-region { overflow: auto }
`;

test('allows nested layout and utility declarations following nested rules', () => {
  assert.deepEqual(checkFile(utilityFile, utilityCss), []);
  assert.deepEqual(checkFile('src/styles/base.css', ':root { & main { font-size: inherit } color: CanvasText }'), []);
});

test('rejects root font size following a nested rule', () => {
  assert.deepEqual(
    checkFile('src/styles/base.css', ':root { & main { color: CanvasText } font-size: 16px }'),
    ['keep the root font size at the browser default'],
  );
});

test('rejects root font shorthand following a nested rule in a media block', () => {
  assert.deepEqual(
    checkFile('src/styles/base.css', ':root { @media (width > 20rem) { & main { color: CanvasText } font: inherit } }'),
    ['keep the root font size at the browser default'],
  );
});

test('rejects a utility color following a nested rule in a media block', () => {
  assert.deepEqual(
    checkFile(utilityFile, utilityCss.replace('gap: var(--space-2)', 'color: CanvasText')),
    ['utility property color must serve layout, access, or typography'],
  );
});

test('enforces primitive ownership and layer placement inside media rules', () => {
  const componentRule = '@media (forced-colors: active) { .pt-button { color: ButtonText } }';
  assert.deepEqual(checkFile('src/styles/components/button.css', componentRule), []);
  assert.deepEqual(
    checkFile('src/styles/base.css', componentRule),
    ['primitive rules belong in styles/components/'],
  );
  assert.deepEqual(
    checkFile('src/styles/components/button.css', `@layer components { ${componentRule} }`),
    ['layer and import declarations belong in index.css'],
  );
});

test('allows Svelte custom property directives and rejects other style directives', () => {
  const file = 'src/views/Example.svelte';
  assert.deepEqual(checkFile(file, '<main style:--gap={gap}></main>'), []);
  assert.deepEqual(
    checkFile(file, '<main style:color={color}></main>'),
    ['style directives must set custom properties'],
  );
});

test('rejects an icon drawn outside the shared list and allows a chart', () => {
  const icon = '<button><span><svg viewBox="0 0 12 12"><path d="M0 0" /></svg></span></button>';
  const rule = ['show an icon with <Icon>, from the shared list'];
  assert.deepEqual(checkFile('src/components/Button.svelte', icon), rule);
  assert.deepEqual(checkFile('src/views/GeneralPage.svelte', `{#if true}${icon}{/if}`), rule);
  assert.deepEqual(checkFile('harness/LabItem.svelte', `{#snippet mark()}${icon}{/snippet}`), rule);
  assert.deepEqual(checkFile('src/components/curve-preview/v1.svelte', icon), []);
  assert.deepEqual(checkFile('src/components/curve-preview/v1.svelte', icon + icon), rule);
  assert.deepEqual(checkFile('src/views/GeneralPage.svelte', '<img src="help.svg" alt="" />'), rule);
  const image = '.pt-button { mask: url("../icons/help.svg") }';
  assert.deepEqual(checkFile('src/styles/components/button.css', image), ['images belong in the icon list of src/styles']);
  assert.deepEqual(checkFile('src/styles/exploratory-icons.css', ':root { --icon-help: url("../icons/help.svg") }'), []);
  for (const own of ['style="--icon: url(/help.svg)"', 'style:--icon="url(/help.svg)"', 'style:--icon={`url(${file})`}']) {
    assert.deepEqual(checkFile('src/views/GeneralPage.svelte', `<span ${own}></span>`), ['images belong in the icon list of src/styles'], own);
  }
});
