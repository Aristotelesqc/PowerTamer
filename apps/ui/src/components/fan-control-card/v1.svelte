<script lang="ts">
  import ToggleSwitch from '../ToggleSwitch.svelte';
  import type { Props } from './contract';
  let { title, description, enabled, onEnabled, onLabel, offLabel, children }: Props = $props();
  const id = $props.id();
</script>

<section class="pt-fan-control-card" aria-labelledby={id} data-ui-component="fan-control-card" data-ui-version="v1">
  <div class="pt-fan-control-card-heading" data-ui-slot="switch">
    <div><strong id={id}>{title}</strong><small id={id + '-value'}>{description}</small></div>
    <ToggleSwitch checked={enabled} labelledBy={id} describedBy={id + '-value'}
      {onLabel} {offLabel} onRequestChange={onEnabled} />
  </div>
  {@render children()}
</section>
