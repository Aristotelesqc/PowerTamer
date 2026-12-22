// Languages for the UI layout harness (#483): what a host declares, and the
// pseudo-languages that RenderRail adds for any host.
//
// A pseudo-language shows, without a translation, what a real one would break:
// cut text, text written in code, sentences glued together, a layout that assumes
// left to right or spaces between words. Pure functions on text: no host, message
// format, DOM or Playwright here.

const LETTER = /\p{L}/u;
// Markup, placeholders, entities and access keys keep their exact text.
const KEPT = /(<[^<>]*>|\{[^{}]*\}|&(?:#\w+|\w+);|&\p{L}|%[sd])/u;
const ACCENTS = Object.fromEntries([...'aåbƀcçdðeéfƒgĝhĥiîjĵkķlļmɱnñoöpþqɋrŕsštţuûvṽwŵxẋyýzž'
  + 'AÅBƁCÇDÐEÉFƑGĜHĤIÎJĴKĶLĻMṀNÑOÖPÞQɊRŔSŠTŢUÛVṼWŴXẊYÝZŽ'].reduce((pairs, char, index, all) => (
  index % 2 ? pairs : [...pairs, [char, all[index + 1]]]), []));
const FILLER = ['öñé', 'ţŵö', 'ţĥŕéé', 'ƒöûŕ', 'ƒîṽé', 'šîẋ'];
const EAST_ASIAN = [...'設定画面の表示言語を選択する한국어화면簡体字與繁體字'];
const WIDE = { '.': '。', ',': '、', ':': '：', ';': '；', '!': '！', '?': '？' };
const RLO = '\u202e';
const PDF = '\u202c';

const lengthOf = (text) => [...text].length;

/** Applies `change` to the text between the kept parts, and leaves the outer spaces outside. */
function inside(text, wrap, change) {
  const [, before, body, after] = /^(\s*)([\s\S]*?)(\s*)$/.exec(text);
  if (!LETTER.test(body)) return text;
  const changed = body.split(KEPT).map((part, index) => (index % 2 ? part : change(part))).join('');
  return before + wrap(changed, body) + after;
}

/** Accented and longer, between brackets: at least 40 % longer, twice as long for one or two words. */
function longer(text) {
  return inside(text, (changed, body) => {
    const target = Math.ceil(lengthOf(body) * (body.split(/\s+/).length <= 2 ? 2 : 1.4));
    let result = changed;
    for (let index = 0; lengthOf(result) < target; index += 1) result += ` ${FILLER[index % FILLER.length]}`;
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
  let next = 0;
  return inside(text, (changed) => changed, (part) => part
    .replace(/\p{L}+/gu, (word) => Array.from({ length: Math.ceil(lengthOf(word) / 2) },
      () => EAST_ASIAN[next++ % EAST_ASIAN.length]).join(''))
    .replace(/(?<=\P{ASCII})[.,:;!?]/gu, (mark) => WIDE[mark])
    .replace(/(?<=\P{ASCII}) (?=\P{ASCII})/gu, ''));
}

/** What remains of a visible text once its transformed parts and the declared data are removed. */
function leftovers(transformed, foreign) {
  return (text, data = []) => {
    const rest = [...data].sort((a, b) => b.length - a.length)
      .reduce((value, known) => value.replaceAll(known, ' '), text).replace(transformed, ' ');
    return rest.match(foreign) ?? [];
  };
}

/**
 * `transform` turns a source text into the pseudo-language. `untranslated` lists the words of a
 * visible text that did not go through it: written in code, or missing from the host's `data`.
 */
export const PSEUDO_LANGUAGES = [
  {
    tag: 'en-XA', direction: 'ltr', pseudo: true, transform: longer,
    untranslated: leftovers(/\[[^[\]]*\]/gu, /\p{L}[\p{L}\p{M}’'-]*/gu),
  },
  {
    tag: 'ar-XB', direction: 'rtl', pseudo: true, transform: rightToLeft,
    untranslated: leftovers(/\u202e[^\u202c]*\u202c/gu, /\p{L}[\p{L}\p{M}’'-]*/gu),
  },
  {
    // Japanese as the base: Windows then picks one regular face for Han and kana.
    tag: 'ja-XC', direction: 'ltr', pseudo: true, transform: eastAsian,
    untranslated: leftovers(/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]+/gu, /\p{L}[\p{L}\p{M}’'-]*/gu),
  },
];

/** The direction of a language, from its script. */
export function directionOf(tag) {
  const locale = new Intl.Locale(tag);
  const { direction } = locale.getTextInfo?.() ?? locale.textInfo ?? {};
  if (!direction) throw new Error(`the runtime does not know the direction of ${tag}`);
  return direction;
}

/**
 * The languages a host declares, then the pseudo-languages. A host gives its source language and
 * the BCP 47 tag of each language; a direction only where the script does not settle it.
 */
export function declareLanguages({ source, languages }) {
  const declared = languages.map((entry) => (typeof entry === 'string' ? { tag: entry } : entry))
    .map(({ tag, direction }) => ({ tag, direction: direction ?? directionOf(tag), pseudo: false }));
  const tags = declared.map(({ tag }) => tag);
  if (new Set(tags).size !== tags.length) throw new Error(`a language is declared twice: ${tags.join(', ')}`);
  if (!tags.includes(source)) throw new Error(`the source language ${source} is not declared`);
  const reserved = PSEUDO_LANGUAGES.find(({ tag }) => tags.includes(tag));
  if (reserved) throw new Error(`${reserved.tag} is a pseudo-language of the harness`);
  return [...declared, ...PSEUDO_LANGUAGES];
}
