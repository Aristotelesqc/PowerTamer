<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { flip } from 'svelte/animate';
  import { prefersReducedMotion } from 'svelte/motion';
  import Button from '../../../components/Button.svelte';
  import Dialog from '../../../components/Dialog.svelte';
  import Icon from '../../../components/Icon.svelte';
  import InfoBar from '../../../components/InfoBar.svelte';
  import Select from '../../../components/Select.svelte';
  import { admitted, explorationSession } from '../../../exploration/admission';
  import { observeModulePreference, type ModulePreference } from '../../../exploration/module-preferences';
  import { defaultScenario, isScenarioId, scenarioKey, scenarios, type ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import type { SectionSnapshot } from '../../../section-client';
  import { keepAwakeActiveKey } from '../../section-presentation';
  import { allowedSize, catalogue, isWidgetId, widgetIds, widgetModules, type WidgetId } from './catalogue';
  import { defaultLayout, moveWidget, packWidgets, savedLayout, type WidgetPlacement } from './layout';
  import WidgetContent from './WidgetContent.svelte';

  let { epoch, keepAwake, navigate }: {
    epoch: string; keepAwake?: SectionSnapshot; navigate: (id: string) => void;
  } = $props();

  interface Drag {
    id: WidgetId;
    pointer: number;
    capture: HTMLButtonElement;
    startX: number;
    startY: number;
    scrollY: number;
    height: number;
    minX: number;
    maxX: number;
  }

  let scenarioId = $state<ScenarioId>();
  let preferences = $state.raw<Record<string, ModulePreference>>({});
  let committed = $state.raw<WidgetPlacement[]>(defaultLayout());
  let draft = $state.raw<WidgetPlacement[]>();
  let picker = $state(false);
  let saving = $state(false);
  let failure = $state(false);
  let announced = $state('');
  let drag: Drag | undefined;
  let handle = $state<WidgetId>();
  let dragX = $state(0);
  let dragY = $state(0);
  let pointerX = 0;
  let pointerY = 0;
  let scrollFrame = 0;
  let lastFrame = 0;
  let target = $state<WidgetId>();
  let startButton = $state<HTMLButtonElement>();
  let catalogueButton = $state<HTMLButtonElement>();
  let duration = $state(0);
  let persist: ((items: WidgetPlacement[]) => Promise<void>) | undefined;

  const active = $derived(draft ?? committed);
  const missing = $derived(widgetIds.filter((id) => !active.some((entry) => entry.id === id)));
  const medium = $derived(packWidgets(active, 2));
  const wide = $derived(packWidgets(active, 3));
  const expanded = $derived(packWidgets(active, 4));
  const scenario = $derived(scenarioId ? scenarios[scenarioId] : undefined);
  const keepAwakeText = $derived(t(keepAwakeActiveKey(keepAwake?.observed_context.active)));
  const titleId = $props.id();

  onMount(() => {
    const startEpoch = epoch;
    const session = explorationSession(startEpoch);
    const layoutKey = 'dashboard.layout';
    let open = true;
    const motion = getComputedStyle(document.documentElement).getPropertyValue('--motion-duration-normal').trim();
    duration = Number.parseFloat(motion) || 0;

    async function load() {
      if (!await admitted(startEpoch)) throw new Error('EXPLORATION_NOT_ADMITTED');
      const [selected, stored] = await Promise.all([session.read(scenarioKey), session.read(layoutKey)]);
      if (!open) return;
      committed = savedLayout(stored);
      scenarioId = isScenarioId(selected) ? selected : defaultScenario;
    }

    persist = async (items) => {
      await session.write(layoutKey, JSON.stringify(items));
      if (open) committed = items;
    };
    const stop = widgetModules.map((id) => observeModulePreference(session, id, 'on',
      (value) => { preferences = { ...preferences, [id]: value }; }));
    void load().catch(() => { if (open) failure = true; });
    return () => { open = false; persist = undefined; stopDrag(); stop.forEach((unobserve) => unobserve()); session.close(); };
  });

  function name(id: WidgetId): string {
    return t('dashboard-' + id);
  }

  async function modify(): Promise<void> {
    draft = [...committed];
    announced = '';
    await tick();
    catalogueButton?.focus();
  }

  async function done(save: boolean): Promise<void> {
    if (!draft || saving) return;
    if (save) {
      if (!persist) return;
      saving = true;
      failure = false;
      try {
        await persist([...draft]);
      } catch {
        failure = true;
        return;
      } finally {
        saving = false;
      }
    }
    draft = undefined;
    stopDrag();
    await tick();
    startButton?.focus();
  }

  function resize(id: WidgetId, value: string): void {
    if (!draft || saving || !allowedSize(id, value)) return;
    draft = draft.map((entry) => entry.id === id ? { id, size: value } : entry);
  }

  function reorder(id: WidgetId, to: number): void {
    if (!draft || saving || to < 0 || to >= draft.length || draft[to]?.id === id) return;
    draft = moveWidget(draft, id, to);
    announced = t('dashboard-moved', { widget: name(id), position: to + 1 });
  }

  async function moveWithButton(event: MouseEvent, id: WidgetId, to: number): Promise<void> {
    const button = event.currentTarget as HTMLButtonElement;
    reorder(id, to);
    await tick();
    if (button !== document.activeElement && button.isConnected) button.focus();
  }

  function grab(event: PointerEvent, id: WidgetId): void {
    if (!draft || saving || drag || !event.isPrimary || event.button !== 0) return;
    const capture = event.currentTarget as HTMLButtonElement;
    const tile = capture.closest('.widget-slot');
    const grid = tile?.closest('.grid');
    if (!tile || !grid) return;
    capture.setPointerCapture(event.pointerId);
    const box = tile.getBoundingClientRect();
    const bounds = grid.getBoundingClientRect();
    drag = {
      id, pointer: event.pointerId, capture,
      startX: event.clientX, startY: event.clientY,
      scrollY: window.scrollY, height: box.height,
      minX: bounds.left - box.left, maxX: bounds.right - box.right,
    };
  }

  function moveDrag(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointer) return;
    const distance = Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY);
    if (!handle && distance < 4) return;
    pointerX = event.clientX;
    pointerY = event.clientY;
    if (!handle) {
      handle = drag.id;
      lastFrame = performance.now();
      scrollFrame = requestAnimationFrame(scrollDrag);
    }
    updateDrop();
  }

  function updateDrop(): void {
    if (!drag) return;
    dragX = Math.max(drag.minX, Math.min(pointerX - drag.startX, drag.maxX));
    dragY = pointerY - drag.startY + window.scrollY - drag.scrollY;
    const y = Math.max(0, Math.min(pointerY, document.documentElement.clientHeight - 1));
    const slot = document.elementFromPoint(pointerX, y)?.closest<HTMLElement>('.widget-slot');
    const id = slot?.dataset.widget;
    target = isWidgetId(id) && id !== drag.id ? id : undefined;
  }

  function scrollDrag(now: number): void {
    if (!drag) return;
    const height = document.documentElement.clientHeight;
    const edge = Math.min(drag.height, height / 3);
    const speed = (Math.min(0, pointerY - edge) + Math.max(0, pointerY - (height - edge))) / edge;
    if (speed) {
      const before = window.scrollY;
      window.scrollBy({ top: Math.min(2, Math.max(-2, speed)) * (now - lastFrame), behavior: 'instant' });
      if (before !== window.scrollY) updateDrop();
    }
    lastFrame = now;
    scrollFrame = requestAnimationFrame(scrollDrag);
  }

  function drop(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointer) return;
    if (handle && target && draft) reorder(handle, draft.findIndex((entry) => entry.id === target));
    stopDrag();
  }

  function cancelPointer(event: PointerEvent): void {
    if (event.pointerId === drag?.pointer) stopDrag();
  }

  function stopDrag(): void {
    const current = drag;
    drag = undefined;
    handle = undefined;
    target = undefined;
    cancelAnimationFrame(scrollFrame);
    if (current?.capture.hasPointerCapture(current.pointer)) {
      current.capture.releasePointerCapture(current.pointer);
    }
  }

  async function closePicker(): Promise<void> {
    picker = false;
    await tick();
    catalogueButton?.focus();
  }

  function add(id: WidgetId): void {
    if (!draft || !missing.includes(id)) return;
    draft = [...draft, { id, size: catalogue[id].defaultSize }];
    announced = t('dashboard-added', { widget: name(id) });
    void closePicker();
  }

  async function remove(id: WidgetId): Promise<void> {
    if (!draft || saving) return;
    draft = draft.filter((entry) => entry.id !== id);
    announced = t('dashboard-removed', { widget: name(id) });
    await tick();
    catalogueButton?.focus();
  }
</script>

<svelte:window onkeydown={(event) => { if (event.key === 'Escape' && drag) stopDrag(); }} />

{#if scenario}
  <section class="dashboard" aria-labelledby={titleId}>
    <header class="toolbar">
      <div><h2 id={titleId}>{t('dashboard-title')}</h2><p>{t('dashboard-illustrative')}</p></div>
      {#if draft}
        <div class="actions">
          <Button bind:element={catalogueButton} aria-disabled={saving || missing.length === 0 || undefined}
            onclick={() => { if (!saving && missing.length) picker = true; }}>{t('dashboard-catalogue')}</Button>
          <Button aria-disabled={saving || undefined} onclick={() => { if (!saving) draft = defaultLayout(); }}>
            {t('dashboard-reset')}
          </Button>
          <Button aria-disabled={saving || undefined} onclick={() => done(false)}>{t('dashboard-cancel')}</Button>
          <Button variant="accent" aria-disabled={saving || undefined} onclick={() => done(true)}>{t('dashboard-save')}</Button>
        </div>
      {:else}
        <Button bind:element={startButton} onclick={modify}>{t('dashboard-customize')}</Button>
      {/if}
    </header>

    <InfoBar open={failure} tone="caution" title={t('dashboard-layout-error')} />
    <p class="u-sr-only" role="status">{announced}</p>
    {#if active.length === 0}
      <p>{t('dashboard-empty')}</p>
    {/if}
    <ul class="grid" role="list">
      {#each active as item, index (item.id)}
        {const destination = $derived(catalogue[item.id].route)}
        <li class="widget-slot" data-widget={item.id}
          data-dragging={handle === item.id} data-target={target === item.id && handle !== item.id}
          style:--span-medium={medium[index]} style:--span-wide={wide[index]} style:--span-expanded={expanded[index]}
          style:--drag-x={handle === item.id ? dragX + 'px' : undefined}
          style:--drag-y={handle === item.id ? dragY + 'px' : undefined}
          animate:flip={{ duration: prefersReducedMotion.current ? 0 : duration }}>
          <article class="widget" data-size={item.size} aria-label={name(item.id)}>
            <div class="widget-heading">
              <h3>{name(item.id)}</h3>
              {#if !draft && destination}
                <Button variant="subtle" aria-label={t('dashboard-open-widget', { widget: name(item.id) })}
                  onclick={() => navigate(destination)}><span class="open-icon"><Icon name="chevron-right" /></span></Button>
              {/if}
            </div>
            <WidgetContent id={item.id} size={item.size} {scenario} {preferences} keepAwake={keepAwakeText} />
            {#if draft}
              <div class="widget-actions">
                <Select label={t('dashboard-size-for', { widget: name(item.id) })} hideLabel value={item.size}
                  options={catalogue[item.id].sizes.map((value) => ({ value, label: t('dashboard-size-' + value) }))}
                  onRequestChange={(value) => resize(item.id, value)} />
                <div class="actions">
                  <span class="grip">
                    <Button variant="subtle" aria-label={t('dashboard-drag-widget', { widget: name(item.id) })}
                      onpointerdown={(event) => grab(event, item.id)} onpointermove={moveDrag} onpointerup={drop}
                      onpointercancel={cancelPointer} onlostpointercapture={cancelPointer} tabindex={-1}>
                      <span class="grip-icon"><Icon name="gripper" /></span>
                    </Button>
                  </span>
                  <Button variant="subtle" aria-label={t('dashboard-earlier-widget', { widget: name(item.id) })}
                    aria-disabled={index === 0 || saving || undefined} onclick={(event) => moveWithButton(event, item.id, index - 1)}>
                    {t('dashboard-earlier')}
                  </Button>
                  <Button variant="subtle" aria-label={t('dashboard-later-widget', { widget: name(item.id) })}
                    aria-disabled={index === active.length - 1 || saving || undefined} onclick={(event) => moveWithButton(event, item.id, index + 1)}>
                    {t('dashboard-later')}
                  </Button>
                  <Button variant="subtle" aria-label={t('dashboard-remove-widget', { widget: name(item.id) })}
                    aria-disabled={saving || undefined} onclick={() => remove(item.id)}>{t('dashboard-remove')}</Button>
                </div>
              </div>
            {/if}
          </article>
        </li>
      {/each}
    </ul>

    <Dialog open={picker} title={t('dashboard-catalogue')} closeLabel={t('dashboard-cancel')} size="wide"
      onRequestClose={closePicker}>
      <ul class="catalogue" role="list">
        {#each missing as id (id)}
          <li class="widget" aria-label={name(id)}>
            <h3>{name(id)}</h3>
            <p>{t('dashboard-description-' + id)}</p>
            <WidgetContent {id} size="compact" {scenario} {preferences} keepAwake={keepAwakeText} />
            <div>
              <Button aria-label={t('dashboard-add-widget', { widget: name(id) })} onclick={() => add(id)}>
                {t('dashboard-add')}
              </Button>
            </div>
          </li>
        {/each}
      </ul>
    </Dialog>
  </section>
{:else if failure}
  <InfoBar tone="caution" title={t('dashboard-layout-error')} />
{/if}

<style>
  .dashboard {
    display: grid;
    gap: var(--space-3);
    min-inline-size: 0;
    container: home / inline-size;
  }

  .toolbar,
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .toolbar {
    justify-content: space-between;
    padding-block: var(--space-2);
  }

  p,
  h2,
  h3 {
    margin: 0;
  }

  p {
    color: var(--text-secondary);
  }

  h2 {
    font-size: var(--text-size-subtitle);
  }

  h3 {
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  .grid,
  .catalogue {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    padding: 0;
    margin: 0;
    list-style: none;
  }

  .widget-slot {
    --drag-layer: 1;
    --span-medium: 1;
    --span-wide: 1;
    --span-expanded: 1;
    --drag-x: 0;
    --drag-y: 0;

    display: grid;
    border-radius: var(--radius-control);
  }

  .widget-slot[data-target="true"],
  .widget-slot[data-dragging="true"] {
    outline: var(--stroke-width) dashed var(--accent-fill-default);
  }

  .widget-heading {
    min-block-size: var(--control-min-block-size);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-1);
  }

  .widget {
    display: grid;
    align-content: start;
    gap: var(--space-2);
    padding: var(--space-3);
    min-inline-size: 0;
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
    overflow-wrap: anywhere;
    container: widget / inline-size;
  }

  .widget-slot[data-dragging="true"] {
    z-index: var(--drag-layer);
  }

  .widget-slot[data-dragging="true"] .widget {
    pointer-events: none;
    translate: var(--drag-x) var(--drag-y);
    background-color: var(--surface-picker-solid);
    box-shadow: var(--shadow-flyout);
  }

  .grip {
    display: inline-flex;
    touch-action: none;
    user-select: none;
  }

  .open-icon,
  .grip-icon {
    inline-size: var(--text-size-body);
    block-size: var(--text-size-body);
  }

  .grip-icon {
    cursor: grab;
  }

  .widget-actions {
    display: grid;
    gap: var(--space-2);
  }


  @container home (inline-size >= 31rem) {
    .grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .widget-slot {
      grid-column: span var(--span-medium);
    }
  }

  @container home (inline-size >= 44rem) {
    .grid {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }

    .widget-slot {
      grid-column: span var(--span-wide);
    }
  }

  @container home (inline-size >= 57rem) {
    .grid {
      grid-template-columns: repeat(4, minmax(0, 1fr));
    }

    .widget-slot {
      grid-column: span var(--span-expanded);
    }
  }
</style>
