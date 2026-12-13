<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../components/Button.svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import ToggleSwitch from '../../components/ToggleSwitch.svelte';
  import { admitted, explorationSession } from '../../exploration/admission';
  import { defaultScenario, isScenarioId, scenarioKey, scenarios } from '../../exploration/scenarios';
  import { t } from '../../i18n.svelte';

  let { epoch, view = 'activity', openActivity }: {
    epoch: string; view?: 'activity' | 'notice'; openActivity?: () => void;
  } = $props();

  interface Run {
    started: number;
    stopped?: number;
    recovery: 'settled' | 'unresolved';
  }

  const key = 'activity.observation';
  const drainDuration = 800;
  let run = $state.raw<Run>();
  let now = $state(Date.now());
  let ready = $state(false);
  let busy = $state(false);
  let failure = $state(false);
  let request: ((enabled: boolean) => Promise<void>) | undefined;

  const active = $derived(!!run && run.stopped === undefined);
  const pending = $derived(run?.stopped !== undefined &&
    (run.recovery === 'unresolved' || run.stopped < run.started + drainDuration));
  const phase = $derived(pending ? 'pending' : !run || !active ? 'off'
    : now < run.started + drainDuration ? 'entering' : run.recovery);
  const decisionTime = $derived(run && run.recovery === 'settled' && (run.stopped ?? now) >= run.started + drainDuration
    ? run.started + drainDuration : undefined);

  function parse(value: string | null): Run | undefined {
    if (value === null) return;
    const saved: Partial<Run> | null = JSON.parse(value);
    if (!saved || typeof saved.started !== 'number' || !Number.isSafeInteger(saved.started) ||
      saved.started < 0 || saved.started > Date.now() ||
      (saved.stopped !== undefined && (!Number.isSafeInteger(saved.stopped) || saved.stopped < saved.started)) ||
      (saved.recovery !== 'settled' && saved.recovery !== 'unresolved')) return;
    return { started: saved.started, stopped: saved.stopped, recovery: saved.recovery };
  }

  $effect(() => {
    if (!run || !active) return;
    const delay = run.started + drainDuration - Date.now();
    const timer = window.setTimeout(() => { now = Date.now(); }, Math.max(0, delay));
    return () => window.clearTimeout(timer);
  });

  onMount(() => {
    const session = explorationSession(epoch);
    let open = true;

    async function load(): Promise<void> {
      if (!await admitted(epoch)) return;
      const value = await session.read(key);
      if (!open) return;
      run = parse(value);
      now = Date.now();
      ready = true;
    }

    request = async (enabled) => {
      if (!ready || busy || active === enabled) return;
      busy = true;
      failure = false;
      try {
        let next: Run;
        if (enabled) {
          const selected = await session.read(scenarioKey);
          const scenario = scenarios[isScenarioId(selected) ? selected : defaultScenario];
          const unresolved = scenario.processor.owner !== 'system' || scenario.cooling.control === 'other-tool'
            || scenario.monitors.some((monitor) => monitor.state === 'missing');
          next = { started: Date.now(), recovery: unresolved ? 'unresolved' : 'settled' };
        } else {
          if (!run) return;
          next = { ...run, stopped: Date.now() };
        }
        await session.write(key, JSON.stringify(next));
        if (open) {
          run = next;
          now = Date.now();
        }
      } catch {
        if (open) failure = true;
      } finally {
        if (open) busy = false;
      }
    };
    void load().catch(() => { if (open) failure = true; });
    return () => { open = false; request = undefined; session.close(); };
  });
</script>

{#if view === 'activity'}
  <InfoBar title={t('exploration-label')} message={t('exploration-page-message')} />
  <SettingsCard title={t('observation-title')} description={t('observation-description')}>
    {#snippet children(titleId, descriptionId)}
      <ToggleSwitch labelledBy={titleId} describedBy={descriptionId} checked={active} disabled={!ready} {busy}
        onLabel={t('ui-on')} offLabel={t('ui-off')} onRequestChange={(value) => { void request?.(value); }} />
    {/snippet}
  </SettingsCard>
  <InfoBar open={ready} tone={pending || phase === 'unresolved' ? 'caution' : 'info'} title={t('observation-state-' + phase)}
    message={t('observation-detail-' + phase)} />
  <SettingsCard title={t('observation-decisions')} variant="stacked">
    {#if decisionTime !== undefined}
      {#if !active}<p>{t('observation-previous')}</p>{/if}
      <ol class="decisions">
        <li>
          <time datetime={new Date(decisionTime).toISOString()}>{t('observation-time', { at: decisionTime })}</time>
          <strong>{t('observation-example-title')}</strong>
          <p>{t('observation-example-detail')}</p>
        </li>
      </ol>
    {:else}
      <p>{t(pending || phase === 'unresolved' ? 'observation-no-unresolved' : 'observation-no-decisions')}</p>
    {/if}
  </SettingsCard>
{:else if active || pending}
  <InfoBar tone={pending || phase === 'unresolved' ? 'caution' : 'info'} title={t('observation-state-' + phase)}
    message={t('observation-detail-' + phase)}>
    {#snippet action()}
      <div class="actions">
        <Button onclick={openActivity}>{t('observation-open')}</Button>
        {#if active}
          <Button aria-disabled={busy || undefined} onclick={() => { void request?.(false); }}>{t('observation-stop')}</Button>
        {/if}
      </div>
    {/snippet}
  </InfoBar>
{/if}
<InfoBar open={failure} tone="caution" title={t('observation-unavailable')} />

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .decisions {
    margin: 0;
    padding-inline-start: var(--space-5);
  }

  time {
    display: block;
    color: var(--text-secondary);
  }

  p {
    margin: 0;
    color: var(--text-secondary);
  }
</style>
