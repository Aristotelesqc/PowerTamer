<script lang="ts">
  import SelectedCard from 'pt-selected-settings-card';
  import type { SettingsCardProps } from './settings-card/contract';

  let props: SettingsCardProps = $props();
</script>

<SelectedCard {...props} />
