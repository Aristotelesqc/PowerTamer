import type { TreeEntry } from '../../routes';

export const settingsPages = [
  { kind: 'exploratory', id: 'settings-modules', title: 'exploration-settings-modules', icon: '\uE74C', parent: 'general' },
  { kind: 'exploratory', id: 'settings-updates', title: 'exploration-settings-updates', icon: '\uE895', parent: 'general' },
  { kind: 'exploratory', id: 'settings-elevated', title: 'exploration-settings-elevated', icon: '\uEA18', parent: 'general' },
  { kind: 'exploratory', id: 'settings-data', title: 'exploration-settings-data', icon: '\uEDA2', parent: 'general' },
  { kind: 'exploratory', id: 'settings-about', title: 'exploration-settings-about', icon: '\uE946', parent: 'general' },
] as const satisfies readonly TreeEntry[];
