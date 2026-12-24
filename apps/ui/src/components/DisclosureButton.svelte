<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';

  // A subtle button with a chevron that shows or hides a DisclosurePanel placed elsewhere in the page,
  // for optional settings that belong to something already on screen (such as a diagram's commands).
  let { controls, expanded, disabled = false, onRequestExpanded, children }: {
    /** The id of the DisclosurePanel this button shows or hides. */
    controls: string;
    expanded: boolean;
    disabled?: boolean;
    onRequestExpanded: (expanded: boolean) => void;
    children: Snippet;
  } = $props();
</script>

<Button variant="subtle" data-ui-component="disclosure-button" aria-expanded={expanded} aria-controls={controls}
  {disabled} onclick={() => onRequestExpanded(!expanded)}>
  <span class="pt-disclosure-label">
    {@render children()}
    <span class="pt-disclosure-chevron" data-ui-slot="chevron"><Icon name="chevron-down" /></span>
  </span>
</Button>
