export interface Props {
  open: boolean;
  title: string;
  cancel: string;
  accept: string;
  children: import('svelte').Snippet;
  onFinish: (accepted: boolean) => void;
}
