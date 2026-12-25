// node proof/probe.mjs <config-name> : plants errors in the UI sources, one case at a time, and records what `check` reports.
import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync, rmSync, mkdirSync, readdirSync, statSync, existsSync } from 'node:fs';
import { join, relative } from 'node:path';
const name = process.argv[2];
const [shard, shards] = (process.argv[3] ?? '0/1').split('/').map(Number);
const ui = join(process.cwd(), 'apps/ui');
const out = join(process.cwd(), 'proof-out');
mkdirSync(out, { recursive: true });
const cli = join(ui, 'node_modules/svelte-check/bin/svelte-check');
const slash = (p) => p.replaceAll('\\', '/');
function check(extra = ['--fail-on-warnings']) {
  const t = Date.now();
  const r = spawnSync(process.execPath, [cli, '--tsconfig', './tsconfig.json', '--output', 'machine-verbose', ...extra], { cwd: ui, encoding: 'utf8', maxBuffer: 1 << 28 });
  const diags = [], rest = [];
  let completed = null;
  for (const line of r.stdout.split(/\r?\n/)) {
    const m = /^\d+ (\{.*\})$/.exec(line);
    if (m) { const d = JSON.parse(m[1]); diags.push({ type: d.type, file: slash(d.filename), line: d.start.line + 1, col: d.start.character + 1, code: d.code, source: d.source, message: d.message }); }
    else if (/COMPLETED/.test(line)) completed = line.replace(/^\d+ /, '');
    else if (line.trim() && !/ START /.test(line)) rest.push(line);
  }
  return { exit: r.status, ms: Date.now() - t, completed, diags, rest: rest.join('\n').slice(0, 1500), stderr: r.stderr.slice(0, 1500) };
}
const walk = (d) => readdirSync(d).flatMap((f) => { const p = join(d, f); return statSync(p).isDirectory() ? walk(p) : [p]; });
const files = walk(join(ui, 'src')).filter((f) => /\.(ts|svelte)$/.test(f)).map((f) => slash(relative(ui, f))).sort();
const result = { name, files: files.length };

result.baseline = check();
console.log(name, 'baseline', result.baseline.exit, result.baseline.completed, result.baseline.ms + 'ms', result.baseline.rest, result.baseline.stderr);

// 1. Coverage: a wrong type in every .ts and .svelte script, a wrong member in every template and an accessibility warning in every template.
const saved = new Map(files.map((f) => [f, readFileSync(join(ui, f), 'utf8')]));
for (const [f, text] of saved) {
  let t = text;
  if (f.endsWith('.ts')) t = `${text}\nconst __ptProbeTs: number = 'x';\n`;
  else {
    const at = t.search(/<script(?![^>]*module)[^>]*>/);
    if (at < 0) t = `<script lang="ts">\n  const __ptProbeScript: number = 'x';\n</script>\n${t}`;
    else { const end = t.indexOf('>', at) + 1; t = `${t.slice(0, end)}\n  const __ptProbeScript: number = 'x';${t.slice(end)}`; }
    const style = t.lastIndexOf('\n<style');
    const add = `\n{('s').__ptProbeTemplate}\n<img src="__ptProbe.png">\n`;
    t = style < 0 ? t + add : t.slice(0, style) + add + t.slice(style);
  }
  writeFileSync(join(ui, f), t);
}
const cov = check();
for (const [f, text] of saved) writeFileSync(join(ui, f), text);
const hit = (re) => new Set(cov.diags.filter((d) => re.test(`${d.code} ${d.message}`)).map((d) => d.file));
const script = cov.diags.filter((d) => d.code === 2322);
const template = hit(/__ptProbeTemplate/), warn = hit(/a11y_missing_attribute/);
const scriptFiles = new Set(script.map((d) => d.file));
result.coverage = {
  exit: cov.exit, completed: cov.completed, ms: cov.ms,
  ts: { total: files.filter((f) => f.endsWith('.ts')).length, missed: files.filter((f) => f.endsWith('.ts') && !scriptFiles.has(f)) },
  svelteScript: { total: files.filter((f) => f.endsWith('.svelte')).length, missed: files.filter((f) => f.endsWith('.svelte') && !scriptFiles.has(f)) },
  svelteTemplate: { missed: files.filter((f) => f.endsWith('.svelte') && !template.has(f)) },
  svelteWarning: { missed: files.filter((f) => f.endsWith('.svelte') && !warn.has(f)) },
};
console.log(name, 'coverage', JSON.stringify(result.coverage));

// 2. One deliberate mistake at a time.
const S = (script, markup = '', style = '') => `<script lang="ts">\n${script}\n</script>\n${markup}\n${style ? `<style>\n${style}\n</style>\n` : ''}`;
const cases = JSON.parse(readFileSync(new URL('./cases.json', import.meta.url), 'utf8'));
result.cases = {};
for (const c of cases.filter((_, i) => i % shards === shard)) {
  const file = join(ui, c.file ?? 'src/views/PtProbe.svelte');
  const before = existsSync(file) ? readFileSync(file, 'utf8') : null;
  let text;
  if (c.replace) { if (!before.includes(c.replace[0])) throw new Error(`${c.id}: text not found`); text = before.replace(c.replace[0], () => c.replace[1]); }
  else if (c.append) text = before + c.append;
  else text = c.raw ?? S(c.script ?? '', c.markup, c.style);
  writeFileSync(file, text);
  const r = check();
  if (before === null) rmSync(file); else writeFileSync(file, before);
  result.cases[c.id] = r;
  console.log(name, c.id, 'exit', r.exit, r.diags.map((d) => `${d.type[0]}:${d.code}@${d.line}:${d.col}`).join(' ') || r.rest.slice(0, 300) || r.stderr.slice(0, 300) || '-');
}
// 3. --fail-on-warnings: same warning with and without the flag.
const w = join(ui, 'src/views/PtProbe.svelte');
writeFileSync(w, '<img src="a.png">\n');
result.failOnWarnings = { with: check().exit, without: check([]).exit };
rmSync(w);
console.log(name, 'failOnWarnings', JSON.stringify(result.failOnWarnings));
writeFileSync(join(out, `${name}-${shard}.json`), JSON.stringify(result, null, 1));
