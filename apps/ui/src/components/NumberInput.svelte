<script lang="ts">
  import { untrack } from 'svelte';

  type Issue = 'number' | 'bounds' | 'step';

  interface Props {
    label: string;
    describedBy?: string;
    value: number;
    min: number;
    max: number;
    step?: number | 'any';
    allowAnyStep?: boolean;
    pageSteps?: number;
    disabled?: boolean;
    element?: HTMLInputElement;
    errorMessage: (issue: Issue) => string;
    rejectionMessage: (issue: Issue) => string;
    onEditingChange?: (editing: boolean) => void;
    onRequestChange: (value: number) => void;
  }

  let {
    label, describedBy, value, min, max, step = 1, allowAnyStep = false, pageSteps = 10,
    disabled = false, element = $bindable(), errorMessage, rejectionMessage,
    onEditingChange, onRequestChange,
  }: Props = $props();
  const id = $props.id();
  const errorId = `${id}-error`;
  let draftIssue = $state<Issue>();
  let rejectedIssue = $state<Issue>();
  let editing = $state(false);

  $effect(() => {
    if (!element) return;
    // A new confirmed value supersedes the current edit.
    element.value = String(value);
    rejectedIssue = undefined;
    untrack(finishEditing);
  });

  function setEditing(next: boolean): void {
    if (editing === next) return;
    editing = next;
    onEditingChange?.(next);
  }

  function finishEditing(): void {
    draftIssue = undefined;
    setEditing(false);
  }

  function propose(input: HTMLInputElement): void {
    const proposed = input.valueAsNumber;
    restore(input);
    if (proposed !== value) onRequestChange(proposed);
  }

  function restore(input: HTMLInputElement): void {
    input.value = String(value);
    finishEditing();
  }

  function validationIssue(input: HTMLInputElement): Issue | undefined {
    const validity = input.validity;
    if (validity.badInput || validity.valueMissing) return 'number';
    if (validity.rangeUnderflow || validity.rangeOverflow) return 'bounds';
    if (validity.stepMismatch) return 'step';
  }

  function updateDraft(input: HTMLInputElement): void {
    rejectedIssue = undefined;
    draftIssue = validationIssue(input);
    setEditing(true);
  }

  function commit(input: HTMLInputElement): void {
    if (!editing) return;
    rejectedIssue = validationIssue(input);
    if (rejectedIssue) restore(input);
    else propose(input);
  }

  function stepBy(input: HTMLInputElement | undefined, steps: number): void {
    if (!input || disabled) return;
    input.value = String(value);
    const allowsAny = input.step === 'any';
    if (allowsAny) input.step = String(step === 'any' ? 1 : step);
    try {
      input.stepUp(steps);
    } finally {
      if (allowsAny) input.step = 'any';
    }
    rejectedIssue = undefined;
    propose(input);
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
  }
</script>

<div class="pt-number-field">
  <label for={id}>{label}</label>
  <div class="pt-number-frame">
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
      aria-invalid={draftIssue ? 'true' : undefined}
      aria-describedby={[describedBy, draftIssue && errorId].filter(Boolean).join(' ') || undefined}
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
      >&#xE70E;</button>
      <button
        class="pt-number-step"
        type="button"
        aria-hidden="true"
        tabindex="-1"
        {disabled}
        onmousedown={(event) => event.preventDefault()}
        onclick={() => stepBy(element, -1)}
      >&#xE70D;</button>
    </div>
  </div>
  <div class="pt-number-error" id={errorId}>
    {draftIssue ? errorMessage(draftIssue) : ''}
  </div>
  <div class="pt-number-error" aria-live="polite" aria-atomic="true">
    {rejectedIssue ? rejectionMessage(rejectedIssue) : ''}
  </div>
</div>
