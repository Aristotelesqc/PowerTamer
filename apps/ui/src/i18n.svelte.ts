import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import { Amount, canonicalTag, catalogSources, directionOf, EXACT, isolated, matchLanguage, orderLanguages } from './languages';

type MessageArgs = Record<string, FluentVariable>;

const files = import.meta.glob<string>(
  '../../../locales/*/{ui,status,general,keep-awake-settings,tiers,monitors,lighting}.ftl',
  { eager: true, query: '?raw', import: 'default' },
);
// The mock identity strings are bundled statically in mock-capable builds only.
const mockFiles = __PT_EXPLORATION__
  ? import.meta.glob<string>('../../../locales/*/ui-mock.ftl', { eager: true, query: '?raw', import: 'default' })
  : {};

interface PseudoLanguage { tag: string; direction: 'ltr' | 'rtl'; transform: (text: string) => string }
let pseudo: PseudoLanguage | undefined;
// The pseudo-language on screen: none while a catalog other than English is shown.
let shown: PseudoLanguage | undefined;

/** Shows the English messages through a pseudo-language: the development pages only (#483). */
export function setPseudoLanguage(language: PseudoLanguage | undefined): void {
  pseudo = language;
}

export function createBundle(locale: string, source: string): FluentBundle {
  const bundle = new FluentBundle(locale, {
    transform: (text) => (locale === 'en' && shown ? shown.transform(text) : text),
  });
  const errors = bundle.addResource(new FluentResource(source));
  if (errors.length) console.warn('UI_CATALOG_INVALID', locale, errors);
  return bundle;
}

const bundles = new Map(Object.entries(catalogSources({ ...files, ...mockFiles }))
  .map(([code, source]) => [code, createBundle(code, source)]));

/** The languages with a catalog, English first. */
export const catalogLanguages: readonly string[] = orderLanguages(bundles.keys());

/** Registers catalogs from lazily loaded modules such as exploration before mounting (ADR 0022 §3). */
export function registerCatalogs(sources: Record<string, string>): void {
  for (const [code, source] of Object.entries(sources)) {
    const errors = bundles.get(code)?.addResource(new FluentResource(source));
    if (errors?.length) console.warn('UI_CATALOG_INVALID', code, errors);
  }
}

let locale = $state('en');
let formattingLocale = $state('en');

export function setLocale(language: string): void {
  formattingLocale = canonicalTag(language) ?? 'en';
  locale = matchLanguage(formattingLocale, catalogLanguages) ?? 'en';
  shown = locale === 'en' ? pseudo : undefined;
  document.documentElement.lang = shown?.tag ?? locale;
  document.documentElement.dir = shown?.direction ?? directionOf(locale);
}

export function resolve(bundle: FluentBundle, key: string, args?: MessageArgs): string | undefined {
  const value = bundle.getMessage(key)?.value;
  if (value == null) return;

  const errors: Error[] = [];
  const text = bundle.formatPattern(value, args, errors);
  if (errors.length === 0) return text;

  console.warn('UI_MESSAGE_INVALID', bundle.locales[0], key, errors);
}

export function t(key: string, args?: MessageArgs): string {
  for (const code of new Set([locale, 'en'])) {
    const bundle = bundles.get(code);
    const text = bundle && resolve(bundle, key, args);
    if (text !== undefined) return text;
  }
  return key;
}

export function formatUtcDate(timestamp: string, includeTime = false): string {
  return new Intl.DateTimeFormat(formattingLocale, {
    dateStyle: 'medium',
    ...(includeTime ? { timeStyle: 'short' } : {}),
    timeZone: 'UTC',
  }).format(Date.parse(timestamp));
}

export function formatNumber(value: number, unit?: 'second' | 'minute' | 'hour' | 'percent'): string {
  return new Intl.NumberFormat(formattingLocale, {
    ...(unit ? { style: 'unit', unit } : {}),
    ...EXACT,
  }).format(value);
}

/** A number that a sentence counts with, as a message argument. */
export function amount(value: number): Amount {
  return new Amount(value, formatNumber(value), EXACT);
}

/** A size in pixels, a position or a rate: no thousands separator. */
export function formatPlainNumber(value: number): string {
  return new Intl.NumberFormat(formattingLocale, { useGrouping: false, ...EXACT }).format(value);
}

/** Names one after the other, with the separators of the language of the text. */
export function formatList(items: readonly string[]): string {
  return new Intl.ListFormat(locale, { type: 'conjunction', style: 'narrow' }).format(items.map(isolated));
}

export function formatDuration(seconds: number): string {
  if (seconds > 0 && seconds % 3600 === 0) return formatNumber(seconds / 3600, 'hour');
  if (seconds > 0 && seconds % 60 === 0) return formatNumber(seconds / 60, 'minute');
  return formatNumber(seconds, 'second');
}
