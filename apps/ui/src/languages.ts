// The rule that picks a language, as crates/powertamer-contracts/src/language.rs applies it:
// both run the cases of crates/powertamer-contracts/tests/language-cases.txt (#484).

import { FluentNumber } from '@fluent/bundle';

/** English first, then the catalogs without a region, with the likely region, and the others. */
export function orderLanguages(tags: Iterable<string>): string[] {
  const rank = (tag: string) => {
    const { language, script, region } = new Intl.Locale(tag);
    if (tag === 'en') return 0;
    if (!region) return 1;
    return region === new Intl.Locale(language, { script }).maximize().region ? 2 : 3;
  };
  return [...tags].sort((a, b) => rank(a) - rank(b) || (a < b ? -1 : 1));
}

/** The catalog of a language tag: the same tag, else the same language and script. */
export function matchLanguage(tag: string, available: readonly string[]): string | undefined {
  try {
    const wanted = new Intl.Locale(tag.replaceAll('_', '-'));
    const { language, script } = wanted.maximize();
    return available.find((candidate) => candidate === wanted.baseName) ?? available.find((candidate) => {
      const likely = new Intl.Locale(candidate).maximize();
      return likely.language === language && likely.script === script;
    });
  } catch {
    return undefined;
  }
}

/** The name of a language in that language, with the capital that a list entry takes. */
export function languageName(tag: string): string {
  const name = new Intl.DisplayNames([tag], { type: 'language', languageDisplay: 'standard' }).of(tag) ?? tag;
  const [first = '', ...rest] = name;
  return first.toLocaleUpperCase(tag) + rest.join('');
}

/** Groups catalog files imported with `import.meta.glob('…/locales/<language>/<file>.ftl')`. */
export function catalogSources(files: Record<string, string>): Record<string, string> {
  const sources: Record<string, string> = {};
  for (const [path, source] of Object.entries(files)) {
    const tag = path.split('/').at(-2) ?? '';
    sources[tag] = `${sources[tag] ?? ''}${source}\n`;
  }
  return sources;
}

/** A number that a sentence counts with: the message shows `text` and picks its plural form from `value`. */
export class Amount extends FluentNumber {
  readonly text: string;

  constructor(value: number, text: string) {
    super(value);
    this.text = text;
  }

  override toString(): string {
    return this.text;
  }
}
