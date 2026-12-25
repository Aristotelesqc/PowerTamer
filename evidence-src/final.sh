set -uo pipefail
mkdir -p evidence/final; i=0
for f in "$PWD"/final/docs/.mermaid/*.svg; do
  b=$(basename "$f" .svg); d=$(mktemp -d); bg=ffffff; case $b in *-dark) bg=0d1117;; esac
  printf '<!doctype html><body style="margin:16px;background:#%s"><style>img{max-width:100%%}</style><img src="file://%s">' $bg "$f" > "$d/p.html"
  timeout 40 google-chrome --headless=new --no-sandbox --user-data-dir="$d/u" --hide-scrollbars --allow-file-access-from-files --force-device-scale-factor=2 --window-size=390,1700 --screenshot="$PWD/evidence/final/$b.png" "file://$d/p.html" >/dev/null 2>&1 &
  i=$((i+1)); [ $((i % 4)) = 0 ] && wait
done; wait; ls evidence/final
