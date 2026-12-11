<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    description?: string;
    summary?: string;
    note?: string;
    /** Every text `note` can take, so the header keeps its size when the note appears. */
    reserveNotes?: readonly string[];
    /** Every text `summary` can take, so the header keeps its size when the summary changes. */
    reserveSummaries?: readonly string[];
    icon?: Snippet;
    expanded?: boolean;
    disabled?: boolean;
    onRequestExpanded: (expanded: boolean) => void;
    children: Snippet;
  }

  let {
    title, description, summary, note, reserveNotes, reserveSummaries, icon, expanded = false, disabled = false,
    onRequestExpanded, children,
  }: Props = $props();
  const id = $props.id();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
  const summaryId = `${id}-summary`;
  const noteId = `${id}-note`;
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
    aria-describedby={[description && descriptionId, summary && summaryId, note && noteId].filter(Boolean).join(' ') || undefined}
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
    </span>
    {#if summary}
      <span class="pt-expander-value" id={summaryId}>
        {#each reserveSummaries ?? [] as reserved}<span class="pt-expander-value-sizer" aria-hidden="true">{reserved}</span>{/each}
        <span class="pt-expander-value-text">{summary}</span>
      </span>
    {/if}
    {#if note || reserveNotes?.length}
      <span class="pt-expander-note" id={note ? noteId : undefined}>
        {#each reserveNotes ?? [] as reserved}<span class="pt-expander-note-sizer" aria-hidden="true">{reserved}</span>{/each}
        <span class="pt-expander-note-text">{note ?? ''}</span>
      </span>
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
