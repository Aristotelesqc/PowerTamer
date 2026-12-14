<script lang="ts">
  import CurvePreview from '../CurvePreview.svelte';
  import Slider from '../Slider.svelte';
  import type { Props } from './contract';
  let { values, position, demand, label, labels, bounds, format, onChange }: Props = $props();
  const prefix = $props.id();
  let limit = $state('');
  function edit(i: number, value: number) {
    const low = values[i - 1] ?? 0;
    const high = values[i + 1] ?? 100;
    const clamped = Math.min(high, Math.max(low, value));
    limit = clamped === value ? '' : bounds(low, high);
    onChange(values.with(i, clamped));
  }
</script>

<div class="pt-curve-editor" data-ui-component="curve-editor" data-ui-version="v1">
  <CurvePreview {values} {position} {demand} {label} onMove={edit} />
  {#each values as value, i (i)}
    <div class="pt-curve-editor-point" data-ui-slot="point">
      <Slider describedBy={prefix + i} label={labels[i]!} {value} valueText={format(value)}
        min={0} max={100} onRequestChange={(next) => edit(i, next)} />
      <small id={prefix + i}>{bounds(values[i - 1] ?? 0, values[i + 1] ?? 100)}</small>
    </div>
  {/each}
  <span class="u-sr-only" role="status">{limit}</span>
</div>
