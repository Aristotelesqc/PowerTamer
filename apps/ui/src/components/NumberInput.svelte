<script lang="ts">
  import { untrack } from 'svelte';
  import Icon from './Icon.svelte';

  type Issue = 'number' | 'bounds' | 'step';

  interface Props {
    label: string;
    hideLabel?: boolean;
    inlineErrors?: boolean;
    invalid?: boolean;
    externalErrorId?: string;
    element?: HTMLInputElement;
    describedBy?: string;
    value: number | null;
    min: number;
    max: number;
    step?: number | 'any';
    allowAnyStep?: boolean;
    pageSteps?: number;
    compact?: boolean;
    disabled?: boolean;
    errorMessage: (issue: Issue) => string;
    rejectionMessage: (issue: Issue) => string;
    onRequestChange: (value: number) => void;
    onEditingChange?: (editing: boolean, rejected?: boolean) => void;
    onIssueChange?: (draft: Issue | undefined, rejected: Issue | undefined) => void;
  }

  let {
    label, hideLabel = false, inlineErrors = true, invalid, externalErrorId, element = $bindable(),
    describedBy, value, min, max, step = 1, allowAnyStep = false, pageSteps = 10, compact = false,
    disabled = false, errorMessage, rejectionMessage, onRequestChange, onEditingChange,
    onIssueChange,
  }: Props = $props();
  const id = $props.id();
  const errorId = `${id}-error`;
  let draftIssue = $state<Issue>();
  let rejectedIssue = $state<Issue>();
  let editing = $state(false);

  $effect(() => {
    if (!element) return;
    // A new confirmed value supersedes the current edit.
    restore(element);
    rejectedIssue = undefined;
  });

  $effect(() => {
    const draft = draftIssue;
    const rejected = rejectedIssue;
    untrack(() => onIssueChange?.(draft, rejected));
  });

  function propose(input: HTMLInputElement): void {
    const proposed = input.valueAsNumber;
    restore(input);
    if (proposed !== value) onRequestChange(proposed);
  }

  function restore(input: HTMLInputElement): void {
    input.value = value === null ? '' : String(value);
    editing = false;
    draftIssue = undefined;
  }

  function validationIssue(input: HTMLInputElement): Issue | undefined {
    const validity = input.validity;
    if (validity.badInput || validity.valueMissing) return 'number';
    if (validity.rangeUnderflow || validity.rangeOverflow) return 'bounds';
    if (validity.stepMismatch) return 'step';
  }

  function updateDraft(input: HTMLInputElement): void {
    if (!editing) onEditingChange?.(true);
    editing = true;
    rejectedIssue = undefined;
    draftIssue = validationIssue(input);
  }

  function commit(input: HTMLInputElement): void {
    if (!editing) return;
    rejectedIssue = validationIssue(input);
    if (rejectedIssue) restore(input);
    else propose(input);
    onEditingChange?.(false, !!rejectedIssue);
  }

  function stepBy(input: HTMLInputElement | undefined, steps: number): void {
    if (!input || disabled || value === null) return;
    restore(input);
    const allowsAny = input.step === 'any';
    if (allowsAny) input.step = String(step === 'any' ? 1 : step);
    try {
      input.stepUp(steps);
    } finally {
      if (allowsAny) input.step = 'any';
    }
    rejectedIssue = undefined;
    propose(input);
    onEditingChange?.(false);
  }

  function keydown(event: KeyboardEvent & { currentTarget: HTMLInputElement }): void {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
    const input = event.currentTarget;
    switch (event.key) {
      case 'Enter':
        if (!editing) return;
        event.preventDefault();
        commit(input);
        return;
      case 'Escape':
        if (!editing && !rejectedIssue) return;
        event.preventDefault();
        rejectedIssue = undefined;
        restore(input);
        onEditingChange?.(false);
        return;
      case 'Home':
        input.valueAsNumber = min;
        break;
      case 'End':
        input.valueAsNumber = max;
        if (input.validity.stepMismatch) input.stepDown();
        break;
      case 'ArrowUp':
      case 'ArrowDown':
      case 'PageUp':
      case 'PageDown': {
        const count = event.key.startsWith('Page') ? pageSteps : 1;
        const direction = event.key.endsWith('Up') ? 1 : -1;
        event.preventDefault();
        stepBy(input, direction * count);
        return;
      }
      default:
        return;
    }
    event.preventDefault();
    rejectedIssue = undefined;
    propose(input);
    onEditingChange?.(false);
  }
</script>

<div class="pt-number-field">
  {#if !hideLabel}<label for={id}>{label}</label>{/if}
  <div class="pt-number-frame" data-compact={compact ? 'true' : undefined}>
    <input
      class="pt-number"
      type="number"
      {id}
      {min}
      {max}
      step={allowAnyStep ? 'any' : step}
      {value}
      {disabled}
      required
      bind:this={element}
      aria-label={hideLabel ? label : undefined}
      aria-invalid={(draftIssue || invalid) ? 'true' : undefined}
      aria-describedby={[describedBy, inlineErrors && draftIssue && errorId, externalErrorId].filter(Boolean).join(' ') || undefined}
      oninput={(event) => updateDraft(event.currentTarget)}
      onchange={(event) => commit(event.currentTarget)}
      onblur={(event) => commit(event.currentTarget)}
      oninvalid={(event) => {
        // Show the localized inline error in place of the browser validation bubble.
        event.preventDefault();
        updateDraft(event.currentTarget);
      }}
      onkeydown={keydown}
    />
    <div class="pt-number-steppers">
      <button
        class="pt-number-step"
        type="button"
        aria-hidden="true"
        tabindex="-1"
        {disabled}
        onmousedown={(event) => event.preventDefault()}
        onclick={() => stepBy(element, 1)}
      ><span class="pt-number-chevron"><Icon name="chevron-up" /></span></button>
      <button
        class="pt-number-step"
        type="button"
        aria-hidden="true"
        tabindex="-1"
        {disabled}
        onmousedown={(event) => event.preventDefault()}
        onclick={() => stepBy(element, -1)}
      ><span class="pt-number-chevron"><Icon name="chevron-down" /></span></button>
    </div>
  </div>
  {#if inlineErrors}
    <div class="pt-number-error" id={errorId}>
      {draftIssue ? errorMessage(draftIssue) : ''}
    </div>
    <div class="pt-number-error" aria-live="polite" aria-atomic="true">
      {rejectedIssue ? rejectionMessage(rejectedIssue) : ''}
    </div>
  {/if}
</div>
