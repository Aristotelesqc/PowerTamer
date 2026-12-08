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
  import { reasonKey, sectionNoticeKey } from './section-presentation';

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
  const simulated = $derived(snapshot?.capability.simulated === true ||
    snapshot?.observed_context.simulated === true || snapshot?.effective_tier_and_control.simulated === true);
  // Keep the numeric draft editors mounted during navigation and reconnect.
  const tiers = $derived($sections.snapshots.tiers);
  const sectionNotice = $derived(snapshot && sectionNoticeKey(snapshot));
  const reviewNotice = $derived(notice?.kind === 'uncertain' ? notice : undefined);
  const outcomeKeys = {
    not_dispatched: 'ui-patch-not-dispatched',
    not_persisted: 'ui-patch-not-persisted',
    persisted_apply_failed: 'ui-patch-persisted-apply-failed',
    uncertain: 'ui-patch-uncertain',
  };
  const outcomeKey = $derived(notice && notice.kind !== 'stale' && notice.kind !== 'rejected'
    ? outcomeKeys[notice.kind] : undefined);
  const pageNotice = $derived.by(() => {
    if ($sections.connection === 'disconnected' || $sections.connection === 'degraded') {
      return {
        title: t(outcomeKey ?? ($sections.connection === 'degraded' ? 'ui-invalid-baseline' : 'ui-disconnected')),
        message: t(snapshot ? 'ui-stale-settings' : outcomeKey ? 'ui-patch-reconnect-message' :
          $sections.connection === 'degraded' ? 'ui-invalid-baseline-message' : 'ui-disconnected-message'),
        tone: 'caution' as const, action: 'reconnect',
      };
    }
    if ($sections.connection === 'loading') {
      return { title: t('ui-loading'), message: snapshot ? t('ui-stale-settings') : undefined };
    }
    if (notice && (outcomeKey || notice.section === page)) {
      const fallback = outcomeKey ? `${outcomeKey}-message` : 'ui-patch-rejected-message';
      const message = notice.kind === 'stale' ? 'ui-patch-stale-message' :
        notice.code === 'out_of_bounds' ? 'ui-patch-bounds' :
        notice.code === 'invariant_violation' ? 'tiers-patch-gap' :
        reasonKey(notice.reason ?? notice.code, fallback);
      return {
        title: t(outcomeKey ?? `ui-patch-${notice.kind}`), message: t(message),
        tone: 'caution' as const, action: reviewNotice ? 'review' : undefined, dismissible: true,
      };
    }
    if (!snapshot) return { title: t('ui-section-missing') };
    if (sectionNotice) {
      const reason = reasonKey(snapshot.capability.unavailable_reason ?? snapshot.capability.owner_hint);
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
  let heading: HTMLHeadingElement;
  let main: HTMLElement;
  const drawerId = $props.id();
  const headingId = `${drawerId}-heading`;

  onMount(() => {
    const wide = matchMedia('(width >= 47.5rem)');
    const closeOnResize = () => {
      if (wide.matches && drawer.open) {
        closeDrawer(true);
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
      const setting = focused.closest<HTMLElement>('[data-setting]');
      void tick().then(() => {
        if (document.activeElement === document.body) {
          (setting?.checkVisibility() ? setting : heading).focus();
        }
      });
    }
  });

  async function selectPage(id: string): Promise<void> {
    const selected = settingsPages.find((entry) => entry === id);
    if (!selected) return;
    const changed = page !== selected;
    page = selected;
    if (drawer.open) {
      closeDrawer(changed);
      return;
    }
    await tick();
    heading.focus();
  }

  function closeDrawer(focusHeading = false): void {
    drawer.close();
    drawerOpen = false;
    if (focusHeading) {
      void tick().then(() => { if (!drawer.open) heading.focus(); });
    } else {
      menuButton?.focus();
    }
  }

  async function reviewWrite(): Promise<void> {
    if (!reviewNotice) return;
    const { section, field } = reviewNotice;
    await selectPage(section);
    main.querySelector<HTMLElement>(`[data-setting="${CSS.escape(field)}"]`)?.focus();
  }

  function openDrawer(): void {
    menuButton?.focus();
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
  <dialog id={drawerId} aria-label={t('ui-navigation')} closedby="any" bind:this={drawer}
    oncancel={(event) => { event.preventDefault(); closeDrawer(); }}
    onclose={() => { if (!drawer.open) drawerOpen = false; }}>
    <Button variant="subtle" onclick={() => closeDrawer()}>{t('ui-close-menu')}</Button>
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
          {:else if pageNotice?.action === 'review' && reviewNotice &&
              $sections.snapshots[reviewNotice.section]?.desired_settings.values[reviewNotice.field]}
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
