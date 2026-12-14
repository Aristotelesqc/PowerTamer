<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Button from '../../../components/Button.svelte';
  import CalibrationDialog from '../../../components/CalibrationDialog.svelte';
  import CurveEditor from '../../../components/CurveEditor.svelte';
  import CurvePreview from '../../../components/CurvePreview.svelte';
  import Dialog from '../../../components/Dialog.svelte';
  import FanControlCard from '../../../components/FanControlCard.svelte';
  import MetricBar from '../../../components/MetricBar.svelte';
  import Select from '../../../components/Select.svelte';
  import SensorCard from '../../../components/SensorCard.svelte';
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import SettingsExpander from '../../../components/SettingsExpander.svelte';
  import Slider from '../../../components/Slider.svelte';
  import { admitted, explorationSession } from '../../../exploration/admission';
  import type { ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import { celsius, percent, rpm } from '../measurements';
  import { advance, combine, defaults, evaluate, fanIds, modes, operations, pointCounts, resample, restore, sensors, sources,
    target, temperatures, type Fan } from './fan-model';

  let { epoch, scenarioId }: { epoch: string; scenarioId: ScenarioId } = $props();
  let draft = $state(defaults());
  let baseline = $state(JSON.stringify(defaults()));
  let ready = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  let saved = $state(false);
  let expanded = $state(false);
  let editor = $state<HTMLDivElement>();
  async function editCurve(index: number) {
    editing = index;
    expanded = true;
    await tick();
    editor?.querySelector('select')?.focus();
    editor?.scrollIntoView({ block: 'start' });
  }
  let editing = $state(0);
  let settings = $state<number>();
  let calibration = $state<number>();
  let working = $state<Fan>();
  let submit: (() => void) | undefined;
  const dirty = $derived(JSON.stringify(draft) !== baseline);
  const values = $derived(evaluate(draft));
  const readings = $derived(sensors(draft));
  const options = (list: readonly string[]) => list.map(value => ({ value, label: t('fans-' + value) }));
  const names = $derived(fanIds.map(id => t('fans-' + id)));
  const curves = $derived(options(modes.slice(0, 2)));
  let manualRpm = $state(false);
  const fields = ['manual', 'minimum', 'maximum', 'offset', 'start', 'stop', 'rise', 'fall'] as const;
  const capacity = [1800, 1600, 1400, 2200];
  const speed = (i: number, value: number) => rpm(Math.round(value * capacity[i]! / 100));
  const summary = (i: number) => t('fans-output', {
    temperature: celsius(values[i]!.temperature), demand: percent(values[i]!.demand),
  });

  onMount(() => {
    const session = explorationSession(epoch);
    const key = 'hardware.fans.' + scenarioId;
    let live = true;
    async function load() {
      if (!await admitted(epoch)) return;
      const data = await session.read(key);
      if (!live) return;
      try {
        if (data) draft = restore(data);
      } catch {
        failed = true;
      }
      baseline = JSON.stringify(draft);
      ready = true;
    }
    async function save() {
      if (!ready || busy || !dirty) return;
      const next = JSON.stringify(draft);
      busy = true;
      failed = saved = false;
      try {
        await session.write(key, next);
        if (live) {
          baseline = next;
          saved = true;
        }
      } catch {
        if (live) failed = true;
      } finally {
        if (live) busy = false;
      }
    }
    submit = () => { void save(); };
    void load().catch(() => { if (live) failed = true; });
    return () => { live = false; session.close(); submit = undefined; };
  });
</script>

{#snippet targets()}
  <div class="targets" aria-label={t('fans-targets')} role="group">
    {#each draft.fans as fan, i (i)}
      <MetricBar label={names[i]!} value={fan.enabled ? target(fan, draft) : 0}
        valueText={fan.enabled ? percent(target(fan, draft)) : t('fans-released')} />
    {/each}
  </div>
{/snippet}

{#snippet actions()}
  <div class="actions">
    <Button variant="accent" disabled={!dirty || busy} onclick={() => submit?.()}>{t('hardware-curve-save')}</Button>
    <Button disabled={!dirty || busy} onclick={() => {
      draft = restore(baseline);
      saved = failed = false;
    }}>{t('hardware-curve-discard')}</Button>
    <Button onclick={() => advance(draft)}>{t('fans-step')}</Button>
  </div>
  <div class="feedback" role="status">
    {failed ? t('hardware-curve-error') : dirty ? t('fans-unsaved') : saved ? t('hardware-curve-saved') : t('fans-session')}
  </div>
{/snippet}

{#if ready}
  <div class="workspace">
    <h2>{t('fans-workspace')}</h2>
    <p>{t('fans-hint')}</p>
    {@render actions()}
    <div class="grid">
      {#each draft.fans as fan, i (i)}
        {@const demand = target(fan, draft)}
        <FanControlCard title={names[i]!}
          description={t(fan.calibrated ? 'fans-calibrated' : 'fans-uncalibrated')}
          enabled={fan.enabled} onEnabled={(value) => { fan.enabled = value; }}
          onLabel={t('ui-on')} offLabel={t('ui-off')}>
          <MetricBar label={t('fans-target')} value={fan.enabled ? demand : 0}
            valueText={fan.enabled ? percent(demand) : t('fans-released')} />
          <strong>{fan.enabled ? t('fans-speed', { current: speed(i, fan.speed), target: speed(i, demand) })
            : t('fans-released')}</strong>
          <Select label={t('fans-driver')} value={fan.mode} options={options(modes)} disabled={!fan.enabled}
            onRequestChange={(value) => { fan.mode = modes.find(mode => mode === value)!; }} />
          <div class="actions">
            <Button onclick={() => {
              manualRpm = false;
              settings = i;
              working = { ...fan };
            }}>{t('fans-details')}</Button>
            <Button disabled={!fan.enabled} onclick={() => { calibration = i; }}>{t('fans-calibrate')}</Button>
          </div>
        </FanControlCard>
      {/each}
    </div>
    <h2>{t('fans-curves')}</h2>
    <div class="grid">
      {#each draft.curves as curve, i (i)}
        <SensorCard title={curves[i]!.label} description={t('fans-' + curve.source)} reading={summary(i)}>
          <CurvePreview values={curve.points} position={values[i]!.position} demand={values[i]!.demand} label={summary(i)} />
          <div class="axis" aria-hidden="true">
            {#each temperatures(3) as point (point)}<small>{celsius(point)}</small>{/each}
          </div>
          <Select label={t('fans-source')} value={curve.source} options={options(sources)}
            onRequestChange={(value) => { curve.source = sources.find(source => source === value)!; }} />
          <Button onclick={() => void editCurve(i)}>{t('fans-open', { name: curves[i]!.label })}</Button>
        </SensorCard>
      {/each}
    </div>
    <SettingsExpander title={t('hardware-fan-curve-title')} description={t('fans-edit-hint')}
      {expanded} onRequestExpanded={(value) => { expanded = value; }}>
      {#if expanded}
        <div class="editor" bind:this={editor}>
          <Select label={t('fans-edit')} options={curves} value={curves[editing]!.value}
            onRequestChange={(value) => { editing = curves.findIndex(c => c.value === value); }} />
          <Select label={t('fans-count')} value={String(draft.curves[editing]!.points.length)}
            options={pointCounts.map(n => ({ value: String(n), label: String(n) }))}
            onRequestChange={(value) => {
              const curve = draft.curves[editing]!;
              curve.points = resample(curve.points, Number(value));
            }} />
          <p>{t('fans-resample')}</p>
          <strong>{summary(editing)}</strong>
          {@render targets()}
          <CurveEditor values={draft.curves[editing]!.points} position={values[editing]!.position}
            demand={values[editing]!.demand} label={summary(editing)} format={percent}
            labels={temperatures(draft.curves[editing]!.points.length).map(v => t('hardware-curve-point', { temperature: celsius(v) }))}
            bounds={(low, high) => t('hardware-curve-bounds', { low: percent(low), high: percent(high) })}
            onChange={(points) => { draft.curves[editing]!.points = points; }} />
        </div>
      {/if}
    </SettingsExpander>
    <SettingsCard title={t('fans-combined')} description={t('fans-pair', {
      first: percent(values[0]!.demand), second: percent(values[1]!.demand),
      result: percent(combine(values[0]!.demand, values[1]!.demand, draft.combine)),
    })}>
      <Select label={t('fans-operation')} value={draft.combine} options={options(operations)}
        onRequestChange={(value) => { draft.combine = operations.find(op => op === value)!; }} />
    </SettingsCard>

    <h2>{t('fans-sensors')}</h2>
    {@render targets()}
    <div class="grid">
      {#each ['cpu', 'gpu'] as id, i (id)}
        {@const source = i === 0 ? 'cpu' : 'gpu'}
        <SensorCard title={t('fans-' + id)} description={t('fans-input')} reading={celsius(draft[source])}>
          <Slider label={t('fans-' + id)} min={20} max={95} value={draft[source]}
            valueText={celsius(draft[source])} onRequestChange={(v) => { draft[source] = v; }} />
        </SensorCard>
      {/each}
      <SensorCard title={t('fans-custom')} description={t('fans-custom-info')} reading={celsius(readings.custom)}>
        <Select label={t('fans-operation')} value={draft.mix} options={options(operations)}
          onRequestChange={(value) => { draft.mix = operations.find(op => op === value)!; }} />
      </SensorCard>
      <SensorCard title={t('fans-rolling')} description={t('fans-window-info')} reading={celsius(readings.rolling)}>
        <Slider label={t('fans-window')} min={2} max={10} value={draft.window}
          valueText={t('fans-seconds', { count: draft.window })} onRequestChange={(v) => { draft.window = v; }} />
      </SensorCard>
    </div>
    <div class="actions">
      <Button onclick={() => advance(draft)}>{t('fans-step')}</Button>
      <Button disabled={!dirty || busy} onclick={() => submit?.()}>{t('fans-save-all')}</Button>
    </div>
    <p>{failed ? t('hardware-curve-error') : dirty ? t('fans-unsaved') : saved ? t('hardware-curve-saved') : ''}</p>
  </div>
{:else if failed}
  <p role="alert">{t('hardware-curve-error')}</p>
{/if}

<Dialog open={settings !== undefined} title={names[settings ?? 0]!} closeLabel={t('fans-cancel')}
  primary={{ label: t('fans-apply') }} onRequestClose={(reason) => {
    if (reason === 'primary' && settings !== undefined && working) draft.fans[settings] = { ...working };
    settings = undefined;
  }}>
  {#if working}
    {@const f = working}
    <div class="editor">
      <Select label={t('fans-driver')} value={f.mode} options={options(modes)}
        onRequestChange={(value) => { f.mode = modes.find(mode => mode === value)!; }} />
      {#if f.mode === 'manual'}
        <Select label={t('fans-units')} value={manualRpm ? 'rpm' : 'percent'} options={options(['percent', 'rpm'])}
          onRequestChange={(v) => { manualRpm = v === 'rpm'; }} />
      {/if}
      {#each fields as field (field)}
        {@const low = field === 'maximum' ? f.minimum : field === 'offset' ? -50 :
          field === 'start' ? f.stop + 1 : field === 'rise' || field === 'fall' ? 1 : 0}
        {@const high = field === 'minimum' ? f.maximum : field === 'offset' ? 50 :
          field === 'stop' ? f.start - 1 : 100}
        {#if field === 'manual' && f.mode === 'manual' && manualRpm}
          {@const step = capacity[settings ?? 0]! / 100}
          <Slider label={t('fans-field-manual')} min={0} max={step * 100} {step} value={f.manual * step}
            valueText={rpm(f.manual * step)} onRequestChange={(v) => { f.manual = Math.round(v / step); }} />
        {:else if field !== 'manual' || f.mode === 'manual'}
          <Slider label={t('fans-field-' + field)} min={low} max={high} value={f[field]}
            disabled={low === high} valueText={percent(f[field])} onRequestChange={(v) => { f[field] = v; }} />
        {/if}
      {/each}
    </div>
  {/if}
</Dialog>

<CalibrationDialog open={calibration !== undefined} title={t('fans-calibration', { name: names[calibration ?? 0]! })}
  cancel={t('fans-cancel')} accept={t('fans-apply')} onFinish={(accepted) => {
    if (accepted && calibration !== undefined) {
      const fan = draft.fans[calibration]!;
      fan.start = 20 + calibration;
      fan.stop = 8 + calibration;
      fan.calibrated = true;
    }
    calibration = undefined;
  }}>
  <p>{t('fans-calibration-info')}</p>
  {#each [25, 50, 75, 100] as level (level)}
    <MetricBar label={percent(level)} value={level} valueText={speed(calibration ?? 0, level)} />
  {/each}
  <strong>{t('fans-thresholds', { start: percent(20 + (calibration ?? 0)), stop: percent(8 + (calibration ?? 0)) })}</strong>
</CalibrationDialog>

<style>
  .workspace,
  .editor,
  .grid {
    display: grid;
    gap: var(--space-3);
    min-inline-size: 0;
    grid-template-columns: minmax(0, 1fr);
    overflow-wrap: anywhere;
  }

  .grid {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, calc(2 * var(--settings-card-content-min-inline-size) + 2 * var(--space-4))), 1fr));
  }

  .targets {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--select-inline-size)), 1fr));
    gap: var(--space-3);
    min-inline-size: 0;
  }

  .editor {
    padding: var(--space-4);
  }

  .axis {
    display: flex;
    justify-content: space-between;
    color: var(--text-secondary);
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .actions {
    display: flex;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  h2 {
    margin-block: var(--space-3) 0;
    font-size: var(--text-size-subtitle);
  }

  p,
  .feedback {
    color: var(--text-secondary);
    margin: 0;
  }
</style>
