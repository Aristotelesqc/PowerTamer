<script lang="ts">
  import CurvePreview from '../src/components/CurvePreview.svelte';
  import MetricBar from '../src/components/MetricBar.svelte';
  import enCooling from '../../../locales/en/exploration.ftl?raw';
  import frCooling from '../../../locales/fr/exploration.ftl?raw';
  import Button from '../src/components/Button.svelte';
  import DisclosureButton from '../src/components/DisclosureButton.svelte';
  import DisclosurePanel from '../src/components/DisclosurePanel.svelte';
  import InfoBar from '../src/components/InfoBar.svelte';
  import MonitorLayout from '../src/components/MonitorLayout.svelte';
  import Select from '../src/components/Select.svelte';
  import SettingsCard from '../src/components/SettingsCard.svelte';
  import SettingsCardV1 from '../src/components/settings-card/v1.svelte';
  import SettingsCardV2 from '../src/components/settings-card/v2.svelte';
  import Slider from '../src/components/Slider.svelte';
  import ToggleSwitch from '../src/components/ToggleSwitch.svelte';
  import { createBundle, resolve } from '../src/i18n.svelte';
  import enSource from '../../../locales/en/ui-preview.ftl?raw';
  import frSource from '../../../locales/fr/ui-preview.ftl?raw';
  import { MONITOR_ARRANGEMENTS } from './monitor-layout-samples';

  let { locale }: { locale: 'en' | 'fr' } = $props();
  const coolingBundle = $derived(createBundle(locale, locale === 'fr' ? frCooling : enCooling));
  const cooling = (key: string) => resolve(coolingBundle, key) ?? key;
  const percent = (v: number) => new Intl.NumberFormat(locale, { style: 'percent' }).format(v / 100);
  // A fixed illustrative curve: 20 % up to 40 degrees, then a straight rise to 100 % at 90 degrees.
  const sampleCurve = (temperature: number) => Math.max(20, Math.min(100, 20 + (temperature - 40) * 1.6));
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
  let disclosed = $state(false);
  let chosen = $state<string>();
  let revision = $state(0);

  $effect(() => {
    const listen = (event: MessageEvent) => {
      // Only the workbench that frames this page drives it: the browser preview is public (#455).
      if (event.source !== window.parent || event.origin !== location.origin
        || typeof event.data !== 'object' || event.data?.type !== 'pt-lab') return;
      component = event.data.component;
      props = event.data.props;
      checked = props.checked === true;
      selected = String(props.value ?? 'balanced');
      slider = Number(props.value ?? 45);
      open = true;
      disclosed = props.expanded === true;
      chosen = props.selected === 'none' ? undefined : String(props.selected ?? 'first');
      revision += 1;
    };
    window.addEventListener('message', listen);
    window.parent.postMessage({ type: 'pt-lab-ready' }, location.origin);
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
  const arrangement = $derived(MONITOR_ARRANGEMENTS[String(props.arrangement)] ?? MONITOR_ARRANGEMENTS['portrait-left']);
  const tiles = $derived(arrangement.tiles.map(({ labelKey, ...tile }) => ({ ...tile, label: text(labelKey) })));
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
    {:else if component === 'MetricBar'}
      <MetricBar label={cooling('cooling-target-label')} value={slider} valueText={percent(slider)} />
    {:else if component === 'CurvePreview'}
      <CurvePreview
        label={cooling('cooling-target-label')}
        sample={sampleCurve}
        temperature={slider}
        demand={sampleCurve(slider)}
        points={[{ temperature: 40, demand: 20 }, { temperature: 90, demand: 100 }]}
      />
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
    {:else if component === 'Disclosure'}
      <DisclosureButton controls="lab-disclosure" expanded={disclosed} disabled={props.disabled === true}
        onRequestExpanded={(value) => (disclosed = value)}>{text('preview-disclosure-title')}</DisclosureButton>
      <DisclosurePanel id="lab-disclosure" expanded={disclosed}>
        <p>{text('preview-disclosure-body')}</p>
      </DisclosurePanel>
    {:else if component === 'MonitorLayout'}
      <h2 id="lab-monitor-layout">{text('preview-monitor-layout')}</h2>
      <MonitorLayout labelledBy="lab-monitor-layout" ratio={arrangement.ratio} {tiles}
        unplaced={props.unplaced === true ? [{ id: 'detached', label: text('preview-monitor-detached') }] : []}
        unplacedLabel={text('preview-monitor-unplaced')} selected={chosen} onSelect={(id) => (chosen = id)}
        commands={props.commands === true ? labCommands : undefined}
        footer={props.commands === true ? labFooter : undefined} />
    {/if}
  {/key}
</main>

{#snippet labCommands()}
  <DisclosureButton controls="lab-monitor-preferences" expanded={disclosed}
    onRequestExpanded={(value) => (disclosed = value)}>{text('preview-disclosure-title')}</DisclosureButton>
  <Button>{text('preview-monitor-identify')}</Button>
{/snippet}

{#snippet labFooter()}
  <DisclosurePanel id="lab-monitor-preferences" expanded={disclosed}>
    <p>{text('preview-disclosure-body')}</p>
  </DisclosurePanel>
{/snippet}
