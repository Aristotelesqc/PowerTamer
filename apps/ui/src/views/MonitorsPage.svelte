<script module lang="ts">
  // The chosen monitor and its folded details outlive the page while the window is open: leaving
  // Monitors and coming back finds them as they were. A monitor that is gone falls back to the first.
  const remembered = $state<{ chosen?: string; detailsOpen: boolean }>({ detailsOpen: false });
</script>

<script lang="ts">
  import { invoke, isTauri } from '@tauri-apps/api/core';
  import type { Attachment } from 'svelte/attachments';
  import Button from '../components/Button.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import RadioGroup from '../components/RadioGroup.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import {
    canAdjustPlacement, layOut, monitorLabels, readDiscovery, type LayoutAnchor, type LayoutScale, type Monitor, type Rotation,
  } from './monitors-layout';
  import { readOnlyReason } from './section-presentation';

  let { snapshot, busy, patch }: { snapshot: SectionSnapshot; busy: boolean; patch: PatchSetting } = $props();
  const group = $props.id();
  const discovery = $derived(readDiscovery(snapshot.observed_context));
  const monitors = $derived(discovery.state === 'observed' ? discovery.monitors : []);
  const scaleSetting = $derived(snapshot.desired_settings.values.layout_scale);
  const anchorSetting = $derived(snapshot.desired_settings.values.layout_anchor);
  // Real size and the top edge are the defaults, also when the core has not published the setting.
  const scale = $derived<LayoutScale>(scaleSetting?.value === 'windows' ? 'windows' : 'physical');
  const anchor = $derived<LayoutAnchor>(anchorSetting?.value === 'center' || anchorSetting?.value === 'end'
    ? anchorSetting.value : 'start');
  let customizing = $state(false);
  const scaleLocked = $derived(!scaleSetting ||
    !!readOnlyReason(snapshot, scaleSetting, 'monitors.set_layout_scale'));
  const showPlacement = $derived(scale === 'physical' && canAdjustPlacement(monitors));
  const anchorLocked = $derived(busy || scale === 'windows' || !anchorSetting ||
    !!readOnlyReason(snapshot, anchorSetting, 'monitors.set_layout_anchor'));
  const layout = $derived(layOut(monitors, { scale, anchor }));
  const showViews = $derived(layout.tiles.length > 1 && layout.tiles.some(({ monitor }) => monitor.physical_size_mm));
  const labels = $derived(monitorLabels(monitors, { scale, anchor }));
  const scaleOptions = $derived([
    { value: 'physical', title: t('monitors-scale-physical'), description: t('monitors-size-hint') },
    { value: 'windows', title: t('monitors-scale-windows'), description: t('monitors-pixels-hint') },
  ]);
  const anchorOptions = $derived([
    { value: 'start', label: t('monitors-anchor-start') },
    { value: 'center', label: t('monitors-anchor-center') },
    { value: 'end', label: t('monitors-anchor-end') },
  ]);
  // Simulated monitors do not match this computer's displays, so nothing is drawn on them.
  const simulated = $derived(snapshot.capability.simulated === true || snapshot.observed_context.simulated === true);
  const selected = $derived(monitors.find(({ resource_id }) => resource_id === remembered.chosen) ??
    layout.tiles[0]?.monitor ?? monitors[0]);
  let failure = $state<string>();
  let identifying = $state(false);

  const label = (item: Monitor) => labels.get(item.resource_id) ?? item.display_name;

  const orientationKeys: Record<Rotation, string> = {
    0: 'monitors-landscape', 90: 'monitors-portrait', 180: 'monitors-landscape-flipped', 270: 'monitors-portrait-flipped',
  };
  // Known facts only; numbers go in as text so Fluent applies no grouping.
  const dimensions = (width: number, height: number) =>
    t('monitors-dimensions', { width: String(width), height: String(height) });
  const diagonal = (item: Monitor) => item.physical_size_mm
    ? Math.round(Math.hypot(item.physical_size_mm.width, item.physical_size_mm.height) / 25.4) : 0;
  const summaryOf = (item: Monitor) => {
    const mode = item.desktop_mode;
    return [
      diagonal(item) > 0 ? t('monitors-diagonal', { inches: String(diagonal(item)) }) : '',
      mode ? dimensions(mode.width, mode.height) : '',
      mode?.refresh_hz ? t('monitors-refresh-value', { rate: String(mode.refresh_hz) }) : '',
      mode && mode.rotation !== 0 ? t(orientationKeys[mode.rotation]) : '',
    ].filter(Boolean).join(' · ');
  };
  const detailsOf = (item: Monitor): [string, string][] => {
    const mode = item.desktop_mode;
    const size = item.physical_size_mm;
    return ([
      [t('monitors-physical-size'), size ? t('monitors-size-mm', {
        width: String(Math.round(size.width)), height: String(Math.round(size.height)),
      }) : ''],
      [t('monitors-resolution'), mode ? dimensions(mode.width, mode.height) : ''],
      [t('monitors-refresh'), mode?.refresh_hz ? t('monitors-refresh-value', { rate: String(mode.refresh_hz) }) : ''],
      [t('monitors-orientation'), mode ? t(orientationKeys[mode.rotation]) : ''],
      [t('monitors-position'), mode ? t('monitors-position-value', { x: String(mode.x), y: String(mode.y) }) : ''],
      [t('monitors-adapter'), item.adapter_name ?? ''],
      [t('monitors-model'), item.edid_model_id ?? ''],
      [t('monitors-output'), item.display_name],
    ] as [string, string][]).filter(([, value]) => value !== '');
  };

  // A click on a tile picks its monitor without the browser scrolling to the radio, which sits hidden
  // at the tile's top edge: the page stays where the reader left it, open details included.
  function pick(event: MouseEvent): void {
    if (!(event.target instanceof Element) || event.target instanceof HTMLInputElement) return;
    const input = event.target.closest('.tile')?.querySelector('input');
    if (!input) return;
    event.preventDefault();
    remembered.chosen = input.value;
    input.focus({ preventScroll: true });
  }

  // The radios inside give the group its focus and arrow keys, so this listener only changes how a
  // pointer click focuses the chosen radio; it adds no interaction of its own to the container.
  const pickOnClick: Attachment<HTMLElement> = (element) => {
    element.addEventListener('click', pick);
    return () => element.removeEventListener('click', pick);
  };

  // The defaults are inherited, so resetting the section has nothing left to restore.
  const save = (field: 'layout_scale' | 'layout_anchor', value: string, initial: string) =>
    patch(snapshot, field, value === initial ? { op: 'inherit' } : { op: 'override', value });

  async function identify(): Promise<void> {
    if (identifying) return;
    identifying = true;
    try {
      await invoke('identify_monitors', {
        monitors: layout.tiles.map(({ monitor }) => ({ display_name: monitor.display_name, label: label(monitor) })),
      });
      failure = undefined;
    } catch {
      failure = 'monitors-identify-failed';
    } finally {
      identifying = false;
    }
  }

  async function openDisplaySettings(): Promise<void> {
    try {
      await invoke('open_display_settings');
      failure = undefined;
    } catch {
      failure = 'monitors-windows-settings-failed';
    }
  }
</script>

{#snippet choice(item: Monitor, rotation: Rotation = 0)}
  <input class="u-sr-only" type="radio" name={group} value={item.resource_id}
    checked={selected?.resource_id === item.resource_id} onchange={() => { remembered.chosen = item.resource_id; }} />
  <span class="screen" data-rotation={rotation}>
    <span class="panel">{label(item)}</span>
    <span class="buttons" aria-hidden="true"><span></span><span></span><span></span></span>
  </span>
{/snippet}

{#if discovery.state === 'failed'}
  <InfoBar tone="caution" title={t('monitors-failed')}
    message={t('monitors-failed-message', { code: discovery.code ?? '?' })} />
{:else if discovery.state === 'pending'}
  <SettingsCard title={t('monitors-pending')} />
{:else if monitors.length === 0}
  <SettingsCard title={t('monitors-none')} />
{:else}
  <section class="layout" aria-labelledby="{group}-title">
    <h2 id="{group}-title" class="u-sr-only">{t('monitors-layout')}</h2>
    <p class="hint">{t('monitors-layout-description')}</p>
    <!-- One canvas: the drawing on a stage of constant height, its commands along the bottom edge as
         in Windows Settings > Display, and the diagram preferences unfolding below without moving it. -->
    <div class="canvas">
      <div class="layout-groups" role="radiogroup" aria-labelledby="{group}-title" {@attach pickOnClick}>
        {#if layout.tiles.length > 0}
          <div class="stage">
            <div class="diagram" style:--diagram-ratio={layout.ratio}>
              {#each layout.tiles as tile (tile.monitor.resource_id)}
                <label class="tile" style:--tile-left={tile.left} style:--tile-top={tile.top}
                  style:--tile-width={tile.width} style:--tile-height={tile.height}>
                  {@render choice(tile.monitor, tile.rotation)}
                </label>
              {/each}
            </div>
          </div>
        {/if}
        {#if layout.unplaced.length > 0}
          <div class="unplaced">
            <span class="hint">{t('monitors-unplaced')}</span>
            {#each layout.unplaced as item (item.resource_id)}
              <label class="tile">{@render choice(item)}</label>
            {/each}
          </div>
        {/if}
      </div>
      {#if showViews || (isTauri() && !simulated && layout.tiles.length > 0)}
        <div class="commands">
          {#if showViews}
            <div class="customize-command">
              <Button variant="subtle" aria-expanded={customizing} aria-controls="{group}-preferences"
                onclick={() => { customizing = !customizing; }}>
                <span class="customize">
                  {t('monitors-customize')}
                  <svg class:open={customizing} viewBox="0 0 12 12" aria-hidden="true" focusable="false">
                    <path d="M1.65 4.15a.5.5 0 0 1 .7 0L6 7.79l3.65-3.64a.5.5 0 0 1 .7.7l-4 4a.5.5 0 0 1-.7 0l-4-4a.5.5 0 0 1 0-.7Z" />
                  </svg>
                </span>
              </Button>
            </div>
          {/if}
          {#if isTauri() && !simulated && layout.tiles.length > 0}
            <Button aria-disabled={identifying || undefined} onclick={() => void identify()}>{t('monitors-identify')}</Button>
          {/if}
        </div>
      {/if}
      {#if showViews}
        <div class="preferences" id="{group}-preferences" hidden={!customizing}>
          <RadioGroup title={t('monitors-scale')} options={scaleOptions} value={scale} {busy}
            disabled={scaleLocked} onRequestChange={async (value) => { await save('layout_scale', value, 'physical'); }} />
          {#if showPlacement}
            <div class="placement">
              <Select label={t('monitors-anchor')} value={anchor} options={anchorOptions} disabled={anchorLocked}
                describedBy="{group}-placement" onRequestChange={(value) => save('layout_anchor', value, 'start')} />
              <p class="hint" id="{group}-placement">{t('monitors-anchor-hint')}</p>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </section>
  {#if failure}
    <InfoBar tone="caution" title={t(failure)}
      dismiss={{ label: t('ui-dismiss-notice'), onclick: () => { failure = undefined; } }} />
  {/if}
  {#if selected}
    <header class="monitor-header">
      <h2 class="monitor-title">{label(selected)}</h2>
      {#if summaryOf(selected)}<p class="monitor-summary u-tabular">{summaryOf(selected)}</p>{/if}
    </header>
    <SettingsExpander title={t('monitors-details')} expanded={remembered.detailsOpen}
      onRequestExpanded={(value) => { remembered.detailsOpen = value; }}>
      <dl class="facts u-tabular">
        {#each detailsOf(selected) as [name, value] (name)}
          <div class="fact"><dt>{name}</dt><dd>{value}</dd></div>
        {/each}
      </dl>
    </SettingsExpander>
  {/if}
  {#if isTauri() && !simulated}
    <div class="windows-settings">
      <Button variant="subtle" onclick={() => void openDisplaySettings()}>
        <span>{t('monitors-windows-settings')} <span aria-hidden="true">↗</span></span>
      </Button>
    </div>
  {/if}
{/if}
{#if discovery.state === 'observed' && discovery.ambiguous.length > 0}
  <InfoBar title={t('monitors-ambiguous', {
    outputs: discovery.ambiguous.map(({ display_name }) => display_name.replace(/^\\\\\.\\/, '')).join(', '),
  })}
    message={t('monitors-ambiguous-message')} />
{/if}

<style>
  .layout {
    display: grid;
    gap: var(--space-2);
  }

  .hint {
    margin: 0;
    color: var(--text-secondary);
  }

  /* A single framed area, recessed like the Windows display arrangement. */
  .canvas {
    display: grid;
    container-type: inline-size;
    overflow: clip;
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-overlay);
    background-color: var(--monitor-layout-area);
  }

  /* The monitors float in the middle of the canvas with room on every side. */
  .layout-groups {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-10) var(--space-4) var(--space-6);
  }

  /* Constant height in both drawings: switching only redraws inside it, nothing below moves. */
  .stage {
    display: grid;
    place-items: center;
    block-size: var(--monitors-diagram-block-size);
  }

  .tile {
    /* Anchors the visually hidden radio inside its tile. */
    position: relative;
    display: grid;
    box-sizing: border-box;
    padding: var(--space-1);
    container-type: inline-size;
  }

  /* The page sets the ratio and each tile's box, in percent of the virtual desktop. */
  .diagram {
    --diagram-ratio: 1;

    position: relative;
    inline-size: min(100%, calc(var(--monitors-diagram-block-size) * var(--diagram-ratio)));
    aspect-ratio: var(--diagram-ratio);
  }

  .diagram .tile {
    --tile-left: 0;
    --tile-top: 0;
    --tile-width: 100;
    --tile-height: 100;

    position: absolute;
    inset-inline-start: calc(var(--tile-left) * 1%);
    inset-block-start: calc(var(--tile-top) * 1%);
    inline-size: calc(var(--tile-width) * 1%);
    block-size: calc(var(--tile-height) * 1%);
  }

  .unplaced {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .unplaced .tile {
    min-inline-size: var(--settings-card-content-min-inline-size);
    min-block-size: var(--settings-card-min-block-size);
  }

  /* The bezel: a dark frame with a subtle stroke around the screen. */
  .screen {
    position: relative;
    display: grid;
    min-inline-size: 0;
    padding: var(--monitors-bezel-size);
    border: var(--stroke-width) solid var(--monitor-stroke);
    border-radius: var(--radius-control);
    background-color: var(--monitor-bezel);
    cursor: default;
  }

  .panel {
    display: grid;
    place-items: center;
    min-inline-size: 0;
    padding: var(--space-1);
    overflow: hidden;
    border-radius: calc(var(--radius-control) / 2);
    background-color: var(--monitor-screen);
    color: var(--text-primary);
    font-weight: var(--weight-semibold);
    text-align: center;
    overflow-wrap: anywhere;
  }

  /* A narrow panel, such as a 1440p portrait monitor drawn in pixels beside a 4K one, keeps its whole
     model name on one line with caption text before a name is ever split. */
  @container (inline-size < 6rem) {
    .panel {
      padding: 0;
      font-size: var(--text-size-caption);
      line-height: var(--leading-caption);
    }
  }

  /* Two or three button dots sit on the bezel at the panel's native bottom-right corner. Turning the
     monitor clockwise carries them to the left edge (90), the top edge (180) and the right edge (270).
     Physical sides, because a monitor does not mirror in right-to-left languages. */
  .buttons {
    --button-gap: var(--monitors-button-size);
    --button-inset: calc((var(--monitors-bezel-size) - var(--monitors-button-size)) / 2);
    --button-corner: calc(var(--monitors-bezel-size) + var(--space-1));

    position: absolute;
    display: flex;
    flex-direction: row;
    gap: var(--button-gap);
    inset: auto var(--button-corner) var(--button-inset) auto;
    pointer-events: none;
  }

  .buttons span {
    inline-size: var(--monitors-button-size);
    block-size: var(--monitors-button-size);
    border-radius: var(--radius-full);
    background-color: var(--monitor-button);
  }

  .screen[data-rotation="90"] .buttons {
    flex-direction: column;
    inset: auto auto var(--button-corner) var(--button-inset);
  }

  .screen[data-rotation="180"] .buttons {
    inset: var(--button-inset) auto auto var(--button-corner);
  }

  .screen[data-rotation="270"] .buttons {
    flex-direction: column;
    inset: var(--button-corner) var(--button-inset) auto auto;
  }

  .tile:hover .panel {
    background-color: var(--monitor-screen-hover);
  }

  .tile:has(input:checked) .panel {
    background-color: var(--accent-fill-default);
    color: var(--text-on-accent-primary);
  }

  .tile:has(input:focus-visible) .screen {
    outline: var(--focus-width) solid var(--focus-outer);
    outline-offset: var(--focus-offset);
  }

  .commands,
  .customize {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  /* Along the canvas's bottom edge: the drawing's own preferences first, Identify at the end. */
  .commands {
    flex-wrap: wrap;
    justify-content: flex-end;
    padding: 0 var(--space-4) var(--space-4);
  }

  .customize-command {
    margin-inline-end: auto;
  }

  .customize svg {
    flex: none;
    inline-size: var(--space-3);
    fill: var(--icon-fill);
  }

  .customize .open {
    rotate: 180deg;
  }

  /* Unfolds under the canvas's commands, on the card surface, so the drawing stays in view above. */
  .preferences:not([hidden]) {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-4);
    border-block-start: var(--stroke-width) solid var(--stroke-card);
    background-color: var(--surface-card);
  }

  @media (prefers-reduced-motion: no-preference) {
    .diagram,
    .diagram .tile {
      transition-duration: var(--motion-duration-slow);
      transition-timing-function: var(--motion-ease-decelerate);
    }

    .diagram {
      transition-property: inline-size, aspect-ratio;
    }

    .diagram .tile {
      transition-property: inset-inline-start, inset-block-start, inline-size, block-size;
    }
  }

  .placement {
    display: grid;
    gap: var(--space-1);
  }

  .windows-settings {
    margin-block-start: var(--space-3);
  }

  .monitor-header {
    display: grid;
    margin-block-start: var(--space-4);
  }

  .monitor-title {
    margin: 0;
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }

  .monitor-summary {
    margin: 0;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }

  /* Label and value in two columns; one column when the page is narrow or zoomed. */
  .facts {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-2) var(--space-4);
    margin: 0;
  }

  .fact {
    display: contents;
  }

  .facts dt {
    color: var(--text-secondary);
  }

  .facts dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  @media (width <= 30em) {
    .facts {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }

    .fact dd {
      margin-block-end: var(--space-2);
    }
  }

  @media (forced-colors: active) {
    .panel {
      border: var(--stroke-width) solid ButtonText;
    }

    .tile:has(input:checked) .panel {
      forced-color-adjust: none;
      border-color: Highlight;
      background-color: Highlight;
      color: HighlightText;
    }

    .buttons span {
      forced-color-adjust: none;
      background-color: ButtonText;
    }
  }
</style>
