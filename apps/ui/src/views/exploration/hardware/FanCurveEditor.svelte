<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../../components/Button.svelte';
  import Slider from '../../../components/Slider.svelte';
  import { admitted, explorationSession } from '../../../exploration/admission';
  import type { ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import { celsius, percent } from '../measurements';

  let { epoch, scenarioId }: { epoch: string; scenarioId: ScenarioId } = $props();
  const prefix = $props.id();
  let limit = $state('');
  const temperature = [35, 55, 75] as const;
  const initial = [25, 50, 80];
  let applied = $state([...initial]);
  let draft = $state([...initial]);
  let ready = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  let saved = $state(false);
  let submit: (() => void) | undefined;
  const changed = $derived(draft.some((value, index) => value !== applied[index]));
  const footprint = $derived(draft.map((demand, index) => [index * 100, 100 - demand].join(',')).join(' '));

  function parseCurve(stored: string | null): number[] {
    const shape: unknown = stored === null ? initial : JSON.parse(stored);
    if (!Array.isArray(shape) || shape.length !== temperature.length
      || !shape.every((value, index) => Number.isInteger(value) && value >= 0 && value <= 100
        && (index === 0 || value >= shape[index - 1]))) throw new Error('INVALID_CURVE_PREVIEW');
    return shape;
  }

  onMount(() => {
    const connection = epoch;
    const session = explorationSession(connection);
    const key = 'hardware.curve.' + scenarioId;
    let open = true;

    async function load(): Promise<void> {
      if (!await admitted(connection)) throw new Error('EXPLORATION_NOT_ADMITTED');
      const stored = await session.read(key);
      if (!open) return;
      let restored: number[];
      try {
        restored = parseCurve(stored);
      } catch {
        restored = initial;
        failed = true;
      }
      applied = [...restored];
      draft = [...restored];
      ready = true;
    }

    async function save(): Promise<void> {
      if (!ready || busy || !changed) return;
      busy = true;
      limit = '';
      failed = false;
      saved = false;
      const selected = [...draft];
      try {
        await session.write(key, JSON.stringify(selected));
        if (open) {
          applied = selected;
          saved = true;
        }
      } catch {
        if (open) failed = true;
      } finally {
        busy = false;
      }
    }

    submit = () => { void save(); };
    void load().catch(() => { if (open) failed = true; });
    return () => { open = false; submit = undefined; session.close(); };
  });
</script>

<div class="curve">
  <p>{t('hardware-curve-preview-only')}</p>
  <svg viewBox="-3 -3 206 106" preserveAspectRatio="none" aria-hidden="true" focusable="false">
    {#each draft as value, index (index)}
      <circle cx={index * 100} cy={100 - value} r="2" fill="currentColor" />
    {/each}
    <polyline points={footprint} vector-effect="non-scaling-stroke" />
  </svg>
  <div class="points">
    {#each temperature as point, index (point)}
      {@const low = draft[index - 1] ?? 0}
      {@const high = draft[index + 1] ?? 100}
      {@const bounds = t('hardware-curve-bounds', { low: percent(low), high: percent(high) })}
      <div class="point">
        <Slider describedBy={prefix + index} label={t('hardware-curve-point', { temperature: celsius(point) })}
          value={draft[index] ?? 0} valueText={percent(draft[index] ?? 0)}
          min={0} max={100}
          disabled={!ready || busy}
          onRequestChange={(value) => {
            const clamped = Math.max(low, Math.min(value, high));
            limit = clamped === value ? '' : bounds;
            if (clamped !== draft[index]) {
              draft[index] = clamped;
              saved = false;
            }
          }} />
        <p id={prefix + index}>{bounds}</p>
      </div>
    {/each}
  </div>
  <div class="actions">
    <Button variant="accent" aria-disabled={!ready || busy || !changed || undefined}
      onclick={() => submit?.()}>{t('hardware-curve-save')}</Button>
    <Button aria-disabled={!ready || busy || !changed || undefined}
      onclick={() => { if (ready && !busy && changed) draft = [...applied]; }}>{t('hardware-curve-discard')}</Button>
  </div>
  <span class="u-sr-only" role="status" aria-live="polite">{limit || (saved ? t('hardware-curve-saved') : failed ? t('hardware-curve-error') : '')}</span>
  <div class="feedback" aria-hidden="true">
    <span aria-hidden={!saved}>{t('hardware-curve-saved')}</span>
    <span aria-hidden={!failed}>{t('hardware-curve-error')}</span>
  </div>
</div>

<style>
  .curve {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
  }

  p {
    margin: 0;
    color: var(--text-secondary);
  }

  svg {
    box-sizing: border-box;
    display: block;
    inline-size: 100%;
    aspect-ratio: 3 / 1;
    padding: var(--space-2);
    border: var(--stroke-width) solid var(--stroke-card);
  }

  polyline {
    fill: none;
    stroke: var(--accent-fill-default);
    stroke-width: var(--stroke-width);
  }

  .points {
    display: grid;
    gap: var(--space-5);
  }

  .point {
    display: grid;
    gap: var(--space-1);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .feedback {
    display: grid;
    color: var(--text-secondary);
  }

  .feedback span {
    grid-area: 1 / 1;
  }

  .feedback [aria-hidden="true"] {
    visibility: hidden;
  }
</style>
