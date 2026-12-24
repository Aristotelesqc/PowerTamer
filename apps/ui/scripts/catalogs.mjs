// The languages that have a catalog, for tests that must cover every one of them (#484).
import { readdirSync } from 'node:fs';
import { orderLanguages } from '../src/languages.ts';

export const catalogs = new URL('../../../locales/', import.meta.url);
export const languages = orderLanguages(readdirSync(catalogs, { withFileTypes: true })
  .filter((entry) => entry.isDirectory()).map(({ name }) => name));
