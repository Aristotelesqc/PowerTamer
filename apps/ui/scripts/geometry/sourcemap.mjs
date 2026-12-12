// Minimal source map reader (version 3): maps a generated position to the original
// one. Pure, no Node APIs. The inspector uses it to turn a rule's line in the
// injected dev stylesheet into the source file and line (Vite `css.devSourcemap`).

const BASE64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

function decodeSegment(segment) {
  const values = [];
  let shift = 0;
  let value = 0;
  for (const char of segment) {
    const digit = BASE64.indexOf(char);
    if (digit < 0) throw new SyntaxError(`invalid base64 VLQ digit ${char}`);
    value += (digit & 31) << shift;
    if (digit & 32) shift += 5;
    else {
      values.push(value & 1 ? -(value >>> 1) : value >>> 1);
      value = 0;
      shift = 0;
    }
  }
  return values;
}

// Returns { source, line, column } (all 0-based, source as listed in the map), or null.
export function originalPosition(map, line, column = 0) {
  const lines = map.mappings.split(';');
  if (line < 0 || line >= lines.length) return null;
  let source = 0;
  let originalLine = 0;
  let originalColumn = 0;
  let best = null;
  for (let index = 0; index <= line; index += 1) {
    let generatedColumn = 0;
    for (const segment of lines[index] ? lines[index].split(',') : []) {
      const fields = decodeSegment(segment);
      generatedColumn += fields[0];
      if (fields.length >= 4) {
        source += fields[1];
        originalLine += fields[2];
        originalColumn += fields[3];
        if (index === line && generatedColumn <= column) {
          best = { source: map.sources[source], line: originalLine, column: originalColumn };
        }
      }
    }
  }
  return best;
}

export function parseDataUrlMap(url) {
  const match = /^data:application\/json(?:;charset=[^;,]+)?(;base64)?,(.*)$/s.exec(url ?? '');
  if (!match) return null;
  const text = match[1] ? atob(match[2]) : decodeURIComponent(match[2]);
  return JSON.parse(new TextDecoder().decode(Uint8Array.from(text, (char) => char.charCodeAt(0))));
}
