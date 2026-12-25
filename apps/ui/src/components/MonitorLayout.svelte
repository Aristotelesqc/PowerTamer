<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Attachment } from 'svelte/attachments';

  type Rotation = 0 | 90 | 180 | 270;

  interface PlacedMonitor {
    id: string;
    label: string;
    /** Percentages of the drawing's box. */
    left: number;
    top: number;
    width: number;
    height: number;
    /** Degrees the monitor is turned clockwise; moves its button dots to the matching edge. */
    rotation: Rotation;
  }

  interface UnplacedMonitor {
    id: string;
    label: string;
  }

  // The monitors drawn in a recessed canvas, as in Windows Settings > Display: a radio group of monitor
  // tiles on a stage of constant height, the caller's commands along the bottom edge and an optional
  // footer (such as a DisclosurePanel) below them, inside the same frame.
  let { labelledBy, ratio, tiles, unplaced = [], unplacedLabel = '', selected, onSelect, commands, footer }: {
    labelledBy: string;
    /** Width divided by height of the drawing. */
    ratio: number;
    tiles: readonly PlacedMonitor[];
    /** Monitors without a known position, listed under the drawing after unplacedLabel. */
    unplaced?: readonly UnplacedMonitor[];
    unplacedLabel?: string;
    selected?: string;
    onSelect: (id: string) => void;
    commands?: Snippet;
    footer?: Snippet;
  } = $props();
  const name = $props.id();

  // A click on a tile picks its monitor without the browser scrolling to the radio, which sits hidden
  // at the tile's top edge: the page stays where the reader left it.
  function pick(event: MouseEvent): void {
    if (!(event.target instanceof Element) || event.target instanceof HTMLInputElement) return;
    const input = event.target.closest('.pt-monitor-layout-tile')?.querySelector('input');
    if (!input) return;
    event.preventDefault();
    onSelect(input.value);
    input.focus({ preventScroll: true });
  }

  // The radios inside give the group its focus and arrow keys, so this listener only changes how a
  // pointer click focuses the chosen radio; it adds no interaction of its own to the container.
  const pickOnClick: Attachment<HTMLElement> = (element) => {
    element.addEventListener('click', pick);
    return () => element.removeEventListener('click', pick);
  };
</script>

{#snippet choice(id: string, label: string, rotation: Rotation = 0)}
  <input class="u-sr-only" type="radio" {name} value={id} checked={selected === id} onchange={() => onSelect(id)} />
  <span class="pt-monitor-layout-screen" data-ui-slot="screen" data-rotation={rotation}>
    <span class="pt-monitor-layout-panel" data-ui-slot="panel"><bdi>{label}</bdi></span>
    <span class="pt-monitor-layout-buttons" aria-hidden="true"><span></span><span></span><span></span></span>
  </span>
{/snippet}

<div class="pt-monitor-layout" data-ui-component="monitor-layout">
  <div class="pt-monitor-layout-area" data-ui-slot="area" role="radiogroup" aria-labelledby={labelledBy}
    {@attach pickOnClick}>
    {#if tiles.length > 0}
      <div class="pt-monitor-layout-stage" data-ui-slot="stage">
        <div class="pt-monitor-layout-diagram" data-ui-slot="diagram" style:--diagram-ratio={ratio}>
          {#each tiles as tile (tile.id)}
            <label class="pt-monitor-layout-tile" data-ui-slot="tile" style:--tile-left={tile.left}
              style:--tile-top={tile.top} style:--tile-width={tile.width} style:--tile-height={tile.height}>
              {@render choice(tile.id, tile.label, tile.rotation)}
            </label>
          {/each}
        </div>
      </div>
    {/if}
    {#if unplaced.length > 0}
      <div class="pt-monitor-layout-unplaced" data-ui-slot="unplaced">
        <span class="pt-monitor-layout-unplaced-label">{unplacedLabel}</span>
        {#each unplaced as item (item.id)}
          <label class="pt-monitor-layout-tile" data-ui-slot="tile">{@render choice(item.id, item.label)}</label>
        {/each}
      </div>
    {/if}
  </div>
  {#if commands}
    <div class="pt-monitor-layout-commands" data-ui-slot="commands">{@render commands()}</div>
  {/if}
  {@render footer?.()}
</div>
