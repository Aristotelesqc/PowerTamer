// The names of the shared icons (#537). Each one has its drawing in src/icons/<name>.svg and its
// variable --icon-<name> in one of the two lists of src/styles.

/** In every build: src/styles/icons.css. */
export const ICONS = ['chevron-down', 'checkmark', 'dismiss', 'info', 'success', 'caution', 'critical'] as const;

/** For exploratory pages and the harness, left out of stable builds: src/styles/exploratory-icons.css. */
export const EXPLORATORY_ICONS = [
  'monitor', 'fan', 'curve-graph', 'curve-mix', 'sensor-mix', 'sensor-average', 'help',
] as const;

export type IconName = (typeof ICONS)[number] | (typeof EXPLORATORY_ICONS)[number];

/** The icons that show an inline direction, which a right-to-left page has to mirror (ADR 0043 §4). */
export const DIRECTIONAL_ICONS: readonly IconName[] = ['curve-mix'];
