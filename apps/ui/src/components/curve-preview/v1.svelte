<script lang="ts">
  import type { Props } from './contract';
  let { values, position, demand, label, onMove }: Props = $props();
  const x = (fraction: number) => 8 + 284 * fraction;
  const y = (value: number) => 108 - value;
  const points = $derived(values.map((v, i) => [x(i / (values.length - 1)), y(v)].join(',')).join(' '));
  let drag = -1;

  function move(event: PointerEvent & { currentTarget: SVGSVGElement }): void {
    if (!onMove || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const matrix = event.currentTarget.getScreenCTM();
    if (!matrix) return;
    const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    if (event.type === 'pointerdown') {
      drag = Math.round(Math.min(1, Math.max(0, (point.x - 8) / 284)) * (values.length - 1));
    }
    onMove(drag, Math.round(Math.min(100, Math.max(0, 108 - point.y))));
  }
</script>

<div class="pt-curve-preview" data-ui-component="curve-preview" data-ui-version="v1">
  <svg viewBox="0 0 300 116" role="img" aria-label={label} data-variant={onMove ? 'editable' : undefined}
    onpointerdown={(e) => {
      if (!onMove || !e.isPrimary || e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      move(e);
    }} onpointermove={move}>
    <path d="M8 8H292 M8 58H292 M8 108H292 M8 8V108 M150 8V108 M292 8V108" />
    <polyline points={points} />
    {#each values as value, i (i)}
      <circle cx={x(i / (values.length - 1))} cy={y(value)} r="4" />
    {/each}
    <circle data-ui-slot="current" cx={x(position)} cy={y(demand)} r="6" />
  </svg>
</div>
