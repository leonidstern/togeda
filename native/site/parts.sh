#!/bin/bash
# parts.sh <site folder> <zip> <name>...
# Puts <zip> into the site in parts of 20 MiB (Pages' limit is 25 MiB a file) and writes the worker that
# serves it whole at /<name> for each name (native/site/worker.js). The first name is the versioned one
# (cached), the others are the "latest" links (no-cache).
set -euo pipefail
SITE="$1"; ZIP="$2"; shift 2
HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$SITE/parts"
split -b 20m -a 2 "$ZIP" "$SITE/parts/app."
SIZE="$(wc -c < "$ZIP" | tr -d ' ')"
PARTS=""
for p in "$SITE"/parts/app.*; do
  mv "$p" "$p.bin"
  PARTS="$PARTS${PARTS:+,}\"/parts/$(basename "$p").bin\""
done
FILES=""; CACHE="public, max-age=31536000, immutable"; ROUTES=""
for name in "$@"; do
  FILES="$FILES${FILES:+,}\"/$name\":{\"size\":$SIZE,\"cache\":\"$CACHE\",\"parts\":[$PARTS]}"
  ROUTES="$ROUTES${ROUTES:+,}\"/$name\""
  CACHE="no-cache"
done
awk -v files="{$FILES}" '{ i = index($0, "__FILES__"); if (i) $0 = substr($0, 1, i - 1) files substr($0, i + 9); print }' \
  "$HERE/worker.js" > "$SITE/_worker.js"
printf '{"version":1,"include":[%s],"exclude":[]}\n' "$ROUTES" > "$SITE/_routes.json"
