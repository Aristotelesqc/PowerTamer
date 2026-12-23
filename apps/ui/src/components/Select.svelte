<script lang="ts">
  interface Option {
    value: string;
    label: string;
    disabled?: boolean;
    /** Language of the label, when it is not the one of the page. */
    lang?: string;
  }

  interface Props {
    label: string;
    hideLabel?: boolean;
    describedBy?: string;
    value: string;
    options: readonly Option[];
    placeholder?: string;
    /** Labels an option may take in other states; the control reserves their width too. */
    reserveLabels?: readonly string[];
    size?: 'standard' | 'compact';
    disabled?: boolean;
    onRequestChange: (value: string) => void;
  }

  let {
    label, hideLabel = false, describedBy, value, options, placeholder, reserveLabels = [],
    size = 'standard', disabled = false, onRequestChange,
  }: Props = $props();
  const sizing = $derived([...new Set([
    ...(placeholder ? [placeholder] : []), ...options.map((option) => option.label), ...reserveLabels,
  ])]);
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
  <!-- Like a WinUI ComboBox, the control is as wide as its widest option, and as tall as
       its tallest wrapped option, whatever is selected (#200). The hidden sizer stacks
       every label in the select's grid cell. -->
  <div class="pt-select-box" data-size={size}>
    <span class="pt-select-sizer" aria-hidden="true">
      {#each sizing as text (text)}<span>{text}</span>{/each}
    </span>
    <select class="pt-select" {id} {value} {disabled} aria-label={hideLabel ? label : undefined}
      aria-describedby={describedBy} onchange={requestChange}>
      {#if placeholder}<option value="" disabled>{placeholder}</option>{/if}
      {#each options as option (option.value)}
        <option value={option.value} lang={option.lang} disabled={option.disabled}>{option.label}</option>
      {/each}
    </select>
  </div>
</div>
