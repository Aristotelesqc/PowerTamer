export interface Props {
  title: string;
  description: string;
  enabled: boolean;
  onEnabled: (value: boolean) => void;
  onLabel: string;
  offLabel: string;
  children: import('svelte').Snippet;
}
