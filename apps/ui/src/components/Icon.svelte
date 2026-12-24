<script lang="ts">
  import type { IconName } from '../icons';

  // A decorative symbol from the shared list, in the color of the text around it. It fills its
  // container, which sets the size. The control that shows it carries the accessible name.
  let { name }: { name: IconName } = $props();
</script>

<span class="pt-icon" data-ui-component="icon" style:--icon="var(--icon-{name})" aria-hidden="true"></span>
