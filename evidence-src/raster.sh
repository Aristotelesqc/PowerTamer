set -uo pipefail
cd evidence; mkdir -p png/phone png/full
google-chrome --version | tee png/chrome.txt
for f in ubuntu-latest/svg/*.svg; do
  b=$(basename "$f" .svg); bg=ffffff; case "$b" in *-dark) bg=0d1117;; esac
  # phone: 390 px screen with 16 px margins, 3x density, image scaled down as max-width:100% does
  for m in phone full; do
    if [ $m = phone ]; then css='img{max-width:358px;height:auto}'; w=390; d=3; h=1600; else css='img{width:1600px;height:auto}'; w=1632; d=1; h=2600; fi
    printf '<!doctype html><body style="margin:16px;background:#%s"><style>%s</style><img src="../%s">' $bg "$css" "$f" > page.html
    mkdir -p tmp; cp page.html tmp/page.html
    google-chrome --headless=new --no-sandbox --hide-scrollbars --allow-file-access-from-files --force-device-scale-factor=$d --window-size=$w,$h --screenshot="$PWD/png/$m/$b.png" "file://$PWD/tmp/page.html" >/dev/null 2>&1
    convert "png/$m/$b.png" -trim +repage -bordercolor "#$bg" -border 20 "png/$m/$b.png" || true
  done
done
rm -rf tmp page.html; ls png/*
