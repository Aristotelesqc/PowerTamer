<script lang="ts">
  import CurvePreview from '../CurvePreview.svelte';
  import Button from '../Button.svelte';
  import NumberInput from '../NumberInput.svelte';
  import Select from '../Select.svelte';
  import { sample } from '../curve-preview/interpolate';
  import type { Props } from './contract';
  let { values, xs, smooth, position, demand, label, text, onChange }: Props = $props();
  let selected = $state(0);
  const index = $derived(Math.min(selected, values.length - 1));
  const clamp = (v: number, min: number, max: number) => Math.min(max, Math.max(min, v));
  function edit(i: number, x: number, y: number) {
    selected = i;
    const nextX = clamp(x, (xs[i - 1] ?? -1) + 1, (xs[i + 1] ?? 101) - 1);
    const nextY = clamp(y, values[i - 1] ?? 0, values[i + 1] ?? 100);
    onChange(xs.with(i, nextX), values.with(i, nextY));
  }
  function add(x: number, y: number) {
    if (xs.includes(x)) { selected = xs.indexOf(x); return; }
    if (xs.length >= 32) return;
    const i = xs.filter(v => v < x).length;
    const next = clamp(y, values[i - 1] ?? 0, values[i] ?? 100);
    selected = i;
    onChange(xs.toSpliced(i, 0, x), values.toSpliced(i, 0, next));
  }
  function split() {
    const limits = [-1, ...xs, 101];
    const gaps = limits.slice(1).map((n, i) => n - limits[i]!);
    const largest = Math.max(...gaps);
    const x = limits[gaps.indexOf(largest)]! + Math.floor(largest / 2);
    add(x, Math.round(sample(xs, values, x, smooth)));
  }
</script>

<div class="pt-curve-editor" data-ui-component="curve-editor" data-ui-version="v1">
  <div class="pt-curve-editor-readout">
    <span>{text.y}</span>
    <strong class="u-tabular" data-ui-slot="output">{label}</strong>
  </div>
  <div class="pt-curve-editor-chart">
    <div class="pt-curve-editor-y" aria-hidden="true">
      <small class="pt-curve-editor-y-size">{text.percent(100)}</small>
      {#each [100, 50, 0] as v (v)}<small data-value={v}>{text.percent(v)}</small>{/each}
    </div>
    <CurvePreview {values} {xs} {smooth} {position} {demand} {label} selected={index} onMove={edit} onInsert={add} />
    <div class="pt-curve-editor-axis" aria-hidden="true">
      {#each [0, 25, 50, 75, 100] as v (v)}<small>{text.degrees(v)}</small>{/each}
    </div>
  </div>
  <div class="pt-curve-editor-point" data-ui-slot="point">
    <Select label={text.point} value={String(index)}
      options={xs.map((v, i) => ({ value: String(i), label: text.degrees(v) + ' · ' + text.percent(values[i]!) }))}
      onRequestChange={v => { selected = Number(v); }} />
    {#each [true, false] as horizontal (horizontal)}
      {@const min = horizontal ? (xs[index - 1] ?? -1) + 1 : values[index - 1] ?? 0}
      {@const max = horizontal ? (xs[index + 1] ?? 101) - 1 : values[index + 1] ?? 100}
      <NumberInput label={horizontal ? text.x : text.y} value={horizontal ? xs[index]! : values[index]!}
        {min} {max} disabled={min === max} errorMessage={() => text.error(min, max)}
        rejectionMessage={() => text.error(min, max)}
        onRequestChange={v => edit(index, horizontal ? v : xs[index]!, horizontal ? values[index]! : v)} />
    {/each}
  </div>
  <div class="pt-curve-editor-actions">
    <Button disabled={xs.length >= 32} onclick={split}>{text.add}</Button>
    <Button disabled={xs.length <= 2} onclick={() => {
      const i = index;
      selected = Math.max(0, i - 1);
      onChange(xs.toSpliced(i, 1), values.toSpliced(i, 1));
    }}>{text.remove}</Button>
  </div>
</div>
