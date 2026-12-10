<script lang="ts">
  import { tick } from 'svelte';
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
    onRequestChange: (value: string) => void | Promise<void>;
  } = $props();
  const name = $props.id();
  const legendId = `${name}-legend`;
  const descriptionId = `${name}-description`;

  let fieldset = $state<HTMLFieldSetElement>();
  let requesting = $state(false);

  $effect.pre(() => {
    const currentGroup = fieldset;
    const enabledOptions = options.filter((option) => !option.disabled);
    const focused = document.activeElement;
    if (!currentGroup || disabled || !(focused instanceof HTMLInputElement) ||
        focused.name !== name || enabledOptions.some((option) => option.value === focused.value)) return;

    // The focused option is about to disappear or become unavailable.
    void tick().then(() => {
      if (!currentGroup.isConnected || disabled ||
          (document.activeElement !== focused && document.activeElement !== document.body)) return;
      const replacement = currentGroup.querySelector<HTMLInputElement>('input:checked:enabled') ??
        currentGroup.querySelector<HTMLInputElement>('input:enabled');
      replacement?.focus();
    });
  });

  async function requestChange(event: Event & { currentTarget: HTMLFieldSetElement }): Promise<void> {
    const input = event.target;
    if (!(input instanceof HTMLInputElement) || input.type !== 'radio' || input.name !== name) return;

    // Native selection moves focus. Keep the checked state tied to the caller's confirmed value.
    for (const radio of event.currentTarget.querySelectorAll<HTMLInputElement>('input[type="radio"]')) {
      radio.checked = radio.value === value;
    }
    if (disabled || busy || requesting || input.disabled || input.value === value) return;
    requesting = true;
    try {
      await onRequestChange(input.value);
    } finally {
      requesting = false;
    }
  }
</script>

<fieldset class="pt-radio-group" role="radiogroup" bind:this={fieldset} {disabled}
  aria-busy={busy || requesting || undefined}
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
