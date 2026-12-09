<script lang="ts">
  import RadioButton from './RadioButton.svelte';

  interface Option {
    value: string;
    title: string;
    description?: string;
    disabled?: boolean;
  }

  let { title, description, options, value, disabled = false, busy = false, onRequestChange }: {
    title: string;
    description?: string;
    options: readonly Option[];
    value: string | undefined;
    disabled?: boolean;
    busy?: boolean;
    onRequestChange: (value: string) => void;
  } = $props();
  const name = $props.id();
  const legendId = `${name}-legend`;
  const descriptionId = `${name}-description`;

  function requestChange(event: Event & { currentTarget: HTMLFieldSetElement }): void {
    const input = event.target;
    if (!(input instanceof HTMLInputElement) || input.type !== 'radio' || input.name !== name) return;

    // Native selection moves focus. Keep the checked state tied to the caller's confirmed value.
    for (const radio of event.currentTarget.querySelectorAll<HTMLInputElement>('input[type="radio"]')) {
      radio.checked = radio.value === value;
    }
    if (!disabled && !busy && input.value !== value) onRequestChange(input.value);
  }
</script>

<fieldset class="pt-radio-group" role="radiogroup" {disabled} aria-busy={busy || undefined}
  aria-labelledby={legendId} aria-describedby={description ? descriptionId : undefined}
  onchange={requestChange}>
  <legend class="pt-radio-legend" id={legendId}>{title}</legend>
  {#if description}
    <p class="pt-radio-description" id={descriptionId}>{description}</p>
  {/if}
  {#each options as option (option.value)}
    <RadioButton {name} value={option.value} title={option.title} description={option.description}
      checked={value === option.value} disabled={option.disabled} />
  {/each}
</fieldset>
