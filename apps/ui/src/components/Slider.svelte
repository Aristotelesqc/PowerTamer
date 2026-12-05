<script lang="ts">
  interface Props {
    label: string;
    describedBy?: string;
    value: number;
    valueText: string;
    min: number;
    max: number;
    step?: number;
    pageSteps?: number;
    disabled?: boolean;
    onRequestChange: (value: number) => void;
  }

  let {
    label, describedBy, value, valueText, min, max, step = 1, pageSteps = 10,
    disabled = false, onRequestChange,
  }: Props = $props();
  const id = $props.id();
  const progress = $derived(max === min ? 0 : (value - min) / (max - min));
  let element = $state<HTMLInputElement>();

  $effect(() => element?.style.setProperty('--_slider-progress', String(progress)));

  function propose(slider: HTMLInputElement): void {
    const proposed = slider.valueAsNumber;
    slider.valueAsNumber = value;
    if (proposed !== value) onRequestChange(proposed);
  }

  function page(event: KeyboardEvent & { currentTarget: HTMLInputElement }): void {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
    if (event.key !== 'PageUp' && event.key !== 'PageDown') return;
    event.preventDefault();
    const slider = event.currentTarget;
    slider.stepUp(event.key === 'PageUp' ? pageSteps : -pageSteps);
    propose(slider);
  }
</script>

<div class="pt-slider-field">
  <label for={id}>{label}</label>
  <span class="pt-slider-value" aria-hidden="true">{valueText}</span>
  <input
    class="pt-slider"
    type="range"
    {id}
    {min}
    {max}
    {step}
    {value}
    {disabled}
    aria-describedby={describedBy}
    aria-valuetext={valueText}
    bind:this={element}
    oninput={(event) => propose(event.currentTarget)}
    onkeydown={page}
  />
</div>
