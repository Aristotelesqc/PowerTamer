// RenderRail's "Copy context" (#324): what an agent or a person needs to reproduce an
// inspection without rebuilding it from a screenshot. The shape is versioned by
// `schema`; a field that cannot be verified is null, never guessed. The README
// documents every field. Pure, no Node or DOM APIs: the gallery and the tests use it.

export const INSPECTION_CONTEXT_SCHEMA = 'renderrail.inspection-context/1';

// Contracts that measure a component: the manifest tags each contract with the
// component anchors its host uses (contracts.test.mjs keeps the tags honest).
export function contractsFor(componentId, contracts) {
  if (!componentId) return [];
  return contracts.filter(({ tags }) => tags?.includes(componentId)).map(({ name }) => name);
}

// A repo-relative source position, or null: an absolute path would name this machine.
export function repoSource(entry) {
  if (!entry?.file) return null;
  const file = String(entry.file).replaceAll('\\', '/');
  if (/^(?:[A-Za-z]:)?\//.test(file) || file.startsWith('..') || /^[a-z]+:/i.test(file)) return null;
  return { file, line: entry.line ?? null };
}

// The route relative to the dev server, so the context carries no host or port.
export function relativeRoute(route) {
  const url = new URL(route, 'http://renderrail.invalid');
  return `${url.pathname}${url.search}`;
}

// The inspector command that reproduces the inspection against any dev server.
export function reproduceCommand({ route, selector, viewport, previewTheme, textScale }) {
  const quote = (value) => `"${String(value).replaceAll('"', '\\"')}"`;
  return [
    'node apps/ui/scripts/geometry/inspector.mjs',
    quote(relativeRoute(route)),
    quote(selector),
    `--viewport ${viewport.width}x${viewport.height}`,
    previewTheme !== 'system' ? `--theme ${previewTheme}` : null,
    textScale !== 100 ? `--text-scale ${textScale}` : null,
  ].filter(Boolean).join(' ');
}

export function buildInspectionContext({
  view, route, scenario = null, lab = null, locale, previewTheme, textScale,
  viewport, selector, description, contracts, revision = null,
}) {
  const { component, rect, box, tag, chain = [] } = description;
  return {
    schema: INSPECTION_CONTEXT_SCHEMA,
    revision: revision ? { commit: revision.commit ?? null, dirty: revision.dirty ?? null } : null,
    view,
    route: relativeRoute(route),
    scenario: view === 'app' ? scenario : null,
    // The lab renders what the workbench posts to it, so its component and props are
    // recorded; the inspector command cannot post them, so the lab view has no command.
    lab: view === 'lab' && lab ? { component: lab.component, props: { ...lab.props } } : null,
    locale,
    previewTheme,
    textScale,
    viewport: { width: viewport.width, height: viewport.height },
    component: component
      ? {
        id: component.id,
        version: component.version ?? null,
        instance: component.instance ?? null,
        enclosing: component.enclosing ?? [],
        contracts: contractsFor(component.id, contracts),
      }
      : null,
    element: { tag, selector },
    bounds: { ...rect },
    box: { ...box },
    // Svelte reports files relative to the Vite root (apps/ui); anything else is dropped.
    source: chain[0] && repoSource(chain[0]) ? { file: `apps/ui/${repoSource(chain[0]).file}`, line: chain[0].line ?? null } : null,
    command: view === 'lab' ? null : reproduceCommand({ route, selector, viewport, previewTheme, textScale }),
  };
}
