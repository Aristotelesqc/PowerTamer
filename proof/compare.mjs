import { readFileSync } from 'node:fs';
const [a, b] = ['a', 'b'].map((n) => JSON.parse(readFileSync(`proof-out/${n}.json`, 'utf8')));
const key = (d) => `${d.type} ${d.source}:${d.code} ${d.file}:${d.line}:${d.col}`;
for (const n of ['baseline', 'failOnWarnings']) console.log(n, JSON.stringify([a[n], b[n]].map((x) => ({ ...x, diags: x.diags?.length }))));
console.log('coverage', JSON.stringify(a.coverage), '\n        ', JSON.stringify(b.coverage));
let same = 0;
for (const id of Object.keys(a.cases)) {
  const [x, y] = [a.cases[id], b.cases[id]];
  const [kx, ky] = [x, y].map((r) => r.diags.map(key).sort());
  if (x.exit === y.exit && kx.join() === ky.join()) { same++; console.log('SAME ', id, x.exit, kx.join(' | ')); continue; }
  console.log(!!x.exit === !!y.exit ? 'DIFF ' : 'VERDICT', id, 'exit', x.exit, y.exit);
  for (const [l, r] of [['TS6', x], ['TS7', y]]) { for (const d of r.diags) console.log('   ', l, key(d), d.message.split('\n')[0].slice(0, 160)); if (!r.diags.length) console.log('   ', l, 'no diagnostic', r.rest.slice(0, 400), r.stderr.slice(0, 400)); }
}
console.log(same, 'of', Object.keys(a.cases).length, 'cases identical');
