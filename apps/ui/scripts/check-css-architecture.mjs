import { globSync, readFileSync } from 'node:fs';
import { parse } from 'svelte/compiler';

const entry = 'src/styles/index.css';
const layers = '@layer reset, tokens, base, components, views, utilities;';
const utilities = new Set(['u-stack', 'u-cluster', 'u-sr-only', 'u-tabular', 'u-truncate', 'u-scroll-region']);
const utilityProperties = /^(?:align-|justify-|flex|grid|(?:row-|column-)?gap$|display$|position$|inset|(?:min-|max-)?(?:inline|block)-size$|overflow|scrollbar-gutter$|margin|padding|clip-path$|white-space$|text-overflow$|font-variant-numeric$)/;
const localLayers = {
  'properties.css': '',
  'tokens.css': 'tokens',
  'reset.css': 'reset',
  'base.css': 'base',
  'icons.css': 'base',
  'utilities.css': 'utilities',
};

function requireRule(condition, file, message) {
  if (condition) return;
  console.error(`${file}: ${message}`);
  process.exitCode = 1;
}

function inspectMarkup(node, file) {
  if (!node || typeof node !== 'object') return;
  if (node.type === 'StyleDirective') {
    requireRule(/^--[a-z][\w-]*$/.test(node.name), file, 'style directives must set custom properties');
  }
  if (node.type === 'Attribute' && node.name === 'style') {
    const value = Array.isArray(node.value) && node.value.every(({ type }) => type === 'Text')
      ? node.value.map(({ data }) => data).join('')
      : '';
    requireRule(
      /^\s*--[a-z][\w-]*\s*:[^;]+(?:;\s*--[a-z][\w-]*\s*:[^;]+)*;?\s*$/.test(value),
      file, 'inline style must contain only custom property declarations',
    );
  }
  for (const child of Object.values(node)) inspectMarkup(child, file);
}

function inspectCss(css, file) {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, '').trim();
  if (file === entry) {
    requireRule(source.startsWith(layers), file, 'declare the ADR 0002 layer order first');
    const imported = new Set();
    const imports = source.slice(layers.length).replace(
      /@import\s+["']([^"']+)["'](?:\s+layer\((\w+)\))?\s*;/g,
      (_, path, layer = '') => {
        const expected = path.startsWith('./') && !path.startsWith('./components/')
          ? localLayers[path.slice(2)]
          : 'components';
        requireRule(layer === expected, file, `incorrect layer for ${path}`);
        requireRule(!imported.has(path), file, `import ${path} once`);
        imported.add(path);
        return '';
      },
    );
    requireRule(!imports.trim(), file, 'the entry point may only declare layer order and import styles');
    for (const path of ['properties.css', 'tokens.css', 'base.css']) {
      requireRule(imported.has(`./${path}`), file, `import ${path} from the CSS entry point`);
    }
    return;
  }
  requireRule(!/@(?:layer|import)\b/.test(source), file, 'layer and import declarations belong in index.css');
  requireRule(file === 'src/styles/properties.css' || !/@property\b/.test(source), file, 'property registrations belong in properties.css');

  const seenUtilities = new Set();
  for (const match of source.matchAll(/([^{};]+)\{/g)) {
    const [, selector] = match;
    const declarations = source.slice(match.index + match[0].length).split(/[{}]/, 1)[0];
    const primitive = /\.pt-[\w-]+/.test(selector);
    const usedUtilities = [...selector.matchAll(/\.(u-[\w-]+)/g)].map((match) => match[1]);
    requireRule(!primitive || file.startsWith('src/styles/components/'), file, 'primitive rules belong in styles/components/');
    requireRule(!usedUtilities.length || file === 'src/styles/utilities.css', file, 'utility rules belong in utilities.css');
    if (/(?:^|[,\s(])(?:html|:root)(?:[.:#\[][\w[\]="'-]+)*\s*(?:[,)]|$)/m.test(selector)) {
      requireRule(!/(?:^|;)\s*font(?:-size)?\s*:/.test(declarations), file, 'keep the root font size at the browser default');
    }
    if (file === 'src/styles/utilities.css' && !selector.trimStart().startsWith('@')) {
      requireRule(usedUtilities.length > 0, file, 'scope utility rules to their utility class');
      for (const utility of usedUtilities) seenUtilities.add(utility);
      for (const [, property, value] of declarations.matchAll(/(?:^|;)\s*([a-z-]+)\s*:\s*([^;]+)/g)) {
        const hiddenBorder = selector.trim() === '.u-sr-only' && property === 'border' && /^0(?:\s*!important)?\s*$/.test(value);
        requireRule(hiddenBorder || utilityProperties.test(property), file, `utility property ${property} must serve layout, access, or typography`);
      }
      requireRule(!/!\s*important\b/i.test(declarations) || selector.trim() === '.u-sr-only', file, 'only .u-sr-only may use !important');
    }
  }
  if (file === 'src/styles/utilities.css') {
    requireRule(seenUtilities.size === utilities.size && [...seenUtilities].every((name) => utilities.has(name)), file, 'use exactly the six ADR 0002 utilities');
  }
}

for (const file of ['index.html', ...globSync('src/**/*.{css,svelte}').map((path) => path.replaceAll('\\', '/'))]) {
  const source = readFileSync(file, 'utf8');
  if (file.endsWith('.css')) {
    inspectCss(source, file);
  } else {
    const { css, fragment } = parse(source, { filename: file, modern: true });
    requireRule(!css || file.startsWith('src/views/'), file, 'Svelte style blocks belong in views/');
    if (css) inspectCss(css.content.styles, file);
    inspectMarkup(fragment, file);
  }
}
