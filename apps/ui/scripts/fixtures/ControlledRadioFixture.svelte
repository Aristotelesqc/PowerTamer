<script lang="ts">
  import RadioGroup from '../../src/components/RadioGroup.svelte';
  import { createBundle, resolve } from '../../src/i18n.svelte';
  import en from '../../../../locales/en/ui-preview.ftl?raw';

  const bundle = createBundle('en', en);
  const text = (key: string) => resolve(bundle, key) ?? key;
  let confirmed = $state('balanced');
  let pending = $state(false);
  let showCustom = $state(false);
  let showEfficient = $state(true);
  let externalBusy = $state(false);
  let requests: string[] = [];
  let settle: ((accepted: boolean) => void) | undefined;

  function request(value: string): Promise<void> {
    requests.push(value);
    pending = true;
    return new Promise((resolve) => {
      settle = (accepted) => {
        if (accepted) confirmed = value;
        settle = undefined;
        pending = false;
        resolve();
      };
    });
  }

  Object.assign(window, { radioFixture: {
    requests: () => requests.slice(),
    settle: (accepted: boolean) => settle?.(accepted),
    busy: (value: boolean) => { externalBusy = value; },
    setCustom: () => { confirmed = 'custom'; showCustom = true; },
    setBalanced: () => { confirmed = 'balanced'; showCustom = false; },
    removeEfficient: () => { showEfficient = false; },
  } });
</script>

<button id="before" type="button">{text('preview-radio-before')}</button>
<RadioGroup title={text('preview-radio-title')} value={confirmed} busy={externalBusy}
  onRequestChange={request}
  options={[
    { value: 'balanced', title: text('preview-option-balanced'), description: text('preview-radio-balanced') },
    ...(showEfficient ? [{ value: 'efficient', title: text('preview-option-efficient') }] : []),
    ...(showCustom ? [{ value: 'custom', title: text('preview-radio-custom'),
      description: text('preview-radio-custom-description'), disabled: true }] : []),
  ]} />
<button id="after" type="button">{text('preview-radio-after')}</button>
<output data-pending={pending}></output>
