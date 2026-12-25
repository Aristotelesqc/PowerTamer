// node evidence-src/variants.mjs OUT: phone variants of the nine diagrams of the two vision documents.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import { transformMarkdown } from '../tools/mermaid-render/render.mjs';
const req = createRequire(path.resolve('tools/mermaid-render/package.json'));
const { createMermaid } = await import(pathToFileURL(req.resolve('mermaid')).href).catch(() => import(import.meta.resolve('../tools/mermaid-render/node_modules/mermaid/dist/mermaid.core.mjs')));
const out = process.argv[2]; mkdirSync(out, { recursive: true });
const rows = [];
for (const f of ['apps/ui/harness/VISION.md', 'docs/product-vision.md']) {
  const { diagrams } = transformMarkdown(readFileSync(f, 'utf8'), { filePosixPath: f });
  let n = 0;
  for (const d of diagrams) {
    n += 1;
    const base = `${f.includes('harness') ? 'harness' : 'product'}-${n}`;
    const cases = { asis: d.source };
    if (d.source.startsWith('flowchart LR')) cases.tb = d.source.replace('flowchart LR', 'flowchart TB');
    for (const [k, src] of Object.entries(cases)) for (const theme of ['default', 'dark']) {
      const m = createMermaid();
      m.initialize({ deterministic: true, theme, output: { cssVariables: false }, flowchart: { useMaxWidth: false } });
      const name = `${base}-${k}-${theme === 'dark' ? 'dark' : 'light'}`;
      const { svg } = await m.render(name, src);
      writeFileSync(path.join(out, `${name}.svg`), svg.endsWith('\n') ? svg : `${svg}\n`);
      if (theme === 'default') rows.push(`${name} ${/<svg[^>]*>/.exec(svg)[0].replace(/font-family="[^"]*"/, '')}`);
    }
  }
}
writeFileSync(path.join(out, 'roots.txt'), rows.join('\n') + '\n');
