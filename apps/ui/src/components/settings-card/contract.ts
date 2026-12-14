import type { Snippet } from 'svelte';

export interface SettingsCardProps {
  title: string;
  description?: string;
  icon?: Snippet;
  variant?: 'stacked';
  children?: Snippet<[titleId: string, descriptionId: string | undefined]>;
}
