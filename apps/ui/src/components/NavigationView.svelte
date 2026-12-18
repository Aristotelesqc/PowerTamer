<script lang="ts">
  import type { Snippet } from 'svelte';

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

<nav class="pt-nav" aria-label={label}>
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
