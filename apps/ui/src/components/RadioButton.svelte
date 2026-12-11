<script lang="ts">
  let { name, value, title, description, checked, disabled = false }: {
    name: string;
    value: string;
    title: string;
    description?: string;
    checked: boolean;
    disabled?: boolean;
  } = $props();
  const id = $props.id();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
</script>

<label class="pt-radio-row">
  <input class="pt-radio" type="radio" {name} {value} {checked} {disabled}
    aria-labelledby={titleId} aria-describedby={description ? descriptionId : undefined} />
  <span class="pt-radio-copy">
    <span id={titleId}>{title}</span>
    {#if description}
      <span class="pt-radio-description" id={descriptionId}>{description}</span>
    {/if}
  </span>
</label>
