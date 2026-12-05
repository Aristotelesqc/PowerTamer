import { FluentBundle, FluentResource } from '@fluent/bundle';
import enSource from '../../../locales/en/ui.ftl?raw';
import frSource from '../../../locales/fr/ui.ftl?raw';

type Locale = 'en' | 'fr';
type MessageKey = 'ui-window-title' | 'ui-settings-coming';

export function createBundle(locale: Locale, source: string): FluentBundle {
  const bundle = new FluentBundle(locale);
  const errors = bundle.addResource(new FluentResource(source));
  if (errors.length) console.warn('UI_CATALOG_INVALID', locale, errors);
  return bundle;
}

const bundles = {
  en: createBundle('en', enSource),
  fr: createBundle('fr', frSource),
};

let locale = $state<Locale>('en');

export function setLocale(language: string): void {
  locale = language.toLowerCase().split('-')[0] === 'fr' ? 'fr' : 'en';
  document.documentElement.lang = locale;
  document.documentElement.dir = 'ltr';
}

export function resolve(bundle: FluentBundle, key: string): string | undefined {
  const value = bundle.getMessage(key)?.value;
  if (value == null) return;

  const errors: Error[] = [];
  const text = bundle.formatPattern(value, undefined, errors);
  if (errors.length === 0) return text;

  console.warn('UI_MESSAGE_INVALID', bundle.locales[0], key, errors);
}

export function t(key: MessageKey): string {
  return resolve(bundles[locale], key) ?? (locale === 'fr' ? resolve(bundles.en, key) : undefined) ?? key;
}
