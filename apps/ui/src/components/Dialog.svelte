<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './Button.svelte';

  interface Props {
    open: boolean;
    title: string;
    closeLabel: string;
    primary?: { label: string; disabled?: boolean };
    size?: 'standard' | 'wide';
    onRequestClose: (reason: 'close' | 'escape' | 'primary') => void;
    children: Snippet;
  }

  let { open, title, closeLabel, primary, size = 'standard', onRequestClose, children }: Props = $props();
  const titleId = $props.id();
  let dialog = $state<HTMLDialogElement>();
  let heading = $state<HTMLHeadingElement>();

  $effect(() => {
    if (!dialog || !heading) return;
    if (open && !dialog.open) {
      // Start at the title so long content can be read before the actions.
      heading.autofocus = true;
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  });

  function wrapTab(event: KeyboardEvent & { currentTarget: HTMLDialogElement }): void {
    if (event.key !== 'Tab' || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;

    const focusable = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
      'a[href], button, input, select, summary, textarea, [tabindex]',
    )).filter((element) =>
      element.tabIndex >= 0 && !element.matches(':disabled') &&
      !element.closest('[inert]') && element.checkVisibility({ visibilityProperty: true }),
    );
    const first = focusable[0];
    const last = focusable.at(-1);
    const focused = document.activeElement;
    if (event.shiftKey && (focused === first || focused === heading)) {
      event.preventDefault();
      last?.focus();
    } else if (!event.shiftKey && focused === last) {
      event.preventDefault();
      first?.focus();
    }
  }
</script>

<dialog
  class="pt-dialog"
  data-size={size}
  bind:this={dialog}
  aria-labelledby={titleId}
  onkeydown={wrapTab}
  oncancel={(event) => {
    if (event.defaultPrevented) return;
    event.preventDefault();
    onRequestClose('escape');
  }}
>
  <h2 class="pt-dialog-title" id={titleId} tabindex="-1" bind:this={heading}>{title}</h2>
  <div class="pt-dialog-body">
    {@render children()}
  </div>
  <div class="pt-dialog-actions">
    {#if primary}
      <Button variant="accent" disabled={primary.disabled} onclick={() => onRequestClose('primary')}>
        {primary.label}
      </Button>
    {/if}
    <Button onclick={() => onRequestClose('close')}>{closeLabel}</Button>
  </div>
</dialog>
