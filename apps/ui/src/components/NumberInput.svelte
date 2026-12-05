<script lang="ts">
  type Issue = 'number' | 'bounds' | 'step';

  interface Props {
    label: string;
    describedBy?: string;
    value: number | null;
    min: number;
    max: number;
    step?: number;
    allowAnyStep?: boolean;
    pageSteps?: number;
    disabled?: boolean;
    errorMessage: (issue: Issue) => string;
    rejectionMessage: (issue: Issue) => string;
    onRequestChange: (value: number) => void;
    onEditingChange?: (editing: boolean, rejected?: boolean) => void;
  }

  let {
    label, describedBy, value, min, max, step = 1, allowAnyStep = false, pageSteps = 10,
    disabled = false, errorMessage, rejectionMessage, onRequestChange, onEditingChange,
  }: Props = $props();
  const id = $props.id();
  const errorId = `${id}-error`;
  let field = $state<HTMLInputElement>();
  let draftIssue = $state<Issue>();
  let rejectedIssue = $state<Issue>();
  let editing = $state(false);

  $effect(() => {
    if (!field) return;
    // A new confirmed value supersedes the current edit.
    restore(field);
    rejectedIssue = undefined;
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
        restore(input);
        // Decimal inputs accept any precision while still supporting keyboard steps.
        if (allowAnyStep) input.step = String(step);
        input.stepUp(direction * count);
        if (allowAnyStep) input.step = 'any';
        break;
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
  <label for={id}>{label}</label>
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
    bind:this={field}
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
  <div class="pt-number-error" id={errorId}>
    {draftIssue ? errorMessage(draftIssue) : ''}
  </div>
  <div class="pt-number-error" aria-live="polite" aria-atomic="true">
    {rejectedIssue ? rejectionMessage(rejectedIssue) : ''}
  </div>
</div>
