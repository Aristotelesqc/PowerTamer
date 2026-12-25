// The languages of the workbench and its pages (#483): PowerTamer's catalogs, then the
// pseudo-languages of the geometry harness, which this host makes from its English text.
import { createLanguages } from '../scripts/geometry/languages.mjs';
import { createBundle, resolve, setLocale, setPseudoLanguage } from '../src/i18n.svelte';
import { catalogSources, orderLanguages } from '../src/languages';

export interface Language {
  tag: string;
  direction: 'ltr' | 'rtl';
  pseudo: boolean;
  transform?: (text: string) => string;
}

const SOURCE = 'en';
// Without `?lang=`, the pages show the longer labels.
const DEFAULT = 'fr';

const bundles = new Map(Object.entries(catalogSources(import.meta.glob<string>(
  '../../../locales/*/{ui-preview,exploration}.ftl',
  { eager: true, query: '?raw', import: 'default' },
))).map(([tag, source]) => [tag, createBundle(tag, source)]));

export const LANGUAGES: readonly Language[] = createLanguages()
  .declareLanguages({ source: SOURCE, languages: orderLanguages(bundles.keys()) });

export function languageOf(tag: string | null): Language {
  return LANGUAGES.find((language) => language.tag === tag)
    ?? LANGUAGES.find((language) => language.tag === DEFAULT)!;
}

/** The catalog of a language: a pseudo-language changes the text of the source catalog. */
export const catalogOf = ({ tag, pseudo }: Language): string => (pseudo ? SOURCE : tag);

/** Shows this page in a language, before anything is mounted. */
export function showLanguage(language: Language): void {
  setPseudoLanguage(language.pseudo ? language as Required<Language> : undefined);
  setLocale(catalogOf(language));
  document.documentElement.lang = language.tag;
  document.documentElement.dir = language.direction;
}

/** A sample text or a text of the workbench, in English where the catalog has none. */
export function message(locale: string, key: string): string {
  for (const tag of [locale, SOURCE]) {
    const bundle = bundles.get(tag);
    const text = bundle && resolve(bundle, key);
    if (text !== undefined) return text;
  }
  return key;
}
