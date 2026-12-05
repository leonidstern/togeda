#!/bin/bash
# A live offscreen editor for an agent playing a person (options 4, 12 and 14 of the agentic UI testing page): one
# `shots --serve` on a fresh copy of the Demo Song (or a hostile project), kept open between Bash calls through a fifo.
#
#   session.sh start [name] [--hostile] [--size 1440x900]   a new session in $TMPDIR/togeda-persona/<name>
#   session.sh step [name] '<step>'                         one step (click:@Split, key:cmd-z, drag:@clip:Bass>@lane:Keys|9…);
#                                                           prints the editor's answer, and "→ nothing changed" when the
#                                                           window's words are the same after it (a dead click)
#   session.sh look [name]                                  what the window says (state) and what can be pressed (targets)
#   session.sh shot [name] <pic>                            a picture, $dir/pics/<pic>.png (look at it with Read)
#   session.sh save [name] <file.test>                      the steps that worked, as a script `--test` runs, ending
#                                                           at the check that failed last; after a crash, from the log
#   session.sh log [name]                                   every step sent, with ok / error / nothing changed
#   session.sh check [name] <task>                          is tasks.md's <task> done? (its done lines, in this session)
#   session.sh score [name] <task>                          check, then the task's score line (score.mjs)
#   session.sh stop [name]
#
# Steps are the scenarios' steps (crates/app/scenarios/*.test; `targets` lists the names to press). Build first:
#   cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
BIN="$ROOT/target/release"
BASE="${TMPDIR:-/tmp}/togeda-persona"
cmd="${1:-}"; shift || true
name="main"
if [ $# -gt 0 ] && [[ "$1" != --* ]] && { [ "$cmd" = start ] || [ $# -gt 1 ] || [[ "$cmd" =~ ^(look|log|stop)$ ]]; }; then name="$1"; shift; fi
HERE="$(cd "$(dirname "$0")" && pwd)"
# A session's name is a folder under $BASE that start empties: letters, digits, - and _ only.
[[ "$name" =~ ^[A-Za-z0-9_-]+$ ]] || { echo "a session name is letters, digits, - and _ only: $name"; exit 1; }
d="$BASE/$name"

# The pid in $d/<f> when it is still ours: the editor (shots --serve on this folder) or the fifo's holder, a sleep
# whose length carries this session's token ($d/token, new at each start), so a pid reused by another sleep isn't ours.
ours() {
  local p; p=$(cat "$d/$1" 2>/dev/null) || return 1
  [[ "$p" =~ ^[0-9]+$ ]] || return 1
  local c; c=$(ps -p "$p" -o command= 2>/dev/null) || return 1
  case "$1" in pid) [[ "$c" == *shots*--serve*"$d"* ]] ;; holder) local k; k=$(cat "$d/token" 2>/dev/null) && [ -n "$k" ] && [ "$c" = "sleep 86400.$k" ] ;; *) return 1 ;; esac && echo "$p"
}
alive() { ours pid >/dev/null; }
stopped() { echo "error: the editor stopped: $(grep -m1 -E 'panicked|error' "$d/out" 2>/dev/null || tail -1 "$d/out" 2>/dev/null)"; }
# One line into the fifo, given up after 5 s: opening it waits for a reader, so an editor that died after the check
# would hang it (the holder only writes).
put() {
  printf '%s\n' "$1" > "$d/in" &
  local w=$! n=0
  while kill -0 "$w" 2>/dev/null; do
    n=$((n + 1)); [ $n -gt 50 ] && { kill "$w" 2>/dev/null; wait "$w" 2>/dev/null; return 1; }
    sleep 0.1
  done
  wait "$w"
}
# Sends one line and prints the answer up to its "ok" or "error: …".
send() {
  # Writing to the fifo with the editor gone would wait forever: say it stopped instead.
  alive || { echo "$(stopped) (session.sh stop, then start)"; return 1; }
  local before; before=$(wc -l < "$d/out")
  put "$1" || { stopped; return 1; }
  local n=0
  while :; do
    local now; now=$(wc -l < "$d/out")
    if [ "$now" -gt "$before" ] && tail -n +"$((before + 1))" "$d/out" | grep -qE '^(ok|error: .*)$'; then break; fi
    # The editor gone (a panic): say so at once with its last words, not after a minute's wait.
    alive || { stopped; return 1; }
    n=$((n + 1)); [ $n -gt 600 ] && { echo "error: the editor didn't answer in 60 s"; return 1; }
    sleep 0.1
  done
  tail -n +"$((before + 1))" "$d/out"
}
# The window's words without what changes on its own (frame costs).
words() { send state | grep -vE '^(frame\.|ok$)'; }

case "$cmd" in
  start)
    hostile=""; size="1440x900"
    while [ $# -gt 0 ]; do case "$1" in --hostile) hostile=1 ;; --size) size="$2"; shift ;; esac; shift; done
    [ -x "$BIN/shots" ] || { echo "build shots first (see the top of this file)"; exit 1; }
    if alive; then echo "session $name is running (session.sh stop $name)"; exit 1; fi
    rm -rf "${d:?}"; mkdir -p "$d/pics"
    if [ -n "$hostile" ]; then "$BIN/mkproject" "$d/made" --hostile >/dev/null; else "$BIN/mkproject" "$d/made" --demo >/dev/null; fi
    cp -R "$d/made/Demo Song" "$d/"
    mkfifo "$d/in"; : > "$d/out"; : > "$d/log"; echo "$size" > "$d/size"
    # Which project a saved script needs beside it (run.sh: a `# project: hostile` line gets the hostile one).
    if [ -n "$hostile" ]; then echo hostile > "$d/project"; else echo demo > "$d/project"; fi
    # This session's token, in the holder's command line (ours).
    printf '%05d%05d\n' "$RANDOM" "$RANDOM" > "$d/token"
    # A fresh home: no settings or kept view from the Mac's own Togeda.
    mkdir -p "$d/home"
    # The pid is shots' own (nohup execs it), not a subshell's, so stop and the checks find the editor itself. The
    # project is named from the folder ("Demo Song"), so a saved script opens the copy run.sh puts beside it.
    (cd "$d" && { HOME="$d/home" nohup "$BIN/shots" --serve "Demo Song" --size "$size" --out "$d/pics" < "$d/in" > "$d/out" 2>&1 & echo $! > "$d/pid"; })
    # Something keeps the fifo open between steps.
    (nohup sleep "86400.$(cat "$d/token")" > "$d/in" & echo $! > "$d/holder")
    for _ in $(seq 1 300); do grep -q '^ready' "$d/out" && break; sleep 0.1; done
    head -1 "$d/out"
    ;;
  step)
    step="$*"
    # One step is one editor line: a line break inside would send several.
    case "$step" in *$'\n'*|*$'\r'*) echo "a step is one line: no line breaks in it"; exit 2 ;; esac
    # A check (expect:, keep:, same:, changed:) changes nothing by design: its answer alone, logged as a check.
    if [[ "$step" =~ ^(expect|keep|same|changed): ]]; then
      r=$(send "$step") || true
      echo "$r"
      printf '%s\t%s\n' "$step" "$(echo "$r" | tail -1)" >> "$d/log"
      exit 0
    fi
    b=$(words || true)
    r=$(send "$step") || true
    echo "$r"
    a=$(words || true)
    mark=$(echo "$r" | tail -1)
    if [ "$mark" = ok ] && [ "$a" = "$b" ]; then echo "→ nothing changed"; mark="nothing changed"; fi
    printf '%s\t%s\n' "$step" "$mark" >> "$d/log"
    ;;
  look) send state; send targets ;;
  shot) send "shot:$1" >/dev/null; echo "$d/pics/$1.png" ;;
  save)
    f="$(cd "$(dirname "${1:?a file.test}")" && pwd)/$(basename "$1")"
    # The check that failed last (a step's or one of check's done lines), even when a check after it passed.
    last=$(awk -F'\t' '$1 ~ /^(expect|same|changed):/ && $2 ~ /^error/ { l = $0 } END { print l }' "$d/log" 2>/dev/null || true)
    if alive; then
      send "save:$f"
      # The hostile project: run.sh gives the script that one (the editor's save names only the folder's Demo Song).
      if [ "$(cat "$d/project" 2>/dev/null)" = hostile ]; then
        tmp=$(mktemp "$(dirname "$f")/.save.XXXXXX") && { echo "# project: hostile"; cat "$f"; } > "$tmp" && mv "$tmp" "$f"
      fi
      # The editor keeps only steps that worked: the check that failed last goes on the end, so the script fails there.
      if [[ "$last" =~ ^(expect|same|changed): ]] && [[ "${last#*$'\t'}" == error* ]]; then
        printf '# failed here: %s\n%s\n' "${last#*$'\t'error: }" "${last%%$'\t'*}" >> "$f"
        echo "added the failing check: ${last%%$'\t'*}"
      fi
    else
      # The editor stopped (a crash): the script comes from the log, every step that worked and the one it stopped on.
      { [ "$(cat "$d/project" 2>/dev/null)" = hostile ] && echo "# project: hostile"
        echo "open: Demo Song"; echo "size: $(cat "$d/size" 2>/dev/null || echo 1440x900)"
        awk -F'\t' '$2 == "ok" || $2 == "nothing changed" { print $1; next } $2 ~ /editor stopped/ { sub(/^error: the editor stopped: /, "", $2); sub(/ \(session.sh stop.*$/, "", $2); print "# the editor stopped here: " $2; print $1; exit }' "$d/log"
      } > "$f"
      echo "the editor stopped: wrote $f from the log, ending at the step it stopped on"
    fi
    ;;
  log) cat "$d/log" ;;
  check|score)
    task="${1:?which task (score.mjs --list)}"
    done_lines=$(awk -v t="## $task " 'index($0, t) == 1 { on = 1; next } /^## / { on = 0 } on && /^done: / { sub(/^done: /, ""); print }' "$HERE/tasks.md")
    [ -n "$done_lines" ] || { echo "no task $task in tasks.md"; exit 1; }
    verdict=done
    while IFS= read -r l; do
      r=$(send "$l" | tail -1)
      # Logged as a check step is, so save ends on the done line that failed last.
      printf '%s\t%s\n' "$l" "$r" >> "$d/log"
      [ "$r" = ok ] || { verdict=not; echo "not yet: $l → ${r#error: }"; }
    done <<< "$done_lines"
    if [ "$cmd" = check ]; then echo "$task: $verdict"; else node "$HERE/score.mjs" "$task" "$d/log" "$verdict"; fi
    ;;
  stop)
    alive && put quit || true
    sleep 0.2
    for f in holder pid; do p=$(ours "$f") && kill "$p" 2>/dev/null || true; done
    rm -f "$d/holder" "$d/pid" "$d/token"
    echo "stopped $name ($d kept: log, pics)"
    ;;
  *) sed -n 2,16p "$0"; exit 1 ;;
esac
