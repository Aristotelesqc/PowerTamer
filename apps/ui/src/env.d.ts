/** True only in mock-capable build channels (local, pr, dev); replaced at build time by vite.config.ts. */
declare const __PT_EXPLORATION__: boolean;

/** Catalogue projection, injected only into the exploratory application module. */
declare const __PT_EXPLORATORY_SCENARIOS__: typeof import('./scenario-catalogue').exploratoryScenarios;
declare module 'pt-selected-settings-card' {
  const SettingsCard: import('svelte').Component<import('./components/settings-card/contract').SettingsCardProps>;
  export default SettingsCard;
}
