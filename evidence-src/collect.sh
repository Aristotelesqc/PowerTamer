# $1: runner name. Writes evidence/<runner>/.
set -uo pipefail
o="$PWD/evidence/$1"; mkdir -p "$o"
log() { echo "== $*" | tee -a "$o/log.txt"; }
run() { log "$*"; "$@" >>"$o/log.txt" 2>&1; echo "exit $?" | tee -a "$o/log.txt"; }
s=$(date +%s); run npm ci --ignore-scripts --no-audit --no-fund --prefix tools/mermaid-render
log "npm ci took $(( $(date +%s) - s )) s; $(du -sk tools/mermaid-render/node_modules | cut -f1) KB; $(ls -d tools/mermaid-render/node_modules/* tools/mermaid-render/node_modules/@*/* | wc -l) folders"
run npm --prefix tools/mermaid-render test
log "documented command, from the repository root, before any render (the real tree has 23 blocks)"
run npm --prefix tools/mermaid-render run check
log "same check with the real root"; run node tools/mermaid-render/render.mjs --check
s=$(date +%s); run node tools/mermaid-render/render.mjs; log "render took $(( $(date +%s) - s )) s"
s=$(date +%s); run node tools/mermaid-render/render.mjs --check; log "check took $(( $(date +%s) - s )) s"
cp -r docs/.mermaid "$o/svg"; git diff --stat > "$o/diffstat.txt"; git diff > "$o/md.diff"
(cd docs/.mermaid && sha256sum -b *.svg | sed 's/ \*/  /' | sort -k2) > "$o/sha256.txt"
log "repair: damage one SVG, run the advertised repair, check again"
f=$(ls docs/.mermaid/*-light.svg | head -1); echo '<!-- damaged -->' >> "$f"
run node tools/mermaid-render/render.mjs --check
run node tools/mermaid-render/render.mjs
run node tools/mermaid-render/render.mjs --check
run node tools/mermaid-render/render.mjs --force
run node tools/mermaid-render/render.mjs --check
exit 0
