// The browser contract manifest (#202): every host test that runs in the browser
// fixture, with the page, options and tags it needs. `run-contracts.mjs` runs them;
// the README table describes what each one checks. Pure data, no Node APIs.
//
// Tags are for `pnpm test:geometry -- --only <name|tag>`: a component (toggle-switch,
// select, radio, expander, number-input, dialog, navigation), a page (general,
// keep-awake, tiers, status) or a concern (layout, focus, overlay, harness).
// A contract whose host locates a `data-ui-component` anchor carries that anchor as a
// tag (contracts.test.mjs checks it): RenderRail's inspector lists them per component.

const SETTINGS = 'scripts/fixtures/settings-pages.html?simulated=true';

export const CONTRACTS = [
  {
    name: 'settings-card-versions', host: 'settings-card-versions.contract.playwright.js',
    url: 'harness/lab.html?lang=en', tags: ['layout', 'harness', 'settings-card'],
  },
  {
    name: 'profiles-monitors', host: 'profiles-monitors.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, tags: ['exploration', 'layout', 'scenarios', 'disclosure-panel', 'settings-card'],
  },
  {
    name: 'exploratory-observation', host: 'exploratory-observation.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'status'],
  },
  { name: 'settings-geometry', host: 'settings-geometry.playwright.js', url: SETTINGS, tags: ['navigation', 'layout'] },
  {
    name: 'settings-layout', host: 'settings-layout.contract.playwright.js', url: SETTINGS,
    tags: ['layout', 'general', 'keep-awake', 'tiers', 'status', 'select', 'settings-card'],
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
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'general', 'settings-card'],
  },
  {
    name: 'exploration-scenarios', host: 'exploration-scenarios.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, options: { fixtureHooks: true }, tags: ['exploration', 'layout', 'scenarios'],
  },
  {
    name: 'hardware-spaces', host: 'hardware-spaces.contract.playwright.js',
    url: `${SETTINGS}&profile=exploratory`, tags: ['exploration', 'layout', 'hardware'],
  },
  {
    name: 'toggle-switch', host: 'toggle-switch.contract.playwright.js', url: SETTINGS,
    options: { fixtureHooks: true }, tags: ['toggle-switch', 'keep-awake', 'status', 'settings-card'],
  },
  {
    name: 'select-card', host: 'select-card.contract.playwright.js', url: SETTINGS,
    tags: ['select', 'general', 'tiers', 'settings-card'],
  },
  {
    name: 'select-card-fr', host: 'select-card.contract.playwright.js', url: `${SETTINGS}&system=fr`,
    options: { locales: ['fr'] }, tags: ['select', 'general', 'tiers', 'settings-card'],
  },
  { name: 'radio-expander', host: 'radio-expander.contract.playwright.js', url: SETTINGS, tags: ['radio', 'expander', 'tiers'] },
  { name: 'number-input', host: 'number-input.contract.playwright.js', url: SETTINGS, tags: ['number-input', 'expander', 'tiers'] },
  { name: 'tab-order', host: 'tab-order.contract.playwright.js', url: SETTINGS, tags: ['focus', 'general', 'keep-awake', 'tiers', 'status'] },
  { name: 'dialog-nav', host: 'dialog-nav.contract.playwright.js', url: SETTINGS, tags: ['dialog', 'navigation', 'settings-card'] },
  {
    name: 'scenario-layout', host: 'scenario-layout.contract.playwright.js', url: SETTINGS,
    tags: ['scenarios', 'layout', 'status', 'tiers', 'keep-awake', 'general', 'monitor-layout', 'settings-card'],
  },
  { name: 'overlay', host: 'overlay.contract.playwright.js', url: SETTINGS, tags: ['overlay', 'harness', 'settings-card'] },
  {
    name: 'harness-workbench', host: 'harness-workbench.contract.playwright.js', url: 'harness/index.html?lang=en',
    tags: ['harness', 'overlay', 'layout', 'settings-card'],
  },
  {
    name: 'harness-inspection', host: 'harness-inspection.contract.playwright.js', url: 'harness/index.html?lang=en',
    tags: ['harness', 'overlay', 'settings-card'],
  },
  {
    name: 'overlay-csp', host: 'overlay.contract.playwright.js', url: 'scripts/fixtures/overlay-csp.html',
    options: { csp: true }, tags: ['overlay', 'harness', 'settings-card'],
  },
  {
    name: 'geometry-fixture', host: 'geometry-fixture.playwright.js', url: 'scripts/fixtures/geometry.html',
    // Deliberately broken fixtures: its reports fail on purpose, so they stay out of the consolidated report.
    selfTest: true, tags: ['harness'],
  },
];

// `only` is a list of contract names or tags; empty selects everything.
export function selectContracts(contracts, only = []) {
  if (!only.length) return [...contracts];
  const known = new Set(contracts.flatMap(({ name, tags }) => [name, ...tags]));
  const unknown = only.filter((word) => !known.has(word));
  if (unknown.length) throw new Error(`Unknown contract or tag: ${unknown.join(', ')}. Known: ${[...known].sort().join(', ')}`);
  return contracts.filter(({ name, tags }) => only.some((word) => word === name || tags.includes(word)));
}
