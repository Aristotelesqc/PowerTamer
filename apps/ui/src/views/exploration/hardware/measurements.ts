import { formatNumber, t } from '../../../i18n.svelte';
import type { Reading } from '../../../exploration/scenarios';

export function readingText(reading: Reading<number>, format: (number: number) => string): string {
  if ('value' in reading) {
    const value = format(reading.value);
    return reading.state === 'stale' ? t('hardware-reading-stale', { value }) : value;
  }
  return t('hardware-reading-' + reading.state);
}

export const percent = (number: number): string => formatNumber(number, 'percent');
export const celsius = (number: number): string => t('hardware-celsius', { value: formatNumber(number) });
export const watts = (number: number): string => t('hardware-watts', { value: formatNumber(number) });
export const rpm = (number: number): string => t('hardware-rpm', { value: formatNumber(number) });
