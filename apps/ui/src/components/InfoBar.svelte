<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    tone?: 'info' | 'success' | 'caution' | 'critical';
    title: string;
    message?: string;
    /** Id of the message, so a control elsewhere can name it as its description. */
    messageId?: string;
    open?: boolean;
    action?: Snippet;
    dismiss?: { label: string; onclick: () => void };
  }

  let { tone = 'info', title, message, messageId, open = true, action, dismiss }: Props = $props();
</script>

{#snippet notice()}
  <strong class="pt-infobar-title">{title}</strong>
  {#if message}{' '}<span id={messageId}>{message}</span>{/if}
{/snippet}

<aside class="pt-infobar" data-tone={tone}>
  {#if open}
    <!-- InfoBar_themeresources.xaml: every severity is a filled circle (F136) with its glyph knocked
         out: F13F information, F13E success, F13C warning (exclamation), F13D error (cross). -->
    <span class="pt-infobar-icon"><Icon name={tone} /></span>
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
      <span class="pt-infobar-icon"><Icon name="dismiss" /></span>
    </Button>
  {/if}
</aside>
