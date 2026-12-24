<script module lang="ts">
  // The chosen monitor and its folded details outlive the page while the window is open: leaving
  // Monitors and coming back finds them as they were. A monitor that is gone falls back to the first.
  const remembered = $state<{ chosen?: string; detailsOpen: boolean }>({ detailsOpen: false });
</script>

<script lang="ts">
  import { invoke, isTauri } from '@tauri-apps/api/core';
  import Button from '../components/Button.svelte';
  import DisclosureButton from '../components/DisclosureButton.svelte';
  import DisclosurePanel from '../components/DisclosurePanel.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import MonitorLayout from '../components/MonitorLayout.svelte';
  import RadioGroup from '../components/RadioGroup.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import { formatNumber, formatPlainNumber, t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import { betterResolution, higherRefresh, type Connection, type Hdr } from './monitor-facts';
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
  const tiles = $derived(layout.tiles.map(({ monitor, ...box }) => ({ id: monitor.resource_id, label: label(monitor), ...box })));
  const unplaced = $derived(layout.unplaced.map((item) => ({ id: item.resource_id, label: label(item) })));
  const canIdentify = $derived(isTauri() && !simulated && layout.tiles.length > 0);

  const orientationKeys: Record<Rotation, string> = {
    0: 'monitors-landscape', 90: 'monitors-portrait', 180: 'monitors-landscape-flipped', 270: 'monitors-portrait-flipped',
  };
  const connectionKeys: Record<Connection, string> = {
    vga: 'monitors-connection-vga', dvi: 'monitors-connection-dvi', hdmi: 'monitors-connection-hdmi',
    displayport: 'monitors-connection-displayport', internal: 'monitors-connection-internal',
    miracast: 'monitors-connection-miracast', indirect_wired: 'monitors-connection-indirect-wired',
    virtual: 'monitors-connection-virtual', other: 'monitors-connection-other',
  };
  const hdrKeys: Record<Hdr, string> = {
    on: 'monitors-hdr-on', available: 'monitors-hdr-available', off: 'monitors-hdr-off', unsupported: 'monitors-hdr-unsupported',
  };
  // Known facts only.
  const dimensions = (width: number, height: number) =>
    t('monitors-dimensions', { width: formatPlainNumber(width), height: formatPlainNumber(height) });
  // The number chooses the plural form, and its regional text is what the message shows (ADR 0010).
  const counted = (count: number) => ({ count, number: formatNumber(count) });
  const diagonal = (item: Monitor) => item.physical_size_mm
    ? Math.round(Math.hypot(item.physical_size_mm.width, item.physical_size_mm.height) / 25.4) : 0;
  const summaryOf = (item: Monitor) => {
    const mode = item.desktop_mode;
    return [
      diagonal(item) > 0 ? t('monitors-diagonal', { inches: formatPlainNumber(diagonal(item)) }) : '',
      mode ? dimensions(mode.width, mode.height) : '',
      mode?.refresh_hz ? t('monitors-refresh-value', { rate: formatPlainNumber(mode.refresh_hz) }) : '',
      item.facts?.hdr === 'on' ? t('monitors-hdr') : '',
      mode && mode.rotation !== 0 ? t(orientationKeys[mode.rotation]) : '',
    ].filter(Boolean);
  };
  // What the monitor can do better is worth a word only when it is not already in use.
  const resolutionOf = ({ facts, desktop_mode: mode }: Monitor): string => {
    if (!mode) return '';
    const best = facts ? betterResolution(facts, mode) : undefined;
    const current = dimensions(mode.width, mode.height);
    return best ? t('monitors-resolution-recommended', { current, best: dimensions(best.width, best.height) }) : current;
  };
  const refreshOf = ({ facts, desktop_mode: mode }: Monitor): string => {
    if (!mode?.refresh_hz) return '';
    const best = facts ? higherRefresh(facts, mode) : undefined;
    const rate = formatPlainNumber(mode.refresh_hz);
    return best ? t('monitors-refresh-up-to', { rate, best: formatPlainNumber(best) }) : t('monitors-refresh-value', { rate });
  };
  const manufacturedOf = ({ facts }: Monitor): [string, string] => {
    const date = facts?.manufactured;
    if (!date) return ['', ''];
    const year = formatPlainNumber(date.year);
    return [
      t(date.model_year ? 'monitors-model-year' : 'monitors-manufactured'),
      date.week ? t('monitors-manufactured-week', { year, week: formatPlainNumber(date.week) }) : year,
    ];
  };
  const detailsOf = (item: Monitor): [string, string][] => {
    const mode = item.desktop_mode;
    const size = item.physical_size_mm;
    const facts = item.facts;
    return ([
      [t('monitors-physical-size'), size ? t('monitors-size-mm', {
        width: formatPlainNumber(Math.round(size.width)), height: formatPlainNumber(Math.round(size.height)),
      }) : ''],
      [t('monitors-resolution'), resolutionOf(item)],
      [t('monitors-refresh'), refreshOf(item)],
      [t('monitors-hdr'), facts?.hdr ? t(hdrKeys[facts.hdr]) : ''],
      [t('monitors-color-depth'), facts?.bits_per_color
        ? t('monitors-color-depth-value', counted(facts.bits_per_color)) : ''],
      [t('monitors-peak-brightness'), facts?.peak_nits
        ? t('monitors-peak-brightness-value', counted(facts.peak_nits)) : ''],
      [t('monitors-orientation'), mode ? t(orientationKeys[mode.rotation]) : ''],
      [t('monitors-position'), mode ? t('monitors-position-value', { x: formatPlainNumber(mode.x), y: formatPlainNumber(mode.y) }) : ''],
      [t('monitors-connection'), facts?.connection ? t(connectionKeys[facts.connection]) : ''],
      [t('monitors-adapter'), item.adapter_name ?? ''],
      manufacturedOf(item),
      [t('monitors-model'), item.edid_model_id ?? ''],
      [t('monitors-output'), item.display_name],
    ] as [string, string][]).filter(([, value]) => value !== '');
  };

  // The defaults are inherited, so resetting the section has nothing left to restore.
  const save = (field: 'layout_scale' | 'layout_anchor', value: string, initial: string) =>
    patch(snapshot, field, value === initial ? { op: 'inherit' } : { op: 'override', value });

  async function identify(): Promise<void> {
    if (identifying) return;
    identifying = true;
    try {
      await invoke('identify_monitors', {
        // Monitors under "Position unknown" get a label too; the host matches them by device name.
        monitors: [...layout.tiles.map(({ monitor }) => monitor), ...layout.unplaced]
          .map((monitor) => ({ display_name: monitor.display_name, label: label(monitor) })),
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

{#snippet commands()}
  {#if showViews}
    <DisclosureButton controls="{group}-preferences" expanded={customizing}
      onRequestExpanded={(value) => { customizing = value; }}>{t('monitors-customize')}</DisclosureButton>
  {/if}
  {#if canIdentify}
    <Button aria-disabled={identifying || undefined} onclick={() => void identify()}>{t('monitors-identify')}</Button>
  {/if}
{/snippet}

{#snippet preferences()}
  <DisclosurePanel id="{group}-preferences" expanded={customizing}>
    <RadioGroup title={t('monitors-scale')} options={scaleOptions} value={scale} {busy}
      disabled={scaleLocked} onRequestChange={async (value) => { await save('layout_scale', value, 'physical'); }} />
    {#if showPlacement}
      <div class="placement">
        <Select label={t('monitors-anchor')} value={anchor} options={anchorOptions} disabled={anchorLocked}
          describedBy="{group}-placement" onRequestChange={(value) => save('layout_anchor', value, 'start')} />
        <p class="hint" id="{group}-placement">{t('monitors-anchor-hint')}</p>
      </div>
    {/if}
  </DisclosurePanel>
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
    <MonitorLayout labelledBy="{group}-title" ratio={layout.ratio} {tiles} {unplaced}
      unplacedLabel={t('monitors-unplaced')} selected={selected?.resource_id}
      onSelect={(id) => { remembered.chosen = id; }}
      commands={showViews || canIdentify ? commands : undefined} footer={showViews ? preferences : undefined} />
  </section>
  {#if failure}
    <InfoBar tone="caution" title={t(failure)}
      dismiss={{ label: t('ui-dismiss-notice'), onclick: () => { failure = undefined; } }} />
  {/if}
  {#if selected}
    <header class="monitor-header">
      <h2 class="monitor-title"><bdi>{label(selected)}</bdi></h2>
      {#if summaryOf(selected).length > 0}
        <p class="monitor-summary u-tabular">{#each summaryOf(selected) as fact, i (i)}{i > 0 ? ' · ' : ''}<bdi>{fact}</bdi>{/each}</p>
      {/if}
    </header>
    <SettingsExpander title={t('monitors-details')} expanded={remembered.detailsOpen}
      onRequestExpanded={(value) => { remembered.detailsOpen = value; }}>
      <div class="details">
        <dl class="facts u-tabular">
          {#each detailsOf(selected) as [name, value], i (i)}
            <div class="fact"><dt>{name}</dt><dd><bdi>{value}</bdi></dd></div>
          {/each}
        </dl>
      </div>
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

  .placement {
    display: grid;
    gap: var(--space-1);
  }

  .windows-settings {
    margin-block-start: var(--space-3);
  }

  .monitor-header {
    display: grid;
    margin-block: var(--space-4) var(--space-1);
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

  .details {
    container: monitor-details / inline-size;
  }

  /* Label and value in two columns; one column when the card is narrow or its text is large. */
  .facts {
    display: grid;
    grid-template-columns: fit-content(50%) minmax(0, 1fr);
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

  @container monitor-details (inline-size < 26rem) {
    .facts {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }

    .fact:not(:last-child) dd {
      margin-block-end: var(--space-2);
    }
  }
</style>
