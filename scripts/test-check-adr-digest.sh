#!/usr/bin/env bash
# Positive and negative cases for check-adr-digest.sh, in a throwaway repository.
set -euo pipefail

check="$(cd "$(dirname "$0")" && pwd)/check-adr-digest.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"
git init -q
git config user.name test
git config user.email test@example.invalid
mkdir -p docs/adr
echo "# ADR 0001" > docs/adr/0001-a.md
echo "# Index" > docs/adr/README.md
echo "x" > other.txt
git add -A
git commit -qm "before the digest"
pre="$(git rev-parse HEAD)"
echo "# Digest" > docs/adr/DECISIONS.md
git add -A
git commit -qm base
root="$(git rev-parse HEAD)"

failures=0
# expect <pass|fail> <name> <setup commands...>
expect() {
  local want="$1" name="$2"
  shift 2
  git checkout -q --detach "$root"
  eval "$@"
  local head
  head="$(git rev-parse HEAD)"
  if "$check" "$root" "$head" > /dev/null 2>&1; then got=pass; else got=fail; fi
  if [ "$got" = "$want" ]; then
    echo "ok   $name"
  else
    echo "FAIL $name (expected $want, got $got)"
    failures=$((failures + 1))
  fi
}

expect pass "unrelated change" 'echo y >> other.txt; git commit -qam c'
expect pass "index-only change" 'echo y >> docs/adr/README.md; git commit -qam c'
expect fail "ADR edit without digest" 'echo y >> docs/adr/0001-a.md; git commit -qam c'
expect pass "ADR edit with digest" 'echo y >> docs/adr/0001-a.md; echo y >> docs/adr/DECISIONS.md; git commit -qam c'
expect fail "ADR added without digest" 'echo n > docs/adr/0002-b.md; git add -A; git commit -qm c'
expect pass "ADR added with digest" 'echo n > docs/adr/0002-b.md; echo y >> docs/adr/DECISIONS.md; git add -A; git commit -qm c'
expect fail "ADR deleted without digest" 'git rm -q docs/adr/0001-a.md; git commit -qm c'
expect pass "ADR deleted with digest" 'git rm -q docs/adr/0001-a.md; echo y >> docs/adr/DECISIONS.md; git commit -qam c'
expect fail "digest deleted alone" 'git rm -q docs/adr/DECISIONS.md; git commit -qm c'
expect fail "digest deleted with ADR edit" 'echo y >> docs/adr/0001-a.md; git rm -q docs/adr/DECISIONS.md; git commit -qam c'
expect fail "digest emptied" ': > docs/adr/DECISIONS.md; git commit -qam c'
expect pass "ADR typo with exemption trailer" 'echo y >> docs/adr/0001-a.md; git commit -qam "fix typo" -m "ADR-Digest-Exempt: typo only"'
expect fail "exemption cannot excuse a missing digest" 'echo y >> docs/adr/0001-a.md; git rm -q docs/adr/DECISIONS.md; git commit -qam c -m "ADR-Digest-Exempt: typo only"'
expect fail "mixed exempt and non-exempt ADR commits" 'echo y >> docs/adr/0001-a.md; git commit -qam typo -m "ADR-Digest-Exempt: typo"; echo z >> docs/adr/0001-a.md; git commit -qam semantic'
expect pass "several exempt ADR commits" 'echo y >> docs/adr/0001-a.md; git commit -qam typo -m "ADR-Digest-Exempt: typo"; echo z >> docs/adr/0001-a.md; git commit -qam link -m "ADR-Digest-Exempt: link"'
expect fail "unrelated trailer does not exempt an ADR edit" 'echo y >> other.txt; git commit -qam c -m "ADR-Digest-Exempt: nothing"; echo z >> docs/adr/0001-a.md; git commit -qam semantic'
expect fail "digest replaced by a symlink" 'git rm -q docs/adr/DECISIONS.md; ln -s README.md docs/adr/DECISIONS.md; git add -A; git commit -qm c'
expect fail "ADR change in a merge resolution cannot be exempted" 'git checkout -q -b side; echo s >> docs/adr/0001-a.md; git commit -qam side -m "ADR-Digest-Exempt: typo"; git checkout -q --detach "$root"; echo t >> other.txt; git commit -qam main; git merge -q --no-commit side >/dev/null; echo resolved >> docs/adr/0001-a.md; git add -A; git commit -qm merge; git branch -q -D side'

# A trailer in a commit before the range does not exempt the range.
git checkout -q --detach "$root"
git commit -q --allow-empty -m "earlier" -m "ADR-Digest-Exempt: earlier change"
earlier="$(git rev-parse HEAD)"
echo y >> docs/adr/0001-a.md
git commit -qam c
if "$check" "$earlier" "$(git rev-parse HEAD)" > /dev/null 2>&1; then
  echo "FAIL trailer before the range does not count (expected fail, got pass)"
  failures=$((failures + 1))
else
  echo "ok   trailer before the range does not count"
fi

# A branch started before the digest existed passes once merged with a base that has it.
git checkout -q --detach "$pre"
echo y >> other.txt && git commit -qam c
old_head="$(git rev-parse HEAD)"
git checkout -q --detach "$root"
git merge -q -m merge "$old_head"
if "$check" "$root" "$old_head" "$(git rev-parse HEAD)" > /dev/null 2>&1; then
  echo "ok   pre-digest branch passes against its merge commit"
else
  echo "FAIL pre-digest branch passes against its merge commit (expected pass, got fail)"
  failures=$((failures + 1))
fi

# Mechanical facts: table rows, statuses and anchors.
facts="$(cd "$(dirname "$check")" && pwd)/check-adr-digest-facts.py"
facts_case() {
  local want="$1" name="$2" dir
  dir="$(mktemp -d)"
  printf '# ADR 0001: A\n\n- Status: accepted\n\n## Decision\n' > "$dir/0001-a.md"
  printf '# ADR 0002: B\n\n- Status: proposed\n' > "$dir/0002-b.md"
  printf '| ADR | Status | Later |\n|---|---|---|\n%s\n\nSee [ADR 0001](0001-a.md#decision).\n' "$3" > "$dir/DECISIONS.md"
  if python3 "$facts" "$dir" > /dev/null 2>&1; then got=pass; else got=fail; fi
  rm -rf "$dir"
  if [ "$got" = "$want" ]; then echo "ok   facts: $name"; else
    echo "FAIL facts: $name (expected $want, got $got)"; failures=$((failures + 1)); fi
}
good='| [0001](0001-a.md) A | accepted | — |
| [0002](0002-b.md) B | proposed | — |'
facts_case pass "matching table" "$good"
facts_case fail "missing row" '| [0001](0001-a.md) A | accepted | — |'
facts_case fail "duplicate row" "$good
| [0002](0002-b.md) B | proposed | — |"
facts_case fail "stale status" '| [0001](0001-a.md) A | accepted | — |
| [0002](0002-b.md) B | accepted | — |'
facts_case fail "row for a missing file" "$good
| [0003](0003-c.md) C | accepted | — |"

[ "$failures" -eq 0 ] || { echo "$failures case(s) failed"; exit 1; }
echo "All cases passed."
