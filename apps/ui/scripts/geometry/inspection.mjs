// Shared by the CDP inspector and the gallery: the layout properties worth showing
// and the plain-text diagnostic an agent or a person can paste. Pure, no Node APIs.

export const LAYOUT_PROPERTIES = [
  'display', 'position', 'box-sizing', 'overflow',
  'padding', 'margin', 'gap', 'row-gap', 'column-gap',
  'width', 'height', 'inline-size', 'block-size',
  'min-width', 'min-height', 'max-width', 'max-height', 'min-inline-size', 'min-block-size', 'max-inline-size', 'max-block-size',
  'inset', 'top', 'right', 'bottom', 'left',
  'grid-template-columns', 'grid-template-rows', 'grid-area', 'grid-column', 'grid-row',
  'flex', 'flex-direction', 'flex-wrap', 'flex-grow', 'flex-shrink', 'flex-basis',
  'align-items', 'align-self', 'justify-content', 'justify-items', 'justify-self',
  'font-size', 'line-height',
];

// Runs in the page (and so must stay self-contained): component chain, box and resolved
// tokens of the element. Used by the CDP inspector through page.evaluate and by the gallery.
export function describeInPage({ selector, index, properties }) {
  const element = document.querySelectorAll(selector)[index];
  if (!element) return null;
  // The nearest component anchor, which rendered instance of that component it is
  // (document order, with its name) and the anchors around it, nearest first. A hidden
  // instance is not one a person can click, so it is not counted. Missing facts stay null.
  const round = (value) => Math.round(value * 100) / 100;
  const boundsOf = (node) => {
    const own = node.getBoundingClientRect();
    return { x: round(own.x), y: round(own.y), width: round(own.width), height: round(own.height) };
  };
  const anchor = element.closest('[data-ui-component]');
  const clean = (value) => value?.trim().replace(/\s+/g, ' ').slice(0, 120) || null;
  // aria-label, then aria-labelledby, then the content of a control named by its
  // content, then the first heading or legend.
  const spoken = (node) => {
    const copy = node.cloneNode(true);
    for (const hidden of copy.querySelectorAll('[aria-hidden="true"]')) hidden.remove();
    return copy.textContent;
  };
  const nameOf = (node) => {
    const label = clean(node.getAttribute('aria-label'));
    if (label) return label;
    const ids = node.getAttribute('aria-labelledby')?.split(/\s+/).filter(Boolean) ?? [];
    const labelled = clean(ids.map((id) => document.getElementById(id)?.textContent ?? '').join(' '));
    if (labelled) return labelled;
    if (node.matches('button, a[href], summary, [role="button"], [role="link"], [role="tab"]')) return clean(spoken(node));
    return clean(node.querySelector('h1, h2, h3, h4, h5, h6, [role="heading"], legend')?.textContent);
  };
  let component = null;
  if (anchor) {
    const id = anchor.dataset.uiComponent;
    const rendered = (node) => node === anchor || node.getClientRects().length > 0;
    const peers = [...document.querySelectorAll('[data-ui-component]')]
      .filter((node) => node.dataset.uiComponent === id && rendered(node));
    const enclosing = [];
    for (let node = anchor.parentElement?.closest('[data-ui-component]'); node; node = node.parentElement?.closest('[data-ui-component]')) {
      enclosing.push(node.dataset.uiComponent);
    }
    component = {
      id,
      version: anchor.dataset.uiVersion ?? null,
      instance: { index: peers.indexOf(anchor) + 1, count: peers.length, name: nameOf(anchor) },
      enclosing,
      bounds: boundsOf(anchor),
    };
  }
  const style = getComputedStyle(element);
  const metaOf = (node) => (node.__svelte_meta?.loc
    ? { file: node.__svelte_meta.loc.file, line: node.__svelte_meta.loc.line, column: node.__svelte_meta.loc.column }
    : null);
  const chain = [];
  for (let node = element; node && chain.length < 4; node = node.parentElement) {
    const loc = metaOf(node);
    if (loc) chain.push({ tag: node.localName, className: String(node.className?.baseVal ?? node.className ?? ''), ...loc });
  }
  const px = (name) => Math.round(parseFloat(style.getPropertyValue(name)) * 100) / 100;
  return {
    tag: element.localName,
    component,
    id: element.id || null,
    className: String(element.className?.baseVal ?? element.className ?? ''),
    matches: document.querySelectorAll(selector).length,
    // Viewport coordinates: the document's scroll offset and color scheme say what they
    // were measured against.
    rect: boundsOf(element),
    scroll: { x: round(scrollX), y: round(scrollY) },
    colorScheme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light',
    box: {
      padding: ['top', 'right', 'bottom', 'left'].map((side) => px(`padding-${side}`)),
      margin: ['top', 'right', 'bottom', 'left'].map((side) => px(`margin-${side}`)),
      border: ['top', 'right', 'bottom', 'left'].map((side) => px(`border-${side}-width`)),
      gap: [px('row-gap') || 0, px('column-gap') || 0],
    },
    computed: Object.fromEntries(properties.map((name) => [name, style.getPropertyValue(name)])),
    chain,
    tokens: Object.fromEntries([...new Set(
      [...document.styleSheets].flatMap((sheet) => { try { return [...sheet.cssRules]; } catch { return []; } })
        .flatMap((rule) => (rule.cssText.match(/var\(--[\w-]+\)/g) ?? [])),
    )].map((token) => [token.slice(4, -1), style.getPropertyValue(token.slice(4, -1)).trim()])),
  };
}

// Runs in the page: a short selector that matches exactly this element.
export function selectorFor(element) {
  const part = (node) => {
    const tag = node.localName;
    const classes = [...node.classList].filter((name) => !/^svelte-/.test(name)).map((name) => `.${CSS.escape(name)}`).join('');
    const siblings = node.parentElement ? [...node.parentElement.children].filter((sibling) => sibling.localName === tag) : [node];
    return `${tag}${classes}${siblings.length > 1 ? `:nth-of-type(${siblings.indexOf(node) + 1})` : ''}`;
  };
  const path = [];
  for (let node = element; node && node !== document.documentElement; node = node.parentElement) {
    path.unshift(part(node));
    const selector = path.join(' > ');
    if (node.id) return `#${CSS.escape(node.id)}${path.length > 1 ? ` > ${path.slice(1).join(' > ')}` : ''}`;
    if (document.querySelectorAll(selector).length === 1) return selector;
  }
  return path.join(' > ');
}

const sides = (values) => (values.every((value) => value === values[0]) ? `${values[0]}`
  : values[0] === values[2] && values[1] === values[3] ? `${values[0]} ${values[1]}` : values.join(' '));

// One line naming the component instance: id, version, which one of how many, its name.
export function componentLine(component) {
  if (!component) return 'none (no data-ui-component anchor around this element)';
  const { id, version, instance, enclosing } = component;
  return [
    id,
    version ?? 'unversioned',
    instance ? `${instance.index} of ${instance.count}${instance.name ? ` "${instance.name}"` : ''}` : null,
    enclosing?.length ? `inside ${enclosing.join(' < ')}` : null,
  ].filter(Boolean).join(' · ');
}

export function formatInspection(inspection) {
  if (!inspection.found) return `No element matches ${inspection.selector} (index ${inspection.index}).`;
  const { rect, box, source, ancestors, rules } = inspection;
  const lines = [
    `Element: <${inspection.tag}${inspection.className ? ` class="${inspection.className}"` : ''}> matching ${inspection.selector} (${inspection.matches} match${inspection.matches === 1 ? '' : 'es'}, index ${inspection.index})`,
    `Rendered by: ${source ? `${source.file}:${source.line}` : 'unknown'}${ancestors?.length ? ` (inside ${ancestors.map(({ file, line }) => `${file}:${line}`).join(' < ')})` : ''}`,
    `Box: ${rect.width} x ${rect.height} px at (${rect.x}, ${rect.y}); padding ${sides(box.padding)}; margin ${sides(box.margin)}; border ${sides(box.border)}; gap ${box.gap[0]} / ${box.gap[1]}`,
  ];
  lines.splice(2, 0, `Component: ${componentLine(inspection.component)}`);
  const computed = Object.entries(inspection.computed).filter(([, value]) => value && value !== 'auto' && value !== 'normal' && value !== 'none' && value !== '0px');
  lines.push(`Computed: ${computed.map(([name, value]) => `${name}: ${value}`).join('; ')}`);
  if (rules) lines.push('Layout rules, in cascade order (the last declaration of a property wins):');
  else lines.push(`Layout rules: not available here. For each rule with its file and line, run:\n  ${inspection.command}`);
  for (const rule of rules ?? []) {
    const where = rule.file ? `${rule.file}${rule.line ? `:${rule.line}` : ''}${rule.generated ? ' (generated)' : ''}` : 'unknown file';
    lines.push(`- ${where}  ${rule.selector}${rule.layer ? ` @layer ${rule.layer}` : ''}`);
    for (const declaration of rule.declarations) {
      const token = declaration.token ? `  [${declaration.token} = ${declaration.tokenValue ?? '?'}]` : '';
      lines.push(`    ${declaration.name}: ${declaration.value}${declaration.important ? ' !important' : ''}${declaration.overridden ? '   (overridden)' : ''}${token}`);
    }
  }
  if (inspection.note) lines.push(`Note: ${inspection.note}`);
  return lines.join('\n');
}
