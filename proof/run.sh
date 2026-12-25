#!/usr/bin/env bash
# bash proof/run.sh <a|b> <label> : installs one configuration, runs the probes and builds the front end.
set -euo pipefail
c=$1
cp proof/$c/package.json proof/$c/pnpm-lock.yaml proof/$c/tsconfig.json apps/ui/
echo >> apps/ui/README.md   # both configurations build from a modified tree, so the revision shown is the same
rm -rf apps/ui/node_modules
pnpm --dir apps/ui install --frozen-lockfile
node -p "'typescript ' + require('./apps/ui/node_modules/typescript/package.json').version + ', svelte-check ' + require('./apps/ui/node_modules/svelte-check/package.json').version"
[ "${2:-}" = build-only ] || node proof/probe.mjs "$c"
for channel in stable local; do
  rm -rf apps/ui/dist
  POWERTAMER_BUILD_CHANNEL=$channel pnpm --dir apps/ui run build
  node proof/hash.mjs apps/ui/dist "proof-out/bundle-$channel-$c${2:+-$2}.txt"
done
rm -rf target/renderrail
pnpm --dir apps/ui run build:renderrail
node proof/hash.mjs target/renderrail "proof-out/bundle-renderrail-$c${2:+-$2}.txt"
git checkout -q -- apps/ui
