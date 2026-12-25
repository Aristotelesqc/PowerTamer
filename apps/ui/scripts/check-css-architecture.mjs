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
// Charts and gauges draw their own data. Every icon comes from the shared list (#537).
const drawings = {
  'src/components/curve-preview/v1.svelte': 1,
  'src/views/exploration/hardware/CoolingCurveCard.svelte': 1,
  'src/views/exploration/hardware/CoolingCurveEditor.svelte': 1,
  'src/views/exploration/hardware/CoolingSensorCard.svelte': 1,
};
const iconLists = new Set(['src/styles/icons.css', 'src/styles/exploratory-icons.css']);
const aliasLayers = { 'pt-exploratory-icons-style': 'base' };

function inspectMarkup(node, requireRule) {
  if (!node || typeof node !== 'object') return;
  if (node.type === 'StyleDirective') {
    requireRule(/^--[a-z][\w-]*$/.test(node.name), 'style directives must set custom properties');
    requireRule(!/\burl\(/i.test(JSON.stringify(node.value)), 'images belong in the icon lists of src/styles');
  }
  if (node.type === 'Attribute' && node.name === 'style') {
    const value = Array.isArray(node.value) && node.value.every(({ type }) => type === 'Text')
      ? node.value.map(({ data }) => data).join('')
      : '';
    requireRule(
      /^\s*--[a-z][\w-]*\s*:[^;]+(?:;\s*--[a-z][\w-]*\s*:[^;]+)*;?\s*$/.test(value),
      'inline style must contain only custom property declarations',
    );
    requireRule(!/\burl\(/i.test(value), 'images belong in the icon lists of src/styles');
  }
  for (const child of Object.values(node)) inspectMarkup(child, requireRule);
}

function countDrawings(node) {
  if (!node || typeof node !== 'object') return 0;
  return Object.values(node).reduce((sum, child) => sum + countDrawings(child),
    node.type === 'RegularElement' && ['svg', 'img'].includes(node.name) ? 1 : 0);
}

function inspectEntry(css, requireRule) {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, '').trim();
  requireRule(source.startsWith(layers), 'declare the ADR 0002 layer order first');
  const imported = new Set();
  const imports = source.slice(layers.length).replace(
    /@import\s+["']([^"']+)["'](?:\s+layer\((\w+)\))?\s*;/g,
    (_, path, layer = '') => {
      const expected = path.startsWith('./') && !path.startsWith('./components/')
        ? localLayers[path.slice(2)]
        : aliasLayers[path] ?? 'components';
      requireRule(layer === expected, `incorrect layer for ${path}`);
      requireRule(!imported.has(path), `import ${path} once`);
      imported.add(path);
      return '';
    },
  );
  requireRule(!imports.trim(), 'the entry point may only declare layer order and import styles');
  for (const path of ['properties.css', 'tokens.css', 'base.css']) {
    requireRule(imported.has(`./${path}`), `import ${path} from the CSS entry point`);
  }
}

function inspectCss(nodes, source, file, requireRule) {
  const utilityFile = file === 'src/styles/utilities.css';
  const seenUtilities = new Set();
  function visit(children, context = { root: false, utility: false, srOnly: false }) {
    for (const node of children) {
      if (node.type === 'Rule') {
        const selector = source.slice(node.prelude.start, node.prelude.end).trim();
        const primitive = /\.pt-[\w-]+/.test(selector);
        const usedUtilities = [...selector.matchAll(/\.(u-[\w-]+)/g)].map((match) => match[1]);
        requireRule(!primitive || file.startsWith('src/styles/components/'), 'primitive rules belong in styles/components/');
        requireRule(utilityFile || usedUtilities.length === 0, 'utility rules belong in utilities.css');
        const utility = context.utility || usedUtilities.length > 0;
        if (utilityFile) {
          requireRule(utility, 'scope utility rules to their utility class');
          for (const name of usedUtilities) seenUtilities.add(name);
        }
        const root = matchesRoot(node.prelude, context.root);
        const srOnly = selector === '.u-sr-only' || (context.srOnly && selector === '&');
        visit(node.block.children, { root, utility, srOnly });
      } else if (node.type === 'Atrule') {
        const name = node.name.toLowerCase();
        requireRule(name !== 'layer' && name !== 'import', 'layer and import declarations belong in index.css');
        requireRule(file === 'src/styles/properties.css' || name !== 'property', 'property registrations belong in properties.css');
        if (node.block) visit(node.block.children, context);
      } else if (node.type === 'Declaration') {
        const property = node.property.toLowerCase();
        requireRule(!context.root || !/^font(?:-size)?$/.test(property), 'keep the root font size at the browser default');
        requireRule(iconLists.has(file) || !/\burl\(/i.test(node.value), 'images belong in the icon lists of src/styles');
        if (utilityFile) {
          const hiddenBorder = context.srOnly && property === 'border' && /^0(?:\s*!important)?\s*$/i.test(node.value);
          requireRule(hiddenBorder || utilityProperties.test(property), `utility property ${property} must serve layout, access, or typography`);
          requireRule(context.srOnly || !/!\s*important\b/i.test(node.value), 'only .u-sr-only may use !important');
        }
      }
    }
  }
  visit(nodes);
  if (utilityFile) {
    requireRule(seenUtilities.size === utilities.size && [...seenUtilities].every((name) => utilities.has(name)), 'use exactly the six ADR 0002 utilities');
  }
}

function matchesRoot(list, parentIsRoot) {
  return list.children.some(({ children }) => children.at(-1).selectors.some((selector) => (
    (selector.type === 'TypeSelector' && selector.name.toLowerCase() === 'html')
    || (selector.type === 'NestingSelector' && parentIsRoot)
    || (selector.type === 'PseudoClassSelector' && (
      selector.name === 'root'
      || (['is', 'where'].includes(selector.name) && selector.args && matchesRoot(selector.args, parentIsRoot))
    ))
  )));
}

export function checkFile(file, source) {
  const errors = [];
  const requireRule = (condition, message) => {
    if (!condition) errors.push(message);
  };

  if (file === entry) {
    inspectEntry(source, requireRule);
  } else if (file.endsWith('.css')) {
    const wrapped = `<style>${source}</style>`;
    const { css } = parse(wrapped, { filename: file, modern: true });
    if (css) inspectCss(css.children, wrapped, file, requireRule);
  } else {
    const { css, fragment } = parse(source, { filename: file, modern: true });
    requireRule(!css || file.startsWith('src/views/'), 'Svelte style blocks belong in views/');
    if (css) inspectCss(css.children, source, file, requireRule);
    inspectMarkup(fragment, requireRule);
    requireRule(countDrawings(fragment) <= (drawings[file] ?? 0), 'show an icon with <Icon>, from the shared list');
  }
  return errors;
}

if (import.meta.main) {
  for (const file of ['index.html', 'harness/LabItem.svelte', ...globSync('src/**/*.{css,svelte}').map((path) => path.replaceAll('\\', '/'))]) {
    for (const error of checkFile(file, readFileSync(file, 'utf8'))) {
      console.error(`${file}: ${error}`);
      process.exitCode = 1;
    }
  }
}
