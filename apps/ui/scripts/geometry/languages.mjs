// Languages for the UI layout harness (#483): what a host declares, and the
// pseudo-languages that RenderRail adds for any host.
//
// A pseudo-language shows, without a translation, what a real one would break:
// cut text, text written in code, sentences glued together, a layout that assumes
// left to right or spaces between words. Pure functions on text: no host, message
// format, DOM or Playwright here.
//
// The host formats numbers, dates and plurals with its source language: a
// pseudo-language is no locale of the platform.
//
// Like core.mjs, everything lives inside one factory, which can run anywhere.

export function createLanguages() {
  const LETTER = /\p{L}/u;
  // Markup, placeholders, entities and access keys keep their exact text.
  const KEPT = /(<[^<>]*>|\{[^{}]*\}|&(?:#\w+|\w+);|&\p{L}|%(?:\d+\$)?[sd])/u;
  const ACCENTS = Object.fromEntries([...'aåbƀcçdðeéfƒgĝhĥiîjĵkķlļmɱnñoöpþqɋrŕsštţuûvṽwŵxẋyýzž'
    + 'AÅBƁCÇDÐEÉFƑGĜHĤIÎJĴKĶLĻMṀNÑOÖPÞQɊRŔSŠTŢUÛVṼWŴXẊYÝZŽ'].reduce((pairs, char, index, all) => (
    index % 2 ? pairs : [...pairs, [char, all[index + 1]]]),
  // Brackets of the source would read as the delimiters.
  [['[', '('], [']', ')']]));
  const FILLER = ['öñé', 'ţŵö', 'ţĥŕéé', 'ƒöûŕ', 'ƒîṽé', 'šîẋ'];
  // The three scripts take turns, so that a short label has them all.
  const EAST_ASIAN = [...'設の화定を면表示언語る어選す국択と글簡が자體に말'];
  const WIDE = { '.': '。', ',': '、', ':': '：', ';': '；', '!': '！', '?': '？' };
  const RLO = '\u202e';
  const PDF = '\u202c';

  const lengthOf = (text) => [...text].length;
  // What the reader sees: tags take no room.
  const shown = (text) => text.replace(/<[^<>]*>/g, '');

  /** Applies `change` to the text between the kept parts, and leaves the outer spaces outside. */
  function inside(text, wrap, change) {
    const [, before, body, after] = /^(\s*)([\s\S]*?)(\s*)$/.exec(text);
    const parts = body.split(KEPT); // every second part is kept
    if (!parts.some((part, index) => index % 2 === 0 && LETTER.test(part))) return text;
    return before + wrap(parts.map((part, index) => (index % 2 ? part : change(part))).join(''), body) + after;
  }

  /** Accented and longer, between brackets: at least 40 % longer, twice as long for one or two words. */
  function longer(text) {
    return inside(text, (changed, body) => {
      const visible = shown(body).trim();
      const target = Math.ceil(lengthOf(visible) * (visible.split(/\s+/).length <= 2 ? 2 : 1.4));
      let result = changed;
      for (let index = 0; lengthOf(shown(result)) < target; index += 1) result += ` ${FILLER[index % FILLER.length]}`;
      return `[${result}]`;
    }, (part) => [...part].map((char) => {
      const accented = ACCENTS[char] ?? char;
      // Longer words, not only more words: a compound word cannot wrap.
      return /[aeiou]/.test(char) ? accented + accented : accented;
    }).join(''));
  }

  /** The same letters, displayed from right to left. */
  function rightToLeft(text) {
    return inside(text, (changed) => `${RLO}${changed}${PDF}`, (part) => part);
  }

  /** Han, kana and Hangul without spaces: font fallback, line breaks and line height. */
  function eastAsian(text) {
    // Two labels of the same length must not become the same text.
    let next = [...text].reduce((sum, char) => sum + char.codePointAt(0), 0);
    return inside(text, (changed) => changed, (part) => part
      .replace(/[\p{L}\p{M}]+/gu, (word) => Array.from({ length: Math.ceil(lengthOf(word) / 2) },
        () => EAST_ASIAN[next++ % EAST_ASIAN.length]).join(''))
      .replace(/(?<=\P{ASCII})[.,:;!?]/gu, (mark) => WIDE[mark])
      .replace(/(?<=\P{ASCII}) (?=\P{ASCII})/gu, ''));
  }

  /**
   * What remains of a visible text once its transformed parts, the declared data and the access keys
   * are removed, after the places where two messages are glued.
   */
  function leftovers(transformed, glued = /(?!)/g) {
    return (text, data = []) => {
      const own = [...data].filter(Boolean).sort((a, b) => b.length - a.length)
        .reduce((value, known) => value.replaceAll(known, '\ufffc'), text);
      const words = own.replace(transformed, ' ').replace(/&\p{L}/gu, ' ').match(/\p{L}[\p{L}\p{M}’'-]*/gu);
      return [...own.match(glued) ?? [], ...words ?? []];
    };
  }

  /**
   * `transform` turns a source text into the pseudo-language: the texts of a parsed message, not a
   * source with nested braces. `untranslated` lists the words of a
   * visible text that did not go through it: written in code, or missing from the host's `data`. In
   * `en-XA` it also finds two messages glued together, by their brackets. A message around a value has
   * the value there; if that value is a message too, the host puts it between Unicode isolates
   * (U+2066 to U+2069), as a right-to-left sentence needs anyway. Separate items in a row, with a
   * middle dot, a bullet or a bar between them, make no sentence and are not glued.
   */
  const PSEUDO_LANGUAGES = [
    {
      tag: 'en-XA', direction: 'ltr', pseudo: true, transform: longer,
      untranslated: leftovers(/\[[^[\]]*\]/gu, /\](?!\s*[·•|]\s*\[)[^\p{L}\p{N}\ufffc\u2066-\u2069[\]]*\[/gu),
    },
    {
      tag: 'ar-XB', direction: 'rtl', pseudo: true, transform: rightToLeft,
      untranslated: leftovers(/\u202e[^\u202c]*\u202c/gu),
    },
    {
      // Japanese as the base: Windows then picks one regular face for Han and kana.
      tag: 'ja-XC', direction: 'ltr', pseudo: true, transform: eastAsian,
      untranslated: leftovers(/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]+/gu),
    },
  ];

  /** The direction of a language, from its script. */
  function directionOf(tag) {
    const locale = new Intl.Locale(tag);
    const { direction } = locale.getTextInfo?.() ?? locale.textInfo ?? {};
    if (!direction) throw new Error(`the runtime does not know the direction of ${tag}`);
    return direction;
  }

  /**
   * The languages a host declares, then the pseudo-languages. A host gives its source language and
   * the BCP 47 tag of each language; a direction only where the script does not settle it.
   */
  function declareLanguages({ source, languages }) {
    const declared = languages.map((entry) => (typeof entry === 'string' ? { tag: entry } : entry))
      .map(({ tag, direction = directionOf(tag) }) => ({ tag: Intl.getCanonicalLocales(tag)[0], direction, pseudo: false }));
    const lost = declared.find(({ direction }) => !['ltr', 'rtl'].includes(direction));
    if (lost) throw new Error(`the direction of ${lost.tag} must be ltr or rtl`);
    const tags = declared.map(({ tag }) => tag);
    const [origin] = Intl.getCanonicalLocales(source);
    if (new Set(tags).size !== tags.length) throw new Error(`a language is declared twice: ${tags.join(', ')}`);
    if (!tags.includes(origin)) throw new Error(`the source language ${source} is not declared`);
    const reserved = PSEUDO_LANGUAGES.find(({ tag }) => tags.includes(tag));
    if (reserved) throw new Error(`${reserved.tag} is a pseudo-language of the harness`);
    return [...declared, ...PSEUDO_LANGUAGES];
  }

  return { PSEUDO_LANGUAGES, directionOf, declareLanguages };
}
