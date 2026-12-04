import { readFileSync } from 'node:fs';
import { lint } from '@google/design.md/linter';
import { parse } from 'svelte/compiler';

const colorNames = {
  primary: 'accent-fill-default', 'primary-hover': 'accent-fill-hover',
  'on-primary': 'text-on-accent-primary', 'surface-base': 'surface-window',
};
// The design model stores rendered baselines for these colors. CSS supplies the inputs.
const derivedColors = new Set([
  'primary', 'primary-hover', 'accent-text', 'surface-base', 'surface-card', 'surface-card-secondary',
  'control-fill-default', 'control-fill-hover', 'control-fill-active', 'control-alt-fill',
  'control-subtle-hover', 'control-subtle-active', 'text-primary', 'text-secondary', 'status-info-fg', 'status-info-bg',
]);
const geometry = {
  'settings-card.height': 'settings-card-min-block-size', 'nav-item.height': 'nav-item-min-block-size',
  'nav-indicator.width': 'nav-indicator-inline-size', 'nav-indicator.height': 'nav-indicator-block-size',
  'toggle-switch.width': 'switch-inline-size', 'toggle-switch.height': 'switch-block-size',
  'button-standard.padding': 'button-padding-inline', 'button-standard.height': 'control-min-block-size',
  'radio-row.height': 'radio-row-min-block-size', 'checkbox.size': 'checkbox-size',
  'infobar-info.height': 'infobar-min-block-size', 'infobar-info-icon.size': 'infobar-icon-size',
  'content-dialog.width': 'dialog-max-inline-size',
};
const aliases = new Set(['text-size-body-strong', 'nav-item-min-block-size', 'radio-row-min-block-size']);

const normalize = (value) => value.toLowerCase().replace(/^#([\da-f])([\da-f])([\da-f])$/, '#$1$1$2$2$3$3').replace(/^0px$/, '0');
const dimension = ({ value, unit }) => `${value}${unit}`;

export function checkTokens(design, css) {
  const errors = [];
  const declarations = new Map();
  const source = `<style>${css}</style>`;
  function collect(nodes, parent = '') {
    for (const { type, prelude, name, block, property, value } of nodes) {
      if (block) {
        const scope = type === 'Rule' ? source.slice(prelude.start, prelude.end) : `@${name} ${prelude}`;
        collect(block.children, `${parent}${scope.trim()} `);
      } else if (property?.startsWith('--')) {
        const key = parent + property;
        if (declarations.has(key)) errors.push(`tokens.css: duplicate ${key}`);
        declarations.set(key, value);
      }
    }
  }
  collect(parse(source, { modern: true }).css?.children ?? []);

  function expect(name, expected) {
    const value = declarations.get(`:root --${name}`);
    if (value === undefined) {
      errors.push(`tokens.css: missing --${name} in :root`);
    } else if (expected !== undefined && !aliases.has(name)) {
      const literal = value.match(/^light-dark\((#[\da-f]+),\s*#[\da-f]+\)$/i)?.[1] ?? value;
      if (normalize(literal) !== normalize(expected)) errors.push(`tokens.css: --${name} is ${literal}, expected ${expected} from DESIGN.md`);
    }
  }

  const { colors, spacing, rounded, typography, components } = lint(design, { rules: [] }).designSystem;
  for (const [name, { hex }] of colors) expect(colorNames[name] ?? name, derivedColors.has(name) ? undefined : hex);
  for (const [name, value] of spacing) expect(name, dimension(value));
  for (const [name, value] of rounded) expect(`radius-${name}`, dimension(value));
  for (const [role, { fontSize }] of typography) {
    expect(`text-size-${role}`, dimension(fontSize));
    expect(`leading-${role}`);
  }
  for (const [path, token] of Object.entries(geometry)) {
    const [name, property] = path.split('.');
    const value = components.get(name)?.properties.get(property);
    expect(token, value?.type === 'dimension' ? dimension(value) : undefined);
  }
  // --icon is set by components and has no declaration in tokens.css.
  for (const [, name] of design.matchAll(/`--([\w-]+)`/g)) if (name !== 'icon') expect(name);
  for (const [, name, value] of design.matchAll(/^\| `--(motion-[\w-]+)` \| `([^`\r\n]+)`/gm)) expect(name, value);
  return [...new Set(errors)];
}

if (import.meta.main) {
  const errors = checkTokens(readFileSync('../../DESIGN.md', 'utf8'), readFileSync('src/styles/tokens.css', 'utf8'));
  for (const error of errors) console.error(error);
  if (errors.length) process.exitCode = 1;
}
