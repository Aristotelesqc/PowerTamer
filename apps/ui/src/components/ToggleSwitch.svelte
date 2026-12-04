<script lang="ts">
  type Props = {
    checked?: boolean;
    disabled?: boolean;
    onRequestChange?: (checked: boolean) => void;
    busy?: boolean;
    onLabel: string;
    offLabel: string;
    describedBy?: string;
  } & ({ label: string; labelledBy?: never } | { labelledBy: string; label?: never });

  let {
    checked = $bindable(false),
    disabled = false,
    onRequestChange,
    busy = false,
    onLabel,
    offLabel,
    label,
    labelledBy,
    describedBy,
  }: Props = $props();

  function change(event: Event & { currentTarget: HTMLInputElement }): void {
    const requested = event.currentTarget.checked;
    if (onRequestChange) {
      event.currentTarget.checked = checked;
      if (!busy) onRequestChange(requested);
    } else {
      checked = requested;
    }
  }

  function activateOnEnter(event: KeyboardEvent & { currentTarget: HTMLInputElement }): void {
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    if (!event.repeat) event.currentTarget.click();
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
    aria-disabled={busy || undefined}
    aria-label={label}
    aria-labelledby={labelledBy}
    aria-describedby={describedBy}
    onkeydown={activateOnEnter}
    onchange={change}
  />
</label>
