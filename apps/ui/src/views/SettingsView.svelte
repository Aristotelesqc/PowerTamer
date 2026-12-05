<script lang="ts">
  import { invoke, isTauri } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount, tick } from 'svelte';
  import Button from '../components/Button.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import NavigationView from '../components/NavigationView.svelte';
  import { setLocale, t } from '../i18n.svelte';
  import { createSectionClient, settingsPages, type SectionSnapshot, type SettingsPage } from '../section-client';
  import GeneralPage from './GeneralPage.svelte';
  import KeepAwakePage from './KeepAwakePage.svelte';
  import StatusPage from './StatusPage.svelte';
  import TiersPage from './TiersPage.svelte';
  import { reasonKey } from './section-presentation';

  let { systemLanguage }: { systemLanguage: string } = $props();
  const client = createSectionClient({ invoke, listen });
  const sections = client.state;
  const titles = {
    status: 'status-title',
    general: 'general-title',
    keepAwake: 'keep-awake-title',
    tiers: 'tiers-title',
  };
  const items = $derived(settingsPages.map((id) => ({ id, label: t(titles[id]) })));

  let page = $state<SettingsPage>('status');
  const snapshot = $derived($sections.snapshots[page]);
  const busy = $derived($sections.pending !== undefined || $sections.connection !== 'connected');
  const notice = $derived($sections.notice);
  let lastSimulated = $state(false);
  const simulated = $derived(snapshot ? snapshot.capability.simulated === true ||
    snapshot.observed_context.simulated === true || snapshot.effective_tier_and_control.simulated === true :
    lastSimulated);
  // Keep the numeric draft editors mounted during navigation and reconnect.
  let lastTiers = $state.raw<SectionSnapshot>();
  const tiers = $derived($sections.snapshots.tiers ?? lastTiers);
  const scenario = $derived(snapshot?.observed_context.scenario);
  const sectionNotice = $derived.by(() => {
    switch (scenario) {
      case 'degraded': return 'ui-section-degraded';
      case 'unsupported': return 'ui-section-unsupported';
      case 'conflict': return 'ui-section-conflict';
      case 'unknown': return 'ui-section-unknown';
      default: return snapshot?.capability.write_role === 'unsupported' ? 'ui-section-unsupported' : undefined;
    }
  });
  const writeOutcome = $derived(notice?.kind === 'uncertain' || notice?.kind === 'not_dispatched' ? notice : undefined);
  const writeOutcomeKey = $derived(writeOutcome?.kind === 'uncertain'
    ? 'ui-patch-uncertain' : 'ui-patch-not-dispatched');
  const pageNotice = $derived.by(() => {
    if ($sections.connection === 'disconnected') {
      return {
        title: writeOutcome ? t(writeOutcomeKey) : t('ui-disconnected'),
        message: t(writeOutcome ? 'ui-patch-reconnect-message' : 'ui-disconnected-message'),
        tone: 'caution' as const, action: 'reconnect',
      };
    }
    if ($sections.connection === 'loading') return { title: t('ui-loading') };
    if (writeOutcome) {
      return {
        title: t(writeOutcomeKey), message: t(`${writeOutcomeKey}-message`),
        tone: 'caution' as const, action: 'review', dismissible: true,
      };
    }
    if (!snapshot) return { title: t('ui-section-missing') };
    if (notice?.section === page) {
      const message = notice.kind === 'stale' ? 'ui-patch-stale-message' :
        notice.code === 'out_of_bounds' ? 'ui-patch-bounds' :
        notice.code === 'invariant_violation' ? 'tiers-patch-gap' : 'ui-patch-rejected-message';
      return { title: t(`ui-patch-${notice.kind}`), message: t(message), tone: 'caution' as const, dismissible: true };
    }
    if (sectionNotice) {
      const reason = reasonKey(snapshot.capability.unavailable_reason);
      return {
        title: t(sectionNotice), message: reason === 'ui-reason-read-only' ? undefined : t(reason),
        tone: 'caution' as const,
      };
    }
  });
  const localeSetting = $derived($sections.snapshots.general?.desired_settings.values.locale?.value);

  let drawer: HTMLDialogElement;
  let drawerOpen = $state(false);
  let menuButton = $state<HTMLButtonElement>();
  let focusHeadingOnClose = false;
  let heading: HTMLHeadingElement;
  let main: HTMLElement;
  const drawerId = $props.id();
  const headingId = `${drawerId}-heading`;

  onMount(() => {
    const wide = matchMedia('(width >= 47.5rem)');
    const closeOnResize = () => {
      if (wide.matches && drawer.open) {
        focusHeadingOnClose = true;
        drawer.close();
      }
    };
    wide.addEventListener('change', closeOnResize);
    void client.refresh();
    return () => {
      wide.removeEventListener('change', closeOnResize);
      client.close();
    };
  });

  $effect(() => {
    if ($sections.snapshots.tiers) lastTiers = $sections.snapshots.tiers;
    if (snapshot) lastSimulated = snapshot.capability.simulated === true ||
      snapshot.observed_context.simulated === true || snapshot.effective_tier_and_control.simulated === true;
  });

  $effect(() => {
    if (typeof localeSetting === 'string') {
      setLocale(localeSetting === 'system' ? systemLanguage : localeSetting);
    }
  });

  $effect(() => {
    const title = t('ui-window-title');
    document.title = title;
    if (isTauri()) {
      void getCurrentWindow().setTitle(title).catch((error: unknown) => {
        console.error('UI_TITLE_UPDATE_FAILED', error);
      });
    }
  });

  $effect.pre(() => {
    // If a confirmed update removes a focused control, keep focus in the page.
    void snapshot;
    void $sections.connection;
    void notice;
    const focused = document.activeElement;
    if (focused && main?.contains(focused)) {
      void tick().then(() => {
        if (document.activeElement === document.body) heading.focus();
      });
    }
  });

  async function selectPage(id: string): Promise<void> {
    const selected = settingsPages.find((entry) => entry === id);
    if (!selected) return;
    const changed = page !== selected;
    page = selected;
    if (drawer.open) {
      focusHeadingOnClose = changed;
      drawer.close();
      return;
    }
    await tick();
    heading.focus();
  }

  async function closeDrawer(): Promise<void> {
    if (drawer.open) return;
    drawerOpen = false;
    const focusHeading = focusHeadingOnClose;
    focusHeadingOnClose = false;
    await tick();
    if (!drawer.open) (focusHeading ? heading : menuButton)?.focus();
  }

  async function reviewWrite(): Promise<void> {
    if (!writeOutcome) return;
    const { section, field } = writeOutcome;
    await selectPage(section);
    main.querySelector<HTMLElement>(`[data-setting="${CSS.escape(field)}"]`)?.focus();
  }

  function openDrawer(): void {
    drawer.showModal();
    drawerOpen = true;
    drawer.querySelector<HTMLButtonElement>('[aria-current="page"]')?.focus();
  }
</script>

<div class="shell">
  <div class="navigation">
    <NavigationView label={t('ui-navigation')} {items} current={page} onSelect={selectPage} />
  </div>
  <div class="menu">
    <Button bind:element={menuButton} variant="subtle" aria-expanded={drawerOpen}
      aria-controls={drawerId} onclick={openDrawer}>
      {t('ui-menu')}
    </Button>
  </div>
  <dialog id={drawerId} aria-label={t('ui-navigation')} closedby="any" bind:this={drawer} onclose={closeDrawer}>
    <Button variant="subtle" onclick={() => drawer.close()}>{t('ui-close-menu')}</Button>
    <NavigationView label={t('ui-navigation')} {items} current={page} onSelect={selectPage} />
  </dialog>

  <main aria-labelledby={headingId} bind:this={main}>
    <div class="page-header">
      <h1 id={headingId} tabindex="-1" bind:this={heading}>{t(titles[page])}</h1>
      {#if simulated}<small title={t('ui-simulated-message')}>{t('ui-simulated')}</small>{/if}
    </div>
    <div class="rows">
      <InfoBar open={!!pageNotice} title={pageNotice?.title ?? ''} tone={pageNotice?.tone}
        message={pageNotice?.message}
        dismiss={pageNotice?.dismissible ? { label: t('ui-dismiss-notice'), onclick: client.dismissNotice } : undefined}>
        {#snippet action()}
          {#if pageNotice?.action === 'reconnect'}
            <Button aria-disabled={$sections.pending !== undefined || undefined}
              onclick={() => { void client.refresh(); }}>
              {t('ui-reconnect')}
            </Button>
          {:else if pageNotice?.action === 'review' && writeOutcome &&
              $sections.snapshots[writeOutcome.section]?.desired_settings.values[writeOutcome.field]}
            <Button onclick={reviewWrite}>{t('ui-review-current-value')}</Button>
          {/if}
        {/snippet}
      </InfoBar>
      {#if snapshot}
        {#if page === 'status'}
          <StatusPage {snapshot} />
        {:else if page === 'general'}
          <GeneralPage {snapshot} {busy} patch={client.patch} />
        {:else if page === 'keepAwake'}
          <KeepAwakePage {snapshot} {busy} patch={client.patch} />
        {/if}
      {/if}
      {#if tiers}
        <div hidden={page !== 'tiers' || !snapshot}>
          <div class="rows">
            <TiersPage snapshot={tiers} {busy} patch={client.patch} />
          </div>
        </div>
      {/if}
    </div>
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: start;
    gap: var(--space-6);
    padding: var(--space-6);
  }

  .navigation {
    position: sticky;
    inset-block-start: var(--space-6);
    max-block-size: calc(100dvb - var(--space-6) - var(--space-6));
    overflow: auto;
    padding: var(--space-1);
  }

  .menu {
    display: none;
  }

  dialog {
    position: fixed;
    inset-block: 0;
    inset-inline: 0 auto;
    box-sizing: border-box;
    inline-size: min(var(--nav-width), 100%);
    block-size: 100%;
    max-inline-size: 100%;
    max-block-size: 100%;
    margin: 0;
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-block-width: 0;
    border-inline-start-width: 0;
    background-color: var(--surface-dialog);
    color: var(--text-primary);
    overscroll-behavior: contain;
  }

  dialog::backdrop {
    background-color: var(--surface-scrim);
  }

  dialog[open] {
    display: grid;
    justify-items: start;
    align-content: start;
    gap: var(--space-4);
  }

  main {
    max-inline-size: var(--content-max);
  }

  .page-header {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-2);
    margin-block-end: var(--space-4);
  }

  h1 {
    margin-block: 0;
    overflow-wrap: anywhere;
  }

  .rows {
    display: grid;
    gap: var(--space-1);
  }

  @media (width < 47.5rem) {
    .shell {
      grid-template-columns: minmax(0, 1fr);
      gap: var(--space-4);
      padding: var(--space-4);
    }

    .navigation {
      display: none;
    }

    .menu {
      display: block;
    }
  }
</style>
