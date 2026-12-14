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
  import Slider from '../../../components/Slider.svelte';
  import { admitted, explorationSession } from '../../../exploration/admission';
  import type { ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import { celsius, percent, rpm } from '../measurements';
  import { advance, combine, defaults, evaluate, fanIds, modes, operations, recipe, recipes, groups, coreCount, restore, sensors, sources,
    target, type Fan, type Source, functions, removeRule } from './fan-model';

  let { epoch, scenarioId }: { epoch: string; scenarioId: ScenarioId } = $props();
  let draft = $state(defaults());
  let baseline = $state(JSON.stringify(defaults()));
  let ready = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  let saved = $state(false);
  const options = (list: readonly string[]) => list.map(value => ({ value, label: t('fans-' + value) }));
  type Panel = 'controls' | 'curves' | 'sensors';
  const panels: Panel[] = ['controls', 'curves', 'sensors'];
  let panel = $state<Panel>('controls');
  let editing = $state(0);
  let ruleIndex = $state(0);
  let workspace = $state<HTMLDivElement>();
  let sensorEditor = $state<HTMLDivElement>();
  async function editSensor(index: number) {
    ruleIndex = index;
    await tick();
    sensorEditor?.scrollIntoView({ block: 'start' });
    sensorEditor?.querySelector<HTMLSelectElement>('select')?.focus({ preventScroll: true });
  }
  const curve = $derived(draft.curves[editing]!);
  const rule = $derived(draft.rules[ruleIndex]!);
  const ruleName = (i: number) => t('fans-rule', { number: i + 1, name: t('fans-' + draft.rules[i]!.group) });
  const sourceName = (source: Source) => typeof source === 'number' ? ruleName(source) : t('fans-' + source);
  const sourceOptions = $derived([...options(sources), ...draft.rules.map((_, i) => ({ value: String(i), label: ruleName(i) }))]);
  const linked = (i: number) => draft.fans.flatMap((f, j) =>
    f.enabled && (f.mode === modes[i] || f.mode === 'combined') ? [names[j]!] : []).join(', ');
  const sourceLinks = (i: number) => [
    ...draft.curves.flatMap((c, j) => c.source === i ? [curves[j]!.label] : []),
    ...draft.rules.flatMap((r, j) => r.group === 'mix' && r.inputs.includes(i) ? [ruleName(j)] : []),
  ].join(', ');
  const available = $derived<Source[]>([...sources, ...draft.rules.slice(0, ruleIndex).map((_, i) => i)]);
  function toggleInput(id: Source) {
    if (rule.inputs.includes(id)) {
      if (rule.inputs.length === 1) return;
      rule.inputs = rule.inputs.filter(v => v !== id);
    } else rule.inputs.push(id);
    if (rule.across === 'difference') rule.across = 'maximum';
  }
  const winner = $derived.by(() => {
    if (rule.seconds !== 1 || !['maximum', 'minimum'].includes(rule.across)) return '';
    const ids: Source[] = rule.group === 'both' ? ['cpu', 'gpu'] : rule.group === 'mix' ? rule.inputs : [];
    return ids.filter(id => (typeof id === 'number' ? readings[id] : draft[id]) === readings[ruleIndex])
      .map(sourceName).join(', ');
  });
  async function show(next: Panel, index?: number) {
    if (next === 'curves' && index !== undefined) editing = index;
    if (next === 'sensors' && index !== undefined) ruleIndex = index;
    panel = next;
    await tick();
    workspace?.querySelector<HTMLButtonElement>('button[aria-pressed="true"]')?.focus({ preventScroll: true });
    workspace?.scrollIntoView({ block: 'start' });
  }
  const formula = $derived(describe(rule));
  function describe(rule: ReturnType<typeof recipe>) {
    const input = rule.group === 'mix' ? rule.inputs.map(sourceName).join(' · ') : t('fans-' + rule.group);
    const across = rule.group === 'cores' ? t('fans-top', { count: rule.count, op: t('fans-' + rule.across) })
      : rule.group === 'both' || rule.group === 'mix' ? t('fans-' + rule.across) : '';
    const over = rule.seconds === 1 ? '' : t('fans-over', { seconds: rule.seconds, op: t('fans-' + rule.over) });
    return [input, ...(rule.timeFirst ? [over, across] : [across, over])].filter(Boolean).join(' → ');
  }
  let settings = $state<number>();
  let calibration = $state<number>();
  let working = $state<Fan>();
  let submit: (() => void) | undefined;
  const dirty = $derived(JSON.stringify(draft) !== baseline);
  const readings = $derived(sensors(draft));
  const values = $derived(evaluate(draft, readings));
  const dominant = $derived((draft.combine === 'maximum' || draft.combine === 'minimum') &&
    values[0]!.demand !== values[1]!.demand
    ? Number((values[1]!.demand > values[0]!.demand) === (draft.combine === 'maximum')) : -1);
  let running = $state(false);
  $effect(() => {
    if (!running || settings !== undefined || busy) return;
    const clock = window.setInterval(() => advance(draft), 1000);
    return () => window.clearInterval(clock);
  });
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
      running = false;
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
      <MetricBar label={names[i]!} value={fan.enabled ? target(fan, draft, values) : 0}
        valueText={fan.enabled ? percent(target(fan, draft, values)) : t('fans-released')} />
    {/each}
  </div>
{/snippet}

{#snippet actions()}
  <div class="actions">
    <Button variant="accent" disabled={!dirty || busy} onclick={() => submit?.()}>{t('hardware-curve-save')}</Button>
    <Button disabled={!dirty || busy} onclick={() => {
      running = false;
      ruleIndex = 0;
      draft = restore(baseline);
      saved = failed = false;
    }}>{t('hardware-curve-discard')}</Button>
  </div>
  <div class="feedback" role="status">
    {failed ? t('hardware-curve-error') : dirty ? t('fans-unsaved') : saved ? t('hardware-curve-saved') : t('fans-session')}
  </div>
{/snippet}

{#if ready}
  <div class="workspace" bind:this={workspace}>
    <div class="workspace-toolbar">
      <div class="actions" role="group" aria-label={t('fans-workspace')}>
        {#each panels as id (id)}
          <Button aria-pressed={panel === id} variant={panel === id ? 'accent' : 'standard'}
            onclick={() => void show(id)}>{t('fans-' + id)}</Button>
        {/each}
      </div>
      <div class="simulation-tools" role="group" aria-label={t('fans-simulation')}>
        <small>{t('fans-simulation')}</small>
        <div class="actions">
          <Button aria-pressed={running} onclick={() => { running = !running; }}>{t(running ? 'fans-pause' : 'fans-play')}</Button>
          <Button disabled={running} onclick={() => advance(draft)}>{t('fans-step')}</Button>
        </div>
      </div>
    </div>
    {#if panel === 'controls'}
      <div class="grid">
        {#each draft.fans as fan, i (i)}
          {@const demand = target(fan, draft, values)}
          {@const j = fan.mode === 'combined' ? Math.max(0, dominant) : fan.mode === 'responsive' ? 1 : 0}
          <FanControlCard title={names[i]!}
            description={fan.enabled ? speed(i, fan.speed) : t('fans-released')}
            readingDetail={fan.enabled ? t('fans-simulated-capacity', { value: percent(fan.speed) }) : undefined}
            enabled={fan.enabled} onEnabled={(value) => { fan.enabled = value; }}
            onLabel={t('ui-on')} offLabel={t('ui-off')}>
            {#snippet preview()}
              {#if fan.enabled && (fan.mode === 'quiet' || fan.mode === 'responsive')}
                <CurvePreview xs={draft.curves[j]!.xs} values={draft.curves[j]!.points}
                  smooth={draft.curves[j]!.smooth} position={values[j]!.position} demand={values[j]!.demand}
                  label={curves[j]!.label + ' · ' + summary(j)} />
              {:else if fan.enabled && fan.mode === 'combined'}
                <div class="curve-inputs">
                  {#each values as output, index (index)}
                    <div><small>{curves[index]!.label}</small><strong class="u-tabular">{percent(output.demand)}</strong></div>
                  {/each}
                </div>
              {/if}
            {/snippet}
            <Select hideLabel label={t('fans-driver')} value={fan.mode} options={options(modes)} disabled={!fan.enabled}
              onRequestChange={(value) => { fan.mode = modes.find(mode => mode === value)!; }} />
            <MetricBar label={t('fans-target') + (fan.enabled && fan.mode !== 'manual' ? ' · ' +
              (fan.mode === 'combined' ? dominant < 0 ? t('fans-' + draft.combine) : curves[dominant]!.label
                : sourceName(draft.curves[j]!.source)) : '')}
              value={fan.enabled ? demand : 0} valueText={fan.enabled ? percent(demand) : t('ui-off')} />
            <div class="actions">
              {#if fan.mode !== 'manual'}
                <Button variant="subtle" onclick={() => void show('curves', j)}>{t('fans-link')}</Button>
              {/if}
              <Button variant="subtle" onclick={() => {
                manualRpm = false;
                settings = i;
                working = { ...fan };
              }}>{t('fans-details')}</Button>
            </div>
          </FanControlCard>
        {/each}
      </div>
    {:else if panel === 'curves'}
      <div class="grid">
        {#each draft.curves as c, i (i)}
          <div class="curve-option" data-selected={editing === i}>
            <div class="curve-option-reading">
              <strong class="u-tabular">{percent(values[i]!.demand)}</strong>
              <small>{celsius(values[i]!.temperature)}</small>
            </div>
            <CurvePreview xs={c.xs} values={c.points} smooth={c.smooth}
              position={values[i]!.position} demand={values[i]!.demand} label={curves[i]!.label + ' · ' + summary(i)} />
            <Button aria-pressed={editing === i} variant={editing === i ? 'accent' : 'standard'}
              onclick={() => { editing = i; }}>{curves[i]!.label}</Button>
            <small class="source-caption">{sourceName(c.source)}</small>
          </div>
        {/each}
      </div>
      <section class="curve-stage" aria-label={t('fans-edit')}>
        <div class="actions">
          <Select label={t('fans-source')} value={String(curve.source)} options={sourceOptions}
            onRequestChange={v => { curve.source = sources.find(id => id === v) ?? Number(v); }} />
          <Select label={t('fans-shape')} value={curve.smooth ? 'smooth' : 'linear'} options={options(['smooth','linear'])}
            onRequestChange={v => { curve.smooth = v === 'smooth'; }} />
          <Button onclick={() => void show('sensors', typeof curve.source === 'number' ? curve.source : undefined)}>
            {t('fans-inputs')}
          </Button>
        </div>
        <small>{linked(editing) ? t('fans-used', { names: linked(editing) }) : t('fans-none')}</small>
        {#if typeof curve.source === 'number'}<strong>{describe(draft.rules[curve.source]!)}</strong>{/if}
        {#key editing}
          <CurveEditor xs={curve.xs} values={curve.points} smooth={curve.smooth} position={values[editing]!.position}
            demand={values[editing]!.demand} label={summary(editing)}
            text={{ point: t('fans-point'), x: t('fans-x'), y: t('fans-y'), degrees: celsius, percent,
              add: t('fans-add'), remove: t('fans-remove'), error: (low, high) => t('hardware-curve-bounds', { low, high }) }}
            onChange={(xs, points) => { curve.xs = xs; curve.points = points; }} />
        {/key}
        <small>{t('fans-xy')}</small>
      </section>
      {#if dominant >= 0}<strong>{t('fans-dominant', { name: curves[dominant]!.label })}</strong>{/if}
      <SettingsCard title={t('fans-combined')} description={t('fans-pair', {
        first: percent(values[0]!.demand), second: percent(values[1]!.demand),
        result: percent(combine(values[0]!.demand, values[1]!.demand, draft.combine)),
      })}>
        <Select label={t('fans-operation')} value={draft.combine} options={options(functions)}
          onRequestChange={(value) => { draft.combine = functions.find(op => op === value)!; }} />
      </SettingsCard>
    {:else}
      <div class="grid">
        {#each sources as id (id)}
          <Slider label={t('fans-' + id)} min={20} max={95} value={draft[id]}
            valueText={celsius(draft[id])} onRequestChange={(v) => { draft[id] = v; }} />
        {/each}
      </div>
      <div class="grid">
        {#each draft.rules as item, i (i)}
          <SensorCard title={ruleName(i)} description={describe(item)} reading={celsius(readings[i]!)}>
            <small class="source-caption">{sourceLinks(i) ? t('fans-used', { names: sourceLinks(i) }) : t('fans-none')}</small>
            <Button variant={ruleIndex === i ? 'accent' : 'standard'} aria-pressed={ruleIndex === i}
              aria-label={t('fans-open', { name: ruleName(i) })} onclick={() => void editSensor(i)}>{t('fans-edit-sensor')}</Button>
          </SensorCard>
        {/each}
      </div>
      <div class="actions">
        <Select label={t('fans-custom')} value={String(ruleIndex)}
          options={draft.rules.map((_, i) => ({ value: String(i), label: ruleName(i) }))}
          onRequestChange={v => { ruleIndex = Number(v); }} />
        <Button disabled={draft.rules.length >= 8} onclick={() => {
          ruleIndex = draft.rules.length;
          draft.rules.push(recipe('peaks'));
        }}>{t('fans-create')}</Button>
        <Button disabled={draft.rules.length < 2 || !!sourceLinks(ruleIndex)} onclick={() => {
          if (removeRule(draft, ruleIndex)) ruleIndex = Math.min(ruleIndex, draft.rules.length - 1);
        }}>{t('fans-delete')}</Button>
      </div>
      <div class="sensor-editor" bind:this={sensorEditor}>
        <SensorCard title={ruleName(ruleIndex)} description={formula}
          reading={celsius(readings[ruleIndex]!)}>
          <small class="source-caption">{sourceLinks(ruleIndex) ? t('fans-used', { names: sourceLinks(ruleIndex) }) : t('fans-none')}</small>
          {#if winner}<strong>{t('fans-dominant', { name: winner })}</strong>{/if}
          <div class="actions">
            <Select label={t('fans-recipe')} value={rule.id} options={options(recipes)}
              onRequestChange={v => { draft.rules[ruleIndex] = recipe(recipes.find(id => id === v)!); }} />
            <Select label={t('fans-inputs')} value={rule.group} options={options(groups)}
              onRequestChange={v => {
                rule.group = groups.find(id => id === v)!;
                if (rule.across === 'sum' || rule.across === 'difference') rule.across = 'maximum';
              }} />
            {#if rule.group === 'cores' || rule.group === 'both' || rule.group === 'mix'}
              <Select label={t('fans-across')} value={rule.across}
                options={options(rule.group === 'mix' ? functions.filter(op => op !== 'difference' || rule.inputs.length === 2) : operations)}
                onRequestChange={v => { rule.across = functions.find(id => id === v)!; }} />
              <Select label={t('fans-order')} value={rule.timeFirst ? 'timeFirst' : 'groupFirst'}
                options={options(['timeFirst', 'groupFirst'])} onRequestChange={v => { rule.timeFirst = v === 'timeFirst'; }} />
            {/if}
            <Select label={t('fans-time')} value={rule.over} options={options(operations)}
              onRequestChange={v => { rule.over = operations.find(id => id === v)!; }} />
          </div>
          {#if rule.group === 'mix'}
            <small>{t('fans-mix-info')}</small>
            <div class="actions">
              {#each available as id (id)}
                <Button aria-pressed={rule.inputs.includes(id)}
                  disabled={rule.inputs.length === 1 && rule.inputs.includes(id)}
                  variant={rule.inputs.includes(id) ? 'accent' : 'standard'} onclick={() => toggleInput(id)}>
                  {sourceName(id)} · {celsius(typeof id === 'number' ? readings[id]! : draft[id])}
                </Button>
              {/each}
            </div>
          {/if}
          {#if rule.group === 'cores'}
            <Slider label={t('fans-count-core')} min={1} max={coreCount} value={rule.count}
              valueText={String(rule.count)} onRequestChange={v => { rule.count = v; }} />
          {/if}
          <Slider label={t('fans-window')} min={1} max={30} value={rule.seconds}
            valueText={t('fans-seconds', { count: rule.seconds })} onRequestChange={v => { rule.seconds = v; }} />
          <div class="actions">
            {#each curves as c, i (i)}
              <Button onclick={() => {
                draft.curves[i]!.source = ruleIndex;
                void show('curves', i);
              }}>{t('fans-assign', { name: c.label })}</Button>
            {/each}
          </div>
        </SensorCard>
      </div>
    {/if}
    {#if panel !== 'controls'}{@render targets()}{/if}
    {@render actions()}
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
      <div class="actions">
        <small>{t(f.calibrated ? 'fans-calibrated' : 'fans-uncalibrated')}</small>
        <Button disabled={!f.enabled} onclick={() => { calibration = settings; }}>{t('fans-calibrate')}</Button>
      </div>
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
      const fan = working!;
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
    gap: var(--space-2);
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
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .editor {
    padding: var(--space-4);
  }

  .workspace-toolbar {
    display: flex;
    justify-content: space-between;
    align-items: end;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .simulation-tools {
    display: grid;
    gap: var(--space-1);
    min-inline-size: 0;
    color: var(--text-secondary);
  }

  .curve-option,
  .curve-stage {
    display: grid;
    gap: var(--space-2);
    min-inline-size: 0;
    padding: var(--space-3);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background: var(--surface-card);
  }

  .curve-option[data-selected="true"] {
    border-color: var(--accent-fill-default);
  }

  .curve-option-reading,
  .curve-inputs div {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .curve-option-reading strong {
    font-size: var(--text-size-title);
    line-height: var(--leading-title);
  }

  .curve-inputs {
    display: grid;
    gap: var(--space-1);
  }

  .curve-inputs small,
  .source-caption,
  .curve-option-reading small {
    color: var(--text-secondary);
  }

  .actions {
    display: flex;
    gap: var(--space-1);
    align-items: end;
    flex-wrap: wrap;
  }

  p,
  .feedback {
    color: var(--text-secondary);
    margin: 0;
  }
</style>
