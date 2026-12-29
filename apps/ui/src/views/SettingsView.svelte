<script lang="ts">
  import { invoke, isTauri } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount, tick, untrack } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { cssTimeMs } from '../css-time';
  import Button from '../components/Button.svelte';
  import Icon from '../components/Icon.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import NavigationView from '../components/NavigationView.svelte';
  import { setLocale, t } from '../i18n.svelte';
  import { applyTheme } from '../theme';
  import { createSectionClient } from '../section-client';
  import { isSettingsPage, resolveRoutes, type ExplorationModule } from '../routes';
  import GeneralPage from './GeneralPage.svelte';
  import KeepAwakePage from './KeepAwakePage.svelte';
  import MonitorsPage from './MonitorsPage.svelte';
  import LightingPage from './LightingPage.svelte';
  import SectionReset from './SectionReset.svelte';
  import { DROWSY_FIELDS } from './tiers-presets';
  import StatusPage from './StatusPage.svelte';
  import TiersPage from './TiersPage.svelte';
  import { reasonKey, sectionNoticeKey, sectionNoticeMessageKey, themeOf } from './section-presentation';

  // initialPage and onPageChange exist for development hosts (the settings fixture
  // keeps the open page in its URL so RenderRail can reopen it); the app passes neither.
  let { systemLanguage, mockLaunch = false, exploration, initialPage, onPageChange }: {
    systemLanguage: string; mockLaunch?: boolean; exploration?: ExplorationModule;
    initialPage?: string; onPageChange?: (page: string | undefined) => void;
  } = $props();
  const client = createSectionClient({ invoke, listen });
  const sections = client.state;
  // Real and conformance windows list integrated pages only; the exploratory profile adds the proposed tree.
  // Launch identity supplies the title. The native bridge owns route admission.
  const epoch = $derived($sections.connection === 'connected'
    ? $sections.snapshots.status?.connection_epoch : undefined);
  let admittedEpoch = $state<string>();
  const admitted = $derived(epoch && epoch === admittedEpoch ? exploration : undefined);
  const routes = $derived(resolveRoutes(admitted));
  const items = $derived(routes.filter(({ parent }) => !parent).map(({ id, title, icon, group, kind }) => ({
    id, label: t(title), icon, group: group && t(group),
    badge: kind === 'exploratory' && exploration ? t(exploration.label) : undefined,
  })));

  // Only an integrated page can open first: an exploratory one needs an admitted session.
  let page = $state<string>(untrack(() => initialPage && isSettingsPage(initialPage) ? initialPage : 'status'));
  $effect(() => {
    const current = isSettingsPage(page) ? page : undefined;
    untrack(() => onPageChange?.(current));
  });
  const route = $derived(routes.find(({ id }) => id === page) ?? routes[0]!);
  const section = $derived(isSettingsPage(route.id) ? route.id : undefined);
  const navPage = $derived(route.parent ?? route.id);
  const SettingsNavigation = $derived(admitted && (route.id === 'general' || route.parent === 'general')
    ? admitted.SettingsNavigation : undefined);
  const settingsRoutes = $derived(routes.filter(({ id, parent }) => id === 'general' || parent === 'general'));
  const snapshot = $derived(section && $sections.snapshots[section]);
  const busy = $derived($sections.pending !== undefined || $sections.connection !== 'connected');
  const notice = $derived($sections.notice);
  const simulated = $derived(snapshot?.capability.simulated === true ||
    snapshot?.observed_context.simulated === true || snapshot?.effective_tier_and_control.simulated === true);
  // Keep the numeric draft editors mounted during navigation and reconnect.
  let handlingBatchValidation = $state(false);
  const tiers = $derived($sections.snapshots.tiers);
  const keepAwake = $derived($sections.snapshots.keepAwake);
  const onPageNotice = $derived((section && notice?.section === section) || (page === 'status' && notice?.section === 'keepAwake'));
  const sectionNotice = $derived(snapshot && sectionNoticeKey(snapshot));
  const reviewNotice = $derived(notice?.kind === 'uncertain' ? notice : undefined);
  const noticeKind = $derived(notice?.kind === 'not_persisted' && notice.code === 'revision_conflict'
    ? 'stale' : notice?.kind);
  const outcomeKeys = {
    not_dispatched: 'ui-patch-not-dispatched',
    not_persisted: 'ui-patch-not-persisted',
    persisted_apply_failed: 'ui-patch-persisted-apply-failed',
    uncertain: 'ui-patch-uncertain',
  };
  const outcomeKey = $derived(noticeKind && noticeKind !== 'stale' && noticeKind !== 'rejected'
    ? outcomeKeys[noticeKind] : undefined);
  const validationKey = $derived(notice?.kind === 'rejected' || notice?.kind === 'not_persisted'
    ? notice.code === 'out_of_bounds' ? 'ui-patch-bounds' :
      notice.code === 'invariant_violation' ? 'tiers-patch-gap' : undefined
    : undefined);
  const inlineBatchError = $derived(page === 'tiers' && handlingBatchValidation &&
    notice?.section === 'tiers' && notice.field === 'drowsy_dwell_sec' && !!validationKey);
  const pageNotice = $derived.by(() => {
    // Exploratory pages use the admitted session. Core notices belong to integrated sections.
    if (route.kind === 'exploratory') return undefined;
    if ($sections.connection === 'disconnected' || $sections.connection === 'degraded') {
      return {
        title: t(outcomeKey ?? ($sections.connection === 'degraded' ? 'ui-invalid-baseline' : 'ui-disconnected')),
        message: t(snapshot ? 'ui-stale-settings' : outcomeKey ? 'ui-patch-reconnect-message' :
          $sections.connection === 'degraded' ? 'ui-invalid-baseline-message' :
            __PT_EXPLORATION__ && mockLaunch ? 'ui-mock-disconnected-message' : 'ui-disconnected-message'),
        tone: 'caution' as const, action: 'reconnect',
      };
    }
    if ($sections.connection === 'loading') {
      return { title: t('ui-loading'), message: snapshot ? t('ui-stale-settings') : undefined };
    }
    if (notice && !inlineBatchError && (outcomeKey || onPageNotice)) {
      const fallback = outcomeKey ? `${outcomeKey}-message` : 'ui-patch-rejected-message';
      const message = noticeKind === 'stale' ? 'ui-patch-stale-message' :
        validationKey ?? reasonKey(notice.reason ?? (outcomeKey ? undefined : notice.code), fallback);
      return {
        title: t(outcomeKey ?? `ui-patch-${noticeKind}`), message: t(message),
        tone: 'caution' as const, action: reviewNotice ? 'review' : undefined, dismissible: true,
      };
    }
    if (!snapshot) return { title: t('ui-section-missing') };
    if (sectionNotice) {
      const message = sectionNoticeMessageKey(snapshot);
      return { title: t(sectionNotice), message: message && t(message), tone: 'caution' as const };
    }
  });
  const themeSetting = $derived($sections.snapshots.general?.desired_settings.values.theme?.value);
  const localeSetting = $derived($sections.snapshots.general?.desired_settings.values.locale?.value);

  let drawer: HTMLDialogElement;
  let drawerOpen = $state(false);
  let topBar: HTMLElement;
  let menuButton = $state<HTMLButtonElement>();
  let menuFocused = false;
  let heading: HTMLHeadingElement;
  let main: HTMLElement;
  const drawerId = $props.id();
  const headingId = `${drawerId}-heading`;

  $effect(() => {
    const module = exploration;
    const requested = epoch;
    if (!module || !requested) return;
    let current = true;
    void module.admit(requested).then((eligible) => {
      if (current && eligible) admittedEpoch = requested;
    });
    return () => {
      current = false;
      admittedEpoch = undefined;
      // An experimental route no longer exists after revocation. Return to Home
      // so the next connection cannot reopen the interrupted interaction.
      if (!isSettingsPage(page)) page = 'status';
    };
  });

  onMount(() => {
    // The shell layout rule below decides when the menu folds. When the menu comes back, after a
    // change of the window or of the text size, the top bar loses its box: close the drawer.
    const folded = new ResizeObserver(() => {
      if (topBar.checkVisibility()) {
        menuFocused = document.activeElement === menuButton;
        return;
      }
      if (drawer.open || drawerOpen || menuFocused) void closeDrawer();
      // When the focus leaves the hidden button, its blur sets the flag again.
      menuFocused = false;
    });
    folded.observe(topBar);
    void client.refresh();
    return () => {
      folded.disconnect();
      client.close();
    };
  });

  // A string, so the effect runs only when the theme to apply changes, not on every store
  // update. A core without `theme` must not keep a forced choice cached from an earlier run.
  const appliedTheme = $derived($sections.snapshots.general ? themeOf(themeSetting) : undefined);
  $effect(() => {
    if (appliedTheme) void applyTheme(appliedTheme);
  });

  $effect(() => {
    if (typeof localeSetting === 'string') {
      setLocale(localeSetting === 'system' ? systemLanguage : localeSetting);
    }
  });

  $effect(() => {
    const title = t(exploration?.windowTitle ?? (__PT_EXPLORATION__ && mockLaunch ? 'ui-window-title-simulated' : 'ui-window-title'));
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

  // Windows Settings refreshes the page on a navigation pane selection: the whole page, title
  // included, slides up into place as it fades in (motion.md: "Top-level pages slide up from
  // the bottom"). The first page and moves between a page and its subpages appear without it.
  const shownPage: { id?: string } = {};
  // The page entrance in flight. A newer selection restarts it from the page shown now.
  let entering: Animation[] = [];
  $effect(() => {
    const next = navPage;
    const previous = shownPage.id;
    shownPage.id = next;
    if (previous === undefined || previous === next) return;
    for (const animation of entering) animation.cancel();
    entering = [];
    if (prefersReducedMotion.current) return;
    const parts = main.querySelectorAll<HTMLElement>(':scope > .page-header, :scope > .rows');
    if (!parts.length) return;
    const token = getComputedStyle(main);
    const read = (name: string) => token.getPropertyValue(name).trim();
    const keyframes = [
      { opacity: 0, translate: `0 ${read('--page-enter-offset')}` },
      { opacity: 1, translate: '0 0' },
    ];
    const duration = cssTimeMs(read('--motion-duration-slow'));
    if (!(duration > 0)) return;
    const options = { duration, easing: read('--motion-ease-decelerate') };
    entering = [...parts].map((part) => part.animate(keyframes, options));
  });

  // Turning on reduced motion during a page entrance shows the page in place at once.
  $effect(() => {
    if (prefersReducedMotion.current) for (const animation of entering) animation.finish();
  });

  async function selectPage(id: string): Promise<void> {
    const selected = routes.find((entry) => entry.id === id)?.id;
    if (!selected) return;
    const changed = page !== selected;
    page = selected;
    if (drawer.open) {
      await closeDrawer(changed);
      return;
    }
    await tick();
    heading.focus();
  }

  async function closeDrawer(focusHeading = false): Promise<void> {
    drawer.close();
    drawerOpen = false;
    // Heading text changes with the page, so announce it after Svelte renders.
    if (focusHeading) await tick();
    if (!drawer.open) focusAfterDrawerClose(focusHeading);
  }

  function focusAfterDrawerClose(focusHeading = false): void {
    (focusHeading || !menuButton?.checkVisibility() ? heading : menuButton).focus();
  }

  function reconcileDrawerClose(): void {
    // A queued close event can arrive after an explicit close or a subsequent open.
    if (drawer.open || !drawerOpen) return;
    drawerOpen = false;
    const focused = document.activeElement;
    if (!focused || focused === document.body || drawer.contains(focused) || !focused.checkVisibility()) {
      focusAfterDrawerClose();
    }
  }

  function dismissDrawer(event: Event): void {
    // Escape and native light dismiss both request cancellation. Restore focus
    // in the same close path as selection, before the drawer's exit animation.
    event.preventDefault();
    void closeDrawer();
  }

  async function reviewWrite(): Promise<void> {
    if (!reviewNotice) return;
    const { section, field } = reviewNotice;
    await selectPage(section);
    main.querySelector<HTMLElement>(`[data-setting="${CSS.escape(field)}"]`)?.focus();
  }

  function leaveMenuButton(): void {
    // The browser takes the focus from a button that disappears before the page can see the new
    // layout: remember that the button had it.
    menuFocused = document.activeElement === menuButton || !menuButton?.checkVisibility();
  }

  function openDrawer(): void {
    if (drawer.open || !menuButton?.checkVisibility()) return;
    menuButton.focus();
    drawer.showModal();
    drawerOpen = true;
    drawer.querySelector<HTMLButtonElement>('[aria-current="page"]')?.focus();
  }
</script>

{#snippet hamburger()}
  <span class="pt-nav-icon"><Icon name="navigation" /></span>
{/snippet}

{#snippet simulatedNotice()}
  {#if __PT_EXPLORATION__ && mockLaunch && route.kind === 'integrated'}
    <InfoBar title={t('ui-simulated')} message={t('ui-simulated-message')} />
  {:else if __PT_EXPLORATION__ && simulated}
    <small title={t('ui-simulated-message')}>{t('ui-simulated')}</small>
  {/if}
{/snippet}

<div class="space">
  <div class="shell" data-settings-shell>
    <div class="navigation">
      <NavigationView label={t('ui-navigation')} {items} current={navPage} onSelect={selectPage} />
    </div>
    <div class="top-bar" bind:this={topBar}>
      <button class="pt-hamburger" type="button" bind:this={menuButton} aria-label={t('ui-menu')}
        aria-expanded={drawerOpen} aria-controls={drawerId} aria-haspopup="dialog" onclick={openDrawer}
        onfocus={() => { menuFocused = true; }} onblur={leaveMenuButton}>
        {@render hamburger()}
      </button>
    </div>
    <dialog class="pt-nav-drawer" id={drawerId} aria-label={t('ui-navigation')} closedby="any"
      bind:this={drawer} oncancel={dismissDrawer} onclose={reconcileDrawerClose}>
      <button class="pt-hamburger" type="button" aria-label={t('ui-close-menu')} onclick={() => closeDrawer()}>
        {@render hamburger()}
      </button>
      <NavigationView label={t('ui-navigation')} {items} current={navPage} onSelect={selectPage} />
    </dialog>

    <main aria-labelledby={headingId} bind:this={main}
      data-workspace={admitted?.widePages?.includes(route.id) ? 'wide' : undefined}>
      <div class="page-header">
        <h1 id={headingId} tabindex="-1" bind:this={heading} class={{ 'settings-title': !!SettingsNavigation }}>
          {#if SettingsNavigation}
            <!-- Reserve the tallest translated heading at this width and text scale. -->
            {#each settingsRoutes as destination (destination.id)}
              <span aria-hidden={destination.id !== route.id || undefined}>
                {t(destination.id === 'general' ? admitted?.applicationTitle ?? destination.title : destination.title)}
              </span>
            {/each}
          {:else}
            {t(route.title)}
          {/if}
        </h1>
        {#if !SettingsNavigation}{@render simulatedNotice()}{/if}
      </div>
      <div class="rows">
        {#if SettingsNavigation}
          <SettingsNavigation current={route.id}
            open={(id) => void selectPage(id)} />
          {@render simulatedNotice()}
        {/if}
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
        {#if admitted && epoch}
          {#key epoch}
            <admitted.Scope {epoch}>
              {#if route.kind === 'exploratory'}
                {#if route.id === 'activity'}
                  <admitted.Observation {epoch} />
                {:else}
                  <admitted.Page {route} {epoch} open={(id) => void selectPage(id)} />
                {/if}
              {/if}
            </admitted.Scope>
          {/key}
        {/if}
        {#if route.kind === 'exploratory'}
          <!-- exploratory pages render above -->
        {:else if snapshot}
          {#if page === 'status'}
            {#if admitted && epoch}
              {#key epoch}
                <admitted.Observation {epoch} view="notice" openActivity={() => void selectPage('activity')} />
              {/key}
            {/if}
            <StatusPage {snapshot} {keepAwake} {busy} patch={client.patch} />
            {#if admitted && epoch}
              {#key epoch}
                <admitted.Dashboard {epoch} {keepAwake} navigate={(id) => void selectPage(id)} />
              {/key}
            {/if}
          {:else if page === 'general'}
            <GeneralPage {snapshot} {busy} action={client.action} patch={client.patch} showAbout={!admitted} showUpdates={!admitted} />
            <SectionReset {snapshot} {busy} patchMany={client.patchMany} items={[
              { title: t('general-language'), fields: ['locale'], action: 'general.set_locale' },
              { title: t('general-theme'), fields: ['theme'], action: 'general.set_theme' },
              ...(snapshot.actions.find(({ action_id }) => action_id === 'general.set_tray_enabled')?.unavailable_reason ===
                  'tray_visibility_unimplemented' ? [] : [
                { title: t('general-tray-icon'), fields: ['tray_icon_enabled'], action: 'general.set_tray_enabled' },
              ]),
              ...(admitted ? [] : [{ title: t('general-updates-mode'), fields: ['update_mode'], action: 'updates.set_mode' }]),
            ]} />
          {:else if page === 'monitors'}
            <MonitorsPage {snapshot} {busy} patch={client.patch} />
          {:else if page === 'lighting'}
            <LightingPage {snapshot} {busy} patch={client.patch} action={client.action} />
          {:else if page === 'keepAwake'}
            <KeepAwakePage {snapshot} {busy} patch={client.patch} />
            <SectionReset {snapshot} {busy} patchMany={client.patchMany} items={[
              { title: t('keep-awake-enabled'), fields: ['enabled'], action: 'keepAwake.set_enabled' },
            ]} />
          {/if}
        {/if}
        {#if tiers}
          <div hidden={page !== 'tiers' || !snapshot}>
            <div class="rows">
              <TiersPage snapshot={tiers} {busy} {notice} patch={client.patch} patchMany={client.patchMany}
                bind:handlingBatchValidation />
              <SectionReset snapshot={tiers} {busy} patchMany={client.patchMany} items={[
                {
                  title: t('tiers-enabled'), fields: ['enabled'], action: 'tiers.set_enabled',
                  note: (current) => current.desired_settings.values.enabled?.value === false
                    ? t('ui-section-reset-tiers-enabled') : undefined,
                },
                { title: t('tiers-away-idle'), fields: ['away_idle_override_sec'] },
                { title: t('tiers-drowsy-preset'), fields: DROWSY_FIELDS },
              ]} />
            </div>
          </div>
        {/if}
      </div>
    </main>
  </div>
</div>

<style>
  /* The room that the window gives to the menu and the page. */
  .space {
    container: shell-space / inline-size;
  }

  .shell {
    display: grid;

    /* Give the page room first. Bound the space beside the menu on ultrawide displays. */
    grid-template-columns:
      clamp(var(--nav-width), 100% - var(--content-max), var(--nav-width) + 2 * var(--space-9))
      minmax(0, 1fr);
    align-items: start;
  }

  .navigation {
    position: sticky;
    inset-block-start: 0;
    box-sizing: border-box;
    max-block-size: 100dvb;
    overflow: auto;
    padding: var(--space-1);
  }

  .top-bar {
    display: none;
    padding: var(--space-1);
  }

  main {
    box-sizing: border-box;
    inline-size: 100%;
    max-inline-size: var(--content-max);
    justify-self: center;
    padding-inline: var(--space-9);
    padding-block: var(--space-6) var(--space-10);
  }

  main[data-workspace="wide"] {
    max-inline-size: none;
  }

  .page-header {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-2);
    margin-block-end: var(--space-4);
  }

  main[data-workspace="wide"] .page-header {
    margin-block-end: var(--space-2);
  }

  h1 {
    margin-block: 0;
    overflow-wrap: anywhere;
  }

  .settings-title {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    inline-size: 100%;
  }

  .settings-title span {
    grid-area: 1 / 1;
  }

  .settings-title [aria-hidden="true"] {
    visibility: hidden;
  }

  .rows {
    display: grid;
    gap: var(--space-1);
  }

  /* The menu and the page grow with the text, so the menu folds sooner with larger text: under 760 px
     of window at 100 %, 1520 px at 200 %. The container leaves out the scrollbar, usually 15 px and up
     to 15.5 px once rounded to the pixels of the screen. */
  @container shell-space (inline-size < calc(47.5rem - 15.5px)) {
    .shell {
      grid-template-columns: minmax(0, 1fr);
    }

    .navigation {
      display: none;
    }

    .top-bar {
      display: block;
    }

    main {
      padding-inline: var(--space-4);
    }
  }
</style>
