<script lang="ts">
  import type { Props } from './contract';
  import { sample } from './interpolate';
  let { values, position, demand, label, xs, smooth = true, selected, onMove, onInsert }: Props = $props();
  const axis = $derived(xs ?? values.map((_, i) => 100 * i / (values.length - 1)));
  const x = (v: number) => 10 + 2.8 * v;
  const y = (v: number) => 110 - v;
  const points = $derived(Array.from({ length: 201 }, (_, i) =>
    [x(i / 2), y(sample(axis, values, i / 2, smooth))].join(',')).join(' '));
  let drag = -1;

  function move(event: PointerEvent & { currentTarget: SVGSVGElement }): void {
    const svg = event.currentTarget;
    if (!onMove || !event.isPrimary || !svg.hasPointerCapture(event.pointerId)) return;
    const matrix = svg.getScreenCTM();
    if (!matrix) return;
    const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    const temp = Math.max(0, Math.min(100, Math.round((p.x - 10) / 2.8)));
    const duty = Math.max(0, Math.min(100, Math.round(110 - p.y)));
    if (event.type === 'pointerdown') {
      const distances = axis.map((t, i) => Math.hypot(x(t) - p.x, y(values[i]!) - p.y));
      const nearest = Math.min(...distances);
      drag = nearest <= 8 ? distances.indexOf(nearest) : -1;
      if (drag < 0) onInsert?.(temp, duty);
      else onMove(drag, axis[drag]!, values[drag]!);
    } else if (drag >= 0) onMove(drag, temp, duty);
  }
</script>

<div class="pt-curve-preview" data-ui-component="curve-preview" data-ui-version="v1">
  <svg viewBox="0 0 300 120" role="img" aria-label={label} data-variant={onMove ? 'editable' : undefined}
    onpointerdown={(e) => {
      if (!onMove || !e.isPrimary || e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      move(e);
    }} onpointermove={move}>
    {#if onMove}
      <path d="M10 10H290 M10 35H290 M10 60H290 M10 85H290 M10 110H290 M10 10V110 M80 10V110 M150 10V110 M220 10V110 M290 10V110" />
    {/if}
    <polygon points={`10,110 ${points} 290,110`} />
    <polyline points={points} vector-effect="non-scaling-stroke" />
    {#if onMove}
      <path data-ui-slot="guides" d={`M10 ${y(demand)} H${x(position * 100)} V110`} stroke-dasharray="3 3" vector-effect="non-scaling-stroke" />
      {#each values as value, i (i)}
        <circle cx={x(axis[i]!)} cy={y(value)} r={selected === i ? 5 : 3} data-selected={selected === i} />
      {/each}
    {/if}
    <circle data-ui-slot="current" cx={x(position * 100)} cy={y(demand)} r="4" />
  </svg>
</div>
