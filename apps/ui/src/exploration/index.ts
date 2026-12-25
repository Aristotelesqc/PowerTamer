import { registerCatalogs } from '../i18n.svelte';
import type { ExplorationModule, TreeEntry } from '../routes';
import { catalogSources } from '../languages';
import { admitted } from './admission';
import ExplorationScope from './ExplorationScope.svelte';
import SettingsNavigation from '../views/exploration/SettingsNavigation.svelte';
import { settingsPages } from '../views/exploration/settings-pages';
import ExplorationPage from '../views/exploration/ExplorationPage.svelte';
import Observation from '../views/exploration/Observation.svelte';

import Dashboard from '../views/exploration/dashboard/Dashboard.svelte';

// Navigation tree of docs/design/information-architecture.md. Entries marked integrated keep their
// real page; the others show an illustrative placeholder until their slice lands (#226).
const automation = 'ui-nav-group-automation';
const hardware = 'ui-nav-group-hardware';
const insight = 'exploration-group-insight';

registerCatalogs(catalogSources(import.meta.glob<string>('../../../../locales/*/exploration.ftl', {
  eager: true, query: '?raw', import: 'default',
})));

const tree = [
  { kind: 'integrated', id: 'status' },
  { kind: 'integrated', id: 'tiers', group: automation },
  { kind: 'exploratory', id: 'profiles', title: 'exploration-nav-profiles', icon: 'bulleted-list', group: automation },
  { kind: 'integrated', id: 'keepAwake', group: automation },
  { kind: 'exploratory', id: 'processes', title: 'exploration-nav-processes', icon: 'diagnostic', group: automation },
  { kind: 'integrated', id: 'monitors' },
  { kind: 'exploratory', id: 'processor', title: 'exploration-nav-processor', icon: 'processor-chip', group: hardware },
  { kind: 'exploratory', id: 'graphics', title: 'exploration-nav-graphics', icon: 'palette', group: hardware },
  { kind: 'exploratory', id: 'cooling', title: 'exploration-nav-cooling', icon: 'thermometer', group: hardware },
  { kind: 'exploratory', id: 'lighting', title: 'exploration-nav-lighting', icon: 'sun', group: hardware },
  { kind: 'exploratory', id: 'activity', title: 'exploration-nav-activity', icon: 'area-chart', group: insight },
  { kind: 'exploratory', id: 'control', title: 'exploration-nav-control', icon: 'permissions-key', group: insight },
  { kind: 'exploratory', id: 'alerts', title: 'exploration-nav-alerts', icon: 'warning-triangle', group: insight },
  { kind: 'integrated', id: 'general' },
  ...settingsPages,
] as const satisfies readonly TreeEntry[];

export type ExplorationRouteId = (typeof tree)[number]['id'];

const exploration: ExplorationModule = {
  windowTitle: 'exploration-window-title',
  applicationTitle: 'exploration-settings-application',
  label: 'exploration-label',
  admit: admitted,
  Scope: ExplorationScope,
  SettingsNavigation,
  Page: ExplorationPage,
  Dashboard,
  Observation,
  widePages: ['cooling'],
  tree,
};

export default exploration;
