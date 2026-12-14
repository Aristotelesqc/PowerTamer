/** True only in mock-capable build channels (local, pr, dev); replaced at build time by vite.config.ts. */
declare const __PT_EXPLORATION__: boolean;

declare module 'pt-selected-settings-card' {
  const SettingsCard: import('svelte').Component<import('./components/settings-card/contract').SettingsCardProps>;
  export default SettingsCard;
}
