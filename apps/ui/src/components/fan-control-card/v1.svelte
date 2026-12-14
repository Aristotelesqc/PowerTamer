<script lang="ts">
  import SettingsCard from '../SettingsCard.svelte';
  import ToggleSwitch from '../ToggleSwitch.svelte';
  import type { Props } from './contract';
  let { title, description, enabled, onEnabled, onLabel, offLabel, children: content }: Props = $props();
</script>

<div class="pt-fan-control-card" data-ui-component="fan-control-card" data-ui-version="v1">
  <SettingsCard {title} {description} variant="stacked">
    {#snippet children(titleId, descriptionId)}
      <div class="pt-fan-control-card-body">
        <div data-ui-slot="switch">
          <ToggleSwitch checked={enabled} labelledBy={titleId} describedBy={descriptionId}
            {onLabel} {offLabel} onRequestChange={onEnabled} />
        </div>
        {@render content()}
      </div>
    {/snippet}
  </SettingsCard>
</div>
