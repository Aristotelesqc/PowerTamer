<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    description?: string;
    summary?: string;
    note?: string;
    /** Show summary and note on a reserved line under the title instead of beside the chevron. */
    statusLine?: boolean;
    /** Every text that line can take; each is laid out in the same cell, so the line fits the widest at any size. */
    reserveStatus?: string[];
    icon?: Snippet;
    expanded?: boolean;
    disabled?: boolean;
    onRequestExpanded: (expanded: boolean) => void;
    children: Snippet;
  }

  let {
    title, description, summary, note, statusLine = false, reserveStatus, icon, expanded = false, disabled = false,
    onRequestExpanded, children,
  }: Props = $props();
  const id = $props.id();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
  const summaryId = `${id}-summary`;
  const noteId = `${id}-note`;
  const statusId = `${id}-status`;
  const bodyId = `${id}-body`;
  let header = $state<HTMLButtonElement>();
  let body = $state<HTMLDivElement>();

  $effect.pre(() => {
    if ((!expanded || disabled) && body?.contains(document.activeElement)) header?.focus();
  });
</script>

<div class="pt-expander">
  <button
    class="pt-expander-summary"
    type="button"
    bind:this={header}
    {disabled}
    aria-expanded={expanded}
    aria-controls={bodyId}
    aria-labelledby={titleId}
    aria-describedby={[description && descriptionId, statusLine ? (summary || note) && statusId : [summary && summaryId, note && noteId]].flat().filter(Boolean).join(' ') || undefined}
    onclick={() => onRequestExpanded(!expanded)}
  >
    {#if icon}
      <span class="pt-expander-icon" aria-hidden="true">{@render icon()}</span>
    {/if}
    <span class="pt-expander-copy">
      <span id={titleId}>{title}</span>
      {#if description}
        <span class="pt-expander-description" id={descriptionId}>{description}</span>
      {/if}
      {#if statusLine}
        <span class="pt-expander-status" id={statusId}>
          {#each new Set(reserveStatus) as reserve (reserve)}
            <span class="pt-expander-status-sizer" aria-hidden="true" data-reserve={reserve}></span>
          {/each}
          <span class="pt-expander-status-text">
            {#if summary}<span>{summary}</span>{/if}
            {#if note}{#if summary}<span>{' · '}</span>{/if}<span class="pt-expander-status-note">{note}</span>{/if}
          </span>
        </span>
      {/if}
    </span>
    {#if !statusLine}
      {#if summary}<span class="pt-expander-value" id={summaryId}>{summary}</span>{/if}
      {#if note}<span class="pt-expander-note" id={noteId}>{note}</span>{/if}
    {/if}
    <span class="pt-expander-chevron" aria-hidden="true">
      <svg viewBox="0 0 12 12" focusable="false">
        <path d="M1.65 4.15a.5.5 0 0 1 .7 0L6 7.79l3.65-3.64a.5.5 0 0 1 .7.7l-4 4a.5.5 0 0 1-.7 0l-4-4a.5.5 0 0 1 0-.7Z" />
      </svg>
    </span>
  </button>
  <div class="pt-expander-body" id={bodyId} hidden={!expanded} inert={!expanded || disabled || undefined} bind:this={body}>
    <div class="pt-expander-content">
      {@render children()}
    </div>
  </div>
</div>
