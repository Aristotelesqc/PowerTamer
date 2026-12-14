<script lang="ts">
  import type { SettingsCardProps } from './contract';

  let { title, description, icon, variant, children }: SettingsCardProps = $props();
  const id = $props.id();
  const titleId = id + '-title';
  const descriptionId = id + '-description';
</script>

<section class="pt-card-v2" data-ui-component="settings-card" data-ui-version="v2"
  data-variant={variant} aria-labelledby={titleId}>
  <div class="pt-card-v2-header" data-ui-slot="heading">
    {#if icon}<span class="pt-card-v2-icon" aria-hidden="true">{@render icon()}</span>{/if}
    <div class="pt-card-v2-copy">
      <p class="pt-card-v2-title" id={titleId}>{title}</p>
      {#if description}<p class="pt-card-v2-description" id={descriptionId}>{description}</p>{/if}
    </div>
  </div>
  {#if children}
    <div class="pt-card-v2-footer" data-ui-slot="control">
      {@render children(titleId, description ? descriptionId : undefined)}
    </div>
  {/if}
</section>
