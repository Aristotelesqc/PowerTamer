import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import enFtl from '../../locales/en/proto.ftl?raw';
import frFtl from '../../locales/fr/proto.ftl?raw';

export type Locale = 'en' | 'fr';

const resources = {
  en: new FluentResource(enFtl),
  fr: new FluentResource(frFtl),
};

const bundles: Record<Locale, FluentBundle> = {
  en: createBundle('en', resources.en),
  fr: createBundle('fr', resources.fr),
};

function createBundle(locale: Locale, resource: FluentResource): FluentBundle {
  const bundle = new FluentBundle(locale, { useIsolating: false });
  const errors = bundle.addResource(resource);
  if (errors.length > 0) {
    console.warn(`Fluent resource parse warnings for ${locale}:`, errors);
  }
  return bundle;
}

interface CatalogCheck {
  resolved: string[];
  errors: Record<string, string[]>;
}

export function checkCatalogs(): Record<Locale, CatalogCheck> {
  const keys = [...new Set(
    Object.values(resources).flatMap((resource) =>
      resource.body.map((entry) => entry.id).filter((id) => !id.startsWith('-')),
    ),
  )].sort();

  function check(locale: Locale): CatalogCheck {
    const bundle = bundles[locale];
    const resolved: string[] = [];
    const errors: Record<string, string[]> = {};
    for (const key of keys) {
      const message = bundle.getMessage(key);
      if (message?.value == null) {
        errors[key] = ['missing value'];
        continue;
      }
      const formatErrors: Error[] = [];
      for (const count of [1, 2]) {
        bundle.formatPattern(message.value, {
          locale, count, seconds: 5, detail: 'self-check', current: '146.0.0.0',
          minimum: '135.0.0.0', cpu: '18.5', gpu: '11.0', tier: 'active',
        }, formatErrors);
      }
      if (formatErrors.length === 0) {
        resolved.push(key);
      } else {
        errors[key] = formatErrors.map((error) => error.message);
      }
    }
    return { resolved, errors };
  }

  return { en: check('en'), fr: check('fr') };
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
