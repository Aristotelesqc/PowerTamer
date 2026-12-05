<script lang="ts">
  type Props = {
    checked?: boolean;
    disabled?: boolean;
    onLabel: string;
    offLabel: string;
    describedBy?: string;
  } & ({ label: string; labelledBy?: never } | { labelledBy: string; label?: never });

  let {
    checked = $bindable(false),
    disabled = false,
    onLabel,
    offLabel,
    label,
    labelledBy,
    describedBy,
  }: Props = $props();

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
    bind:checked
    {disabled}
    aria-label={label}
    aria-labelledby={labelledBy}
    aria-describedby={describedBy}
    onkeydown={activateOnEnter}
  />
</label>
