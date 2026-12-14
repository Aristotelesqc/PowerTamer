<script lang="ts">
  import LoadMeter from '../LoadMeter.svelte';
  import type { Props } from './contract';
  let props: Props = $props();
</script>

<div class="pt-metric-bar" data-ui-component="metric-bar" data-ui-version="v1"><LoadMeter {...props} /></div>
