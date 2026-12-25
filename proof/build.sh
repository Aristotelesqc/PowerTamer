#!/usr/bin/env bash
set -euo pipefail
c=$1
for channel in stable local; do
  rm -rf apps/ui/dist
  POWERTAMER_BUILD_CHANNEL=$channel pnpm --dir apps/ui run build > /dev/null
  node proof/hash.mjs apps/ui/dist "proof-out/bundle-$channel-$c.txt"
done
rm -rf target/renderrail
pnpm --dir apps/ui run build:renderrail > /dev/null
node proof/hash.mjs target/renderrail "proof-out/bundle-renderrail-$c.txt"
