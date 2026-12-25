import type { TreeEntry } from '../../routes';

export const settingsPages = [
  { kind: 'exploratory', id: 'settings-modules', title: 'exploration-settings-modules', icon: 'modules', parent: 'general' },
  { kind: 'exploratory', id: 'settings-updates', title: 'exploration-settings-updates', icon: 'sync', parent: 'general' },
  { kind: 'exploratory', id: 'settings-elevated', title: 'exploration-settings-elevated', icon: 'shield', parent: 'general' },
  { kind: 'exploratory', id: 'settings-data', title: 'exploration-settings-data', icon: 'hard-drive', parent: 'general' },
  { kind: 'exploratory', id: 'settings-about', title: 'exploration-settings-about', icon: 'info-outline', parent: 'general' },
] as const satisfies readonly TreeEntry[];
