// RenderRail component showcase (#456): the catalogue lists every component once, points
// at a lab entry that renders it, and has its guide in both catalogs; every lab entry's
// matrix states use its own controls.
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import test from 'node:test';
import { languages } from './catalogs.mjs';
import { componentManifest } from '../components.manifest.ts';
import { CATALOGUE, FAMILIES } from '../harness/component-catalogue.ts';
import { LAB_COMPONENTS, labFor, stateValues } from '../harness/lab-components.ts';

const components = new URL('../src/components/', import.meta.url);
const files = readdirSync(components).filter((name) => name.endsWith('.svelte')).map((name) => name.replace(/\.svelte$/, ''));
const catalog = (locale) => readFileSync(new URL(`../../../locales/${locale}/ui-preview.ftl`, import.meta.url), 'utf8');
const defined = (source) => new Set([...source.matchAll(/^([a-z0-9-]+) = \S/gm)].map(([, key]) => key));

test('every component in src/components has exactly one catalogue entry, and no entry names a missing file', () => {
  const listed = CATALOGUE.map(({ file }) => file);
  assert.deepEqual([...listed].sort(), [...new Set(listed)].sort(), 'a component is listed twice');
  for (const file of files) assert.ok(listed.includes(file), `${file}.svelte has no catalogue entry`);
  for (const file of listed) assert.ok(files.includes(file), `the catalogue names ${file}, which is not in src/components`);
  assert.equal(new Set(CATALOGUE.map(({ id }) => id)).size, CATALOGUE.length, 'catalogue ids are unique');
});

test('catalogue ids match the anchors the components set, and parts and versions exist', () => {
  const ids = new Set(CATALOGUE.map(({ id }) => id));
  for (const entry of CATALOGUE) {
    assert.ok(FAMILIES.includes(entry.family), `${entry.id}: unknown family ${entry.family}`);
    const source = readFileSync(new URL(`${entry.file}.svelte`, components), 'utf8');
    for (const [, anchor] of source.matchAll(/data-ui-component="([a-z0-9-]+)"/g)) {
      assert.equal(anchor, entry.id, `${entry.file} sets the anchor ${anchor}`);
    }
    for (const part of entry.parts ?? []) assert.ok(ids.has(part), `${entry.id}: part ${part} is not catalogued`);
    for (const other of entry.related ?? []) {
      assert.ok(ids.has(other), `${entry.id}: related ${other} is not catalogued`);
      assert.notEqual(other, entry.id, `${entry.id} lists itself as related`);
    }
    for (const version of entry.versions ?? []) {
      assert.ok(existsSync(new URL(`${entry.id}/${version}.svelte`, components)), `${entry.id}: no ${version}.svelte`);
      const versionSource = readFileSync(new URL(`${entry.id}/${version}.svelte`, components), 'utf8');
      for (const [, anchor] of versionSource.matchAll(/data-ui-component="([a-z0-9-]+)"/g)) {
        assert.equal(anchor, entry.id, `${entry.id}/${version} sets the anchor ${anchor}`);
      }
    }
  }
  for (const [id, version] of Object.entries(componentManifest)) {
    const entry = CATALOGUE.find((candidate) => candidate.id === id);
    assert.ok(entry?.versions?.includes(version), `the manifest selects ${id} ${version}, which the catalogue does not list`);
  }
});

test('every catalogue entry has its guide, and every family its name, in every language', () => {
  for (const locale of languages) {
    const keys = defined(catalog(locale));
    for (const { id } of CATALOGUE) {
      for (const part of ['purpose', 'use', 'a11y']) assert.ok(keys.has(`preview-catalogue-${id}-${part}`), `${locale}: preview-catalogue-${id}-${part}`);
    }
    for (const family of FAMILIES) assert.ok(keys.has(`preview-harness-family-${family}`), `${locale}: preview-harness-family-${family}`);
    for (const key of ['preview-lab-matrix', 'preview-lab-state', 'preview-harness-theme-light', 'preview-harness-theme-dark']) {
      assert.ok(keys.has(key), `${locale}: ${key}`);
    }
  }
});

test('every catalogue entry is rendered by a lab entry, and every lab entry shows a catalogued component', () => {
  const labs = new Set(LAB_COMPONENTS.map(({ id }) => id));
  for (const entry of CATALOGUE) assert.ok(labs.has(entry.lab), `${entry.id}: no lab entry ${entry.lab}`);
  for (const { id } of LAB_COMPONENTS) assert.ok(CATALOGUE.some((entry) => entry.lab === id), `lab entry ${id} shows no catalogued component`);
  for (const entry of CATALOGUE) {
    const source = readFileSync(new URL(`${entry.file}.svelte`, components), 'utf8');
    const anchored = /data-ui-component=/.test(source) || (entry.versions ?? []).some((version) =>
      /data-ui-component=/.test(readFileSync(new URL(`${entry.id}/${version}.svelte`, components), 'utf8')));
    if (anchored) assert.equal(labFor(entry.id)?.id, entry.lab, `Open in lab reaches ${entry.id}`);
  }
});

test('matrix states use their entry’s own controls and valid values', () => {
  for (const entry of LAB_COMPONENTS) {
    const controls = new Map(entry.controls.map((control) => [control.name, control]));
    assert.equal(new Set(entry.states.map(({ id }) => id)).size, entry.states.length, `${entry.id}: state ids are unique`);
    for (const state of entry.states) {
      for (const [name, value] of Object.entries(state.props)) {
        const control = controls.get(name);
        assert.ok(control, `${entry.id}/${state.id}: ${name} is not a control`);
        if (control.type === 'boolean') assert.equal(typeof value, 'boolean', `${entry.id}/${state.id}: ${name}`);
        if (control.type === 'enum') assert.ok(control.options.includes(value), `${entry.id}/${state.id}: ${name}=${value}`);
        if (control.type === 'number') assert.ok(value >= control.min && value <= control.max, `${entry.id}/${state.id}: ${name}=${value}`);
      }
      assert.equal(Object.keys(stateValues(entry, state)).length, entry.controls.length, `${entry.id}/${state.id}: every control has a value`);
    }
  }
});
