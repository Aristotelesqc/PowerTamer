# Mermaid SVG renderer

Automatically renders every fenced `mermaid` diagram in Markdown files across the repository into
deterministic light and dark SVG assets using **Mermaid v13** (DOM-free in Node.js — no browser or
Puppeteer required).

GitHub Mobile does not natively render fenced `mermaid` code blocks. Wrapping each diagram in a
`<picture>` element backed by light/dark SVGs makes every diagram render cleanly on GitHub Web and
GitHub Mobile while keeping the original Mermaid source editable inside a collapsed `<details>`
section right beneath the image.

## How it works

1. Author normal fenced ```` ```mermaid ```` blocks in any Markdown file.
2. When a pull request touches `.md` files, `.github/workflows/mermaid-render.yml` runs
   `tools/mermaid-render/render.mjs`, writes content-addressed SVGs (`<hash>-light.svg` and
   `<hash>-dark.svg`) into `docs/.mermaid/`, wraps each block in `<!-- mermaid-render:start -->`
   … `<!-- mermaid-render:end -->` markers, removes orphaned SVGs, and commits the update back to
   the pull request branch.
3. To edit a diagram later, edit the Mermaid code directly inside the `<details>` block. The next
   run detects the change, generates a new hashed SVG pair (avoiding stale CDN/mobile caches), and
   deletes the previous SVGs.

## Local usage

From the repository root (using Node from `.node-version`):

```sh
npm install --prefix tools/mermaid-render
npm --prefix tools/mermaid-render test
npm --prefix tools/mermaid-render run render
npm --prefix tools/mermaid-render run check
```

## Opt-out markers

- Add `<!-- mermaid-render:ignore -->` immediately before a fenced `mermaid` block to leave that
  single block untouched (for example, an illustrative or intentionally invalid snippet).
- Add `<!-- mermaid-render:ignore-file -->` anywhere in a Markdown file to skip the entire file.
- Mermaid fences quoted inside an outer fence (such as a ```` ````markdown ```` example) and inside
  HTML comments are skipped automatically.
- Pinned third-party reference documentation under `docs/references/` is excluded.

## Branch protection note

Commits pushed by the default `GITHUB_TOKEN` do not trigger new workflow runs (by GitHub Actions
design to prevent infinite loops). If a protected base branch requires status checks on the latest
commit SHA, either configure a repository secret named `MERMAID_BOT_TOKEN` (a fine-grained PAT with
`Contents: Read and write` on this repository) or run `npm --prefix tools/mermaid-render run render`
locally before pushing.
