<script lang="ts">
  import Button from '../components/Button.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import NavigationView from '../components/NavigationView.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { createBundle, resolve } from '../i18n.svelte';
  import enSource from '../../../../locales/en/ui-preview.ftl?raw';
  import frSource from '../../../../locales/fr/ui-preview.ftl?raw';

  let { locale }: { locale: 'en' | 'fr' } = $props();
  const english = createBundle('en', enSource);
  const french = createBundle('fr', frSource);

  function text(key: `preview-${string}`): string {
    return (locale === 'fr' ? resolve(french, key) : undefined) ?? resolve(english, key) ?? key;
  }

  let current = $state('first');
  let lastAction = $state<'standard' | 'accent' | 'subtle' | 'card'>();
  let resetNotices = $state<HTMLButtonElement>();
  let open = $state({ info: true, success: true, caution: true, critical: true });
  let reviewed = $state({ info: false, success: false, caution: false, critical: false });
  const buttons = ['standard', 'accent', 'subtle'] as const;
  const tones = ['info', 'success', 'caution', 'critical'] as const;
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

<main lang={locale}>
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
