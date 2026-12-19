<script lang="ts">
  import Dialog from '../Dialog.svelte';
  import type { Props } from './contract';
  let { open, title, cancel, accept, children, onFinish }: Props = $props();
</script>

<Dialog {open} {title} closeLabel={cancel} primary={{ label: accept }}
  onRequestClose={(reason) => onFinish(reason === 'primary')}>
  <div class="pt-calibration-dialog" data-ui-component="calibration-dialog" data-ui-version="v1">{@render children()}</div>
</Dialog>
