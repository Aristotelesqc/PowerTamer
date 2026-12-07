<script lang="ts">
  import NumberInput from '../../src/components/NumberInput.svelte';
  import { createBundle, resolve } from '../../src/i18n.svelte';
  import enSource from '../../../../locales/en/ui-preview.ftl?raw';
  import frSource from '../../../../locales/fr/ui-preview.ftl?raw';

  const catalogs = { en: createBundle('en', enSource), fr: createBundle('fr', frSource) };
  let locale = $state<'en' | 'fr'>('en');
  let confirmed = $state(30);
  let requests = $state<number[]>([]);

  function text(key: string): string {
    return resolve(catalogs[locale], key) ?? key;
  }
</script>

<p id="number-help">{text('preview-number-help')}</p>
<NumberInput
  label={text('preview-number-label')}
  describedBy="number-help"
  value={confirmed}
  min={10}
  max={120}
  step={5}
  errorMessage={(issue) => text(`preview-number-error-${issue}`)}
  rejectionMessage={(issue) => text(`preview-number-rejected-${issue}`)}
  onRequestChange={(value) => requests.push(value)}
/>
<button type="button" id="confirm" onclick={() => (confirmed = 45)}>Confirm 45</button>
<button type="button" id="french" onclick={() => (locale = 'fr')}>Switch to French</button>
<output id="requests">{requests.join(', ')}</output>
