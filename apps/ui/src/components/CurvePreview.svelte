<script lang="ts">
  import Selected from 'pt-selected-curve-preview';
  import type { Props } from './curve-preview/contract';
  let props: Props = $props();
</script>

<Selected {...props} />
