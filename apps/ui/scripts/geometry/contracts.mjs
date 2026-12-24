// The browser contract manifest (#202): every host test that runs in the browser
// fixture, with the page, options and tags it needs. `run-contracts.mjs` runs them;
// the README table describes what each one checks. Pure data, no Node APIs.
//
// Tags are for `pnpm test:geometry -- --only <name|tag>`: a component (toggle-switch,
// select, radio, expander, number-input, dialog, navigation), a page (general,
// keep-awake, tiers, status) or a concern (layout, focus, overlay, harness).
// `windows-fonts` marks a contract that gave another verdict with another font than Windows' own
// (harness/LINUX-GAP.md), and `windows-only` one that checks what only Windows has: on another
// system their results only advise (harness/hosts.mjs).
// `anchors` lists the `data-ui-component` anchors a contract's host locates
// (contracts.test.mjs checks it): RenderRail's inspector names the contracts that
// measure a component from it, and `--only` accepts an anchor as well.

const SETTINGS = 'scripts/fixtures/settings-pages.html?simulated=true';

export const CONTRACTS = [
  {
    name: 'settings-card-versions', host: 'settings-card-versions.contract.playwright.js',
    url: 'harness/lab.html?lang=en', tags: ['layout', 'harness', 'settings-card'], anchors: ['settings-card'],
  },
  {
    name: 'profiles-monitors', host: 'profiles-monitors.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, tags: ['exploration', 'layout', 'scenarios', 'windows-fonts'], anchors: ['disclosure-panel', 'settings-card'],
  },
  {
    name: 'exploratory-observation', host: 'exploratory-observation.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'status'],
  },
  { name: 'settings-geometry', host: 'settings-geometry.playwright.js', url: SETTINGS, tags: ['navigation', 'layout'] },
  {
    name: 'settings-layout', host: 'settings-layout.contract.playwright.js', url: SETTINGS,
    tags: ['layout', 'general', 'keep-awake', 'tiers', 'status', 'select'], anchors: ['settings-card'],
  },
  {
    name: 'exploratory-dashboard', host: 'exploratory-dashboard.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'status'],
  },
  {
    name: 'exploration-shell', host: 'exploration-shell.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, tags: ['navigation', 'exploration', 'focus'],
  },
  {
    name: 'exploratory-settings', host: 'exploratory-settings.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'general'], anchors: ['settings-card'],
  },
  {
    name: 'exploration-scenarios', host: 'exploration-scenarios.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'scenarios', 'windows-fonts'],
  },
  {
    name: 'hardware-spaces', host: 'hardware-spaces.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, tags: ['exploration', 'layout', 'hardware', 'windows-fonts'],
  },
  {
    name: 'cooling-v2', host: 'cooling-v2.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, tags: ['exploration', 'layout', 'hardware', 'cooling', 'windows-fonts'],
  },
  {
    name: 'toggle-switch', host: 'toggle-switch.contract.playwright.js', url: SETTINGS,
    options: { fixtureHooks: true }, tags: ['toggle-switch', 'keep-awake', 'status'], anchors: ['settings-card'],
  },
  {
    name: 'select-card', host: 'select-card.contract.playwright.js', url: SETTINGS,
    tags: ['select', 'general', 'tiers'], anchors: ['settings-card'],
  },
  {
    name: 'select-card-fr', host: 'select-card.contract.playwright.js', url: `${SETTINGS}&system=fr`,
    options: { locales: ['fr'], variant: 'system-fr' }, tags: ['select', 'general', 'tiers'], anchors: ['settings-card'],
  },
  {
    name: 'window-language', host: 'window-language.contract.playwright.js', url: `${SETTINGS}&system=fr_CA`,
    tags: ['languages', 'general'],
  },
  { name: 'radio-expander', host: 'radio-expander.contract.playwright.js', url: SETTINGS, tags: ['radio', 'expander', 'tiers'] },
  { name: 'number-input', host: 'number-input.contract.playwright.js', url: SETTINGS, tags: ['number-input', 'expander', 'tiers'] },
  { name: 'tab-order', host: 'tab-order.contract.playwright.js', url: SETTINGS, tags: ['focus', 'general', 'keep-awake', 'tiers', 'status'] },
  { name: 'dialog-nav', host: 'dialog-nav.contract.playwright.js', url: SETTINGS, tags: ['dialog', 'navigation'], anchors: ['settings-card'] },
  { name: 'navigation-fold', host: 'navigation-fold.contract.playwright.js', url: SETTINGS, tags: ['navigation', 'layout', 'focus'] },
  {
    name: 'navigation-fold-rtl', host: 'navigation-fold.contract.playwright.js', url: `${SETTINGS}&system=ar-XB`,
    options: { locales: ['ar-XB'] }, tags: ['navigation', 'layout', 'focus', 'languages'],
  },
  { name: 'motion', host: 'motion.contract.playwright.js', url: SETTINGS, tags: ['navigation', 'motion'] },
  {
    name: 'scenario-layout', host: 'scenario-layout.contract.playwright.js', url: SETTINGS,
    tags: ['scenarios', 'layout', 'status', 'tiers', 'keep-awake', 'general'], anchors: ['monitor-layout', 'settings-card'],
  },
  { name: 'overlay', host: 'overlay.contract.playwright.js', url: SETTINGS, tags: ['overlay', 'harness'], anchors: ['settings-card'] },
  {
    name: 'harness-workbench', host: 'harness-workbench.contract.playwright.js', url: 'harness/index.html?lang=en',
    tags: ['harness', 'overlay', 'layout'], anchors: ['settings-card'],
  },
  {
    name: 'harness-inspection', host: 'harness-inspection.contract.playwright.js', url: 'harness/index.html?lang=en',
    tags: ['harness'], anchors: ['settings-card'],
  },
  {
    name: 'harness-showcase', host: 'harness-showcase.contract.playwright.js', url: 'harness/index.html?lang=en',
    tags: ['harness', 'showcase'], anchors: ['calibration-dialog'],
  },
  {
    name: 'overlay-csp', host: 'overlay.contract.playwright.js', url: 'scripts/fixtures/overlay-csp.html',
    options: { csp: true }, tags: ['overlay', 'harness'], anchors: ['settings-card'],
  },
  {
    name: 'geometry-fixture', host: 'geometry-fixture.playwright.js', url: 'scripts/fixtures/geometry.html',
    // Deliberately broken fixtures: its reports fail on purpose, so they stay out of the consolidated report.
    selfTest: true, tags: ['harness'],
  },
  {
    name: 'right-to-left-pages', host: 'right-to-left-pages.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory&system=ar-XB`, tags: ['languages', 'exploration', 'layout', 'cooling'],
  },
  {
    name: 'component-languages', host: 'component-languages.contract.playwright.js', url: 'harness/lab.html?lang=en-XA',
    anchors: ['curve-preview'],
    options: { known: [] }, tags: ['languages', 'layout', 'harness', 'windows-fonts'],
  },
  {
    name: 'icons', host: 'icons.contract.playwright.js', url: 'harness/lab.html?lang=en',
    tags: ['harness', 'icon'], anchors: ['icon'],
  },
  {
    name: 'script-fonts', host: 'script-fonts.contract.playwright.js', url: 'harness/primitives.html?lang=en',
    tags: ['languages', 'windows-only'],
  },
  {
    name: 'language-fixture', host: 'language-fixture.playwright.js', url: 'scripts/fixtures/languages.html',
    selfTest: true, tags: ['languages', 'harness'],
  },
];

// `only` is a list of contract names, tags or anchors; empty selects everything.
export function selectContracts(contracts, only = []) {
  if (!only.length) return [...contracts];
  const words = ({ name, tags, anchors = [] }) => [name, ...tags, ...anchors];
  const known = new Set(contracts.flatMap(words));
  const unknown = only.filter((word) => !known.has(word));
  if (unknown.length) throw new Error(`Unknown contract or tag: ${unknown.join(', ')}. Known: ${[...known].sort().join(', ')}`);
  return contracts.filter((contract) => only.some((word) => words(contract).includes(word)));
}
