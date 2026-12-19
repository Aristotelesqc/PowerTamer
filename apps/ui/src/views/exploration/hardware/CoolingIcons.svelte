<script lang="ts">
  let { name }: {
    name: 'fan' | 'curve-graph' | 'curve-mix' | 'sensor-mix' | 'sensor-avg' | 'help' | 'close';
  } = $props();
</script>

{#if name === 'fan'}
  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
    <circle cx="10" cy="10" r="8" />
    <circle cx="10" cy="10" r="1.8" fill="currentColor" stroke="none" />
    <path d="M10 8.2C10 5.4 12.6 4.1 14 5.5C15.2 6.7 13.6 9.1 11.6 9.5" />
    <path d="M11.6 10.9C14 12.3 13.8 15.2 11.9 15.8C10.3 16.3 9 13.8 9.6 11.8" />
    <path d="M8.4 10.9C6 12.3 3.7 10.7 4.1 8.8C4.5 7.2 7.2 7.3 8.6 8.8" />
  </svg>
{:else if name === 'curve-graph'}
  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
    <path d="M3 16.5H17" />
    <path d="M3.5 3.5V16.5" />
    <path d="M4.5 14C7.5 14 9 10.5 11.5 8.5C13.5 6.9 15.2 6 16.5 5.5" />
    <circle cx="7.5" cy="12.5" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="11.5" cy="8.5" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="16" cy="5.7" r="1.4" fill="currentColor" stroke="none" />
  </svg>
{:else if name === 'curve-mix'}
  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
    <path d="M3.5 6H7.5L10.5 10H16.5" />
    <path d="M3.5 14H7.5L10.5 10" />
    <path d="M14.2 7.7L16.5 10L14.2 12.3" />
  </svg>
{:else if name === 'sensor-mix'}
  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
    <path d="M10 3.2A2 2 0 0 0 8 5.2V11.1A3.4 3.4 0 1 0 12 11.1V5.2A2 2 0 0 0 10 3.2Z" />
    <circle cx="10" cy="13.8" r="1.4" fill="currentColor" stroke="none" />
    <path d="M10 7.5V12.5" />
  </svg>
{:else if name === 'sensor-avg'}
  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
    <circle cx="10" cy="10" r="7.2" />
    <path d="M10 5.8V10.2L13 12" />
  </svg>
{:else if name === 'help'}
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
    <circle cx="8" cy="8" r="6.5" />
    <path d="M6.2 6.1A1.9 1.9 0 0 1 9.8 6.4C9.8 7.6 8 7.8 8 9.2" />
    <circle cx="8" cy="11.6" r="0.75" fill="currentColor" stroke="none" />
  </svg>
{:else}
  <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" focusable="false">
    <path d="M3.15 3.85a.5.5 0 0 1 .7-.7L8 7.29l4.15-4.14a.5.5 0 0 1 .7.7L8.71 8l4.14 4.15a.5.5 0 0 1-.7.7L8 8.71l-4.15 4.14a.5.5 0 0 1-.7-.7L7.29 8 3.15 3.85Z" />
  </svg>
{/if}

<style>
  svg {
    display: block;
    inline-size: 100%;
    block-size: 100%;
  }
</style>
