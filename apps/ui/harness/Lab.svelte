<script lang="ts">
  import MetricBar from '../src/components/MetricBar.svelte';
  import SensorCard from '../src/components/SensorCard.svelte';
  import FanControlCard from '../src/components/FanControlCard.svelte';
  import CalibrationDialog from '../src/components/CalibrationDialog.svelte';
  import CurvePreview from '../src/components/CurvePreview.svelte';
  import CurveEditor from '../src/components/CurveEditor.svelte';
  import enFans from '../../../locales/en/exploration.ftl?raw';
  import frFans from '../../../locales/fr/exploration.ftl?raw';
  import Button from '../src/components/Button.svelte';
  import InfoBar from '../src/components/InfoBar.svelte';
  import Select from '../src/components/Select.svelte';
  import SettingsCard from '../src/components/SettingsCard.svelte';
  import SettingsCardV1 from '../src/components/settings-card/v1.svelte';
  import SettingsCardV2 from '../src/components/settings-card/v2.svelte';
  import Slider from '../src/components/Slider.svelte';
  import ToggleSwitch from '../src/components/ToggleSwitch.svelte';
  import { createBundle, resolve } from '../src/i18n.svelte';
  import enSource from '../../../locales/en/ui-preview.ftl?raw';
  import frSource from '../../../locales/fr/ui-preview.ftl?raw';

  let { locale }: { locale: 'en' | 'fr' } = $props();
  const fanBundle = $derived(createBundle(locale, locale === 'fr' ? frFans : enFans));
  const fan = (key: string, args?: Record<string, string>) => resolve(fanBundle, key, args) ?? key;
  const percent = (v: number) => new Intl.NumberFormat(locale, { style: 'percent' }).format(v / 100);
  const degrees = (v: number) => fan('exploration-unit-celsius', { value: String(v) });
  let xs = $state([0, 50, 100]);
  let levels = $state([20, 50, 80]);
  const english = createBundle('en', enSource);
  const french = createBundle('fr', frSource);
  function text(key: `preview-${string}`): string {
    return (locale === 'fr' ? resolve(french, key) : undefined) ?? resolve(english, key) ?? key;
  }

  // The gallery posts { component, props }. The component keeps its own interactive
  // state (a toggled switch, a moved slider) until the next post replaces it.
  let component = $state('');
  let props = $state<Record<string, string | number | boolean>>({});
  let checked = $state(false);
  let selected = $state('balanced');
  let slider = $state(45);
  let open = $state(true);
  let revision = $state(0);

  $effect(() => {
    const listen = (event: MessageEvent) => {
      if (event.source !== window.parent || typeof event.data !== 'object' || event.data?.type !== 'pt-lab') return;
      component = event.data.component;
      props = event.data.props;
      checked = props.checked === true;
      selected = String(props.value ?? 'balanced');
      slider = Number(props.value ?? 45);
      xs = [0, 50, 100];
      levels = [Math.min(slider, 20), slider, Math.max(slider, 80)];
      open = true;
      revision += 1;
    };
    window.addEventListener('message', listen);
    window.parent.postMessage({ type: 'pt-lab-ready' }, '*');
    return () => window.removeEventListener('message', listen);
  });

  const selectOptions = $derived([
    { value: 'balanced', label: text('preview-option-balanced') },
    { value: 'efficient', label: text('preview-option-efficient') },
    { value: 'unavailable', label: text('preview-option-unavailable'), disabled: true },
  ]);
  const cardVersions = [
    { version: 'v1', Card: SettingsCardV1 },
    { version: 'v2', Card: SettingsCardV2 },
  ] as const;
  const tone = $derived((props.tone as 'info' | 'success' | 'caution' | 'critical') ?? 'info');
</script>

{#snippet monitor()}
  <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <path d="M3.5 2A2.5 2.5 0 0 0 1 4.5v5A2.5 2.5 0 0 0 3.5 12h4v1.5h-2a.5.5 0 0 0 0 1h5a.5.5 0 0 0 0-1h-2V12h4A2.5 2.5 0 0 0 15 9.5v-5A2.5 2.5 0 0 0 12.5 2h-9ZM2 4.5A1.5 1.5 0 0 1 3.5 3h9A1.5 1.5 0 0 1 14 4.5v5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 9.5v-5Z" />
  </svg>
{/snippet}

{#snippet noticeAction()}
  <Button>{text('preview-notice-action')}</Button>
{/snippet}

<main lang={locale}>
  {#key revision}
    {#if component === 'ToggleSwitch'}
      <SettingsCard title={text('preview-switch-off')} description={text('preview-switch-disabled-description')}>
        {#snippet children(titleId, descriptionId)}
          <ToggleSwitch
            labelledBy={titleId}
            describedBy={descriptionId}
            {checked}
            disabled={props.disabled === true}
            busy={props.busy === true}
            onLabel={text('preview-switch-label-on')}
            offLabel={text('preview-switch-label-off')}
            onRequestChange={(value) => (checked = value)}
          />
        {/snippet}
      </SettingsCard>
    {:else if component === 'Button'}
      <Button variant={props.variant as 'standard' | 'accent' | 'subtle'} disabled={props.disabled === true}>
        {text('preview-button-label')}
      </Button>
    {:else if component === 'InfoBar'}
      <InfoBar
        {tone}
        title={text(`preview-notice-${tone}-title`)}
        message={props.message === true ? text(`preview-notice-${tone}-message`) : undefined}
        open={open}
        action={props.action === true ? noticeAction : undefined}
        dismiss={props.dismissible === true ? { label: text(`preview-notice-${tone}-dismiss`), onclick: () => (open = false) } : undefined}
      />
    {:else if component === 'Select'}
      <SettingsCard title={text('preview-select-label')}>
        {#snippet children()}
          <Select
            label={text('preview-select-label')}
            hideLabel={props.hideLabel === true}
            value={selected}
            options={selectOptions}
            disabled={props.disabled === true}
            onRequestChange={(value) => (selected = value)}
          />
        {/snippet}
      </SettingsCard>
    {:else if component === 'Slider'}
      <Slider
        label={text('preview-slider-label')}
        value={slider}
        valueText={`${slider} %`}
        min={0}
        max={100}
        step={5}
        pageSteps={4}
        disabled={props.disabled === true}
        onRequestChange={(value) => (slider = value)}
      />
    {:else if component === 'FanControlCard'}
      <FanControlCard title={fan('fans-radiator')} description={fan('fans-calibrated')} enabled={checked}
        onEnabled={(value) => { checked = value; }} onLabel={text('preview-switch-label-on')} offLabel={text('preview-switch-label-off')}>
        <MetricBar label={fan('fans-target')} value={checked ? slider : 0} valueText={checked ? percent(slider) : fan('fans-released')} />
      </FanControlCard>
    {:else if component === 'MetricBar'}
      <MetricBar label={fan('fans-target')} value={slider} valueText={percent(slider)} />
    {:else if component === 'SensorCard'}
      <SensorCard title={fan('fans-cpu')} description={fan('fans-input')} reading={degrees(slider)} />
    {:else if component === 'CurvePreview'}
      <CurvePreview values={levels} position={0.5} demand={slider} label={percent(slider)} />
    {:else if component === 'CurveEditor'}
      <CurveEditor {xs} smooth={true} values={levels} position={0.5} demand={levels[1]!} label={percent(levels[1]!)}
        text={{ point: fan('fans-point'), x: fan('fans-x'), y: fan('fans-y'), degrees, percent,
          add: fan('fans-add'), remove: fan('fans-remove'),
          error: (min, max) => fan('hardware-curve-bounds', { low: String(min), high: String(max) }) }}
        onChange={(x, y) => { xs = x; levels = y; }} />
    {:else if component === 'CalibrationDialog'}
      <Button onclick={() => { open = true; }}>{fan('fans-calibrate')}</Button>
      <CalibrationDialog {open} title={fan('fans-calibration', { name: fan('fans-intake') })}
        cancel={fan('fans-cancel')} accept={fan('fans-apply')} onFinish={() => { open = false; }}>
        <MetricBar label={fan('fans-target')} value={slider} valueText={percent(slider)} />
      </CalibrationDialog>
    {:else if component === 'SettingsCard'}
      <div class="card-comparison">
        {#each cardVersions.filter(({ version }) => props.version === 'compare' || props.version === version) as { version, Card } (version)}
          <article>
            <h2>{text(version === 'v1' ? 'preview-card-v1' : 'preview-card-v2')}</h2>
            <Card
              title={text('preview-card-title')}
              description={props.description === true ? text('preview-card-description') : undefined}
              icon={props.icon === true ? monitor : undefined}
              variant={props.stacked === true ? 'stacked' : undefined}
            >
              {#snippet children(_titleId, descriptionId)}
                <Button aria-describedby={descriptionId}>{text('preview-card-button')}</Button>
              {/snippet}
            </Card>
          </article>
        {/each}
      </div>
    {/if}
  {/key}
</main>
