<script lang="ts">
  import type { HTMLButtonAttributes } from 'svelte/elements';

  type Props = Omit<HTMLButtonAttributes, 'class' | 'style'> & {
    variant?: 'standard' | 'accent' | 'subtle';
    element?: HTMLButtonElement;
  };

  let {
    variant = 'standard',
    type = 'button',
    element = $bindable(),
    children,
    ...attributes
  }: Props = $props();
</script>

<button {...attributes} {type} class="pt-button" data-variant={variant} bind:this={element}>
  {@render children?.()}
</button>
