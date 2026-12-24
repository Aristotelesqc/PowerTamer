// RenderRail's "Copy context" (#324): what an agent or a person needs to reproduce an
// inspection without rebuilding it from a screenshot. The shape is versioned by
// `schema`; a field that cannot be verified is null, never guessed. The README
// documents every field. Pure, no Node or DOM APIs: the gallery and the tests use it.

export const INSPECTION_CONTEXT_SCHEMA = 'renderrail.inspection-context/1';

// Contracts that measure a component: the manifest lists, for each contract, the
// component anchors its host locates (contracts.test.mjs keeps the lists honest).
export function contractsFor(componentId, contracts) {
  if (!componentId) return [];
  return contracts.filter(({ anchors }) => anchors?.includes(componentId)).map(({ name }) => name);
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

// PowerShell (the project's shell) takes single-quoted strings literally; a quote
// inside is doubled. No `$`, backtick or backslash is expanded.
export const quoteArgument = (value) => `'${String(value).replaceAll("'", "''")}'`;

// The inspector command that reproduces the inspection against any dev server: the
// same route, element, size, resolved color scheme, text size and scroll offset.
export function reproduceCommand({ route, selector, viewport, colorScheme, textScale, scroll }) {
  return [
    'node apps/ui/scripts/geometry/inspector.mjs',
    quoteArgument(relativeRoute(route)),
    quoteArgument(selector),
    `--viewport ${viewport.width}x${viewport.height}`,
    colorScheme ? `--theme ${colorScheme}` : null,
    textScale !== 100 ? `--text-scale ${textScale}` : null,
    scroll && (scroll.x || scroll.y) ? `--scroll ${scroll.x},${scroll.y}` : null,
  ].filter(Boolean).join(' ');
}

export function buildInspectionContext({
  view, route, scenario = null, lab = null, locale, previewTheme, textScale,
  viewport, selector, description, contracts, revision = null, platform = null,
}) {
  const { component, rect, box, tag, chain = [], scroll = null, colorScheme = null } = description;
  return {
    schema: INSPECTION_CONTEXT_SCHEMA,
    revision: revision ? { commit: revision.commit ?? null, dirty: revision.dirty ?? null } : null,
    // The operating system of the browser that rendered it: text is not as wide on Linux (#457).
    platform,
    view,
    route: relativeRoute(route),
    scenario: view === 'app' ? scenario : null,
    // The lab renders what the workbench posts to it, so its component and props are
    // recorded; the inspector command cannot post them, so the lab view has no command.
    // In the state matrix, the inspected cell's state and theme are recorded too.
    lab: view === 'lab' && lab
      ? { component: lab.component, view: lab.view ?? 'interactive', state: lab.state ?? null, scheme: lab.scheme ?? null, props: { ...lab.props } }
      : null,
    locale,
    previewTheme,
    // What "system" resolved to in the preview, which the command reproduces.
    colorScheme,
    textScale,
    viewport: { width: viewport.width, height: viewport.height },
    // Bounds are viewport coordinates at this document scroll offset.
    scroll: scroll ? { x: scroll.x, y: scroll.y } : null,
    component: component
      ? {
        id: component.id,
        version: component.version ?? null,
        instance: component.instance ?? null,
        enclosing: component.enclosing ?? [],
        bounds: component.bounds ? { ...component.bounds } : null,
        contracts: contractsFor(component.id, contracts),
      }
      : null,
    element: { tag, selector },
    bounds: { ...rect },
    box: { ...box },
    // Svelte reports files relative to the Vite root (apps/ui); anything else is dropped.
    source: chain[0] && repoSource(chain[0]) ? { file: `apps/ui/${repoSource(chain[0]).file}`, line: chain[0].line ?? null } : null,
    command: view === 'lab' ? null : reproduceCommand({ route, selector, viewport, colorScheme, textScale, scroll }),
  };
}
