export interface Props {
  title: string;
  description: string;
  readingDetail?: string;
  preview?: import('svelte').Snippet;
  enabled: boolean;
  onEnabled: (value: boolean) => void;
  onLabel: string;
  offLabel: string;
  children: import('svelte').Snippet;
}
