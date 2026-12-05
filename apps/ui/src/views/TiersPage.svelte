<script lang="ts">
  import { t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import SettingRow from './SettingRow.svelte';

  let { snapshot, busy, patch }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
  } = $props();

  // ADR 0004, section 4. These are input bounds. The core resolves values and validates patches.
  const numericSettings = [
    { name: 'away_idle_override_sec', title: 'tiers-away-idle', min: 60, max: 7200, unit: 'second', nullable: true },
    { name: 'drowsy_dwell_sec', title: 'tiers-drowsy-dwell', min: 30, max: 3600, unit: 'second' },
    { name: 'drowsy_enter_core_pct', title: 'tiers-enter-core', min: 5, max: 50, unit: 'percent',
      dependency: { name: 'drowsy_exit_core_pct', title: 'tiers-exit-core' } },
    { name: 'drowsy_exit_core_pct', title: 'tiers-exit-core', min: 20, max: 95, unit: 'percent', gap: 10,
      dependency: { name: 'drowsy_enter_core_pct', title: 'tiers-enter-core' } },
    { name: 'drowsy_enter_total_pct', title: 'tiers-enter-total', min: 2, max: 40, unit: 'percent',
      dependency: { name: 'drowsy_exit_total_pct', title: 'tiers-exit-total' } },
    { name: 'drowsy_exit_total_pct', title: 'tiers-exit-total', min: 5, max: 80, unit: 'percent', gap: 5,
      dependency: { name: 'drowsy_enter_total_pct', title: 'tiers-enter-total' } },
    { name: 'drowsy_enter_busy_cores', title: 'tiers-enter-busy-cores', min: 0.1, max: 2, decimal: true,
      dependency: { name: 'drowsy_exit_busy_cores', title: 'tiers-exit-busy-cores' } },
    { name: 'drowsy_exit_busy_cores', title: 'tiers-exit-busy-cores', min: 0.3, max: 4, decimal: true, gap: 0.25,
      dependency: { name: 'drowsy_enter_busy_cores', title: 'tiers-enter-busy-cores' } },
    { name: 'load_exit_confirm_samples', title: 'tiers-exit-samples', min: 1, max: 5 },
    { name: 'manual_override_ttl_sec', title: 'tiers-override-duration', min: 300, max: 14400, unit: 'second' },
  ] as const;
</script>

<SettingRow {snapshot} {busy} {patch} name="enabled" title={t('tiers-enabled')}
  field={{ kind: 'switch', action: 'tiers.set_enabled' }} />
{#each numericSettings as { name, title, ...bounds } (name)}
  <SettingRow {snapshot} {busy} {patch} {name} title={t(title)} field={{ kind: 'number', ...bounds }} />
{/each}
