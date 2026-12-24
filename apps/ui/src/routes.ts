import type { Component } from 'svelte';
import type { IconName } from './icons';
import type { SectionSnapshot, SettingsPage } from './section-client';

export interface RouteView {
  id: string;
  /** Message id of the page title. */
  title: string;
  icon: IconName;
  /** Message id of the navigation heading, if the route sits in a group. */
  group?: string;
  kind: 'integrated' | 'exploratory';
  parent?: 'general';
}

/** Pages backed by core sections and conformance fixtures. Real and conformance windows list only these. */
// Navigation of docs/design/information-architecture.md, limited to integrated spaces. A group
// with no integrated item has no heading.
const automation = 'ui-nav-group-automation';
const hardware = 'ui-nav-group-hardware';
const integrated: Record<SettingsPage, { title: string; icon: IconName; group?: string }> = {
  status: { title: 'ui-nav-home', icon: 'info-outline' },
  tiers: { title: 'tiers-title', icon: 'power', group: automation },
  keepAwake: { title: 'keep-awake-title', icon: 'cup', group: automation },
  monitors: { title: 'ui-nav-monitors', icon: 'monitor', group: hardware },
  lighting: { title: 'lighting-title', icon: 'lightbulb', group: hardware },
  general: { title: 'ui-nav-settings', icon: 'settings' },
};

export const integratedRoutes: readonly RouteView[] = (Object.keys(integrated) as SettingsPage[]).map(
  (id) => ({ id, ...integrated[id], kind: 'integrated' as const }),
);

/** One entry of the exploratory navigation tree, in display order. */
export type TreeEntry =
  | { kind: 'integrated'; id: SettingsPage; group?: string; title?: string }
  | { kind: 'exploratory'; id: string; title: string; icon: IconName; group?: string; parent?: 'general' };

/** Loaded only for the exploratory mock profile, from a module that `stable` builds do not contain. */
export interface ExplorationModule {
  tree: readonly TreeEntry[];
  admit: (epoch: string) => Promise<boolean>;
  Scope: Component<{ epoch: string; children: import('svelte').Snippet }>;
  SettingsNavigation: Component<{ current: string; open: (id: string) => void }>;
  Page: Component<{ route: RouteView; epoch?: string; open: (id: string) => void }>;
  Dashboard: Component<{ epoch: string; keepAwake?: SectionSnapshot; navigate: (id: string) => void }>;
  Observation: Component<{ epoch: string; view?: 'activity' | 'notice'; openActivity?: () => void }>;
  widePages?: readonly string[];
  windowTitle: string;
  applicationTitle: string;
  /** Message ids. */
  label: string;
}

export function resolveRoutes(exploration?: Pick<ExplorationModule, 'tree'>): readonly RouteView[] {
  if (!exploration) return integratedRoutes;
  return exploration.tree.map((entry): RouteView => {
    if (entry.kind === 'exploratory') return entry;
    const base = integrated[entry.id];
    return { id: entry.id, ...base, ...(entry.title ? { title: entry.title } : {}), group: entry.group ?? base.group, kind: 'integrated' };
  });
}

export function isSettingsPage(id: string): id is SettingsPage {
  return Object.hasOwn(integrated, id);
}
