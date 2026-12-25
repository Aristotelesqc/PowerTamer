// node proof/silent.mjs <a|b> : which files are counted, and whether the TypeScript 7 mode can pass without the Svelte files.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync, renameSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
const name = process.argv[2], ui = join(process.cwd(), 'apps/ui');
const cli = join(ui, 'node_modules/svelte-check/bin/svelte-check');
const run = () => { const r = spawnSync(process.execPath, [cli, '--tsconfig', './tsconfig.json', '--fail-on-warnings', '--output', 'machine'], { cwd: ui, encoding: 'utf8', maxBuffer: 1 << 28 }); return { exit: r.status, out: (r.stdout + r.stderr).trim() }; };
const show = (id, r) => console.log(`RESULT ${name} ${id}: exit ${r.exit}\n${r.out.split('\n').filter((l) => !/ START /.test(l)).slice(0, 6).map((l) => '    ' + l.slice(0, 300)).join('\n')}`);
const index = join(ui, 'node_modules/svelte-check/dist/src/index.js'), original = readFileSync(index, 'utf8');
const mark = '    for (const diagnostic of diagnostics) {\n        writer.file(';
if (!original.includes(mark)) throw new Error('mark not found');
writeFileSync(index, original.replace(mark, "    for (const diagnostic of diagnostics) {\n        console.log('PTFILE ' + diagnostic.filePath);\n        writer.file("));
const listed = run(); writeFileSync(index, original);
const files = listed.out.split(/\r?\n/).filter((l) => l.startsWith('PTFILE ')).map((l) => l.slice(7).replaceAll('\\', '/').replace(/^.*\/apps\/ui\//i, '').replace(/^.*\/node_modules\//, 'node_modules/')).sort();
mkdirSync('proof-out', { recursive: true }); writeFileSync(`proof-out/files-${name}.txt`, files.join('\n') + '\n');
console.log(name, files.length, 'files');
const config = join(ui, 'tsconfig.json'), tsconfig = readFileSync(config, 'utf8');
const svelteConfig = join(ui, 'svelte.config.js'), svelte = readFileSync(svelteConfig, 'utf8');
show('baseline', run());
if (name === 'b') {
  const bad = join(ui, 'src/views/PtProbe.svelte');
  const entry = '"contentMappers": [{ "package": "@sveltejs/ts-content-mapper" }],';
  if (!tsconfig.includes(entry)) throw new Error('entry not found');
  writeFileSync(config, tsconfig.replace(entry, '')); show('entry removed', run());
  writeFileSync(config, tsconfig.replace(entry, entry.replace(' }]', ', "include": ["nowhere/**/*"] }]'))); show('mapper include matches nothing', run());
  writeFileSync(config, tsconfig.replace(entry, entry.replace(' }]', ', "extensions": [".vue"] }]'))); show('mapper registered for another extension', run());
  writeFileSync(config, tsconfig);
  const pkg = join(ui, 'node_modules/@sveltejs/ts-content-mapper');
  renameSync(pkg, pkg + '-away'); show('package not installed', run()); renameSync(pkg + '-away', pkg);
}
writeFileSync(svelteConfig, "throw new Error('broken config');\n"); show('svelte.config.js throws', run()); writeFileSync(svelteConfig, svelte);
show('restored', run());
