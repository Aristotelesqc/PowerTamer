<script lang="ts">
  type Issue = 'number' | 'bounds' | 'step';

  interface Props {
    label: string;
    describedBy?: string;
    value: number;
    min: number;
    max: number;
    step?: number;
    pageSteps?: number;
    disabled?: boolean;
    errorMessage: (issue: Issue) => string;
    onRequestChange: (value: number) => void;
  }

  let {
    label, describedBy, value, min, max, step = 1, pageSteps = 10,
    disabled = false, errorMessage, onRequestChange,
  }: Props = $props();
  const id = $props.id();
  const errorId = `${id}-error`;
  let field = $state<HTMLInputElement>();
  let issue = $state<Issue>();
  let editing = $state(false);

  $effect(() => {
    if (!field) return;
    // A new confirmed value supersedes the current edit.
    field.value = String(value);
    editing = false;
    issue = undefined;
  });

  function propose(input: HTMLInputElement): void {
    const proposed = input.valueAsNumber;
    restore(input);
    if (proposed !== value) onRequestChange(proposed);
  }

  function restore(input: HTMLInputElement): void {
    input.value = String(value);
    editing = false;
  }

  function commit(input: HTMLInputElement): void {
    if (!editing) return;
    const validity = input.validity;
    if (validity.badInput || validity.valueMissing) issue = 'number';
    else if (validity.rangeUnderflow || validity.rangeOverflow) issue = 'bounds';
    else if (validity.stepMismatch) issue = 'step';
    else {
      issue = undefined;
      propose(input);
    }
  }

  function finish(input: HTMLInputElement): void {
    commit(input);
    // Keep feedback for a rejected draft and show the confirmed value once editing ends.
    restore(input);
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
        if (!editing && !issue) return;
        event.preventDefault();
        issue = undefined;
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
        restore(input);
        input.stepUp(direction * count);
        break;
      }
      default:
        return;
    }
    event.preventDefault();
    issue = undefined;
    propose(input);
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
    {step}
    {value}
    {disabled}
    required
    bind:this={field}
    aria-invalid={editing && !!issue}
    aria-describedby={[describedBy, issue && errorId].filter(Boolean).join(' ') || undefined}
    oninput={() => {
      editing = true;
      issue = undefined;
    }}
    onchange={(event) => commit(event.currentTarget)}
    onblur={(event) => finish(event.currentTarget)}
    oninvalid={(event) => {
      // The localized live region supplies the error instead of the browser validation bubble.
      event.preventDefault();
      editing = true;
      commit(event.currentTarget);
    }}
    onkeydown={keydown}
  />
  <div class="pt-number-error" id={errorId} aria-live="polite" aria-atomic="true">
    {issue ? errorMessage(issue) : ''}
  </div>
</div>
