set -uo pipefail
cd evidence; mkdir -p png2 tmp; i=0
shot() { # svg out width dpr height
  local d; d=$(mktemp -d); local bg=ffffff; case "$1" in *-dark.svg) bg=0d1117;; esac
  printf '<!doctype html><body style="margin:16px;background:#%s"><style>img{max-width:100%%}</style><img src="file://%s">' $bg "$PWD/$1" > "$d/p.html"
  timeout 40 google-chrome --headless=new --no-sandbox --user-data-dir="$d/u" --hide-scrollbars --allow-file-access-from-files --force-device-scale-factor=$4 --window-size=$3,$5 --screenshot="$PWD/$2" "file://$d/p.html" >/dev/null 2>&1
}
for f in ubuntu-node26/variants/*.svg; do b=$(basename "$f" .svg)
  shot "$f" "png2/$b-phone.png" 390 3 1700 &
  case $b in *-light) shot "$f" "png2/$b-desktop.png" 1012 1 2100 & ;; esac
  i=$((i+1)); [ $((i % 4)) = 0 ] && wait
done; wait; rm -rf tmp; ls png2 | wc -l
