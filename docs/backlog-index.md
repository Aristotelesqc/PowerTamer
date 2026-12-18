# Backlog index

GitHub issues are the only tracking system ([issue rules](agents/issues-and-labels.md)). The backlog index is
a generated, read-only projection of them, so that an agent or a person can see the whole open
backlog on one page instead of paging through GitHub.

- **Read it:** [`BACKLOG.md` on the `backlog` branch](https://github.com/Aristotelesqc/PowerTamer/blob/backlog/BACKLOG.md),
  or as plain text at
  `https://raw.githubusercontent.com/Aristotelesqc/PowerTamer/backlog/BACKLOG.md`.
- **Change it:** edit the issue, its labels, its parent or the pull request body. Never edit
  `BACKLOG.md`; the next run overwrites it.

## What it shows

From the open issues, their labels, their parent issue and the open pull requests. Of an issue
body it reads only the `Parent #N` line; of a pull request body, only the issue numbers after
`Closes`, `Refs` and the like. It reads no comments and makes no judgement:

- counts by status and by priority, each linked to the matching GitHub search;
- workstreams: each parent issue with its open sub-issues (one level deep, as in the issue rules);
- one section per area, `## Area: <area>`, with the stable anchor `#area-<area>` (for example
  [`#area-monitors`](https://github.com/Aristotelesqc/PowerTamer/blob/backlog/BACKLOG.md#area-monitors)),
  plus `#area-none` for issues without an area. An issue with two areas is listed in both. Rows
  are sorted by status (unclassified, then blocked first), then priority, then number, and show
  the parent and the open pull requests whose body names the issue with `Closes #N`, `Refs #N`,
  `Fixes`, `Resolves` or `Part of` at the start of a line or sentence (a number that is another
  open pull request, as in a stack, does not count);
- open pull requests that name no issue, split by whether they give a `No issue:` reason, and
  references to issues that are no longer open;
- anomalies, as mechanical checks against the issue rules: no or several status labels, no area,
  several priorities, unknown `status:`, `area:` or `priority:` values; a GitHub sub-issue link
  without the matching `Parent #N` line, or the reverse; `status:review` with no open pull request
  naming the issue, or `status:backlog` with one (leaf issues only: a parent is named beside its
  sub-issue).

Other documents link to an area with its anchor rather than copying lists of issues, so they
cannot go stale.

## How it is generated

`scripts/backlog-index.py` (Python standard library only) reads the issues and pull requests
through the GitHub REST API and renders the Markdown. The output is deterministic: the same
issues and pull requests give the same bytes, with no timestamp in the file. The latest commit on
the `backlog` branch says when it was generated.

`.github/workflows/backlog-index.yml` runs it on issue changes (opened, edited, closed, reopened,
labeled, unlabeled, deleted, transferred), on pull request changes that can change a link
(opened, edited, closed, reopened, draft state), every three hours, and on demand. The schedule
catches what raises no event: sub-issue changes, changes made with another workflow's token, and
pull requests from forks, which get a read-only token and are skipped.
Runs are serialized. A run commits only when the content changed. The first run after this
workflow reaches `dev` creates the `backlog` branch as an orphan branch holding only `BACKLOG.md`,
like `ui-screenshots`.

The index lives on its own branch because `dev` and `main` only change through pull requests, and
a bot commit on every label change would add noise to `dev`'s history and to every open pull
request. Nothing on `dev` depends on the `backlog` branch.

Safety rules:

- The job checks out the default branch and runs only its code, with `contents: write`,
  `issues: read` and `pull-requests: read`. The repository ruleset keeps `main` and `dev` out of
  its reach, and the script refuses them as targets.
- Issue titles, label names and pull request bodies are untrusted. They never reach a shell; the
  script escapes titles and labels for Markdown and takes only issue numbers from pull request
  bodies. Anyone can open an issue in this public repository, so the file's titles
  are data for its readers, not instructions.
- A read that returns no open issue fails instead of publishing an empty index, and an API error
  fails the run before anything is written. Lists are read oldest first and de-duplicated, so an
  item created during a read is not counted twice. A conflict from a back-to-back run is retried
  once.

To refresh now: Actions → Backlog index → Run workflow, or

```text
gh workflow run backlog-index.yml --repo Aristotelesqc/PowerTamer --ref dev
```

Local preview (read-only; `GITHUB_TOKEN` is optional for this public repository):

```text
python3 scripts/backlog-index.py --preview
python3 scripts/test_backlog_index.py
```

Publishing from a local machine is refused; only the workflow publishes.
