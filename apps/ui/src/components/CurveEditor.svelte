<script lang="ts">
  import Selected from 'pt-selected-curve-editor';
  import type { Props } from './curve-editor/contract';
  let props: Props = $props();
</script>

<Selected {...props} />
