<script lang="ts">
  // The lab frame (#202): one real component, driven by the workbench over postMessage.
  // The workbench posts { component, props, view }. The interactive view renders the
  // component once with the posted values; the showcase matrix (#456) renders every
  // state of its lab entry side by side, in light and dark, in the page's language and
  // at the workbench's text size.
  import LabItem from './LabItem.svelte';
  import { LAB_COMPONENTS, stateValues } from './lab-components';
  import { message } from './languages';

  let { locale }: { locale: string } = $props();
  const text = (key: `preview-${string}`): string => message(locale, key);

  let component = $state('');
  let props = $state<Record<string, string | number | boolean>>({});
  let view = $state<'matrix' | 'interactive'>('interactive');
  let revision = $state(0);
  const entry = $derived(LAB_COMPONENTS.find(({ id }) => id === component));
  const matrix = $derived(view === 'matrix' && !!entry && entry.states.length > 0);
  const schemes = ['light', 'dark'] as const;

  $effect(() => {
    const listen = (event: MessageEvent) => {
      // Only the workbench that frames this page drives it: the browser preview is public (#455).
      if (event.source !== window.parent || event.origin !== location.origin
        || typeof event.data !== 'object' || event.data?.type !== 'pt-lab') return;
      component = event.data.component;
      props = event.data.props;
      view = event.data.view === 'matrix' ? 'matrix' : 'interactive';
      revision += 1;
    };
    window.addEventListener('message', listen);
    window.parent.postMessage({ type: 'pt-lab-ready' }, location.origin);
    return () => window.removeEventListener('message', listen);
  });
</script>

<main data-lab-view={matrix ? 'matrix' : 'interactive'}>
  {#key revision}
    {#if matrix && entry}
      <table class="lab-matrix" data-lab-matrix={entry.id}>
        <caption>{text('preview-lab-matrix')}</caption>
        <thead>
          <tr>
            <th scope="col">{text('preview-lab-state')}</th>
            {#each schemes as scheme (scheme)}<th scope="col">{text(`preview-harness-theme-${scheme}`)}</th>{/each}
          </tr>
        </thead>
        <tbody>
          {#each entry.states as state (state.id)}
            <tr data-lab-state={state.id}>
              <th scope="row"><code>{state.id}</code></th>
              {#each schemes as scheme (scheme)}
                <td class="lab-cell" data-lab-scheme={scheme} style:color-scheme={scheme}>
                  <LabItem component={entry.id} props={stateValues(entry, state)} {locale} />
                </td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    {:else if component}
      <LabItem {component} {props} {locale} />
    {/if}
  {/key}
</main>
