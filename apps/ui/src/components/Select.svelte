<script lang="ts">
  interface Option {
    value: string;
    label: string;
    disabled?: boolean;
  }

  interface Props {
    label: string;
    hideLabel?: boolean;
    describedBy?: string;
    value: string;
    options: readonly Option[];
    placeholder?: string;
    disabled?: boolean;
    onRequestChange: (value: string) => void;
  }

  let { label, hideLabel = false, describedBy, value, options, placeholder, disabled = false, onRequestChange }: Props = $props();
  const id = $props.id();

  function requestChange(event: Event & { currentTarget: HTMLSelectElement }): void {
    const select = event.currentTarget;
    const option = select.selectedOptions[0];
    select.value = value;
    if (option && !option.disabled && option.value !== value) onRequestChange(option.value);
  }
</script>

<div class="pt-select-field">
  {#if !hideLabel}<label for={id}>{label}</label>{/if}
  <select class="pt-select" {id} {value} {disabled} aria-label={hideLabel ? label : undefined}
    aria-describedby={describedBy} onchange={requestChange}>
    {#if placeholder}<option value="" disabled>{placeholder}</option>{/if}
    {#each options as option (option.value)}
      <option value={option.value} disabled={option.disabled}>{option.label}</option>
    {/each}
  </select>
</div>
