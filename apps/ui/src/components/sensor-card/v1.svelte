<script lang="ts">
  import type { Props } from './contract';
  let { title, reading, description, children }: Props = $props();
  const id = $props.id();
</script>

<section class="pt-sensor-card" aria-labelledby={id} data-ui-component="sensor-card" data-ui-version="v1">
  <div class="pt-sensor-card-heading">
    <strong id={id}>{title}</strong>
    <strong class="pt-sensor-card-reading u-tabular" data-ui-slot="reading">{reading}</strong>
  </div>
  <p class="pt-sensor-card-description">{description}</p>
  {#if children}
    <div class="pt-sensor-card-body">{@render children()}</div>
  {/if}
</section>
