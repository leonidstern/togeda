#!/usr/bin/env bash
# The native app's workflow scripts (the web scenarios moved over, migration gaps T1/T2): each *.test here runs in the
# editor offscreen (`shots --test`, docs/dev/native.md "Checks without pixels") on its own fresh copy of the Demo Song,
# since a script's edits are saved. Sound is checked by the Rust flow tests (crates/app/tests, `cargo test`), not here.
# A script with a line `# project: hostile` gets the monkey's project instead (mkproject --hostile, folder "Demo Song").
# guide/*.test are the guide's tasks as scripts (option 3 of the agentic UI testing page; guide-coverage.mjs lists
# which task each covers). USABILITY_OUT=<file>: each passing script adds its usability numbers there (option 13,
# `shots --test --usability`; usability.mjs compares them with the last run's).
#
#   crates/app/scenarios/run.sh [name.test ...]     all of them, or some; a line per script, exit 1 when one fails
#   NO_BUILD=1 ...                                  use target/release as it is
set -eo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
HERE="$ROOT/crates/app/scenarios"
BIN="$ROOT/target/release"
[ "${NO_BUILD:-0}" = 1 ] || cargo build --release -q --manifest-path "$ROOT/Cargo.toml" -p gpui-timeline --features shots --bin shots --bin mkproject
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
"$BIN/mkproject" "$TMP/made" --demo >/dev/null
if [ $# -gt 0 ]; then FILES=("$@"); else FILES=("$HERE"/*.test "$HERE"/guide/*.test); fi
USE=()
if [ -n "${USABILITY_OUT:-}" ]; then
  # A file of this run's own: its id first, a "complete" line last; usability.mjs compares only with complete runs.
  RUN_ID="$(date +%Y%m%d-%H%M%S)-$$"
  # One it can't write: the scripts still run, without numbers, and the run never becomes a baseline.
  if { printf '{"run":"%s","started":true}\n' "$RUN_ID" > "$USABILITY_OUT"; } 2>/dev/null; then
    USE=(--usability "$USABILITY_OUT")
  else
    echo "warning: usability file $USABILITY_OUT can't be written: running without usability numbers"
  fi
fi
fails=0
missing=0
for f in "${FILES[@]}"; do
  [ -f "$f" ] || f="$HERE/$f"
  [ -f "$f" ] || f="$HERE/guide/$(basename "$f")"
  d="$TMP/$(basename "$f" .test)"
  mkdir -p "$d"
  if grep -q '^# project: hostile' "$f"; then
    [ -d "$TMP/hostile" ] || "$BIN/mkproject" "$TMP/hostile" --hostile >/dev/null
    cp -R "$TMP/hostile/Demo Song" "$d/"
  else
    cp -R "$TMP/made/Demo Song" "$d/"
  fi
  cp "$f" "$d/"
  # A fresh home per script: per-person settings and the kept view (side panel, selection, loop) don't leak in
  # from another script, an earlier run or the Mac's.
  mkdir -p "$d/home"
  rows=0; [ ${#USE[@]} = 0 ] || rows=$(wc -l < "$USABILITY_OUT" 2>/dev/null || echo 0)
  line="$(HOME="$d/home" "$BIN/shots" --test "${USE[@]}" "$d/$(basename "$f")" 2>"$d/shots.err" | grep -E '^(ok|FAIL)' | sed "s#$d/##")" || true
  echo "${line:-FAIL $(basename "$f")  (no answer from shots)}"
  # shots' own warning when a script's usability row couldn't be added (its verdict stands).
  grep -E '^warning: .*usability' "$d/shots.err" | sed "s#$d/##" || true
  case "$line" in
    ok*) [ ${#USE[@]} = 0 ] || [ "$(wc -l < "$USABILITY_OUT" 2>/dev/null || echo 0)" -gt "$rows" ] || missing=$((missing + 1)) ;;
    *) fails=$((fails + 1)) ;;
  esac
done
# "complete" only when every passing script added its row: a run with rows missing is never a baseline.
if [ ${#USE[@]} -gt 0 ]; then
  if [ "$missing" = 0 ]; then
    { printf '{"run":"%s","complete":true,"scripts":%d,"fails":%d}\n' "$RUN_ID" "${#FILES[@]}" "$fails" >> "$USABILITY_OUT"; } 2>/dev/null || echo "warning: usability file: its complete line couldn't be written"
  else
    echo "warning: $missing passing scripts added no usability row: this run isn't a baseline"
  fi
fi
[ "$fails" = 0 ]
