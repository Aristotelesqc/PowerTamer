<script lang="ts">
  import type { IconName } from '../icons';
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';

  type Item = { id: string } & (
    | { kind: 'separator' }
    | ({ label: string; disabled?: boolean } & (
      | { kind?: 'action'; checked?: never }
      | { kind: 'checkbox' | 'radio'; checked: boolean }
    ))
  );

  interface Props {
    label: string;
    items: readonly Item[];
    variant?: 'standard' | 'accent' | 'subtle';
    compact?: boolean;
    iconOnly?: boolean;
    leadingIcon?: IconName;
    disabled?: boolean;
    onRequestAction: (id: string) => void;
  }

  let {
    label, items, variant = 'standard', compact = false, iconOnly = false,
    leadingIcon, disabled = false, onRequestAction,
  }: Props = $props();
  const id = $props.id();
  const triggerId = `${id}-trigger`;
  let trigger = $state<HTMLButtonElement>();
  let menu = $state<HTMLDivElement>();
  let expanded = $state(false);
  let openAtEnd = false;
  const unavailable = $derived(disabled || !items.some((item) => item.kind !== 'separator'));
  const hasMarks = $derived(items.some((item) => item.kind === 'checkbox' || item.kind === 'radio'));

  function menuItems(): HTMLButtonElement[] {
    return Array.from(menu?.querySelectorAll<HTMLButtonElement>('.pt-menu-item') ?? []);
  }

  function beforeToggle(event: ToggleEvent): void {
    expanded = event.newState === 'open';
    if (!expanded) return;
    const fromEnd = openAtEnd;
    openAtEnd = false;
    queueMicrotask(() => {
      if (!menu?.matches(':popover-open')) return;
      menuItems().at(fromEnd ? -1 : 0)?.focus();
    });
  }

  function onTriggerKey(event: KeyboardEvent): void {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const fromEnd = event.key === 'ArrowUp';
    if (menu?.matches(':popover-open')) menuItems().at(fromEnd ? -1 : 0)?.focus();
    else {
      openAtEnd = fromEnd;
      trigger?.click();
    }
  }

  function closeToTrigger(): void {
    menu?.hidePopover();
    trigger?.focus();
  }

  function onMenuKey(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
    if (event.key === 'Escape' || event.key === 'Tab') {
      if (event.key === 'Escape') event.preventDefault();
      // Continue normal tab order from the invoking button.
      closeToTrigger();
      return;
    }

    const buttons = menuItems();
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    let next: HTMLButtonElement | undefined;
    switch (event.key) {
      case 'ArrowDown':
        next = buttons[(current + 1) % buttons.length];
        break;
      case 'ArrowUp':
        next = buttons.at(current <= 0 ? -1 : current - 1);
        break;
      case 'Home':
        next = buttons[0];
        break;
      case 'End':
        next = buttons.at(-1);
        break;
      default: {
        if (event.key === ' ' || Array.from(event.key).length !== 1) return;
        const locale = menu?.closest<HTMLElement>('[lang]')?.lang || undefined;
        const collator = new Intl.Collator(locale, { usage: 'search', sensitivity: 'base' });
        const following = [...buttons.slice(current + 1), ...buttons.slice(0, current + 1)];
        next = following.find((button) =>
          collator.compare(Array.from(button.querySelector('.pt-menu-label')?.textContent.trim() ?? '')[0] ?? '', event.key) === 0,
        );
      }
    }

    event.preventDefault();
    next?.focus();
  }

  $effect(() => {
    if (unavailable && menu?.matches(':popover-open')) menu.hidePopover();
  });
</script>

<div class="pt-menu-anchor" data-compact={compact ? 'true' : undefined}>
  <Button
    id={triggerId}
    bind:element={trigger}
    {variant}
    disabled={unavailable}
    aria-label={iconOnly ? label : undefined}
    popovertarget={id}
    aria-haspopup="menu"
    aria-expanded={expanded}
    aria-controls={id}
    onkeydown={onTriggerKey}
  >
    {#if iconOnly}
      <span class="pt-menu-icon"><Icon name="more" /></span>
    {:else}
      <span class="pt-menu-trigger-content">
        {#if leadingIcon}<span class="pt-menu-icon"><Icon name={leadingIcon} /></span>{/if}
        <span class="pt-menu-label">{label}</span>
        <span class="pt-menu-chevron"><Icon name="chevron-down" /></span>
      </span>
    {/if}
  </Button>

  <div
    class="pt-menu"
    {id}
    role="menu"
    tabindex="-1"
    aria-labelledby={triggerId}
    popover="auto"
    bind:this={menu}
    onbeforetoggle={beforeToggle}
    onkeydown={onMenuKey}
  >
    {#each items as item (item.id)}
      {#if item.kind === 'separator'}
        <div class="pt-menu-separator" role="separator"></div>
      {:else}
        <button
          class="pt-menu-item"
          type="button"
          role={item.kind === 'checkbox' ? 'menuitemcheckbox' : item.kind === 'radio' ? 'menuitemradio' : 'menuitem'}
          aria-checked={item.checked}
          aria-disabled={item.disabled || undefined}
          tabindex="-1"
          onclick={() => {
            if (item.disabled) return;
            closeToTrigger();
            onRequestAction(item.id);
          }}
        >
          {#if hasMarks}
            <span class="pt-menu-mark">{#if item.checked}<Icon name="checkmark" />{/if}</span>
          {/if}
          <span class="pt-menu-label">{item.label}</span>
        </button>
      {/if}
    {/each}
  </div>
</div>
