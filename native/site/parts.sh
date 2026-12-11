#!/bin/bash
# parts.sh <site folder> <file> <name>... [-- <file> <name>...]...
# Puts each <file> into the site in parts of 20 MiB (Pages' limit is 25 MiB a file) and writes the worker that
# serves it whole at /<name> for each of its names (native/site/worker.js). A file's first name is the versioned one
# (cached), the others are the "latest" links (no-cache). The Mac zip is the first file (parts/app.*); more files
# (the Linux AppImage) follow after `--` (parts/f1.*, f2.*, ...).
set -euo pipefail
SITE="$1"; shift
HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$SITE/parts"
FILES=""; ROUTES=""; n=0
while [ $# -gt 0 ]; do
  FILE="$1"; shift
  if [ $n = 0 ]; then PREFIX=app; else PREFIX=f$n; fi
  split -b 20m -a 2 "$FILE" "$SITE/parts/$PREFIX."
  SIZE="$(wc -c < "$FILE" | tr -d ' ')"
  case "$FILE" in *.AppImage) TYPE=',"type":"application/vnd.appimage"' ;; *) TYPE="" ;; esac
  PARTS=""
  for p in "$SITE"/parts/$PREFIX.*; do
    case "$p" in *.bin) continue ;; esac
    mv "$p" "$p.bin"
    PARTS="$PARTS${PARTS:+,}\"/parts/$(basename "$p").bin\""
  done
  CACHE="public, max-age=31536000, immutable"
  while [ $# -gt 0 ] && [ "$1" != "--" ]; do
    FILES="$FILES${FILES:+,}\"/$1\":{\"size\":$SIZE,\"cache\":\"$CACHE\",\"parts\":[$PARTS]$TYPE}"
    ROUTES="$ROUTES${ROUTES:+,}\"/$1\""
    CACHE="no-cache"
    shift
  done
  [ $# -gt 0 ] && shift  # the --
  n=$((n + 1))
done
awk -v files="{$FILES}" '{ i = index($0, "__FILES__"); if (i) $0 = substr($0, 1, i - 1) files substr($0, i + 9); print }' \
  "$HERE/worker.js" > "$SITE/_worker.js"
printf '{"version":1,"include":[%s],"exclude":[]}\n' "$ROUTES" > "$SITE/_routes.json"
