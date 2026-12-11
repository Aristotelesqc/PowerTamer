<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    description?: string;
    icon?: Snippet;
    variant?: 'stacked';
    children?: Snippet<[titleId: string, descriptionId: string | undefined]>;
  }

  let { title, description, icon, variant, children }: Props = $props();
  const id = $props.id();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
</script>

<section class="pt-card" data-variant={variant} aria-labelledby={titleId}>
  <div class="pt-card-heading">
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
    <div class="pt-card-control">
      {@render children(titleId, description ? descriptionId : undefined)}
    </div>
  {/if}
</section>
