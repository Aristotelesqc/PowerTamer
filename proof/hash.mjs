// node proof/hash.mjs <dir> <out> : one line per file, with its size and SHA-256.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync, readdirSync, statSync, mkdirSync } from 'node:fs';
import { join, relative, dirname } from 'node:path';
const [dir, out] = process.argv.slice(2);
const walk = (d) => readdirSync(d).flatMap((f) => { const p = join(d, f); return statSync(p).isDirectory() ? walk(p) : [p]; });
const lines = walk(dir).map((p) => { const b = readFileSync(p); return `${createHash('sha256').update(b).digest('hex')} ${b.length} ${relative(dir, p).replaceAll('\\', '/')}`; }).sort((a, b) => a.split(' ')[2] < b.split(' ')[2] ? -1 : 1);
mkdirSync(dirname(out), { recursive: true }); writeFileSync(out, lines.join('\n') + '\n'); console.log(out, lines.length, 'files');
