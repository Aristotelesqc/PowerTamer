<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './Button.svelte';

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
    <svg class="pt-disclosure-chevron" data-ui-slot="chevron" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
      <path d="M1.65 4.15a.5.5 0 0 1 .7 0L6 7.79l3.65-3.64a.5.5 0 0 1 .7.7l-4 4a.5.5 0 0 1-.7 0l-4-4a.5.5 0 0 1 0-.7Z" />
    </svg>
  </span>
</Button>
