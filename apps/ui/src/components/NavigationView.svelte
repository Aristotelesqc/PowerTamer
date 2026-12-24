<script lang="ts">
  import type { Snippet } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { cssTimeMs } from '../css-time';

  interface Item {
    id: string;
    label: string;
    disabled?: boolean;
    /** Heading shared by consecutive items. Items without one form an unlabelled list. */
    group?: string;
    /** Short tag after the label, for example to mark exploratory destinations. */
    badge?: string;
    icon?: Snippet | string;
  }

  interface Props {
    label: string;
    items: readonly Item[];
    current?: string;
    onSelect: (id: string) => void;
  }

  let { label, items, current, onSelect }: Props = $props();
  const headingBase = $props.id();
  let focused = $state<string>();
  const segments = $derived(items.reduce<{ group?: string; items: Item[] }[]>((all, item) => {
    const last = all.at(-1);
    if (last && last.group === item.group) last.items.push(item);
    else all.push({ group: item.group, items: [item] });
    return all;
  }, []));
  const enabledItems = $derived(items.filter((item) => !item.disabled));
  const tabStop = $derived(
    enabledItems.find((item) => item.id === focused)?.id ??
      enabledItems.find((item) => item.id === current)?.id ??
      enabledItems[0]?.id,
  );

  let nav: HTMLElement;
  // The first selection has no previous pill to move from, so it appears without motion.
  const shown: { id?: string } = {};
  // The pill animation in flight, if any. A new selection replaces it, like WinUI's
  // OnAnimationComplete, so the pill always settles on the item that is selected now.
  let moving: Animation | undefined;

  $effect(() => {
    const next = current;
    const previous = shown.id;
    shown.id = next;
    if (previous === undefined || next === undefined || previous === next) return;
    moving?.cancel();
    moving = prefersReducedMotion.current ? undefined : moveIndicator(previous, next);
  });

  // Turning on reduced motion during a move puts the pill at rest on the selected item at once.
  $effect(() => {
    if (prefersReducedMotion.current) moving?.finish();
  });

  // NavigationView.cpp AnimateSelectionChanged: between items in the same column, the pill
  // stretches toward the new item, then shrinks onto it. The far edge stays fixed in both phases.
  function moveIndicator(from: string, to: string): Animation | undefined {
    const item = (id: string) => nav.querySelector<HTMLElement>(`[data-route-id="${CSS.escape(id)}"]`);
    const source = item(from);
    const target = item(to);
    if (!source || !target || !target.checkVisibility()) return undefined;
    const before = source.getBoundingClientRect();
    const after = target.getBoundingClientRect();
    const height = Number.parseFloat(getComputedStyle(target, '::before').blockSize);
    const distance = before.top + before.height / 2 - (after.top + after.height / 2);
    // Items at another depth scale out and in (PlayIndicatorNonSameLevelAnimations); there are none here.
    if (before.left !== after.left || !height || Math.abs(distance) < 1) return undefined;

    const token = getComputedStyle(nav);
    const read = (name: string) => token.getPropertyValue(name).trim();
    const duration = cssTimeMs(read('--motion-duration-indicator'));
    const stretch = cssTimeMs(read('--motion-duration-indicator-stretch')) / duration;
    if (!(duration > 0) || !(stretch > 0 && stretch < 1)) return undefined;
    const start = `0 ${distance}px`;
    const stretched = `1 ${(Math.abs(distance) + height) / height}`;
    return target.animate([
      { offset: 0, translate: start, scale: '1 1', easing: read('--motion-ease-indicator-stretch') },
      { offset: stretch, translate: distance < 0 ? start : '0 0', scale: stretched, easing: read('--motion-ease-indicator-settle') },
      { offset: 1, translate: '0 0', scale: '1 1' },
    ], { duration, pseudoElement: '::before' });
  }

  function moveFocus(event: KeyboardEvent & { currentTarget: HTMLButtonElement }): void {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return;

    const list = event.currentTarget.closest('nav');
    if (!list) return;
    const buttons = Array.from(list.querySelectorAll<HTMLButtonElement>('.pt-nav-item:enabled'));
    const index = buttons.indexOf(event.currentTarget);
    const last = buttons.length - 1;
    const target = {
      ArrowUp: Math.max(index - 1, 0),
      ArrowDown: Math.min(index + 1, last),
      Home: 0,
      End: last,
    }[event.key];

    if (target === undefined || target === index) return;
    event.preventDefault();
    buttons[target]?.focus();
  }

  function leaveList(event: FocusEvent & { currentTarget: HTMLButtonElement }): void {
    if (event.relatedTarget instanceof Node &&
        event.currentTarget.closest('nav')?.contains(event.relatedTarget)) return;
    focused = undefined;
  }
</script>

<nav class="pt-nav" aria-label={label} bind:this={nav}>
  {#each segments as segment, index (index)}
  {#if segment.group}<p class="pt-nav-heading" id="{headingBase}-{index}">{segment.group}</p>{/if}
  <ul class="pt-nav-list" role="list" aria-labelledby={segment.group ? `${headingBase}-${index}` : undefined}>
    {#each segment.items as item (item.id)}
      <li>
        <button
          class="pt-nav-item"
          type="button"
          disabled={item.disabled}
          tabindex={item.id === tabStop ? 0 : -1}
          aria-current={item.id === current ? 'page' : undefined}
          data-route-id={item.id}
          onfocus={() => (focused = item.id)}
          onblur={leaveList}
          onkeydown={moveFocus}
          onclick={() => onSelect(item.id)}
        >
          {#if item.icon}
            <span class={['pt-nav-icon', typeof item.icon === 'string' && 'pt-nav-glyph']} aria-hidden="true">
              {#if typeof item.icon === 'string'}{item.icon}{:else}{@render item.icon()}{/if}
            </span>
          {/if}
          {item.label}{#if item.badge}<small class="pt-nav-badge">{item.badge}</small>{/if}
        </button>
      </li>
    {/each}
  </ul>
  {/each}
</nav>
