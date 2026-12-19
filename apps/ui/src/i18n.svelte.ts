import { FluentBundle, FluentResource } from '@fluent/bundle';
import enUi from '../../../locales/en/ui.ftl?raw';
import frUi from '../../../locales/fr/ui.ftl?raw';
import enMockUi from '../../../locales/en/ui-mock.ftl?raw';
import frMockUi from '../../../locales/fr/ui-mock.ftl?raw';
import enStatus from '../../../locales/en/status.ftl?raw';
import frStatus from '../../../locales/fr/status.ftl?raw';
import enGeneral from '../../../locales/en/general.ftl?raw';
import frGeneral from '../../../locales/fr/general.ftl?raw';
import enKeepAwake from '../../../locales/en/keep-awake-settings.ftl?raw';
import frKeepAwake from '../../../locales/fr/keep-awake-settings.ftl?raw';
import enTiers from '../../../locales/en/tiers.ftl?raw';
import frTiers from '../../../locales/fr/tiers.ftl?raw';
import enMonitors from '../../../locales/en/monitors.ftl?raw';
import frMonitors from '../../../locales/fr/monitors.ftl?raw';
import enLighting from '../../../locales/en/lighting.ftl?raw';
import frLighting from '../../../locales/fr/lighting.ftl?raw';

type Locale = 'en' | 'fr';
type MessageArgs = Record<string, string | number>;

export function createBundle(locale: Locale, source: string): FluentBundle {
  const bundle = new FluentBundle(locale);
  const errors = bundle.addResource(new FluentResource(source));
  if (errors.length) console.warn('UI_CATALOG_INVALID', locale, errors);
  return bundle;
}

const bundles = {
  en: createBundle('en', [enUi, __PT_EXPLORATION__ ? enMockUi : '', enStatus, enGeneral, enKeepAwake, enTiers, enMonitors, enLighting].join('\n')),
  fr: createBundle('fr', [frUi, __PT_EXPLORATION__ ? frMockUi : '', frStatus, frGeneral, frKeepAwake, frTiers, frMonitors, frLighting].join('\n')),
};

/**
 * Registers catalogs from lazily loaded modules such as exploration before mounting (ADR 0022 §3).
 * The mock identity strings are bundled statically in mock-capable builds.
 */
export function registerCatalogs(sources: Record<Locale, string>): void {
  for (const code of ['en', 'fr'] as const) {
    const errors = bundles[code].addResource(new FluentResource(sources[code]));
    if (errors.length) console.warn('UI_CATALOG_INVALID', code, errors);
  }
}

let locale = $state<Locale>('en');
let formattingLocale = $state('en');

export function setLocale(language: string): void {
  try {
    formattingLocale = Intl.getCanonicalLocales(language)[0] ?? 'en';
  } catch {
    formattingLocale = 'en';
  }
  locale = formattingLocale.split('-')[0] === 'fr' ? 'fr' : 'en';
  document.documentElement.lang = locale;
  document.documentElement.dir = 'ltr';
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
  return resolve(bundles[locale], key, args) ??
    (locale === 'fr' ? resolve(bundles.en, key, args) : undefined) ?? key;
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
    maximumSignificantDigits: 21,
  }).format(value);
}

export function formatDuration(seconds: number): string {
  if (seconds > 0 && seconds % 3600 === 0) return formatNumber(seconds / 3600, 'hour');
  if (seconds > 0 && seconds % 60 === 0) return formatNumber(seconds / 60, 'minute');
  return formatNumber(seconds, 'second');
}
