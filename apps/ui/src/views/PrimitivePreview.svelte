<script lang="ts">
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import DisclosureButton from '../components/DisclosureButton.svelte';
  import DisclosurePanel from '../components/DisclosurePanel.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import MonitorLayout from '../components/MonitorLayout.svelte';
  import NavigationView from '../components/NavigationView.svelte';
  import NumberInput from '../components/NumberInput.svelte';
  import PopupMenu from '../components/PopupMenu.svelte';
  import RadioGroup from '../components/RadioGroup.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import Slider from '../components/Slider.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { createBundle, resolve } from '../i18n.svelte';
  import { catalogSources, matchLanguage } from '../languages';

  // `lang` differs from the catalog's language for a pseudo-language of the harness (#483).
  let { locale, lang = locale }: { locale: string; lang?: string } = $props();
  const sources = catalogSources(import.meta.glob<string>('../../../../locales/*/ui-preview.ftl', {
    eager: true, query: '?raw', import: 'default',
  }));
  const english = createBundle('en', sources.en ?? '');
  const chosen = $derived.by(() => {
    const code = matchLanguage(locale, Object.keys(sources)) ?? 'en';
    return code === 'en' ? english : createBundle(code, sources[code] ?? '');
  });

  function text(key: `preview-${string}`): string {
    return resolve(chosen, key) ?? resolve(english, key) ?? key;
  }

  let current = $state('first');
  let lastAction = $state<'standard' | 'accent' | 'subtle' | 'card'>();
  let resetNotices = $state<HTMLButtonElement>();
  let open = $state({ info: true, success: true, caution: true, critical: true });
  let reviewed = $state({ info: false, success: false, caution: false, critical: false });
  const buttons = ['standard', 'accent', 'subtle'] as const;
  const tones = ['info', 'success', 'caution', 'critical'] as const;
  const dialogExamples = ['standard', 'wide', 'review'] as const;
  const navItems = $derived([
    { id: 'first', label: text('preview-nav-first'), icon: monitor },
    { id: 'disabled', label: text('preview-nav-disabled'), disabled: true },
    { id: 'second', label: text('preview-nav-second'), icon: monitor },
    { id: 'third', label: text('preview-nav-third') },
  ]);
  const switches = [
    { id: 'off', checked: false, disabled: false },
    { id: 'on', checked: true, disabled: false },
    { id: 'disabled-off', checked: false, disabled: true },
    { id: 'disabled-on', checked: true, disabled: true },
  ] as const;

  let collapsedSampleOpen = $state(false);
  let expandedSampleOpen = $state(true);
  let radio = $state('balanced');
  let disclosed = $state(false);
  let chosenMonitor = $state('first');
  // A portrait monitor beside a landscape one, the narrow panel turned clockwise.
  const monitorTiles = $derived([
    { id: 'second', label: text('preview-monitor-second'), left: 0, top: 0, width: 29.67, height: 100, rotation: 90 as const },
    { id: 'first', label: text('preview-monitor-first'), left: 29.67, top: 12.5, width: 70.33, height: 75, rotation: 0 as const },
  ]);
  let selection = $state('');
  let sliderValue = $state(45);
  let numberValue = $state(30);
  let dialogExample = $state<(typeof dialogExamples)[number]>();
  let dialogResult = $state<'close' | 'escape' | 'primary'>();
  let menuResult = $state<string>();
  let includeDisplays = $state(true);
  let includeTimers = $state(false);
  let profile = $state('balanced');
  const id = $props.id();
  const numberHelp = `${id}-number-help`;
  const percent = $derived(new Intl.NumberFormat(locale, { style: 'percent' }));

  const selectOptions = $derived([
    { value: 'balanced', label: text('preview-option-balanced') },
    { value: 'efficient', label: text('preview-option-efficient') },
    { value: 'unavailable', label: text('preview-option-unavailable'), disabled: true },
  ]);

  const menuItems = $derived([
    { id: 'options', label: text('preview-menu-options') },
    { id: 'unavailable', label: text('preview-menu-unavailable'), disabled: true },
    { id: 'preferences-divider', kind: 'separator' },
    { id: 'displays', kind: 'checkbox', label: text('preview-menu-displays'), checked: includeDisplays },
    { id: 'timers', kind: 'checkbox', label: text('preview-menu-timers'), checked: includeTimers },
    { id: 'profiles-divider', kind: 'separator' },
    { id: 'balanced', kind: 'radio', label: text('preview-option-balanced'), checked: profile === 'balanced' },
    { id: 'efficient', kind: 'radio', label: text('preview-option-efficient'), checked: profile === 'efficient' },
  ] as const);

  function requestMenuAction(id: string): void {
    if (id === 'displays') includeDisplays = !includeDisplays;
    if (id === 'timers') includeTimers = !includeTimers;
    if (id === 'balanced' || id === 'efficient') profile = id;
    const item = menuItems.find((item) => item.id === id);
    menuResult = item && 'label' in item ? item.label : undefined;
  }

  function restoreNotices(): void {
    for (const tone of tones) {
      open[tone] = true;
      reviewed[tone] = false;
    }
  }
</script>

{#snippet monitor()}
  <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <path d="M3.5 2A2.5 2.5 0 0 0 1 4.5v5A2.5 2.5 0 0 0 3.5 12h4v1.5h-2a.5.5 0 0 0 0 1h5a.5.5 0 0 0 0-1h-2V12h4A2.5 2.5 0 0 0 15 9.5v-5A2.5 2.5 0 0 0 12.5 2h-9ZM2 4.5A1.5 1.5 0 0 1 3.5 3h9A1.5 1.5 0 0 1 14 4.5v5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 9.5v-5Z" />
  </svg>
{/snippet}

<main {lang}>
  <h1>{text('preview-title')}</h1>

  <section>
    <h2>{text('preview-navigation')}</h2>
    <NavigationView
      label={text('preview-navigation')}
      items={navItems}
      {current}
      onSelect={(id) => (current = id)}
    />
  </section>

  <section>
    <h2>{text('preview-buttons')}</h2>
    {#each buttons as variant (variant)}
      <h3>{text(`preview-button-${variant}`)}</h3>
      <div class="examples">
        <Button {variant} onclick={() => (lastAction = variant)}>{text('preview-button-label')}</Button>
        <Button {variant} disabled>{text('preview-button-disabled')}</Button>
      </div>
    {/each}
    <p role="status" aria-atomic="true">
      {#if lastAction && lastAction !== 'card'}{text(`preview-button-invoked-${lastAction}`)}{/if}
    </p>
  </section>

  <section>
    <h2>{text('preview-cards')}</h2>
    <SettingsCard title={text('preview-card-plain')} />
    <SettingsCard
      title={text('preview-card-title')}
      description={text('preview-card-description')}
      icon={monitor}
    >
      {#snippet children(_titleId, descriptionId)}
        <Button aria-describedby={descriptionId} onclick={() => (lastAction = 'card')}>
          {text('preview-card-button')}
        </Button>
      {/snippet}
    </SettingsCard>
    <p role="status" aria-atomic="true">
      {#if lastAction === 'card'}{text('preview-card-invoked')}{/if}
    </p>
  </section>

  <section>
    <h2>{text('preview-switches')}</h2>
    {#each switches as sample (sample.id)}
      <SettingsCard
        title={text(`preview-switch-${sample.id}`)}
        description={sample.disabled ? text('preview-switch-disabled-description') : undefined}
      >
        {#snippet children(titleId, descriptionId)}
          <ToggleSwitch
            labelledBy={titleId}
            describedBy={descriptionId}
            checked={sample.checked}
            disabled={sample.disabled}
            onLabel={text('preview-switch-label-on')}
            offLabel={text('preview-switch-label-off')}
          />
        {/snippet}
      </SettingsCard>
    {/each}
  </section>

  <section>
    <RadioGroup
      title={text('preview-radio-title')}
      options={[
        { value: 'balanced', title: text('preview-option-balanced'), description: text('preview-radio-balanced') },
        { value: 'unavailable', title: text('preview-option-unavailable'), description: text('preview-radio-unavailable'), disabled: true },
        { value: 'efficient', title: text('preview-option-efficient'), description: text('preview-radio-efficient') },
      ]}
      value={radio}
      onRequestChange={(value) => { radio = value; }}
    />
  </section>

  <section>
    <h2>{text('preview-notices')}</h2>
    {#each tones as tone (tone)}
      <InfoBar
        {tone}
        title={text(`preview-notice-${tone}-title`)}
        message={reviewed[tone] ? text('preview-notice-reviewed') : text(`preview-notice-${tone}-message`)}
        open={open[tone]}
        dismiss={tone === 'critical' ? undefined : {
          label: text(`preview-notice-${tone}-dismiss`),
          onclick: () => {
            resetNotices?.focus();
            open[tone] = false;
          },
        }}
      >
        {#snippet action()}
          {#if tone === 'caution' || tone === 'critical'}
            <Button onclick={() => (reviewed[tone] = !reviewed[tone])}>
              {text('preview-notice-action')}
            </Button>
          {/if}
        {/snippet}
      </InfoBar>
    {/each}
    <div class="examples">
      <Button onclick={restoreNotices} bind:element={resetNotices}>
        {text('preview-notices-reset')}
      </Button>
    </div>
  </section>

  <section>
    <h2>{text('preview-expanders')}</h2>
    <SettingsExpander
      title={text('preview-expander-title')}
      description={text('preview-expander-description')}
      summary={text('preview-expander-summary')}
      icon={monitor}
      expanded={collapsedSampleOpen}
      onRequestExpanded={(expanded) => (collapsedSampleOpen = expanded)}
    >
      <p>{text('preview-expander-body')}</p>
    </SettingsExpander>
    <SettingsExpander
      title={text('preview-expander-open')}
      expanded={expandedSampleOpen}
      onRequestExpanded={(expanded) => (expandedSampleOpen = expanded)}
    >
      <Button onclick={() => (expandedSampleOpen = false)}>{text('preview-expander-collapse')}</Button>
    </SettingsExpander>
    <SettingsExpander title={text('preview-expander-disabled')} disabled onRequestExpanded={() => {}}>
      <p>{text('preview-expander-body')}</p>
    </SettingsExpander>
  </section>

  <section>
    <h2>{text('preview-disclosures')}</h2>
    <div>
      <DisclosureButton controls="{id}-disclosure" expanded={disclosed}
        onRequestExpanded={(value) => (disclosed = value)}>{text('preview-disclosure-title')}</DisclosureButton>
      <DisclosurePanel id="{id}-disclosure" expanded={disclosed}>
        <p>{text('preview-disclosure-body')}</p>
      </DisclosurePanel>
    </div>
  </section>

  <section>
    <h2 id="{id}-monitors">{text('preview-monitor-layouts')}</h2>
    <MonitorLayout labelledBy="{id}-monitors" ratio={3640 / 1920} tiles={monitorTiles}
      unplaced={[{ id: 'detached', label: text('preview-monitor-detached') }]}
      unplacedLabel={text('preview-monitor-unplaced')} selected={chosenMonitor}
      onSelect={(id) => (chosenMonitor = id)}>
      {#snippet commands()}
        <Button>{text('preview-monitor-identify')}</Button>
      {/snippet}
    </MonitorLayout>
  </section>

  <section>
    <h2>{text('preview-selects')}</h2>
    <Select
      label={text('preview-select-label')}
      value={selection}
      options={selectOptions}
      placeholder={text('preview-select-placeholder')}
      onRequestChange={(value) => (selection = value)}
    />
    <Select
      label={text('preview-select-disabled')}
      value="balanced"
      options={selectOptions}
      disabled
      onRequestChange={() => {}}
    />
  </section>

  <section>
    <h2>{text('preview-sliders')}</h2>
    <Slider
      label={text('preview-slider-label')}
      value={sliderValue}
      valueText={percent.format(sliderValue / 100)}
      min={0}
      max={100}
      step={5}
      pageSteps={4}
      onRequestChange={(value) => (sliderValue = value)}
    />
    <Slider
      label={text('preview-slider-disabled')}
      value={60}
      valueText={percent.format(0.6)}
      min={0}
      max={100}
      disabled
      onRequestChange={() => {}}
    />
  </section>

  <section>
    <h2>{text('preview-numbers')}</h2>
    <p id={numberHelp}>{text('preview-number-help')}</p>
    <NumberInput
      label={text('preview-number-label')}
      describedBy={numberHelp}
      value={numberValue}
      min={10}
      max={120}
      step={5}
      pageSteps={4}
      errorMessage={(issue) => text(`preview-number-error-${issue}`)}
      rejectionMessage={(issue) => text(`preview-number-rejected-${issue}`)}
      onRequestChange={(value) => (numberValue = value)}
    />
    <NumberInput
      label={text('preview-number-disabled')}
      value={30}
      min={10}
      max={120}
      step={5}
      disabled
      errorMessage={(issue) => text(`preview-number-error-${issue}`)}
      rejectionMessage={(issue) => text(`preview-number-rejected-${issue}`)}
      onRequestChange={() => {}}
    />
  </section>

  <section>
    <h2>{text('preview-dialogs')}</h2>
    <div class="examples">
      {#each dialogExamples as example (example)}
        <Button onclick={() => {
          dialogResult = undefined;
          dialogExample = example;
        }}>{text(`preview-dialog-open-${example}`)}</Button>
      {/each}
    </div>
    <Dialog
      open={!!dialogExample}
      size={dialogExample === 'wide' ? 'wide' : 'standard'}
      title={text('preview-dialog-title')}
      closeLabel={text('preview-dialog-close')}
      primary={dialogExample === 'review' ? undefined : {
        label: text('preview-dialog-primary'),
        disabled: dialogExample === 'wide',
      }}
      onRequestClose={(reason) => {
        dialogExample = undefined;
        dialogResult = reason;
      }}
    >
      <p>{text('preview-dialog-body')}</p>
      {#if dialogExample === 'wide'}
        <p>{text('preview-dialog-body-wide')}</p>
      {/if}
    </Dialog>
    <p role="status" aria-atomic="true">
      {#if dialogResult}{text(`preview-dialog-result-${dialogResult}`)}{/if}
    </p>
  </section>

  <section>
    <h2>{text('preview-menus')}</h2>
    <div class="examples">
      <PopupMenu label={text('preview-menu-label')} items={menuItems} onRequestAction={requestMenuAction} />
      <PopupMenu label={text('preview-menu-disabled')} items={menuItems} onRequestAction={requestMenuAction} disabled />
    </div>
    <p role="status" aria-atomic="true">{menuResult ?? ''}</p>
  </section>
</main>

<style>
  main {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-6);
    max-inline-size: var(--content-max);
    padding-block: var(--space-6);
    padding-inline: var(--space-4);
    overflow-wrap: anywhere;
  }

  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-2);
    min-inline-size: 0;
  }

  h1,
  h2,
  h3,
  p {
    margin-block: 0;
  }

  .examples {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
