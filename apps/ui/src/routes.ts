import type { Component } from 'svelte';
import type { SectionSnapshot, SettingsPage } from './section-client';

export interface RouteView {
  id: string;
  /** Message id of the page title. */
  title: string;
  /** Segoe Fluent Icons glyph. */
  icon: string;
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
const integrated: Record<SettingsPage, { title: string; icon: string; group?: string }> = {
  status: { title: 'ui-nav-home', icon: '' }, // Info
  tiers: { title: 'tiers-title', icon: '', group: automation }, // PowerButton
  keepAwake: { title: 'keep-awake-title', icon: '\uEC32', group: automation }, // Cafe
  monitors: { title: 'ui-nav-monitors', icon: '\uE7F4', group: hardware }, // TVMonitor
  lighting: { title: 'lighting-title', icon: '\uE82F', group: hardware }, // Lightbulb
  general: { title: 'ui-nav-settings', icon: '' }, // Settings
};

export const integratedRoutes: readonly RouteView[] = (Object.keys(integrated) as SettingsPage[]).map(
  (id) => ({ id, ...integrated[id], kind: 'integrated' as const }),
);

/** One entry of the exploratory navigation tree, in display order. */
export type TreeEntry =
  | { kind: 'integrated'; id: SettingsPage; group?: string; title?: string }
  | { kind: 'exploratory'; id: string; title: string; icon: string; group?: string; parent?: 'general' };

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
