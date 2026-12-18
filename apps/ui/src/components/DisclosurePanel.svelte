<script lang="ts">
  import type { Snippet } from 'svelte';

  // The content a DisclosureButton shows or hides. It unfolds like SettingsExpander's body, on the
  // card surface, attached below whatever sits above it.
  let { id, expanded, children }: { id: string; expanded: boolean; children: Snippet } = $props();
  let panel = $state<HTMLDivElement>();

  // Folding the panel must not strand keyboard focus inside hidden content: return it to the button.
  $effect.pre(() => {
    if (expanded || !panel?.contains(document.activeElement)) return;
    document.querySelector<HTMLElement>(`[aria-controls="${CSS.escape(id)}"]`)?.focus();
  });
</script>

<div class="pt-disclosure-panel" data-ui-component="disclosure-panel" {id} hidden={!expanded}
  inert={!expanded || undefined} bind:this={panel}>
  <div class="pt-disclosure-content" data-ui-slot="content">
    {@render children()}
  </div>
</div>
