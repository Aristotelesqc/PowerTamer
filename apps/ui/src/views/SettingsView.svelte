<script lang="ts">
  import { invoke, isTauri } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount, tick } from 'svelte';
  import Button from '../components/Button.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import NavigationView from '../components/NavigationView.svelte';
  import { setLocale, t } from '../i18n.svelte';
  import { createSectionClient, settingsPages, type SettingsPage } from '../section-client';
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
  const busy = $derived($sections.pending !== undefined);
  const notice = $derived($sections.notice);
  const simulated = $derived(snapshot?.capability.simulated === true ||
    snapshot?.observed_context.simulated === true || snapshot?.effective_tier_and_control.simulated === true);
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
  const patchMessage = $derived(notice?.kind !== 'rejected' ? undefined :
    notice.code === 'out_of_bounds' ? 'ui-patch-bounds' :
    notice.code === 'invariant_violation' ? 'tiers-patch-gap' : 'ui-patch-rejected-message');
  const localeSetting = $derived($sections.snapshots.general?.desired_settings.values.locale?.value);

  let drawer: HTMLDialogElement;
  let drawerOpen = $state(false);
  let heading: HTMLHeadingElement;
  let main: HTMLElement;
  const drawerId = $props.id();
  const headingId = `${drawerId}-heading`;

  onMount(() => {
    const wide = matchMedia('(width >= 47.5rem)');
    const closeOnResize = () => {
      if (wide.matches && drawer.open) {
        drawer.close();
        heading.focus();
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
        if (!focused.isConnected && document.activeElement === document.body) heading.focus();
      });
    }
  });

  async function selectPage(id: string): Promise<void> {
    const selected = settingsPages.find((entry) => entry === id);
    if (!selected) return;
    if (drawer.open) drawer.close();
    page = selected;
    await tick();
    heading.focus();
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
    <Button variant="subtle" aria-expanded={drawerOpen} aria-controls={drawerId} onclick={openDrawer}>
      {t('ui-menu')}
    </Button>
  </div>
  <dialog id={drawerId} aria-label={t('ui-navigation')} closedby="any" bind:this={drawer}
    onclose={() => (drawerOpen = drawer.open)}>
    <Button variant="subtle" onclick={() => drawer.close()}>{t('ui-close-menu')}</Button>
    <NavigationView label={t('ui-navigation')} {items} current={page} onSelect={selectPage} />
  </dialog>

  <main aria-labelledby={headingId} bind:this={main}>
    <h1 id={headingId} tabindex="-1" bind:this={heading}>{t(titles[page])}</h1>
    <div class="rows">
      <InfoBar open={$sections.connection === 'disconnected'} tone="caution"
        title={t('ui-disconnected')} message={t('ui-disconnected-message')}>
        {#snippet action()}
          <Button aria-disabled={busy || undefined} onclick={() => { void client.refresh(); }}>
            {t('ui-reconnect')}
          </Button>
        {/snippet}
      </InfoBar>
      <InfoBar open={$sections.connection === 'loading'} title={t('ui-loading')} />
      <InfoBar open={$sections.connection === 'connected' && !snapshot} title={t('ui-section-missing')} />
      <InfoBar open={simulated} title={t('ui-simulated')} message={t('ui-simulated-message')} />
      <InfoBar open={sectionNotice !== undefined} tone="caution"
        title={sectionNotice ? t(sectionNotice) : ''}
        message={sectionNotice && reasonKey(snapshot?.capability.unavailable_reason) !== 'ui-reason-read-only'
          ? t(reasonKey(snapshot?.capability.unavailable_reason)) : undefined} />
      <InfoBar open={notice?.kind === 'interrupted' || notice?.section === page} tone="caution"
        title={notice ? t(`ui-patch-${notice.kind}`) : ''}
        message={notice?.kind === 'stale' ? t('ui-patch-stale-message') :
          notice?.kind === 'interrupted' ? t('ui-patch-interrupted-message') :
          patchMessage ? t(patchMessage) : undefined}
        dismiss={{ label: t('ui-dismiss-notice'), onclick: client.dismissNotice }} />
      {#if snapshot}
        {#if page === 'status'}
          <StatusPage {snapshot} />
        {:else if page === 'general'}
          <GeneralPage {snapshot} {busy} patch={client.patch} />
        {:else if page === 'keepAwake'}
          <KeepAwakePage {snapshot} {busy} patch={client.patch} />
        {:else}
          <TiersPage {snapshot} {busy} patch={client.patch} />
        {/if}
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
    border-block-width: 0;
    border-inline-start-width: 0;
    overscroll-behavior: contain;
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

  h1 {
    margin-block-end: var(--space-4);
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
