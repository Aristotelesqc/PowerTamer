import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { checkTokens } from './check-tokens-sync.mjs';

const design = readFileSync(new URL('../../../DESIGN.md', import.meta.url), 'utf8');
const css = readFileSync(new URL('../src/styles/tokens.css', import.meta.url), 'utf8');

test('accepts documented tokens and separate theme overrides', () => {
  assert.deepEqual(checkTokens(design, css), []);
});

test('requires a base declaration for a documented derived token', () => {
  const missing = css.replace(/^  --accent-text:.*;\r?\n/m, '');
  assert.deepEqual(checkTokens(design, missing), ['tokens.css: missing --accent-text in :root']);
});

test('rejects duplicate declarations in the same scope', () => {
  const duplicate = `${css}\n:root { --surface-dialog: #fff; }`;
  assert.deepEqual(checkTokens(design, duplicate), ['tokens.css: duplicate :root --surface-dialog']);
});

test('detects drift in directly comparable colors and dimensions', () => {
  const changed = css.replace('#f9f9f9, #2c2c2c', '#f8f8f8, #2c2c2c').replace('0.1875rem', '0.25rem');
  assert.deepEqual(checkTokens(design, changed), [
    'tokens.css: --surface-picker-solid is #f8f8f8, expected #f9f9f9 from DESIGN.md',
    'tokens.css: --nav-indicator-inline-size is 0.25rem, expected 0.1875rem from DESIGN.md',
  ]);
});

test('keeps composited and runtime values out of the literal comparison', () => {
  const changed = css.replace('90%, transparent', '89%, transparent').replace('#003e92', '#003e91');
  assert.deepEqual(checkTokens(design, changed), []);
});

test('exposes an opaque dialog body and a separate picker tint and solid fallback', () => {
  assert.match(css, /--surface-dialog: light-dark\(#fff, #2b2b2b\);/);
  assert.match(css, /--surface-picker: light-dark\(rgb\(252 252 252 \/ 85%\), rgb\(44 44 44 \/ 96\.6%\)\);/);
  assert.match(css, /--surface-picker-solid: light-dark\(#f9f9f9, #2c2c2c\);/);
});

test('uses WinUI system colors for forced-color text and control fills', () => {
  const forcedColors = css.split('@media (forced-colors: active)')[1];
  assert.match(forcedColors, /--accent-text: CanvasText;/);
  const fills = [
    'control-fill-hover', 'control-fill-active', 'control-fill-disabled',
    'control-alt-fill', 'control-alt-fill-hover', 'control-alt-fill-active',
    'control-subtle-hover', 'control-subtle-active',
  ];
  for (const token of fills) assert.match(forcedColors, new RegExp(`--${token}: ButtonFace;`));
});
