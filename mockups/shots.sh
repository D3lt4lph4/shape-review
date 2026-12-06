#!/usr/bin/env bash
# Phone-size screenshots of a one-screen mock-up page through headless Chrome.
#   mockups/shots.sh <page.html> <prefix> [<hash>=<name> ...]
# Each "<hash>=<name>" opens the page at #<hash> and writes mockups/screens/<prefix><name>.png.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
tmp="${TMPDIR:-/tmp}/mockup-shots"; mkdir -p "$tmp" "$here/screens"
chrome="/c/Program Files (x86)/Google/Chrome/Application/chrome.exe"
page="$1"; prefix="$2"; shift 2
{
  printf '<!doctype html><html style="height:100%%"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
  printf '<style>body{margin:0;height:100%%}[hidden]{display:none!important}</style></head><body>'
  cat "$here/$page"
} > "$tmp/page.html"
for pair in "$@"; do
  hash="${pair%%=*}"; name="${pair#*=}"
  printf '<!doctype html><html><body style="margin:0;background:#333"><iframe src="page.html#%s" style="width:390px;height:780px;border:0;display:block"></iframe></body></html>' "$hash" > "$tmp/wrap-$name.html"
  timeout 60 "$chrome" --headless=new --disable-gpu --hide-scrollbars --allow-file-access-from-files --window-size=500,780 --virtual-time-budget=5000 \
    --screenshot="$(cygpath -w "$here/screens/$prefix$name.png")" "file:///$(cygpath -m "$tmp/wrap-$name.html")" > /dev/null 2>&1
  echo "$prefix$name.png"
done
