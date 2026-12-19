<script lang="ts">
  import type { Props } from './contract';
  let { label, sample, temperature, demand, points }: Props = $props();
  const x = (v: number) => 10 + 2.8 * Math.max(0, Math.min(100, v));
  const y = (v: number) => 110 - Math.max(0, Math.min(100, v));
  const line = $derived(Array.from({ length: 201 }, (_, i) => `${x(i / 2)},${y(sample(i / 2))}`).join(' '));
</script>

<div class="pt-curve-preview" data-ui-component="curve-preview" data-ui-version="v1">
  <svg viewBox="0 0 300 120" role="img" aria-label={label}>
    <polygon points={`10,110 ${line} 290,110`} />
    <polyline points={line} vector-effect="non-scaling-stroke" />
    {#if temperature !== null && demand !== null}
      <path data-ui-slot="guides" d={`M10 ${y(demand)} H${x(temperature)} V110`} vector-effect="non-scaling-stroke" />
    {/if}
    {#each points ?? [] as point, i (i)}
      <circle cx={x(point.temperature)} cy={y(point.demand)} r="3" />
    {/each}
    {#if temperature !== null && demand !== null}
      <circle data-ui-slot="current" cx={x(temperature)} cy={y(demand)} r="4" />
    {/if}
  </svg>
</div>
