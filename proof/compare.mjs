import { readFileSync } from 'node:fs';
const [a, b] = ['a', 'b'].map((n) => {
  const parts = [0, 1, 2].map((i) => JSON.parse(readFileSync(`proof-out/${n}-${i}.json`, 'utf8')));
  return { ...parts[0], cases: Object.assign({}, ...parts.map((p) => p.cases)) };
});
const text = (r) => r.diags.map((d) => d.message).sort().join('\n');
const key = (d) => `${d.type} ${d.source}:${d.code} ${d.file}:${d.line}:${d.col}`;
for (const n of ['baseline', 'failOnWarnings']) console.log(n, JSON.stringify([a[n], b[n]].map((x) => ({ ...x, diags: x.diags?.length }))));
console.log('coverage', JSON.stringify(a.coverage), '\n        ', JSON.stringify(b.coverage));
let same = 0, sameText = 0;
for (const id of Object.keys(a.cases)) {
  const [x, y] = [a.cases[id], b.cases[id]];
  const [kx, ky] = [x, y].map((r) => r.diags.map(key).sort());
  if (x.exit === y.exit && kx.join() === ky.join()) { same++; if (text(x) === text(y)) sameText++; else console.log('TEXT ', id, '\n    TS6', text(x), '\n    TS7', text(y)); console.log('SAME ', id, x.exit, kx.join(' | ')); continue; }
  console.log(!!x.exit === !!y.exit ? 'DIFF ' : 'VERDICT', id, 'exit', x.exit, y.exit);
  for (const [l, r] of [['TS6', x], ['TS7', y]]) { for (const d of r.diags) console.log('   ', l, key(d), d.message.split('\n')[0].slice(0, 160)); if (!r.diags.length) console.log('   ', l, 'no diagnostic', r.rest.slice(0, 400), r.stderr.slice(0, 400)); }
}
console.log(same, 'of', Object.keys(a.cases).length, 'cases identical,', sameText, 'with the same message text');
console.log('passes with both:', Object.keys(a.cases).filter((id) => !a.cases[id].exit && !b.cases[id].exit).join(', ') || 'none');
console.log('cases:', Object.keys(a.cases).length, Object.keys(b.cases).length);
