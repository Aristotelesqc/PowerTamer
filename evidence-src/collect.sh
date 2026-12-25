set -uo pipefail
o="$PWD/evidence/$1"; mkdir -p "$o"
{ node --version
npm ci --ignore-scripts --no-audit --no-fund --prefix tools/mermaid-render
node evidence-src/variants.mjs "$o/variants"; echo "variants exit $?"
node tools/mermaid-render/render.mjs; } 2>&1 | tee "$o/log2.txt"
(cd docs/.mermaid && sha256sum -b *.svg | sed 's/ \*/  /' | sort -k2) > "$o/sha256.txt"
(cd "$o/variants" && sha256sum -b *.svg | sed 's/ \*/  /' | sort -k2) > "$o/sha256-variants.txt"
