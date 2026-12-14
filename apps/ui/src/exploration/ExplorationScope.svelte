<script lang="ts">
  import { onDestroy, untrack, type Snippet } from 'svelte';
  import { explorationSession, setExploration } from './admission';

  import { createUpdates, setUpdates } from '../views/exploration/update-session';

  let { epoch, children }: { epoch: string; children: Snippet } = $props();
  const session = setExploration(explorationSession(untrack(() => epoch)));
  const updates = setUpdates(createUpdates(session));
  onDestroy(() => {
    updates.close();
    session.close();
  });
</script>

{@render children()}
