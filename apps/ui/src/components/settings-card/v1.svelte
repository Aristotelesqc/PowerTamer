<script lang="ts">
  import type { SettingsCardProps } from './contract';

  let { title, description, icon, variant, children }: SettingsCardProps = $props();
  const id = $props.id();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
</script>

<section class="pt-card" data-ui-component="settings-card" data-ui-version="v1" data-variant={variant} aria-labelledby={titleId}>
  <div class="pt-card-heading" data-ui-slot="heading">
    {#if icon}
      <span class="pt-card-icon" aria-hidden="true">{@render icon()}</span>
    {/if}
    <div class="pt-card-copy">
      <p class="pt-card-title" id={titleId}>{title}</p>
      {#if description}
        <p class="pt-card-description" id={descriptionId}>{description}</p>
      {/if}
    </div>
  </div>
  {#if children}
    <div class="pt-card-control" data-ui-slot="control">
      {@render children(titleId, description ? descriptionId : undefined)}
    </div>
  {/if}
</section>
