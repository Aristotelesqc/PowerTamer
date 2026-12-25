<script lang="ts">
  // RenderRail workbench (#202, #323): the development chrome around the real
  // application render. The inspected page runs in its own document (the iframe), so the
  // chrome's tokens, theme and styles cannot reach it, and the viewport always has an
  // explicit size: showing or hiding the tools never resizes what is being inspected.
  import './tokens.css';
  import './workbench.css';
  import { tick } from 'svelte';
  import { languageName } from '../src/languages';
  import { LAB_COMPONENTS, labFor, stateValues, type Control } from './lab-components';
  import { CATALOGUE, catalogueFor } from './component-catalogue';
  import { catalogOf, LANGUAGES, message, type Language } from './languages';
  import { componentManifest } from '../components.manifest.ts';
  import { CONTRACTS } from '../scripts/geometry/contracts.mjs';
  import { browserScenarios, exploratoryScenarios, scenarioCatalogue } from '../src/scenario-catalogue';
  import { createOverlayController } from '../scripts/geometry/overlay.mjs';
  import { describeInPage, formatInspection, LAYOUT_PROPERTIES, selectorFor } from '../scripts/geometry/inspection.mjs';
  import { buildInspectionContext, contractsFor, reproduceCommand } from '../scripts/geometry/inspection-context.mjs';
  import { createPlaywrightAdapter } from '../scripts/geometry/adapter.mjs';
  import { digest, formatDigest, reportsOf } from '../scripts/geometry/report-digest.mjs';

  let { initialLanguage }: { initialLanguage: Language } = $props();
  const translated = LANGUAGES.filter(({ pseudo }) => !pseudo);
  const pseudo = LANGUAGES.filter(({ pseudo }) => pseudo);
  // The language of the preview, and the workbench's own, as each has its theme.
  let locale = $state(initialLanguage.tag);
  let toolsLocale = $state(catalogOf(initialLanguage));
  const text = (key: `preview-${string}` | `exploration-scenario-${string}`): string => message(toolsLocale, key);

  // Panel sizes are fixed so the "fill" viewport is computed as if both panels were
  // open: opening or closing a panel then leaves the viewport size unchanged.
  const PANEL_START = 240;
  const PANEL_END = 320;
  const STAGE_PADDING = 16;
  const SIZE_LABEL = 32; // the size readout under the viewport, its margin included

  const widths = [320, 480, 600, 960, 1280, 0] as const; // 0: fill the stage
  const heights = [600, 800, 1000, 0] as const; // 0: fill the stage
  const scales = [100, 150, 200] as const;
  const themes = ['system', 'light', 'dark'] as const;
  const contracts = CONTRACTS.map(({ host }) => host);
  const layerList = [
    { id: 'grid', key: 'preview-harness-layer-grid' },
    { id: 'bounds', key: 'preview-harness-layer-bounds' },
    { id: 'measure', key: 'preview-harness-layer-measure' },
  ] as const;

  let width = $state<(typeof widths)[number]>(0);
  let height = $state<(typeof heights)[number]>(0);
  let scale = $state<(typeof scales)[number]>(100);
  let theme = $state<(typeof themes)[number]>('system');
  let toolsTheme = $state<(typeof themes)[number]>('system');
  let startOpen = $state(true);
  let endOpen = $state(true);
  let layers = $state({ grid: false, bounds: false, measure: false });
  const layersOn = $derived(layers.grid || layers.bounds || layers.measure);
  let sections = $state<{ index: number; title: string }[]>([]);
  let report = $state<string>();
  let reportError = $state(false);
  let frame = $state<HTMLIFrameElement>();
  let root = $state<HTMLElement>();
  let stage = $state<HTMLElement>();
  let rootInline = $state(0);
  let stageBlock = $state(0);
  let gutter = $state(0); // the stage's reserved scrollbar gutter, measured, never assumed
  let frameDocument = $state<Document>();
  let mode = $state<'preview' | 'lab' | 'app'>('preview');
  let scenario = $state(Object.keys(browserScenarios)[0]);
  let labComponent = $state(LAB_COMPONENTS[0].id);
  let labValues = $state<Record<string, Record<string, string | number | boolean>>>(
    Object.fromEntries(LAB_COMPONENTS.map(({ id, controls }) => [id, Object.fromEntries(controls.map(({ name, value }) => [name, value]))])),
  );
  const labEntry = $derived(LAB_COMPONENTS.find(({ id }) => id === labComponent));
  const labControls = $derived<readonly Control[]>(labEntry?.controls ?? []);
  // The showcase matrix (#456) is the lab's default view; a modal component has none.
  let labView = $state<'matrix' | 'interactive'>('matrix');
  const labMatrix = $derived(labView === 'matrix' && (labEntry?.states.length ?? 0) > 0);
  const labGuide = $derived(catalogueFor(labComponent));
  // The guide names other components by file name, as its headings and the lab list do.
  const fileOf = (id: string) => CATALOGUE.find((entry) => entry.id === id)?.file ?? id;
  const shipped = (id: string): string | undefined => (componentManifest as Record<string, string>)[id];
  const familyKeys = {
    action: 'preview-harness-family-action', input: 'preview-harness-family-input', container: 'preview-harness-family-container',
    feedback: 'preview-harness-family-feedback', navigation: 'preview-harness-family-navigation', data: 'preview-harness-family-data',
    overlay: 'preview-harness-family-overlay', icon: 'preview-harness-family-icon',
  } as const;
  let inspectOn = $state(false);
  let diagnostic = $state<string>();
  let copied = $state<'diagnostic' | 'context'>();
  let copyFailed = $state(false);
  type Rect = { x: number; y: number; width: number; height: number };
  type Instance = { index: number; count: number; name: string | null };
  type ComponentFacts = { id: string; version: string | null; instance: Instance; enclosing: string[]; bounds: Rect };
  type Description = {
    tag: string; component: ComponentFacts | null; rect: Rect; scroll: { x: number; y: number }; colorScheme: 'light' | 'dark';
    box: Record<string, number[]>; chain: { file: string; line: number }[];
  };
  // The last inspection and the preview settings it was made with: "Copy context"
  // describes what was clicked, not whatever the toolbar shows later.
  let inspected = $state<{
    selector: string; description: Description; view: typeof mode; route: string; scenario: string;
    lab: {
      component: string; view: 'matrix' | 'interactive'; state?: string; scheme?: 'light' | 'dark';
      props: Record<string, string | number | boolean>;
    };
    locale: string; previewTheme: string; textScale: number; viewport: { width: number; height: number };
  }>();
  const inspectedLab = $derived(inspected?.view === 'lab' ? undefined : labFor(inspected?.description.component?.id));

  const fillInline = $derived(Math.max(320, Math.floor(rootInline - PANEL_START - PANEL_END - 2 * STAGE_PADDING - gutter)));
  const fillBlock = $derived(Math.max(240, Math.floor(stageBlock - 2 * STAGE_PADDING - SIZE_LABEL - gutter)));
  const viewportInline = $derived(width === 0 ? fillInline : width);
  const viewportBlock = $derived(height === 0 ? fillBlock : height);
  const previewScheme = $derived(theme === 'system' ? 'light dark' : theme);

  // The root's inline size does not depend on the panels, and the stage's block size
  // depends only on the toolbar, so neither changes when a panel opens or closes.
  $effect(() => {
    if (!root || !stage) return;
    const measure = (): void => {
      if (root) rootInline = root.getBoundingClientRect().width;
      if (stage) {
        stageBlock = stage.getBoundingClientRect().height;
        gutter = stage.offsetWidth - stage.clientWidth;
      }
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    observer.observe(stage);
    return () => observer.disconnect();
  });

  // Paths under Vite's base: "/" on the dev server, the Pages path on the browser preview (#455).
  const base = import.meta.env.BASE_URL;
  const src = $derived(mode === 'lab' ? `${base}harness/lab.html?lang=${locale}`
    : mode === 'app' ? `${base}scripts/fixtures/settings-pages.html?simulated=true&system=${locale}&scenario=${scenario}`
    : `${base}harness/primitives.html?lang=${locale}`);
  const overlay = createOverlayController();

  // The overlay API takes a Playwright-like page; the preview frame stands in for it.
  const page = $derived.by(() => ({
    evaluate: (fn: (arg: unknown) => unknown, arg: unknown) => {
      const win = frame?.contentWindow as unknown as { eval(code: string): unknown } | null | undefined;
      if (!win) return Promise.resolve(null);
      return Promise.resolve(win.eval(`(${fn.toString()})(${JSON.stringify(arg ?? null)})`));
    },
  }));

  const frameTitle = $derived(text(mode === 'app' ? 'preview-harness-frame-app' : mode === 'lab' ? 'preview-harness-frame-lab' : 'preview-harness-preview-label'));

  // One overlay per frame; each layer is one of its settings. With every layer off the
  // overlay is removed, so nothing of it stays in the inspected document.
  function syncOverlay(): void {
    if (!frame?.contentDocument?.body) return;
    if (layersOn) void overlay.install(page, { showGrid: layers.grid, showBounds: layers.bounds, measure: layers.measure });
    else void overlay.remove(page);
  }

  function applyFrameSettings(): void {
    const frameRoot = frame?.contentDocument?.documentElement;
    if (!frameRoot) return;
    frameRoot.style.colorScheme = theme === 'system' ? '' : theme;
    if (scale === 100) frameRoot.style.removeProperty('font-size');
    else frameRoot.style.setProperty('font-size', `${scale}%`);
  }

  // The preview mounts after the frame's load event (it imports lazily), so wait for it.
  function postLab(): void {
    if (mode !== 'lab') return;
    frame?.contentWindow?.postMessage({
      type: 'pt-lab', component: labComponent, props: $state.snapshot(labValues[labComponent]), view: labMatrix ? 'matrix' : 'interactive',
    }, location.origin);
  }

  // The lab frame announces itself once mounted, and again whenever a control changes.
  $effect(() => {
    const listen = (event: MessageEvent) => {
      if (event.source !== frame?.contentWindow || event.data?.type !== 'pt-lab-ready') return;
      applyFrameSettings();
      postLab();
      syncOverlay();
    };
    window.addEventListener('message', listen);
    return () => window.removeEventListener('message', listen);
  });

  $effect(() => {
    void labComponent; void JSON.stringify(labValues[labComponent]); void mode; void labMatrix;
    postLab();
  });

  function onLoad(): void {
    frameDocument = frame?.contentDocument ?? undefined;
    if (mode === 'lab' || mode === 'app') {
      sections = [];
      if (mode === 'app') {
        applyFrameSettings();
        syncOverlay();
      }
      return;
    }
    const started = performance.now();
    const attempt = (): void => {
      const doc = frame?.contentDocument;
      const headings = doc ? [...doc.querySelectorAll('main > section > h2')] : [];
      if (!headings.length) {
        if (performance.now() - started < 5000) requestAnimationFrame(attempt);
        return;
      }
      sections = headings.map((heading, index) => ({ index, title: heading.textContent ?? '' }));
      applyFrameSettings();
      syncOverlay();
    };
    attempt();
  }

  $effect(() => {
    void theme; void scale;
    applyFrameSettings();
  });

  $effect(() => {
    void layers.grid; void layers.bounds; void layers.measure;
    syncOverlay();
  });

  type FrameWindow = Window & { eval(code: string): unknown; __ptInspectTarget?: Element };
  const inFrame = <T,>(fn: (arg: never) => unknown, arg: unknown): T =>
    (frame?.contentWindow as FrameWindow).eval(`(${fn.toString()})(${JSON.stringify(arg ?? null)})`) as T;

  // While inspecting, a click in the preview selects the element instead of using it.
  function inspectClick(event: MouseEvent): void {
    event.preventDefault();
    event.stopPropagation();
    const win = frame?.contentWindow as FrameWindow | null | undefined;
    if (!win) return;
    win.__ptInspectTarget = event.target as Element;
    const selector = win.eval(`(${selectorFor.toString()})(window.__ptInspectTarget)`) as string;
    const description = inFrame<Record<string, unknown> | null>(describeInPage, { selector, index: 0, properties: LAYOUT_PROPERTIES });
    if (!description) return;
    const { chain, tokens: _tokens, ...rest } = description as { chain: { file: string; line: number }[]; tokens: unknown };
    const fromRoot = (entry: { file: string; line: number }) => ({ ...entry, file: `apps/ui/${entry.file}` });
    const viewport = { width: viewportInline, height: viewportBlock };
    // The frame's own address, not the toolbar's: the fixture keeps the open page in it.
    // Relative to the dev server root, so the copied command reproduces it from the
    // browser preview too, whose pages live under the Pages base.
    const route = `/${win.location.pathname.slice(win.location.pathname.startsWith(base) ? base.length : 1)}${win.location.search}`;
    // In the matrix, the inspected cell's state and theme are what was rendered, not the
    // interactive controls or the frame's colour scheme.
    const cell = inFrame<{ state: string; scheme: 'light' | 'dark' } | null>(() => {
      const td = (window as Window & { __ptInspectTarget?: Element }).__ptInspectTarget?.closest<HTMLElement>('td.lab-cell');
      const state = td?.closest<HTMLElement>('tr')?.dataset.labState;
      return td && state ? { state, scheme: td.dataset.labScheme as 'light' | 'dark' } : null;
    }, null);
    const matrixState = cell ? labEntry?.states.find(({ id }) => id === cell.state) : undefined;
    inspected = {
      selector, description: description as unknown as Description, view: mode, route, scenario,
      lab: !labMatrix
        ? { component: labComponent, view: 'interactive', props: $state.snapshot(labValues[labComponent]) }
        : matrixState && labEntry && cell
          ? { component: labComponent, view: 'matrix', state: matrixState.id, scheme: cell.scheme, props: stateValues(labEntry, matrixState) }
          : { component: labComponent, view: 'matrix', props: {} },
      locale, previewTheme: theme, textScale: scale, viewport,
    };
    diagnostic = formatInspection({
      schema: 'ui-inspection/1', selector, index: 0, found: true, ...rest,
      source: chain[0] ? fromRoot(chain[0]) : null, ancestors: chain.slice(1).map(fromRoot), rules: null,
      command: mode === 'lab'
        ? 'none (lab view: the lab renders what the workbench posts to it)'
        : reproduceCommand({
          route, selector, viewport, textScale: scale,
          colorScheme: (description as unknown as Description).colorScheme, scroll: (description as unknown as Description).scroll,
        }),
      note: null,
    });
    copied = undefined;
    copyFailed = false;
  }

  // Escape always leaves inspect mode, whether focus is in the chrome or in the preview.
  function leaveInspect(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !inspectOn) return;
    event.preventDefault();
    inspectOn = false;
  }

  // Keyed on the loaded document, so a scenario, view or language change re-arms it.
  $effect(() => {
    const doc = frameDocument;
    if (!inspectOn || !doc) return;
    doc.addEventListener('click', inspectClick, true);
    doc.addEventListener('keydown', leaveInspect, true);
    doc.documentElement.style.cursor = 'crosshair';
    return () => {
      doc.removeEventListener('click', inspectClick, true);
      doc.removeEventListener('keydown', leaveInspect, true);
      doc.documentElement.style.cursor = '';
    };
  });

  // A refused clipboard write (permission, document not focused) is reported, not lost.
  async function write(kind: 'diagnostic' | 'context', content: () => Promise<string>): Promise<void> {
    copyFailed = false;
    try {
      await navigator.clipboard.writeText(await content());
      copied = kind;
    } catch {
      copied = undefined;
      copyFailed = true;
    }
  }

  function copy(): Promise<void> {
    return write('diagnostic', async () => diagnostic ?? '');
  }

  // The commit comes from the dev server at copy time; without it, revision is null.
  async function revision(): Promise<{ commit: string | null; dirty: boolean | null } | null> {
    // The browser preview is static: its build records the commit it was built from.
    if (__PT_RENDERRAIL_SITE__) return __PT_RENDERRAIL_REVISION__;
    try {
      const response = await fetch('/__renderrail/revision', { cache: 'no-store' });
      return response.ok ? await response.json() : null;
    } catch {
      return null;
    }
  }

  function copyContext(): Promise<void> {
    const snapshot = inspected && $state.snapshot(inspected);
    if (!snapshot) return Promise.resolve();
    return write('context', async () => `${JSON.stringify(buildInspectionContext({
      ...snapshot, contracts: CONTRACTS, revision: await revision(), platform: createPlaywrightAdapter(null).platformName(navigator),
    }), null, 2)}\n`);
  }

  // Shows the inspected component in the lab, in its version when the lab offers it and
  // otherwise in the lab's default, then moves focus to it: the button that was pressed
  // leaves with the application view.
  async function openInLab(): Promise<void> {
    const entry = inspectedLab;
    if (!entry) return;
    const version = inspected?.description.component?.version;
    const control = entry.controls.find(({ name }) => name === 'version');
    if (control?.type === 'enum') {
      labValues[entry.id].version = version && control.options.includes(version) ? version : control.value;
    }
    labComponent = entry.id;
    // The interactive view shows the inspected version; the matrix shows every state.
    labView = 'interactive';
    mode = 'lab';
    await tick();
    document.querySelector<HTMLButtonElement>('.rr-panel-start .rr-list button[aria-current="true"]')?.focus();
  }

  function jump(index: number): void {
    frame?.contentDocument?.querySelectorAll('main > section > h2')[index]
      ?.scrollIntoView({ block: 'start' });
  }

  async function load(event: Event): Promise<void> {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      const json = JSON.parse((await file.text()).replace(/^﻿/, ''));
      reportsOf(json);
      report = formatDigest(digest(json));
      reportError = false;
    } catch {
      report = undefined;
      reportError = true;
    }
  }
</script>

<svelte:window onkeydown={leaveInspect} />

{#snippet check()}
  <svg class="rr-chip-check" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <path d="M3.5 8.5l3 3 6-7" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
{/snippet}

{#snippet crosshair()}
  <svg class="rr-mode-icon" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <circle cx="8" cy="8" r="4.5" fill="none" stroke="currentColor" stroke-width="1.2" />
    <path d="M8 1v3.5M8 11.5V15M1 8h3.5M11.5 8H15" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
  </svg>
{/snippet}

{#snippet panelIcon(side: 'start' | 'end')}
  <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.2" />
    <rect x={side === 'start' ? 3 : 10} y="4" width="3" height="8" rx="0.5" fill="currentColor" />
  </svg>
{/snippet}

<div
  class="rr-workbench"
  data-rr-theme={toolsTheme}
  lang={toolsLocale}
  bind:this={root}
  style:--rr-panel-start={startOpen ? `${PANEL_START}px` : '0px'}
  style:--rr-panel-end={endOpen ? `${PANEL_END}px` : '0px'}
  style:--rr-stage-padding={`${STAGE_PADDING}px`}
>
  <header class="rr-toolbar">
    <div class="rr-toolbar-row">
      <button
        type="button" class="rr-icon-button" data-rr-control="panel-start"
        aria-expanded={startOpen} aria-controls="rr-panel-start" aria-label={text('preview-harness-panel-start')}
        title={text('preview-harness-panel-start')} onclick={() => (startOpen = !startOpen)}
      >{@render panelIcon('start')}</button>
      <h1 class="rr-title">{text('preview-harness-title')}</h1>
      {#if __PT_RENDERRAIL_SITE__}
        <!-- Browser rendering on simulated data: never native evidence (#455, #333). -->
        <span class="rr-badge" data-rr-host="browser-preview" title={text('preview-harness-browser-preview-detail')}>
          {text('preview-harness-browser-preview')}
        </span>
      {/if}

      <div class="rr-segmented" role="group" aria-label={text('preview-harness-modes')}>
        <button type="button" aria-pressed={mode === 'preview'} data-rr-control="mode-preview" onclick={() => (mode = 'preview')}>{@render check()}{text('preview-harness-mode-preview')}</button>
        <button type="button" aria-pressed={mode === 'lab'} data-rr-control="mode-lab" onclick={() => (mode = 'lab')}>{@render check()}{text('preview-harness-mode-lab')}</button>
        <button type="button" aria-pressed={mode === 'app'} data-rr-control="mode-app" onclick={() => (mode = 'app')}>{@render check()}{text('preview-harness-mode-app')}</button>
      </div>

      <div class="rr-toolbar-end">
        <label class="rr-field">{text('preview-harness-tools-language')}
          <select bind:value={toolsLocale} data-rr-control="tools-language">
            {#each translated as { tag } (tag)}<option value={tag} lang={tag}>{languageName(tag)}</option>{/each}
          </select>
        </label>
        <label class="rr-field">{text('preview-harness-tools-theme')}
          <select bind:value={toolsTheme} data-rr-control="tools-theme">
            {#each themes as option (option)}
              <option value={option}>{text(`preview-harness-theme-${option}`)}</option>
            {/each}
          </select>
        </label>
        <button
          type="button" class="rr-icon-button" data-rr-control="panel-end"
          aria-expanded={endOpen} aria-controls="rr-panel-end" aria-label={text('preview-harness-panel-end')}
          title={text('preview-harness-panel-end')} onclick={() => (endOpen = !endOpen)}
        >{@render panelIcon('end')}</button>
      </div>
    </div>

    <div class="rr-toolbar-row">
      <div class="rr-group" role="group" aria-label={text('preview-harness-preview-settings')}>
        <label class="rr-field">{text('preview-harness-language')}
          <select bind:value={locale} data-rr-control="language">
            {#each translated as { tag } (tag)}<option value={tag} lang={tag}>{languageName(tag)}</option>{/each}
            <optgroup label={text('preview-harness-pseudo')}>
              {#each pseudo as { tag } (tag)}<option value={tag}>{text(`preview-harness-pseudo-${tag.toLowerCase()}`)}</option>{/each}
            </optgroup>
          </select>
        </label>
        <label class="rr-field">{text('preview-harness-theme')}
          <select bind:value={theme} data-rr-control="preview-theme">
            {#each themes as option (option)}
              <option value={option}>{text(`preview-harness-theme-${option}`)}</option>
            {/each}
          </select>
        </label>
        <label class="rr-field">{text('preview-harness-width')}
          <select bind:value={width} data-rr-control="width">
            {#each widths as option (option)}
              <option value={option}>{option === 0 ? text('preview-harness-size-fill') : `${option} px`}</option>
            {/each}
          </select>
        </label>
        <label class="rr-field">{text('preview-harness-height')}
          <select bind:value={height} data-rr-control="height">
            {#each heights as option (option)}
              <option value={option}>{option === 0 ? text('preview-harness-size-fill') : `${option} px`}</option>
            {/each}
          </select>
        </label>
        <label class="rr-field">{text('preview-harness-scale')}
          <select bind:value={scale} data-rr-control="scale">
            {#each scales as option (option)}
              <option value={option}>{option} %</option>
            {/each}
          </select>
        </label>
      </div>

      <div class="rr-group" role="group" aria-label={text('preview-harness-layers')}>
        {#each layerList as layer (layer.id)}
          <button
            type="button" class="rr-chip" data-rr-control={`layer-${layer.id}`} aria-pressed={layers[layer.id]}
            onclick={() => (layers[layer.id] = !layers[layer.id])}
          >{@render check()}{text(layer.key)}</button>
        {/each}
      </div>

      <!-- Inspect is a mode that takes over clicks in the preview, not a passive layer. -->
      <div class="rr-group">
        <button
          type="button" class="rr-chip rr-mode-chip" data-rr-control="inspect" aria-pressed={inspectOn}
          onclick={() => (inspectOn = !inspectOn)}
        >{@render crosshair()}{text('preview-harness-inspect')}</button>
      </div>
    </div>
  </header>

  <div class="rr-body">
    <nav
      id="rr-panel-start" class="rr-panel rr-panel-start" hidden={!startOpen}
      aria-label={mode === 'app' ? text('preview-harness-scenarios') : text('preview-harness-sections')}
    >
      <h2>{mode === 'app' ? text('preview-harness-scenarios') : text('preview-harness-sections')}</h2>
      <ul class="rr-list">
        {#if mode === 'app'}
          {#each Object.entries(browserScenarios) as [id, info] (id)}
            <li><button type="button" title={text(info.description)} aria-current={id === scenario} onclick={() => (scenario = id)}>{id}</button></li>
          {/each}
        {:else if mode === 'lab'}
          {#each LAB_COMPONENTS as item (item.id)}
            <li><button type="button" aria-current={item.id === labComponent} onclick={() => { labComponent = item.id; labView = 'matrix'; }}>{item.id}</button></li>
          {/each}
        {:else}
          {#each sections as section (section.index)}
            <li><button type="button" onclick={() => jump(section.index)}>{section.title}</button></li>
          {/each}
        {/if}
      </ul>
      {#if mode === 'app'}
        <h3 id="exploratory-scenarios">{text('preview-harness-scenarios-exploratory-only')}</h3>
        <ul class="rr-list rr-list-static" aria-labelledby="exploratory-scenarios">
          {#each exploratoryScenarios.ids as id (id)}
            <li title={text(scenarioCatalogue[id].description)}>{text(`exploration-scenario-${id}`)}</li>
          {/each}
        </ul>
      {/if}
    </nav>

    <main class="rr-stage" bind:this={stage} aria-label={text('preview-harness-stage')}>
      <div class="rr-viewport" style:--rr-viewport-inline={`${viewportInline}px`} style:--rr-viewport-block={`${viewportBlock}px`}>
        <iframe
          bind:this={frame}
          {src}
          title={frameTitle}
          onload={onLoad}
          style:color-scheme={previewScheme}
        ></iframe>
      </div>
      <p class="rr-size" data-rr-control="viewport-size">
        <span>{viewportInline} × {viewportBlock} px</span>
        {#if inspectOn}<span class="rr-hint">{text('preview-harness-inspect-escape')}</span>
        {:else if layers.measure}<span class="rr-hint">{text('preview-harness-overlay-hint')}</span>{/if}
      </p>
    </main>

    <aside id="rr-panel-end" class="rr-panel rr-panel-end" hidden={!endOpen} aria-label={text('preview-harness-tools')}>
      {#if mode === 'lab'}
        <section>
          <h2>{text('preview-harness-lab-view')}</h2>
          <div class="rr-segmented" role="group" aria-label={text('preview-harness-lab-view')}>
            <button type="button" aria-pressed={labMatrix} data-rr-control="lab-view-matrix"
              disabled={(labEntry?.states.length ?? 0) === 0} onclick={() => (labView = 'matrix')}>{@render check()}{text('preview-harness-view-matrix')}</button>
            <button type="button" aria-pressed={!labMatrix} data-rr-control="lab-view-interactive"
              onclick={() => (labView = 'interactive')}>{@render check()}{text('preview-harness-view-interactive')}</button>
          </div>
          {#if (labEntry?.states.length ?? 0) === 0}<p class="rr-hint">{text('preview-harness-view-matrix-unavailable')}</p>{/if}
        </section>
        {#if !labMatrix}
        <section>
          <h2>{text('preview-harness-lab-controls')}</h2>
          <ul class="rr-controls">
            {#each labControls as control (control.name)}
              <li>
                {#if control.type === 'boolean'}
                  <label class="rr-check"><input type="checkbox" bind:checked={labValues[labComponent][control.name] as boolean} />{control.name}</label>
                {:else if control.type === 'enum'}
                  <label class="rr-field rr-field-stacked">{control.name}
                    <select bind:value={labValues[labComponent][control.name] as string}>
                      {#each control.options as option (option)}<option value={option}>{option}</option>{/each}
                    </select>
                  </label>
                {:else}
                  <label class="rr-field rr-field-stacked">{control.name}
                    <input type="range" min={control.min} max={control.max} bind:value={labValues[labComponent][control.name] as number} />
                  </label>
                {/if}
              </li>
            {/each}
          </ul>
        </section>
        {/if}
        <section data-rr-guide={labComponent}>
          <h2>{text('preview-harness-guide')}</h2>
          {#each labGuide as entry (entry.id)}
            <article class="rr-guide" data-rr-guide-entry={entry.id}>
              <h3>{entry.file} <span class="rr-guide-note">· {text(familyKeys[entry.family])}</span></h3>
              <dl class="rr-facts">
                <dt>{text('preview-harness-guide-purpose')}</dt>
                <dd>{text(`preview-catalogue-${entry.id}-purpose`)}</dd>
                <dt>{text('preview-harness-guide-use')}</dt>
                <dd>{text(`preview-catalogue-${entry.id}-use`)}</dd>
                <dt>{text('preview-harness-guide-access')}</dt>
                <dd>{text(`preview-catalogue-${entry.id}-a11y`)}</dd>
                {#if entry.versions}
                  <dt>{text('preview-harness-guide-versions')}</dt>
                  <dd>{#each entry.versions as version, index (version)}{index ? ', ' : ''}{version}{#if shipped(entry.id) === version}{' '}<span class="rr-guide-note">({text('preview-harness-guide-shipped')})</span>{/if}{/each}</dd>
                {/if}
                {#if entry.parts}
                  <dt>{text('preview-harness-guide-parts')}</dt>
                  <dd>{entry.parts.map(fileOf).join(', ')}</dd>
                {/if}
                {#if entry.related}
                  <dt>{text('preview-harness-guide-related')}</dt>
                  <dd>{entry.related.map(fileOf).join(', ')}</dd>
                {/if}
              </dl>
            </article>
          {/each}
        </section>
      {/if}
      <section>
        <h2>{text('preview-harness-inspector')}</h2>
        {#if diagnostic && inspected}
          {@const component = inspected.description.component}
          {@const rect = inspected.description.rect}
          {@const covering = contractsFor(component?.id ?? null, CONTRACTS)}
          {@const where = inspected.view === 'app' ? inspected.scenario : inspected.view === 'lab' ? inspected.lab.component : null}
          <p class="rr-hint" data-rr-fact="captured">{text('preview-harness-captured')} {text(inspected.view === 'app' ? 'preview-harness-mode-app' : inspected.view === 'lab' ? 'preview-harness-mode-lab' : 'preview-harness-mode-preview')}{where ? ` · ${where}` : ''} · {inspected.locale}</p>
          <dl class="rr-facts" data-rr-inspection>
            <dt>{text('preview-harness-component')}</dt>
            <dd data-rr-fact="component">{component?.id ?? text('preview-harness-component-none')}</dd>
            {#if component}
              <dt>{text('preview-harness-version')}</dt>
              <dd data-rr-fact="version">{component.version ?? text('preview-harness-version-none')}</dd>
              <dt>{text('preview-harness-instance')}</dt>
              <dd data-rr-fact="instance">{component.instance.index} {text('preview-harness-instance-of')} {component.instance.count}{#if component.instance.name}{' '}<span class="rr-fact-note">{component.instance.name}</span>{/if}</dd>
              {#if component.enclosing.length}
                <dt>{text('preview-harness-enclosing')}</dt>
                <dd data-rr-fact="enclosing">{component.enclosing.join(', ')}</dd>
              {/if}
              <dt>{text('preview-harness-component-bounds')}</dt>
              <dd data-rr-fact="component-bounds">{component.bounds.width} × {component.bounds.height} @ {component.bounds.x}, {component.bounds.y}</dd>
            {/if}
            <dt>{text('preview-harness-bounds')}</dt>
            <dd data-rr-fact="bounds">{rect.width} × {rect.height} @ {rect.x}, {rect.y}</dd>
            {#if component}
              <dt>{text('preview-harness-component-contracts')}</dt>
              <dd data-rr-fact="contracts">
                {#if covering.length}
                  <details>
                    <summary>{covering.length}</summary>
                    <ul class="rr-fact-list">{#each covering as name (name)}<li>{name}</li>{/each}</ul>
                  </details>
                {:else}
                  {text('preview-harness-component-contracts-none')}
                {/if}
              </dd>
            {/if}
          </dl>
          <div class="rr-actions">
            <button type="button" class="rr-button rr-button-primary rr-swap" data-rr-control="copy-context"
              data-rr-copied={copied === 'context' || undefined} onclick={copyContext}>
              <span aria-hidden={copied === 'context'}>{text('preview-harness-copy-context')}</span>
              <span aria-hidden={copied !== 'context'}>{text('preview-harness-copied')}</span>
            </button>
            <button type="button" class="rr-button rr-swap" data-rr-control="copy-diagnostic"
              data-rr-copied={copied === 'diagnostic' || undefined} onclick={copy}>
              <span aria-hidden={copied === 'diagnostic'}>{text('preview-harness-copy')}</span>
              <span aria-hidden={copied !== 'diagnostic'}>{text('preview-harness-copied')}</span>
            </button>
            {#if inspectedLab && mode !== 'lab'}
              <button type="button" class="rr-button" data-rr-control="open-in-lab" onclick={openInLab}>{text('preview-harness-open-in-lab')}</button>
            {/if}
          </div>
          {#if copyFailed}<p class="rr-error" role="alert">{text('preview-harness-copy-failed')}</p>{/if}
          <details class="rr-diagnostic">
            <summary>{text('preview-harness-diagnostic')}</summary>
            <pre class="rr-code">{diagnostic}</pre>
          </details>
        {:else}
          <p class="rr-hint">{text('preview-harness-inspect-hint')}</p>
        {/if}
      </section>
      <section>
        <h2>{text('preview-harness-contracts')}</h2>
        <label class="rr-file">{text('preview-harness-contracts-load')}
          <input type="file" accept="application/json,.json" onchange={load} />
        </label>
        {#if reportError}
          <p class="rr-error" role="alert">{text('preview-harness-contracts-invalid')}</p>
        {:else if report}
          <pre class="rr-code">{report}</pre>
        {:else}
          <p class="rr-hint">{text('preview-harness-contracts-empty')}</p>
        {/if}
        <h3>{text('preview-harness-contracts-run')}</h3>
        <ul class="rr-commands">
          {#each [...new Set(contracts)] as name (name)}
            <li><code>apps/ui/scripts/{name}</code></li>
          {/each}
        </ul>
      </section>
    </aside>
  </div>
</div>
