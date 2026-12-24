/** True only in mock-capable build channels (local, pr, dev); replaced at build time by vite.config.ts. */
declare const __PT_EXPLORATION__: boolean;

/** True only in the RenderRail browser preview build (`vite build --mode renderrail`, #455). */
declare const __PT_RENDERRAIL_SITE__: boolean;

/** The commit the RenderRail browser preview was built from; null in every other build. */
declare const __PT_RENDERRAIL_REVISION__: { commit: string | null; dirty: boolean | null } | null;

/** Catalogue projection, injected only into the exploratory application module. */
declare const __PT_EXPLORATORY_SCENARIOS__: typeof import('./scenario-catalogue').exploratoryScenarios;
declare module 'pt-selected-settings-card' {
  const SettingsCard: import('svelte').Component<import('./components/settings-card/contract').SettingsCardProps>;
  export default SettingsCard;
}

declare module 'pt-selected-metric-bar' {
  const Selected: import('svelte').Component<import('./components/metric-bar/contract').Props>;
  export default Selected;
}

declare module 'pt-selected-curve-preview' {
  const Selected: import('svelte').Component<import('./components/curve-preview/contract').Props>;
  export default Selected;
}

declare module 'pt-selected-calibration-dialog' {
  const Selected: import('svelte').Component<import('./components/calibration-dialog/contract').Props>;
  export default Selected;
}
