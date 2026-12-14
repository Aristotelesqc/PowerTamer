<script lang="ts">
  import SettingsCard from '../SettingsCard.svelte';
  import type { Props } from './contract';
  let { title, reading, description, children }: Props = $props();
</script>

<div class="pt-sensor-card" data-ui-component="sensor-card" data-ui-version="v1">
  <SettingsCard {title} {description} variant="stacked">
    <div class="pt-sensor-card-body">
      <strong data-ui-slot="reading">{reading}</strong>
      {@render children?.()}
    </div>
  </SettingsCard>
</div>
