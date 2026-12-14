<script lang="ts">
  import ToggleSwitch from '../ToggleSwitch.svelte';
  import type { Props } from './contract';
  let { title, description, readingDetail, preview, enabled, onEnabled, onLabel, offLabel, children }: Props = $props();
  const id = $props.id();
</script>

<section class="pt-fan-control-card" aria-labelledby={id} data-ui-component="fan-control-card" data-ui-version="v1">
  <div class="pt-fan-control-card-heading" data-ui-slot="switch">
    <strong id={id}>{title}</strong>
    <ToggleSwitch checked={enabled} labelledBy={id} describedBy={id + '-value'}
      {onLabel} {offLabel} onRequestChange={onEnabled} />
  </div>
  <div class="pt-fan-control-card-instrument">
    <div class="pt-fan-control-card-reading" data-ui-slot="reading" id={id + '-value'}>
      <strong class="u-tabular">{description}</strong>
      {#if readingDetail}<small>{readingDetail}</small>{/if}
    </div>
    {#if preview}<div class="pt-fan-control-card-preview">{@render preview()}</div>{/if}
  </div>
  {@render children()}
</section>
