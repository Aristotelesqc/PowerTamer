import { registerCatalogs } from '../i18n.svelte';
import type { ExplorationModule, TreeEntry } from '../routes';
import enExploration from '../../../../locales/en/exploration.ftl?raw';
import frExploration from '../../../../locales/fr/exploration.ftl?raw';
import { admitted } from './admission';
import ExplorationScope from './ExplorationScope.svelte';
import SettingsNavigation from '../views/exploration/SettingsNavigation.svelte';
import { settingsPages } from '../views/exploration/settings-pages';
import ExplorationPage from '../views/exploration/ExplorationPage.svelte';
import Observation from '../views/exploration/Observation.svelte';

import Dashboard from '../views/exploration/dashboard/Dashboard.svelte';

// Navigation tree of docs/design/information-architecture.md. Entries marked integrated keep their
// real page; the others show an illustrative placeholder until their slice lands (#226).
const automation = 'exploration-group-automation';
const hardware = 'exploration-group-hardware';
const insight = 'exploration-group-insight';

registerCatalogs({ en: enExploration, fr: frExploration });

const tree = [
  { kind: 'integrated', id: 'status', title: 'exploration-nav-home' },
  { kind: 'integrated', id: 'tiers', group: automation },
  { kind: 'exploratory', id: 'profiles', title: 'exploration-nav-profiles', icon: '', group: automation },
  { kind: 'integrated', id: 'keepAwake', group: automation },
  { kind: 'exploratory', id: 'processes', title: 'exploration-nav-processes', icon: '', group: automation },
  { kind: 'exploratory', id: 'monitors', title: 'exploration-nav-monitors', icon: '', group: hardware },
  { kind: 'exploratory', id: 'processor', title: 'exploration-nav-processor', icon: '', group: hardware },
  { kind: 'exploratory', id: 'graphics', title: 'exploration-nav-graphics', icon: '', group: hardware },
  { kind: 'exploratory', id: 'cooling', title: 'exploration-nav-cooling', icon: '', group: hardware },
  { kind: 'exploratory', id: 'lighting', title: 'exploration-nav-lighting', icon: '', group: hardware },
  { kind: 'exploratory', id: 'activity', title: 'exploration-nav-activity', icon: '', group: insight },
  { kind: 'exploratory', id: 'control', title: 'exploration-nav-control', icon: '', group: insight },
  { kind: 'exploratory', id: 'alerts', title: 'exploration-nav-alerts', icon: '', group: insight },
  { kind: 'integrated', id: 'general', title: 'exploration-nav-settings' },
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
