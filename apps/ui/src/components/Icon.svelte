<script module lang="ts">
  import { DIRECTIONAL_ICONS, EXPLORATORY_SYMBOLS, SYMBOLS, type IconName } from '../icons';

  const symbols: Partial<Record<IconName, string>> = __PT_EXPLORATION__ ? { ...SYMBOLS, ...EXPLORATORY_SYMBOLS } : SYMBOLS;
</script>

<script lang="ts">
  // A decorative icon from the shared list, in the color of the text around it. It fills its
  // container, which sets the size. The control that shows it carries the accessible name.
  let { name }: { name: IconName } = $props();
  const symbol = $derived(symbols[name]);
  const mirrored = $derived((__PT_EXPLORATION__ && DIRECTIONAL_ICONS.includes(name)) || undefined);
</script>

{#if symbol}
  <span class="pt-symbol" data-ui-component="icon" data-mirrored={mirrored} aria-hidden="true">
    {#each symbol as layer (layer)}<span>{layer}</span>{/each}
  </span>
{:else if __PT_EXPLORATION__}
  <span class="pt-icon" data-ui-component="icon" data-mirrored={mirrored} style:--icon="var(--icon-{name})" aria-hidden="true"></span>
{/if}
