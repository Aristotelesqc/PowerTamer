import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import enFtl from '../../locales/en/proto.ftl?raw';
import frFtl from '../../locales/fr/proto.ftl?raw';

export type Locale = 'en' | 'fr';

const bundles: Record<Locale, FluentBundle> = {
  en: createBundle('en', enFtl),
  fr: createBundle('fr', frFtl),
};

function createBundle(locale: Locale, source: string): FluentBundle {
  const bundle = new FluentBundle(locale, { useIsolating: false });
  const resource = new FluentResource(source);
  const errors = bundle.addResource(resource);
  if (errors.length > 0) {
    console.warn(`Fluent resource parse warnings for ${locale}:`, errors);
  }
  return bundle;
}

let currentLocale = $state<Locale>('en');

export function getLocale(): Locale {
  return currentLocale;
}

export function setLocale(next: Locale): void {
  currentLocale = next;
  if (typeof document !== 'undefined') {
    document.documentElement.lang = next;
    document.documentElement.dir = 'ltr';
    document.title = t('common-window-title');
  }
}

export function t(key: string, args?: Record<string, FluentVariable>): string {
  const bundle = bundles[currentLocale];
  const fallback = bundles.en;

  const msg = bundle.getMessage(key) ?? fallback.getMessage(key);
  if (!msg || !msg.value) {
    return key;
  }

  const activeBundle = bundle.hasMessage(key) ? bundle : fallback;
  const errors: Error[] = [];
  const formatted = activeBundle.formatPattern(msg.value, args, errors);
  if (errors.length > 0) {
    console.warn(`Fluent format errors for ${key}:`, errors);
  }
  return formatted;
}
