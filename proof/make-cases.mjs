import { writeFileSync } from 'node:fs';
const imp = "  import MetricBar from '../components/MetricBar.svelte';\n  import V1 from '../components/metric-bar/v1.svelte';\n  import Select from '../components/Select.svelte';\n  import ToggleSwitch from '../components/ToggleSwitch.svelte';\n";
const use = '';
const one = (l) => `  ${l}`;
const mb = "  import V1 from '../components/metric-bar/v1.svelte';";
const alias = "  import MetricBar from '../components/MetricBar.svelte';";
const sel = "  import Select from '../components/Select.svelte';";
const T = 'src/PtProbe.ts';
const cases = [
  // TypeScript files
  { id: 'ts-wrong-type', file: T, raw: "export const a: number = 'x';\n" },
  { id: 'ts-missing-module', file: T, raw: "import { x } from './does-not-exist';\nexport const a = x;\n" },
  { id: 'ts-missing-export', file: T, raw: "import { ptNope } from './theme';\nexport const a = ptNope;\n" },
  { id: 'ts-missing-svelte-file', file: T, raw: "import X from './views/DoesNotExist.svelte';\nexport const a = X;\n" },
  { id: 'ts-unchecked-index', file: T, raw: "const l: string[] = [];\nexport const a: string = l[0];\n" },
  { id: 'ts-implicit-any', file: T, raw: "export function f(a) { return a; }\n" },
  { id: 'ts-null', file: T, raw: "export const a: HTMLElement = document.getElementById('x');\n" },
  { id: 'ts-type-import', file: T, raw: "import { Component } from 'svelte';\nexport type A = Component;\n" },
  { id: 'ts-unused-expect-error', file: T, raw: "// @ts-expect-error\nexport const a: number = 1;\n" },
  { id: 'ts-syntax', file: T, raw: "export const a = ;\n" },
  { id: 'ts-mount-missing-prop', file: 'src/identify.ts', replace: ["props: { label: typeof label === 'string' ? label : '' }", 'props: {}'] },
  { id: 'ts-mount-wrong-prop', file: 'src/identify.ts', replace: ["props: { label: typeof label === 'string' ? label : '' }", 'props: { label: 3 }'] },
  { id: 'svelte-ts-module-wrong-type', file: 'src/i18n.svelte.ts', append: "\nconst ptState: number = $state('x');\nexport const ptUse = () => ptState;\n" },
  { id: 'svelte-ts-module-bad-rune', file: 'src/i18n.svelte.ts', append: "\nexport function ptBad() { return $state(1); }\n" },
  { id: 'svelte-ts-module-unknown-rune', file: 'src/i18n.svelte.ts', append: "\nexport const ptBad = $nope(1);\n" },
  // Svelte scripts
  { id: 'sv-script-wrong-type', script: one("const a: number = 'x';"), markup: '<p>{a}</p>' },
  { id: 'sv-script-missing-module', script: one("import { x } from './does-not-exist';"), markup: '<p>{x}</p>' },
  { id: 'sv-script-missing-svelte', script: one("import X from './DoesNotExist.svelte';"), markup: '<X />' },
  { id: 'sv-script-unchecked-index', script: one("const l: string[] = []; const a: string = l[0];"), markup: '<p>{a}</p>' },
  { id: 'sv-script-type-import', script: one("import { SettingsCardProps } from '../components/settings-card/contract'; const a: SettingsCardProps | null = null;"), markup: '<p>{a}</p>' },
  { id: 'sv-script-syntax', script: one('const a = ;'), markup: '<p>x</p>' },
  { id: 'sv-script-state-type', script: one("let a: number = $state('x');"), markup: '<p>{a}</p>' },
  { id: 'sv-script-props-default', script: one("let { a = 'x' }: { a?: number } = $props();"), markup: '<p>{a}</p>' },
  { id: 'sv-script-unknown-rune', script: one('const a = $nope(1);'), markup: '<p>{a}</p>' },
  { id: 'sv-module-script', raw: '<script module lang="ts">\n  export const a: number = \'x\';\n</script>\n<p>{a}</p>\n' },
  // Components
  { id: 'sv-prop-missing', script: mb, markup: '<V1 label="a" value={1} />' },
  { id: 'sv-prop-wrong-type', script: mb, markup: '<V1 label="a" value="1" valueText="b" />' },
  { id: 'sv-prop-unknown', script: mb, markup: '<V1 label="a" value={1} valueText="b" nope={1} />' },
  { id: 'sv-prop-missing-alias', script: alias, markup: '<MetricBar label="a" value={1} />' },
  { id: 'sv-prop-wrong-alias-impl', file: 'src/components/MetricBar.svelte', raw: "<script lang=\"ts\">\n  import Selected from 'pt-selected-metric-bar';\n</script>\n\n<Selected label=\"a\" value=\"1\" valueText=\"b\" />\n" },
  { id: 'sv-prop-callback', script: sel, markup: '<Select label="a" value="a" options={[]} onRequestChange={(v: number) => { void v; }} />' },
  { id: 'sv-prop-array-item', script: sel, markup: '<Select label="a" value="a" options={[{ value: "a" }]} onRequestChange={() => {}} />' },
  { id: 'sv-prop-spread', script: mb + "\n  const p = { label: 'a', value: 'b' };", markup: '<V1 {...p} />' },
  { id: 'sv-prop-renamed-in-child', file: 'src/components/metric-bar/contract.ts', replace: ['valueText: string', 'valueTextRenamed: string'] },
  { id: 'sv-snippet-missing-children', script: "  import Button from '../components/Button.svelte';", markup: '<Button nopeProp={1}>x</Button>' },
  { id: 'sv-snippet-param', script: "  import type { Snippet } from 'svelte';\n  let { row }: { row: Snippet<[number]> } = $props();", markup: "{@render row('x')}" },
  { id: 'sv-component-unknown', script: '  let a = 1;', markup: '<Nope {a} />' },
  // Templates
  { id: 'sv-tpl-member', script: one('const o = { a: 1 };'), markup: '<p>{o.b}</p>' },
  { id: 'sv-tpl-unknown-name', script: one('const o = 1;'), markup: '<p>{o}{nope}</p>' },
  { id: 'sv-tpl-each-item', script: one('const l = [{ a: 1 }];'), markup: '{#each l as item}<p>{item.b}</p>{/each}' },
  { id: 'sv-tpl-if-narrow', script: one('const o: { a: string } | null = Math.random() > 1 ? { a: "x" } : null;'), markup: '<p>{o.a}</p>' },
  { id: 'sv-tpl-await', script: one('const p = Promise.resolve(1);'), markup: '{#await p then v}<p>{v.nope}</p>{/await}' },
  { id: 'sv-tpl-const', script: one('const l = [1];'), markup: '{#each l as i}{@const s: string = i}<p>{s}</p>{/each}' },
  { id: 'sv-tpl-handler', script: one('function f(e: KeyboardEvent) { void e; }'), markup: '<button type="button" onclick={f}>x</button>' },
  { id: 'sv-tpl-attribute-value', script: one('const a = 1;'), markup: '<button type="nope">{a}</button>' },
  { id: 'sv-tpl-attribute-unknown', script: one('const a = 1;'), markup: '<div nopeattr={a}></div>' },
  { id: 'sv-tpl-bind-type', script: one('let v: Date = $state(new Date());'), markup: '<select bind:value={v}></select><input aria-label="a" type="checkbox" bind:checked={v}>' },
  { id: 'sv-tpl-bind-this', script: one('let el: HTMLInputElement | undefined = $state();'), markup: '<p bind:this={el}>x</p>' },
  { id: 'sv-tpl-bind-nonbindable', script: "  import Select from '../components/Select.svelte';\n  let v = $state('a');", markup: '<Select label="a" bind:value={v} options={[]} onRequestChange={() => {}} />' },
  { id: 'sv-tpl-attach', script: one("const at = (n: HTMLInputElement) => { n.select(); };"), markup: '<p {@attach at}>x</p>' },
  { id: 'sv-tpl-action', script: one("const act = (n: HTMLElement, p: number) => { void n; void p; };"), markup: "<p use:act={'x'}>x</p>" },
  // Svelte compiler
  { id: 'sv-warn-a11y-img', raw: '<img src="a.png">\n' },
  { id: 'sv-warn-a11y-click', script: one('const f = () => {};'), markup: '<div onclick={f}>x</div>' },
  { id: 'sv-warn-a11y-label', raw: '<button type="button"></button>\n' },
  { id: 'sv-warn-state-local', script: one('let a = $state(1);\n  const b = a;'), markup: '<button type="button" onclick={() => a++}>{b}</button>' },
  { id: 'sv-warn-non-reactive', script: one('let a = 1;'), markup: '<button type="button" onclick={() => { a += 1; }}>{a}</button>' },
  { id: 'sv-err-export-let', script: one('export let a: number;'), markup: '<p>{a}</p>' },
  { id: 'sv-err-reactive-label', script: one('let a = 1;\n  let b = 0;\n  $: b = a;'), markup: '<p>{b}</p>' },
  { id: 'sv-err-on-directive', script: one('const f = () => {};'), markup: '<button type="button" on:click={f}>x</button>' },
  { id: 'sv-err-unclosed', raw: '<div><p>x</div>\n<span>\n' },
  { id: 'sv-err-block', raw: '{#if true}<p>x</p>\n' },
  { id: 'sv-err-rune-place', script: one('function f() { let { a } = $props(); return a; }'), markup: '<p>{f()}</p>' },
  // CSS
  { id: 'css-unused-selector', raw: '<p class="a">x</p>\n<style>\n  .nope { margin: 0; }\n</style>\n' },
  { id: 'css-unused-nested', raw: '<p class="a">x</p>\n<style>\n  .a { margin: 0; .nope & { margin: 0; } }\n</style>\n' },
  { id: 'css-syntax', raw: '<p class="a">x</p>\n<style>\n  .a { margin 0; }\n</style>\n' },
  { id: 'css-unclosed', raw: '<p class="a">x</p>\n<style>\n  .a { margin: 0;\n</style>\n' },
  { id: 'css-unknown-property', raw: '<p class="a">x</p>\n<style>\n  .a { colr: red; }\n</style>\n' },
  { id: 'css-empty-rule', raw: '<p class="a">x</p>\n<style>\n  .a { }\n</style>\n' },
  { id: 'css-style-outside-views', file: 'src/components/PtProbe.svelte', raw: '<p class="a">x</p>\n<style>\n  .a { margin: 0; }\n</style>\n' },
];
writeFileSync(new URL('./cases.json', import.meta.url), JSON.stringify(cases, null, 1));
