<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './Button.svelte';

  interface Props {
    tone?: 'info' | 'success' | 'caution' | 'critical';
    title: string;
    message?: string;
    open?: boolean;
    action?: Snippet;
    dismiss?: { label: string; onclick: () => void };
  }

  let { tone = 'info', title, message, open = true, action, dismiss }: Props = $props();
</script>

{#snippet notice()}
  <strong class="pt-infobar-title">{title}</strong>
  {#if message}{' '}<span>{message}</span>{/if}
{/snippet}

<aside class="pt-infobar" data-tone={tone}>
  {#if open}
    <svg class="pt-infobar-icon" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
      {#if tone === 'caution'}
        <path fill-rule="evenodd" d="M6.7 2.4a1.5 1.5 0 0 1 2.6 0l6 10.3a1.5 1.5 0 0 1-1.3 2.3H2a1.5 1.5 0 0 1-1.3-2.3l6-10.3ZM8 5a.5.5 0 0 1 .5.5v4a.5.5 0 0 1-1 0v-4A.5.5 0 0 1 8 5Zm0 8a.75.75 0 1 0 0-1.5A.75.75 0 0 0 8 13Z" />
      {:else if tone === 'success'}
        <path fill-rule="evenodd" d="M8 15A7 7 0 1 0 8 1a7 7 0 0 0 0 14Zm3.35-8.65a.5.5 0 0 0-.7-.7L7 9.29 5.35 7.65a.5.5 0 0 0-.7.7l2 2a.5.5 0 0 0 .7 0l4-4Z" />
      {:else if tone === 'critical'}
        <path fill-rule="evenodd" d="M8 15A7 7 0 1 0 8 1a7 7 0 0 0 0 14Zm0-11a.5.5 0 0 1 .5.5v4a.5.5 0 0 1-1 0v-4A.5.5 0 0 1 8 4Zm0 8a.75.75 0 1 0 0-1.5A.75.75 0 0 0 8 12Z" />
      {:else}
        <path fill-rule="evenodd" d="M8 15A7 7 0 1 0 8 1a7 7 0 0 0 0 14Zm.75-9.75a.75.75 0 1 1-1.5 0 .75.75 0 0 1 1.5 0ZM8 7a.5.5 0 0 1 .5.5v4a.5.5 0 0 1-1 0v-4A.5.5 0 0 1 8 7Z" />
      {/if}
    </svg>
  {/if}

  <div class="pt-infobar-content">
    <div class="pt-infobar-copy" role="status" aria-atomic="true">
      {#if open && tone !== 'critical'}{@render notice()}{/if}
    </div>
    <div class="pt-infobar-copy" role="alert" aria-atomic="true">
      {#if open && tone === 'critical'}{@render notice()}{/if}
    </div>
    {#if open && action}{@render action()}{/if}
  </div>

  {#if open && dismiss}
    <Button variant="subtle" aria-label={dismiss.label} onclick={dismiss.onclick}>
      <svg class="pt-infobar-icon" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
        <path d="M3.15 3.85a.5.5 0 0 1 .7-.7L8 7.29l4.15-4.14a.5.5 0 0 1 .7.7L8.71 8l4.14 4.15a.5.5 0 0 1-.7.7L8 8.71l-4.15 4.14a.5.5 0 0 1-.7-.7L7.29 8 3.15 3.85Z" />
      </svg>
    </Button>
  {/if}
</aside>
