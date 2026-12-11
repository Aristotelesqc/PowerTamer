#!/usr/bin/env bash
# Checks that docs/adr/DECISIONS.md exists and that a change to any ADR between two commits
# comes with an update to it. See AGENTS.md, documentation alignment rule.
#
# Usage: check-adr-digest.sh <base-sha> <head-sha> [<tree>]
#   <tree> is the commit whose tree must hold the digest. It defaults to <head-sha>; in a pull
#   request, pass the merge commit so that a branch started before the digest existed passes once
#   merged with its base, while a branch that deletes the digest still fails.
#
# Exemption, for strictly non-semantic ADR edits only (typo, link, formatting): when the pull
# request leaves the digest untouched, every non-merge commit in <base>..<head> that changes an
# ADR file must carry the trailer `ADR-Digest-Exempt: <reason>`. A merge commit in the range
# that itself changes an ADR file (a conflict resolution) cannot be exempted, so the digest must
# be updated. The exemption never excuses a missing digest.
set -euo pipefail

base="$1"
head="$2"
tree="${3:-$2}"
digest="docs/adr/DECISIONS.md"

mode="$(git ls-tree "$tree" -- "$digest" | awk '{ print $1 }')"
if [ -z "$mode" ]; then
  echo "::error file=$digest::$digest is missing at $tree."
  exit 1
fi
if [ "$mode" != "100644" ] && [ "$mode" != "100755" ]; then
  echo "::error file=$digest::$digest is not a regular file at $tree (mode $mode)."
  exit 1
fi
if [ -z "$(git show "$tree:$digest" | tr -d '[:space:]')" ]; then
  echo "::error file=$digest::$digest is empty at $tree."
  exit 1
fi

changes="$(git diff --no-renames --name-status "$base...$head" -- docs/adr/)"
adr_pattern='^docs/adr/[0-9]{4}-[^/]+\.md$'
adrs="$(printf '%s\n' "$changes" | awk -v re="$adr_pattern" '$2 ~ re { print $1 " " $2 }')"

if [ -z "$adrs" ]; then
  echo "No ADR changed."
  exit 0
fi

if printf '%s\n' "$changes" | awk -v d="$digest" '$2 == d && ($1 == "M" || $1 == "A") { found = 1 } END { exit !found }'; then
  echo "ADR changes come with a digest update:"
  printf '%s\n' "$adrs"
  exit 0
fi

# Exemption path: check each commit that changes an ADR file.
missing=""
for commit in $(git rev-list --no-merges "$base..$head"); do
  if git diff-tree --no-commit-id --no-renames -r --name-only "$commit" | grep -Eq "$adr_pattern"; then
    reason="$(git log -1 --format='%(trailers:key=ADR-Digest-Exempt,valueonly)' "$commit" | sed '/^[[:space:]]*$/d')"
    if [ -z "$reason" ]; then
      missing="$missing $commit"
    fi
  fi
done
for commit in $(git rev-list --merges "$base..$head"); do
  if git diff-tree --cc --no-commit-id --name-only "$commit" | grep -Eq "$adr_pattern"; then
    missing="$missing $commit(merge)"
  fi
done
if [ -z "$missing" ]; then
  echo "::notice::ADR changed without a digest update; every ADR commit carries ADR-Digest-Exempt."
  exit 0
fi
echo "Commits changing an ADR without an ADR-Digest-Exempt trailer:$missing"

echo "::error file=$digest::These ADR files changed without an update to $digest:"
printf '%s\n' "$adrs"
echo "Update the digest in this pull request. For a strictly non-semantic edit (typo, link,"
echo "formatting), add the trailer 'ADR-Digest-Exempt: <reason>' to a commit instead."
exit 1
