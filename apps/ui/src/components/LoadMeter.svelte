<script lang="ts">
  let { label, value, valueText }: { label: string; value: number; valueText: string } = $props();
</script>

<div class="pt-load-meter">
  <span>{label}</span>
  <span aria-hidden="true">{valueText}</span>
  <meter class="pt-load-meter-track" min={0} max={100} {value} aria-label={label} aria-valuetext={valueText}></meter>
</div>
