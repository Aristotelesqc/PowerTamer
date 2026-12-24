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

function parseTag(tag: string): Intl.Locale | undefined {
  try {
    return new Intl.Locale(tag.replaceAll('_', '-'));
  } catch {
    return undefined;
  }
}

/** A language tag as `Intl` writes it, or `undefined` for a text that is not one. */
export function canonicalTag(tag: string): string | undefined {
  const locale = parseTag(tag);
  // `Intl` drops the value `true`, which can leave a tag that it refuses: `fr-x-true` gives `fr-x`.
  return locale && (parseTag(locale.toString()) ?? parseTag(locale.baseName))?.toString();
}

/** The catalog of a language tag: the same tag, else the first one with the same language and script. */
export function matchLanguage(tag: string, available: Iterable<string>): string | undefined {
  const wanted = parseTag(tag);
  if (!wanted) return undefined;
  const { language, script } = wanted.maximize();
  const ordered = orderLanguages(available);
  return ordered.find((candidate) => candidate === wanted.baseName) ?? ordered.find((candidate) => {
    const likely = new Intl.Locale(candidate).maximize();
    return likely.language === language && likely.script === script;
  });
}

/** The name of a language in that language, with the capital that a list entry takes. */
export function languageName(tag: string): string {
  const name = new Intl.DisplayNames([tag], { type: 'language', languageDisplay: 'standard' }).of(tag) ?? tag;
  const [first = '', ...rest] = name;
  return first.toLocaleUpperCase(tag) + rest.join('');
}

/** A name or a version inside other text: it keeps its own direction and moves nothing around it. */
export function isolated(text: string): string {
  return `\u2068${text}\u2069`;
}

/** The direction of a language, from its script. */
export function directionOf(tag: string): 'ltr' | 'rtl' {
  return new Intl.Locale(tag).getTextInfo().direction === 'rtl' ? 'rtl' : 'ltr';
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

/** Every digit of a number, for its text and its plural form alike: 1.0001 is not one. */
export const EXACT: Intl.NumberFormatOptions = { maximumSignificantDigits: 21 };

/**
 * A number that a sentence counts with: the message shows `text` and picks its plural form from
 * `value`, with the options that wrote the text. A message uses it as it is: `NUMBER()`, which
 * ADR 0010 leaves out, would write another text.
 */
export class Amount extends FluentNumber {
  readonly text: string;

  constructor(value: number, text: string, options: Intl.NumberFormatOptions) {
    super(value, options);
    this.text = text;
  }

  override toString(): string {
    return this.text;
  }
}
