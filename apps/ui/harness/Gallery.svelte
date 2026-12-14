<script lang="ts">
  import './gallery.css';
  import { createBundle, resolve } from '../src/i18n.svelte';
  import enSource from '../../../locales/en/ui-preview.ftl?raw';
  import frSource from '../../../locales/fr/ui-preview.ftl?raw';
  import enExploration from '../../../locales/en/exploration.ftl?raw';
  import frExploration from '../../../locales/fr/exploration.ftl?raw';
  import { LAB_COMPONENTS, type Control } from './lab-components';
  import { CONTRACTS } from '../scripts/geometry/contracts.mjs';
  import { browserScenarios, exploratoryScenarios, scenarioCatalogue } from '../src/scenario-catalogue';
  import { createOverlayController } from '../scripts/geometry/overlay.mjs';
  import { describeInPage, formatInspection, LAYOUT_PROPERTIES, selectorFor } from '../scripts/geometry/inspection.mjs';
  import { digest, formatDigest, reportsOf } from '../scripts/geometry/report-digest.mjs';

  let { initialLocale }: { initialLocale: 'en' | 'fr' } = $props();
  const english = createBundle('en', [enSource, enExploration].join('\n'));
  const french = createBundle('fr', [frSource, frExploration].join('\n'));
  let locale = $state<'en' | 'fr'>(initialLocale);
  function text(key: `preview-${string}` | `exploration-scenario-${string}`): string {
    return (locale === 'fr' ? resolve(french, key) : undefined) ?? resolve(english, key) ?? key;
  }

  const widths = [320, 480, 600, 960, 0] as const;
  const scales = [100, 150, 200] as const;
  const themes = ['system', 'light', 'dark'] as const;
  const contracts = CONTRACTS.map(({ host }) => host);

  let width = $state<(typeof widths)[number]>(960);
  let scale = $state<(typeof scales)[number]>(100);
  let theme = $state<(typeof themes)[number]>('system');
  let overlayOn = $state(false);
  let sections = $state<{ index: number; title: string }[]>([]);
  let report = $state<string>();
  let reportError = $state(false);
  let frame = $state<HTMLIFrameElement>();
  let mode = $state<'preview' | 'lab' | 'app'>('preview');
  let scenario = $state(Object.keys(browserScenarios)[0]);
  let labComponent = $state(LAB_COMPONENTS[0].id);
  let labValues = $state<Record<string, Record<string, string | number | boolean>>>(
    Object.fromEntries(LAB_COMPONENTS.map(({ id, controls }) => [id, Object.fromEntries(controls.map(({ name, value }) => [name, value]))])),
  );
  const labControls = $derived<readonly Control[]>(LAB_COMPONENTS.find(({ id }) => id === labComponent)?.controls ?? []);
  let inspectOn = $state(false);
  let diagnostic = $state<string>();
  let copied = $state(false);

  const src = $derived(mode === 'lab' ? `/harness/lab.html?lang=${locale}`
    : mode === 'app' ? `/scripts/fixtures/settings-pages.html?simulated=true&system=${locale}&scenario=${scenario}`
    : `/?preview=primitives&lang=${locale}`);
  const overlay = createOverlayController();

  // The overlay API takes a Playwright-like page; the preview frame stands in for it.
  const page = $derived.by(() => ({
    evaluate: (fn: (arg: unknown) => unknown, arg: unknown) => {
      const win = frame?.contentWindow as unknown as { eval(code: string): unknown } | null | undefined;
      if (!win) return Promise.resolve(null);
      return Promise.resolve(win.eval(`(${fn.toString()})(${JSON.stringify(arg ?? null)})`));
    },
  }));

  function applyFrameSettings(): void {
    const root = frame?.contentDocument?.documentElement;
    if (!root) return;
    root.style.colorScheme = theme === 'system' ? '' : theme;
    if (scale === 100) root.style.removeProperty('font-size');
    else root.style.setProperty('font-size', `${scale}%`);
  }

  // The preview mounts after the frame's load event (it imports lazily), so wait for it.
  function postLab(): void {
    if (mode !== 'lab') return;
    frame?.contentWindow?.postMessage({ type: 'pt-lab', component: labComponent, props: $state.snapshot(labValues[labComponent]) }, '*');
  }

  // The lab frame announces itself once mounted, and again whenever a control changes.
  $effect(() => {
    const listen = (event: MessageEvent) => {
      if (event.source !== frame?.contentWindow || event.data?.type !== 'pt-lab-ready') return;
      applyFrameSettings();
      postLab();
      if (overlayOn) void overlay.install(page, {});
    };
    window.addEventListener('message', listen);
    return () => window.removeEventListener('message', listen);
  });

  $effect(() => {
    void labComponent; void JSON.stringify(labValues[labComponent]); void mode;
    postLab();
  });

  function onLoad(): void {
    if (mode === 'lab' || mode === 'app') {
      sections = [];
      if (mode === 'app') {
        applyFrameSettings();
        if (overlayOn) void overlay.install(page, {});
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
      if (overlayOn) void overlay.install(page, {});
    };
    attempt();
  }

  $effect(() => {
    void theme; void scale;
    applyFrameSettings();
  });

  $effect(() => {
    if (!frame?.contentDocument?.body) return;
    if (overlayOn) void overlay.install(page, {});
    else void overlay.remove(page);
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
    diagnostic = formatInspection({
      schema: 'ui-inspection/1', selector, index: 0, found: true, ...rest,
      source: chain[0] ? fromRoot(chain[0]) : null, ancestors: chain.slice(1).map(fromRoot), rules: null,
      command: `node apps/ui/scripts/geometry/inspector.mjs "${location.origin}${src}" "${selector}"`,
      note: null,
    });
    copied = false;
  }

  $effect(() => {
    const doc = frame?.contentDocument;
    if (!inspectOn || !doc) return;
    doc.addEventListener('click', inspectClick, true);
    doc.documentElement.style.cursor = 'crosshair';
    return () => {
      doc.removeEventListener('click', inspectClick, true);
      doc.documentElement.style.cursor = '';
    };
  });

  async function copy(): Promise<void> {
    if (!diagnostic) return;
    await navigator.clipboard.writeText(diagnostic);
    copied = true;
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

<div class="gallery" lang={locale}>
  <header>
    <h1>{text('preview-harness-title')}</h1>
    <label>{text('preview-harness-language')}
      <select bind:value={locale}>
        <option value="en">English</option>
        <option value="fr">Français</option>
      </select>
    </label>
    <label>{text('preview-harness-theme')}
      <select bind:value={theme}>
        {#each themes as option (option)}
          <option value={option}>{text(`preview-harness-theme-${option}`)}</option>
        {/each}
      </select>
    </label>
    <label>{text('preview-harness-width')}
      <select bind:value={width}>
        {#each widths as option (option)}
          <option value={option}>{option === 0 ? text('preview-harness-width-fluid') : `${option} px`}</option>
        {/each}
      </select>
    </label>
    <label>{text('preview-harness-scale')}
      <select bind:value={scale}>
        {#each scales as option (option)}
          <option value={option}>{option} %</option>
        {/each}
      </select>
    </label>
    <label class="check"><input type="checkbox" bind:checked={overlayOn} />{text('preview-harness-overlay')}</label>
    <label class="check"><input type="checkbox" bind:checked={inspectOn} />{text('preview-harness-inspect')}</label>
  </header>

  <div class="body">
    <nav aria-label={text('preview-harness-sections')}>
      <div class="modes" role="group" aria-label={text('preview-harness-title')}>
        <button type="button" aria-pressed={mode === 'preview'} onclick={() => (mode = 'preview')}>{text('preview-harness-mode-preview')}</button>
        <button type="button" aria-pressed={mode === 'lab'} onclick={() => (mode = 'lab')}>{text('preview-harness-mode-lab')}</button>
        <button type="button" aria-pressed={mode === 'app'} onclick={() => (mode = 'app')}>{text('preview-harness-mode-app')}</button>
      </div>
      <h2>{mode === 'app' ? text('preview-harness-scenarios') : text('preview-harness-sections')}</h2>
      <ul>
        {#if mode === 'app'}
          {#each Object.entries(browserScenarios) as [id, info] (id)}
            <li><button type="button" title={text(info.description)} aria-current={id === scenario} onclick={() => (scenario = id)}>{id}</button></li>
          {/each}
        {:else if mode === 'lab'}
          {#each LAB_COMPONENTS as item (item.id)}
            <li><button type="button" aria-current={item.id === labComponent} onclick={() => (labComponent = item.id)}>{item.id}</button></li>
          {/each}
        {:else}
          {#each sections as section (section.index)}
            <li><button type="button" onclick={() => jump(section.index)}>{section.title}</button></li>
          {/each}
        {/if}
      </ul>
      {#if mode === 'app'}
        <h3 id="exploratory-scenarios">{text('preview-harness-scenarios-exploratory-only')}</h3>
        <ul aria-labelledby="exploratory-scenarios">
          {#each exploratoryScenarios.ids as id (id)}
            <li title={text(scenarioCatalogue[id].description)}>{text(`exploration-scenario-${id}`)}</li>
          {/each}
        </ul>
      {/if}
      {#if overlayOn}<p class="hint">{text('preview-harness-overlay-hint')}</p>{/if}
    </nav>

    <iframe
      bind:this={frame}
      {src}
      title={text('preview-harness-preview-label')}
      onload={onLoad}
      style:inline-size={width === 0 ? '100%' : `${width}px`}
    ></iframe>

    <aside aria-label={text('preview-harness-contracts')}>
      <h2>{text('preview-harness-contracts')}</h2>
      <label class="file">{text('preview-harness-contracts-load')}
        <input type="file" accept="application/json,.json" onchange={load} />
      </label>
      {#if reportError}
        <p role="alert">{text('preview-harness-contracts-invalid')}</p>
      {:else if report}
        <pre>{report}</pre>
      {:else}
        <p class="hint">{text('preview-harness-contracts-empty')}</p>
      {/if}
      {#if mode === 'lab'}
        <h3>{text('preview-harness-lab-controls')}</h3>
        <ul class="controls">
          {#each labControls as control (control.name)}
            <li>
              {#if control.type === 'boolean'}
                <label><input type="checkbox" bind:checked={labValues[labComponent][control.name] as boolean} />{control.name}</label>
              {:else if control.type === 'enum'}
                <label>{control.name}
                  <select bind:value={labValues[labComponent][control.name] as string}>
                    {#each control.options as option (option)}<option value={option}>{option}</option>{/each}
                  </select>
                </label>
              {:else}
                <label>{control.name}
                  <input type="range" min={control.min} max={control.max} bind:value={labValues[labComponent][control.name] as number} />
                </label>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      <h3>{text('preview-harness-inspector')}</h3>
      {#if diagnostic}
        <pre>{diagnostic}</pre>
        <button type="button" onclick={copy}>{copied ? text('preview-harness-copied') : text('preview-harness-copy')}</button>
      {:else}
        <p class="hint">{text('preview-harness-inspect-hint')}</p>
      {/if}
      <h3>{text('preview-harness-contracts-run')}</h3>
      <ul class="commands">
        {#each [...new Set(contracts)] as name (name)}
          <li><code>apps/ui/scripts/{name}</code></li>
        {/each}
      </ul>
    </aside>
  </div>
</div>
