<script lang="ts">
  interface Option {
    value: string;
    label: string;
    disabled?: boolean;
  }

  interface Props {
    label: string;
    describedBy?: string;
    value: string;
    options: readonly Option[];
    placeholder?: string;
    disabled?: boolean;
    onRequestChange: (value: string) => void;
  }

  let { label, describedBy, value, options, placeholder, disabled = false, onRequestChange }: Props = $props();
  const id = $props.id();

  function requestChange(event: Event & { currentTarget: HTMLSelectElement }): void {
    const select = event.currentTarget;
    const option = select.selectedOptions[0];
    select.value = value;
    if (option && !option.disabled && option.value !== value) onRequestChange(option.value);
  }
</script>

<div class="pt-select-field">
  <label for={id}>{label}</label>
  <select class="pt-select" {id} {value} {disabled} aria-describedby={describedBy} onchange={requestChange}>
    {#if placeholder}<option value="" disabled>{placeholder}</option>{/if}
    {#each options as option (option.value)}
      <option value={option.value} disabled={option.disabled}>{option.label}</option>
    {/each}
  </select>
</div>
