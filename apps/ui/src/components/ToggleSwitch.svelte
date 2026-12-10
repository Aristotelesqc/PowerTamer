<script lang="ts">
  type Props = {
    checked?: boolean;
    disabled?: boolean;
    busy?: boolean;
    onLabel: string;
    offLabel: string;
    describedBy?: string;
    onRequestChange?: (checked: boolean) => void;
  } & ({ label: string; labelledBy?: never } | { labelledBy: string; label?: never });

  let {
    checked = $bindable(false),
    disabled = false,
    busy = false,
    onLabel,
    offLabel,
    label,
    labelledBy,
    describedBy,
    onRequestChange,
  }: Props = $props();

  function change(event: Event & { currentTarget: HTMLInputElement }): void {
    const input = event.currentTarget;
    const requested = input.checked;
    if (busy || disabled || onRequestChange) {
      input.checked = checked;
      if (!busy && !disabled && requested !== checked) onRequestChange?.(requested);
      return;
    }
    checked = requested;
  }

  function activateOnEnter(event: KeyboardEvent & { currentTarget: HTMLInputElement }): void {
    if (busy && event.key === ' ') event.preventDefault();
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    if (!busy && !event.repeat) event.currentTarget.click();
  }
</script>

<label class="pt-switch-label">
  <span aria-hidden="true">{checked ? onLabel : offLabel}</span>
  <input
    class="pt-switch"
    type="checkbox"
    role="switch"
    {checked}
    {disabled}
    aria-disabled={disabled || undefined}
    aria-busy={busy || undefined}
    aria-label={label}
    aria-labelledby={labelledBy}
    aria-describedby={describedBy}
    onclick={(event) => { if (busy) event.preventDefault(); }}
    onchange={change}
    onkeydown={activateOnEnter}
  />
</label>
