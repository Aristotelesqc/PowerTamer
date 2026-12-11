#!/usr/bin/env bash
# Checks that docs/adr/DECISIONS.md exists and that a change to any ADR between two commits
# comes with an update to it. See AGENTS.md, documentation alignment rule.
#
# Usage: check-adr-digest.sh <base-sha> <head-sha> [<tree>]
#   <tree> is the commit whose tree must hold the digest. It defaults to <head-sha>; in a pull
#   request, pass the merge commit so that a branch started before the digest existed passes once
#   merged with its base, while a branch that deletes the digest still fails.
#
# Exemption, for strictly non-semantic ADR edits only (typo, link, formatting): a commit in
# <base>..<head> carries the trailer `ADR-Digest-Exempt: <reason>`. It never excuses a
# missing digest.
set -euo pipefail

base="$1"
head="$2"
tree="${3:-$2}"
digest="docs/adr/DECISIONS.md"

if ! git cat-file -e "$tree:$digest" 2>/dev/null; then
  echo "::error file=$digest::$digest is missing at $tree."
  exit 1
fi
if [ -z "$(git show "$tree:$digest" | tr -d '[:space:]')" ]; then
  echo "::error file=$digest::$digest is empty at $tree."
  exit 1
fi

changes="$(git diff --no-renames --name-status "$base...$head" -- docs/adr/)"
adrs="$(printf '%s\n' "$changes" | awk '$2 ~ /^docs\/adr\/[0-9][0-9][0-9][0-9]-[^\/]+\.md$/ { print $1 " " $2 }')"

if [ -z "$adrs" ]; then
  echo "No ADR changed."
  exit 0
fi

if printf '%s\n' "$changes" | awk -v d="$digest" '$2 == d && ($1 == "M" || $1 == "A") { found = 1 } END { exit !found }'; then
  echo "ADR changes come with a digest update:"
  printf '%s\n' "$adrs"
  exit 0
fi

reasons="$(git log --format='%(trailers:key=ADR-Digest-Exempt,valueonly)' "$base..$head" | sed '/^[[:space:]]*$/d')"
if [ -n "$reasons" ]; then
  echo "::notice::ADR changed without a digest update, exempted by commit trailer:"
  printf '%s\n' "$reasons"
  exit 0
fi

echo "::error file=$digest::These ADR files changed without an update to $digest:"
printf '%s\n' "$adrs"
echo "Update the digest in this pull request. For a strictly non-semantic edit (typo, link,"
echo "formatting), add the trailer 'ADR-Digest-Exempt: <reason>' to a commit instead."
exit 1
