import { EXPLORATORY_DRAWINGS, EXPLORATORY_SYMBOLS, SYMBOLS, type IconName } from '../src/icons.ts';

/** Every shared icon, for the lab and the checks. Kept out of `src` so that no build ships the list. */
export const ICON_NAMES = [
  ...Object.keys(SYMBOLS), ...Object.keys(EXPLORATORY_SYMBOLS), ...EXPLORATORY_DRAWINGS,
] as readonly IconName[];
