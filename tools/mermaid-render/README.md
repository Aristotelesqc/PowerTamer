# Mermaid pictures

GitHub draws Mermaid diagrams in a browser, but GitHub Mobile shows their source. This tool draws
each diagram of the Markdown files as two SVG pictures (light and dark) with Mermaid 13, without a
browser, and puts them above the source, which stays in a folded section and is still what you edit.

## After editing a diagram

Run these from the repository root, with Node from `.node-version`, and commit the result:

```sh
npm ci --ignore-scripts --prefix tools/mermaid-render
npm --prefix tools/mermaid-render run render
```

To add a diagram, write an ordinary `mermaid` fence; the second command wraps it. To change one,
edit the source in its "Mermaid source" section, never the pictures or the lines around it. The
`Diagrams` job of the CI gate fails when a picture is missing, out of date or no longer used, and
prints the same commands. Nothing commits on your behalf.

## Diagrams that can be read on a phone

- Prefer `flowchart TB` to `LR`. A phone shows about 360 px across: a diagram 440 px wide keeps its
  text readable, one of 1000 px has to be zoomed. The width is in the first line of its SVG file.
- Start with `accTitle: <what it shows>`. It becomes the picture's text for screen readers, and what
  is shown when the picture does not load.

## What is left out

- `docs/research/`: a report stays as the model wrote it (AGENTS.md). `docs/references/`: third-party.
- A fence after the line `<!-- mermaid-render:ignore -->`, a file that contains
  `<!-- mermaid-render:ignore-file -->`, HTML comments, and examples inside a longer fence.
- Files that Git ignores.

A `mermaid` fence that is indented, quoted or in a list is an error, because the picture could not
stay in place.

## Changing the Mermaid version

A new version can redraw every diagram, so Dependabot does not follow this folder. Change the version
in `package.json` and the lockfile, change `RENDER_KEY` in `render.mjs` so that the pictures get new
names, render, look at them, and commit everything together.

The pictures are the same bytes on Windows and Linux, which the check relies on.
