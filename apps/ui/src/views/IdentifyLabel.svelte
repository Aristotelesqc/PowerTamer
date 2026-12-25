<script lang="ts">
  let { label }: { label: string } = $props();
</script>

<p class="label"><bdi>{label}</bdi></p>

<style>
  .label {
    display: grid;
    place-items: center;
    box-sizing: border-box;
    block-size: 100dvh;
    margin: 0;
    padding: var(--space-4);
    overflow: hidden;
    border: var(--stroke-width) solid var(--stroke-card);
    background-color: var(--surface-dialog);
    color: var(--text-primary);
    font-size: var(--text-size-title);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-title);
    text-align: center;
    overflow-wrap: anywhere;
  }

  @media (forced-colors: active) {
    .label {
      border-color: CanvasText;
    }
  }
</style>
