<script module lang="ts">
  import { createBundle } from '../src/i18n.svelte';
  import enCooling from '../../../locales/en/exploration.ftl?raw';
  import frCooling from '../../../locales/fr/exploration.ftl?raw';
  import enSource from '../../../locales/en/ui-preview.ftl?raw';
  import frSource from '../../../locales/fr/ui-preview.ftl?raw';

  // The catalogs are static: one set of bundles serves every item of a matrix.
  const bundles = {
    en: { preview: createBundle('en', enSource), cooling: createBundle('en', enCooling) },
    fr: { preview: createBundle('fr', frSource), cooling: createBundle('fr', frCooling) },
  };
</script>

<script lang="ts">
  // One real component as the lab renders it (#202, #456): the interactive view shows
  // one LabItem, the showcase matrix one per state and theme. Each item keeps its own
  // interactive state (a toggled switch, a moved slider) from the values it was given.
  import CalibrationDialog from '../src/components/CalibrationDialog.svelte';
  import CurvePreview from '../src/components/CurvePreview.svelte';
  import Dialog from '../src/components/Dialog.svelte';
  import LoadMeter from '../src/components/LoadMeter.svelte';
  import MetricBar from '../src/components/MetricBar.svelte';
  import NavigationView from '../src/components/NavigationView.svelte';
  import NumberInput from '../src/components/NumberInput.svelte';
  import PopupMenu from '../src/components/PopupMenu.svelte';
  import RadioGroup from '../src/components/RadioGroup.svelte';
  import SettingsExpander from '../src/components/SettingsExpander.svelte';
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
  import { untrack } from 'svelte';
  import { resolve } from '../src/i18n.svelte';
  import { MONITOR_ARRANGEMENTS } from './monitor-layout-samples';

  let { component, props, locale }: {
    component: string;
    props: Readonly<Record<string, string | number | boolean>>;
    locale: 'en' | 'fr';
  } = $props();
  const uid = $props.id();
  const cooling = (key: string) => resolve(bundles[locale].cooling, key) ?? key;
  const percent = (v: number) => new Intl.NumberFormat(locale, { style: 'percent' }).format(v / 100);
  // A fixed illustrative curve: 20 % up to 40 degrees, then a straight rise to 100 % at 90 degrees.
  const sampleCurve = (temperature: number) => Math.max(20, Math.min(100, 20 + (temperature - 40) * 1.6));
  function text(key: `preview-${string}`): string {
    return (locale === 'fr' ? resolve(bundles.fr.preview, key) : undefined) ?? resolve(bundles.en.preview, key) ?? key;
  }

  // Interactive state, seeded once from the given values: the lab re-creates the item
  // for every new post, and each matrix cell is an item of its own.
  const seed = untrack(() => props);
  let checked = $state(seed.checked === true);
  let selected = $state(String(seed.value ?? 'balanced'));
  let slider = $state(Number(seed.value ?? 45));
  let number = $state(Number(seed.value ?? 30));
  let open = $state(true);
  let disclosed = $state(seed.expanded === true);
  let chosen = $state<string | undefined>(seed.selected === 'none' ? undefined : String(seed.selected ?? 'first'));
  let current = $state(String(seed.current ?? 'first'));
  let dialogOpen = $state(seed.open === true);

  const selectOptions = $derived([
    { value: 'balanced', label: text('preview-option-balanced') },
    { value: 'efficient', label: text('preview-option-efficient') },
    { value: 'unavailable', label: text('preview-option-unavailable'), disabled: true },
  ]);
  const radioOptions = $derived([
    { value: 'balanced', title: text('preview-option-balanced'), description: props.description === true ? text('preview-radio-balanced') : undefined },
    { value: 'unavailable', title: text('preview-option-unavailable'), description: props.description === true ? text('preview-radio-unavailable') : undefined, disabled: true },
    { value: 'efficient', title: text('preview-option-efficient'), description: props.description === true ? text('preview-radio-efficient') : undefined },
  ]);
  const navItems = $derived([
    { id: 'first', label: text('preview-nav-first'), icon: monitor, group: props.groups === true ? text('preview-navigation') : undefined },
    { id: 'disabled', label: text('preview-nav-disabled'), disabled: true, group: props.groups === true ? text('preview-navigation') : undefined },
    { id: 'second', label: text('preview-nav-second'), icon: monitor, group: props.groups === true ? text('preview-menus') : undefined },
    { id: 'third', label: text('preview-nav-third'), group: props.groups === true ? text('preview-menus') : undefined },
  ]);
  let includeDisplays = $state(true);
  const menuItems = $derived([
    { id: 'options', label: text('preview-menu-options') },
    { id: 'unavailable', label: text('preview-menu-unavailable'), disabled: true },
    { id: 'preferences-divider', kind: 'separator' },
    { id: 'displays', kind: 'checkbox', label: text('preview-menu-displays'), checked: includeDisplays },
  ] as const);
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
{:else if component === 'LoadMeter'}
  <LoadMeter label={cooling('cooling-target-label')} value={slider} valueText={percent(slider)} />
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
  <DisclosureButton controls="{uid}-disclosure" expanded={disclosed} disabled={props.disabled === true}
    onRequestExpanded={(value) => (disclosed = value)}>{text('preview-disclosure-title')}</DisclosureButton>
  <DisclosurePanel id="{uid}-disclosure" expanded={disclosed}>
    <p>{text('preview-disclosure-body')}</p>
  </DisclosurePanel>
{:else if component === 'MonitorLayout'}
  <h2 id="{uid}-monitor-layout">{text('preview-monitor-layout')}</h2>
  <MonitorLayout labelledBy="{uid}-monitor-layout" ratio={arrangement.ratio} {tiles}
    unplaced={props.unplaced === true ? [{ id: 'detached', label: text('preview-monitor-detached') }] : []}
    unplacedLabel={text('preview-monitor-unplaced')} selected={chosen} onSelect={(id) => (chosen = id)}
    commands={props.commands === true ? labCommands : undefined}
    footer={props.commands === true ? labFooter : undefined} />
{:else if component === 'RadioGroup'}
  <RadioGroup
    title={text('preview-radio-title')}
    options={radioOptions}
    value={selected}
    disabled={props.disabled === true}
    busy={props.busy === true}
    onRequestChange={(value) => (selected = value)}
  />
{:else if component === 'SettingsExpander'}
  <SettingsExpander
    title={text('preview-expander-title')}
    description={props.description === true ? text('preview-expander-description') : undefined}
    summary={props.summary === true ? text('preview-expander-summary') : undefined}
    icon={props.icon === true ? monitor : undefined}
    expanded={disclosed}
    disabled={props.disabled === true}
    onRequestExpanded={(value) => (disclosed = value)}
  >
    <p>{text('preview-expander-body')}</p>
  </SettingsExpander>
{:else if component === 'NumberInput'}
  <NumberInput
    label={text('preview-number-label')}
    value={number}
    min={10}
    max={120}
    step={5}
    pageSteps={4}
    compact={props.compact === true}
    disabled={props.disabled === true}
    errorMessage={(issue) => text(`preview-number-error-${issue}`)}
    rejectionMessage={(issue) => text(`preview-number-rejected-${issue}`)}
    onRequestChange={(value) => (number = value)}
  />
{:else if component === 'NavigationView'}
  <NavigationView label={text('preview-navigation')} items={navItems} {current} onSelect={(id) => (current = id)} />
{:else if component === 'PopupMenu'}
  <PopupMenu
    label={text('preview-menu-label')}
    items={menuItems}
    variant={props.variant as 'standard' | 'accent' | 'subtle'}
    disabled={props.disabled === true}
    onRequestAction={(id) => { if (id === 'displays') includeDisplays = !includeDisplays; }}
  />
{:else if component === 'Dialog'}
  <Button onclick={() => (dialogOpen = true)}>{text('preview-dialog-open-standard')}</Button>
  <Dialog
    open={dialogOpen}
    size={props.size === 'wide' ? 'wide' : 'standard'}
    title={text('preview-dialog-title')}
    closeLabel={text('preview-dialog-close')}
    primary={props.primary === 'none' ? undefined : { label: text('preview-dialog-primary'), disabled: props.primary === 'disabled' }}
    onRequestClose={() => (dialogOpen = false)}
  >
    <p>{text('preview-dialog-body')}</p>
    {#if props.size === 'wide'}<p>{text('preview-dialog-body-wide')}</p>{/if}
  </Dialog>
{:else if component === 'CalibrationDialog'}
  <Button onclick={() => (dialogOpen = true)}>{text('preview-dialog-open-standard')}</Button>
  <CalibrationDialog
    open={dialogOpen}
    title={text('preview-dialog-title')}
    cancel={text('preview-dialog-close')}
    accept={text('preview-dialog-primary')}
    onFinish={() => (dialogOpen = false)}
  >
    <p>{text('preview-dialog-body')}</p>
  </CalibrationDialog>
{/if}

{#snippet labCommands()}
  <DisclosureButton controls="{uid}-monitor-preferences" expanded={disclosed}
    onRequestExpanded={(value) => (disclosed = value)}>{text('preview-disclosure-title')}</DisclosureButton>
  <Button>{text('preview-monitor-identify')}</Button>
{/snippet}

{#snippet labFooter()}
  <DisclosurePanel id="{uid}-monitor-preferences" expanded={disclosed}>
    <p>{text('preview-disclosure-body')}</p>
  </DisclosurePanel>
{/snippet}
