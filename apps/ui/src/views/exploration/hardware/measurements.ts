import { formatNumber, t } from '../../../i18n.svelte';
import type { Reading } from '../../../exploration/scenarios';

export function readingText(reading: Reading<number>, format: (number: number) => string): string {
  if ('value' in reading) {
    const value = format(reading.value);
    return reading.state === 'stale' ? t('exploration-reading-stale', { value }) : value;
  }
  return t('exploration-reading-' + reading.state);
}

export const percent = (number: number): string => formatNumber(number, 'percent');
export const celsius = (number: number): string => t('exploration-unit-celsius', { value: formatNumber(number) });
export const watts = (number: number): string => t('exploration-unit-watts', { value: formatNumber(number) });
export const rpm = (number: number): string => t('exploration-unit-rpm', { value: formatNumber(number) });
