#!/bin/bash
# picture-bench.sh: times the Mac's native picture path (services/CutRender.mm, ShareVideo.mm, ReadPicture.mm) through
# togeda-picture, so a change can be measured before and after. Mac only. No ffmpeg: the test movies are made by
# togeda-picture itself (a cut list with no shots, only layers, rendered to a .mov).
#
#   native/tools/picture-bench.sh [--repo checkout] [--label name] [--runs n] [--work dir] [--build-dir dir]
#                                 [--no-build] [--quick]
#   native/tools/picture-bench.sh --compare before.tsv after.tsv
#
# One line per measure: its name, the value (the best of --runs, default 3), its unit, and the run's memory (max
# resident size and peak footprint, MB, from /usr/bin/time -l). The same lines go to <work>/results-<label>.tsv.
# To compare two checkouts (--repo: another checkout than this script's, one without the script too), run it for
# each with its own --label, then --compare the two files:
#
#   native/tools/picture-bench.sh --repo ~/togeda-main --label main   --work /tmp/picture-bench
#   native/tools/picture-bench.sh                      --label branch --work /tmp/picture-bench
#   native/tools/picture-bench.sh --compare /tmp/picture-bench/results-main.tsv /tmp/picture-bench/results-branch.tsv
#
# Each checkout builds its own togeda-picture (<checkout>/build, as docs/dev/bridge.md builds) and makes its own
# movies with it. TOGEDA_CUT_CPU=1 in the environment times the Core Graphics path instead of the GPU's.
# --quick: one run each and no 4K.
set -euo pipefail

usage() { sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'; }

if [ "${1:-}" = "--compare" ]; then
  [ $# -eq 3 ] || { usage; exit 1; }
  # name, before, after, change: for times and memory less is better.
  awk -F '\t' '
    FNR == NR { a[$1] = $2; u[$1] = $3; next }
    ($1 in a) {
      d = (a[$1] > 0) ? sprintf("%+.1f%%", ($2 - a[$1]) * 100 / a[$1]) : "";
      printf "%-34s %10s -> %10s %-9s %s\n", $1, a[$1], $2, u[$1], d
    }' "$2" "$3"
  exit 0
fi

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
LABEL="run"
RUNS=3
WORK=""
BUILD_DIR=""
BUILD=1
QUICK=0
while [ $# -gt 0 ]; do
  case "$1" in
    --repo) REPO="$(cd "$2" && pwd)"; shift 2 ;;
    --label) LABEL="$2"; shift 2 ;;
    --runs) RUNS="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --build-dir) BUILD_DIR="$2"; shift 2 ;;
    --no-build) BUILD=0; shift ;;
    --quick) QUICK=1; RUNS=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "picture-bench: unknown option $1" >&2; usage >&2; exit 1 ;;
  esac
done

[ "$(uname -s)" = "Darwin" ] || { echo "picture-bench: a Mac is needed (AVFoundation, Core Image, VideoToolbox)" >&2; exit 1; }
[ -n "$BUILD_DIR" ] || BUILD_DIR="$REPO/build"
[ -n "$WORK" ] || WORK="${TMPDIR:-/tmp}/togeda-picture-bench"
WORK="${WORK%/}"
DIR="$WORK/$LABEL"
rm -rf "$DIR"
mkdir -p "$DIR"

if [ "$BUILD" = 1 ]; then
  if [ ! -f "$BUILD_DIR/CMakeCache.txt" ]; then
    if command -v ninja >/dev/null 2>&1; then
      cmake -S "$REPO/native" -B "$BUILD_DIR" -G Ninja -DCMAKE_BUILD_TYPE=Release >"$DIR/build.log" 2>&1 || { tail -30 "$DIR/build.log" >&2; exit 1; }
    else
      cmake -S "$REPO/native" -B "$BUILD_DIR" -DCMAKE_BUILD_TYPE=Release >"$DIR/build.log" 2>&1 || { tail -30 "$DIR/build.log" >&2; exit 1; }
    fi
  fi
  cmake --build "$BUILD_DIR" --target togeda-picture >>"$DIR/build.log" 2>&1 || { tail -40 "$DIR/build.log" >&2; exit 1; }
fi
BIN="$BUILD_DIR/togeda-picture"
[ -x "$BIN" ] || { echo "picture-bench: no $BIN (build it, or give --build-dir)" >&2; exit 1; }

OUT="$WORK/results-$LABEL.tsv"
: >"$OUT"
echo "# $(sw_vers -productName) $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m), $(git -C "$REPO" rev-parse --short HEAD 2>/dev/null || echo '?') ($LABEL), best of $RUNS${TOGEDA_CUT_CPU:+, TOGEDA_CUT_CPU=$TOGEDA_CUT_CPU}"

# ---- The test movies and cut lists.

# A movie's plan with no shots: five full-frame colors two seconds each (four cuts for the scan), a box crossing
# the frame and a line of type, so every frame differs and the encoder has work to do. $1 w, $2 h, $3 seconds.
base_plan() {
  local w="$1" h="$2" dur="$3" i=0 from to
  printf '{"w":%s,"h":%s,"fps":30,"dur":%s,"shots":[],"layers":[' "$w" "$h" "$dur"
  for color in "#1d3557" "#e63946" "#2a9d8f" "#f4a261" "#6d597a"; do
    from=$((i * 2)); to=$((i * 2 + 2)); i=$((i + 1))
    [ "$from" -lt "$dur" ] || break
    printf '{"kind":"box","from":%s,"to":%s,"x":0,"y":0,"w":1,"h":1,"color":"%s"},' "$from" "$to" "$color"
  done
  printf '{"kind":"box","from":0,"to":%s,"x":0,"y":0.4,"w":0.12,"h":0.2,"color":"#ffffff","keys":[{"t":0,"x":0,"ease":"linear"},{"t":%s,"x":0.88,"rotation":360,"ease":"linear"}]},' "$dur" "$dur"
  printf '{"kind":"text","from":0,"to":%s,"x":0.5,"y":0.2,"size":0.08,"text":"Togeda picture bench","color":"#ffffff","keys":[{"t":0,"scale":0.8},{"t":%s,"scale":1.2}]}' "$dur" "$dur"
  printf ']}\n'
}

# A cut list's plan over a movie: four shots (a crossfade, zooms, a fit), and layers of every costly kind: type by
# letter, a box, a shape drawn on, an adjust layer (grade, vignette), glowing type, a blurred and masked box.
# $1 w, $2 h, $3 the movie.
cut_plan() {
  local w="$1" h="$2" movie="$3"
  cat <<EOF
{"w":$w,"h":$h,"fps":30,"dur":10,
 "shots":[
  {"path":"$movie","start":0,"end":2.5,"srcIn":0,"speed":1,"xf":0,"fit":"fill","zoom":[1,1.1]},
  {"path":"$movie","start":2,"end":5,"srcIn":2,"speed":1,"xf":0.5,"fit":"fill","zoom":[1,1]},
  {"path":"$movie","start":5,"end":7.5,"srcIn":4,"speed":1,"xf":0,"fit":"fit","zoom":[1.2,1]},
  {"path":"$movie","start":7.5,"end":10,"srcIn":6.5,"speed":1,"xf":0,"fit":"fill","zoom":[1,1]}],
 "layers":[
  {"kind":"adjust","from":0,"to":5,"fx":[{"kind":"grade","exposure":0.2,"contrast":1.1,"saturation":1.2,"temperature":0.3},{"kind":"vignette","amount":0.6}]},
  {"kind":"text","from":0.5,"to":4,"x":0.5,"y":0.8,"size":0.07,"text":"A title, letter by letter","color":"#ffffff","box":"#00000099","fade":0.3,"anim":{"by":"letter","in":"rise","out":"slide"}},
  {"kind":"box","from":1,"to":6,"x":0.05,"y":0.05,"w":0.25,"h":0.12,"round":0.01,"color":"#0a84ff","opacity":0.8,"blend":"screen","keys":[{"t":0,"x":0.05},{"t":5,"x":0.7,"ease":"out"}]},
  {"kind":"shape","from":2,"to":8,"x":0,"y":0,"stroke":"#ffd60a","width":0.006,"lines":[{"pts":[0.1,0.9,0.3,0.6,0.5,0.75,0.7,0.5,0.9,0.65],"closed":false}],"trim":[0,0],"keys":[{"t":0,"trim":0},{"t":3,"trim":1}]},
  {"kind":"text","from":5,"to":9.5,"x":0.5,"y":0.45,"size":0.12,"text":"GLOW","color":"#ffffff","fade":0.5,"fx":[{"kind":"glow","radius":0.02,"amount":0.8}],"keys":[{"t":0,"scale":0.9},{"t":4.5,"scale":1.15}]},
  {"kind":"box","from":6,"to":10,"x":0.6,"y":0.6,"w":0.35,"h":0.3,"color":"#ff375f","fx":[{"kind":"blur","radius":0.01}],"mask":{"shape":"ellipse","x":0.6,"y":0.6,"w":0.35,"h":0.3}}],
 "env":{}}
EOF
}

# The export's stretches: five of two seconds. $1 a word for the keys.
segments() {
  printf '[{"from":0,"to":2,"key":"%s-0"},{"from":2,"to":4,"key":"%s-1"},{"from":4,"to":6,"key":"%s-2"},{"from":6,"to":8,"key":"%s-3"},{"from":8,"to":10,"key":"%s-4"}]\n' "$1" "$1" "$1" "$1" "$1"
}

# A movie from its plan, through the export itself. $1 w, $2 h, $3 seconds, $4 the .mov.
make_movie() {
  local plan="$DIR/$(basename "$4" .mov).plan.json" seg="$DIR/$(basename "$4" .mov).segs.json"
  base_plan "$1" "$2" "$3" >"$plan"
  printf '[{"from":0,"to":%s,"key":"base"}]\n' "$3" >"$seg"
  rm -rf "$DIR/base-cache"
  "$BIN" --cut "$plan" --render "$4" --cache "$DIR/base-cache" --segments "$seg" >"$DIR/make.out" 2>"$DIR/make.err" \
    || { echo "picture-bench: can't make $4" >&2; cat "$DIR/make.out" "$DIR/make.err" >&2; exit 1; }
  [ -s "$4" ] || { echo "picture-bench: $4 wasn't made" >&2; cat "$DIR/make.out" "$DIR/make.err" >&2; exit 1; }
}

M1080="$DIR/base-1080.mov"
M4K="$DIR/base-4k.mov"
make_movie 1920 1080 10 "$M1080"
cut_plan 1920 1080 "$M1080" >"$DIR/cut-1080.json"
segments c1080 >"$DIR/segs-1080.json"
if [ "$QUICK" = 0 ]; then
  make_movie 3840 2160 10 "$M4K"
  cut_plan 3840 2160 "$M4K" >"$DIR/cut-4k.json"
  segments c4k >"$DIR/segs-4k.json"
fi

# ---- Measuring.

# The smaller of two numbers ("" counts as none).
least() { awk -v a="$1" -v b="$2" 'BEGIN { if (a == "") print b; else if (b == "") print a; else print (a + 0 <= b + 0) ? a : b }'; }

# measure <name> <what> <unit> <command…>: runs the command RUNS times under /usr/bin/time -l and prints the best.
# <what>: "real" (wall seconds), or a key of the JSON line the command prints ("mean", "secs"…). Before each run
# the shell text in PREP runs (to clear a cache, say). A run that fails prints why and the measure is skipped.
PREP=""
measure() {
  local name="$1" what="$2" unit="$3" best="" rss="" foot="" v r f n=0
  shift 3
  rm -f "$DIR/best.out"
  while [ "$n" -lt "$RUNS" ]; do
    n=$((n + 1))
    [ -z "$PREP" ] || eval "$PREP"
    if ! /usr/bin/time -l -o "$DIR/time.txt" "$@" >"$DIR/run.out" 2>"$DIR/run.err"; then
      printf '%-34s failed: %s\n' "$name" "$(tail -1 "$DIR/run.out" 2>/dev/null) $(tail -1 "$DIR/run.err" 2>/dev/null)"
      rm -f "$DIR/best.out"
      return 0
    fi
    if [ "$what" = "real" ]; then
      v="$(awk '$2 == "real" { print $1; exit }' "$DIR/time.txt")"
    else
      v="$(sed -n "s/.*\"$what\":\\([0-9.][0-9.]*\\).*/\\1/p" "$DIR/run.out" | tail -1)"
    fi
    if [ -z "$v" ]; then
      printf '%-34s failed: no "%s" in %s\n' "$name" "$what" "$(tail -1 "$DIR/run.out")"
      rm -f "$DIR/best.out"
      return 0
    fi
    # Bytes on macOS.
    r="$(awk '/maximum resident set size/ { printf "%.0f", $1 / 1048576; exit }' "$DIR/time.txt")"
    f="$(awk '/peak memory footprint/ { printf "%.0f", $1 / 1048576; exit }' "$DIR/time.txt")"
    if [ "$(least "$best" "$v")" != "$best" ] || [ -z "$best" ]; then
      best="$v"; rss="$r"; foot="$f"
      cp "$DIR/run.out" "$DIR/best.out"
    fi
  done
  printf '%-34s %10s %-9s rss %5s MB  footprint %5s MB\n' "$name" "$best" "$unit" "${rss:-?}" "${foot:-?}"
  printf '%s\t%s\t%s\n' "$name" "$best" "$unit" >>"$OUT"
  [ -z "$rss" ] || printf '%s\t%s\t%s\n' "$name (max rss)" "$rss" "MB" >>"$OUT"
  [ -z "$foot" ] || printf '%s\t%s\t%s\n' "$name (peak footprint)" "$foot" "MB" >>"$OUT"
}

# also <name> <key> <unit>: another number of the JSON line the last measure's best run printed.
also() {
  local v
  v="$(sed -n "s/.*\"$2\":\\([0-9.][0-9.]*\\).*/\\1/p" "$DIR/best.out" 2>/dev/null | tail -1 || true)"
  [ -n "$v" ] || return 0
  printf '%-34s %10s %s\n' "$1" "$v" "$3"
  printf '%s\t%s\t%s\n' "$1" "$v" "$3" >>"$OUT"
}

# Live: the cut list and a plain movie played five seconds at 60 frames a second: the time a frame took (mean and
# 95th percentile) and how many frames came late.
measure "live cut list 1080p"        mean ms/frame "$BIN" --cut "$DIR/cut-1080.json" --play 5 --size 1920x1080
also    "live cut list 1080p p95"    p95  ms/frame
also    "live cut list 1080p late"   late frames
measure "live plain movie 1080p"     mean ms/frame "$BIN" --video "$M1080" --play 5 --size 1920x1080
measure "live plain movie, half size" mean ms/frame "$BIN" --video "$M1080" --play 5 --size 960x540
if [ "$QUICK" = 0 ]; then
  measure "live cut list 4K"         mean ms/frame "$BIN" --cut "$DIR/cut-4k.json" --play 5 --size 3840x2160
  also    "live cut list 4K p95"     p95  ms/frame
  also    "live cut list 4K late"    late frames
  measure "live plain movie 4K"      mean ms/frame "$BIN" --video "$M4K" --play 5 --size 3840x2160
fi

# The export: every stretch rendered, then again with every stretch kept (only the join).
PREP='rm -rf "$DIR/cache-1080"'
measure "export cut list 1080p"      real s "$BIN" --cut "$DIR/cut-1080.json" --render "$DIR/out-1080.mov" --cache "$DIR/cache-1080" --segments "$DIR/segs-1080.json"
PREP=""
measure "export again, unchanged"    real s "$BIN" --cut "$DIR/cut-1080.json" --render "$DIR/out-1080.mov" --cache "$DIR/cache-1080" --segments "$DIR/segs-1080.json"
PREP='rm -rf "$DIR/cache-prores"'
measure "export cut list 1080p ProRes" real s "$BIN" --cut "$DIR/cut-1080.json" --render "$DIR/out-prores.mov" --cache "$DIR/cache-prores" --segments "$DIR/segs-1080.json" --codec prores
if [ "$QUICK" = 0 ]; then
  PREP='rm -rf "$DIR/cache-4k"'
  measure "export cut list 4K"       real s "$BIN" --cut "$DIR/cut-4k.json" --render "$DIR/out-4k.mov" --cache "$DIR/cache-4k" --segments "$DIR/segs-4k.json"
fi
PREP=""

# To Share: the same size with nothing on it (frames go as decoded), with the burn-in, and scaled.
measure "To Share 1080p to 1080p"    secs s "$BIN" --share "$M1080" "$DIR/share-1080.mp4" --size 1920x1080 --fps 30
measure "To Share 1080p, burn-in"    secs s "$BIN" --share "$M1080" "$DIR/share-1080-burn.mp4" --size 1920x1080 --fps 30 --burn
measure "Share Copy 1080p to 720p"   secs s "$BIN" --share "$M1080" "$DIR/share-720.mp4" --size 1280x720 --fps 30
if [ "$QUICK" = 0 ]; then
  measure "To Share 4K to 4K"        secs s "$BIN" --share "$M4K" "$DIR/share-4k.mp4" --size 3840x2160 --fps 30
  measure "To Share 4K, burn-in"     secs s "$BIN" --share "$M4K" "$DIR/share-4k-burn.mp4" --size 3840x2160 --fps 30 --burn
  measure "To Share 4K to 1080p"     secs s "$BIN" --share "$M4K" "$DIR/share-4k-1080.mp4" --size 1920x1080 --fps 30
fi

# Stills: five and a sheet of six far apart (the image generator), a strip of twelve close together (one reader), and
# brightness at twenty times (togeda video check).
measure "stills, 5 far apart"        real s "$BIN" --cut "$DIR/cut-1080.json" --stills "1=$DIR/stills/a.jpg" "3=$DIR/stills/b.jpg" "5.5=$DIR/stills/c.jpg" "7=$DIR/stills/d.jpg" "9=$DIR/stills/e.jpg"
measure "sheet, 6 far apart"         real s "$BIN" --cut "$DIR/cut-1080.json" --sheet "$DIR/sheet.jpg" --at 0.5,2.3,4.1,5.9,7.7,9.5
measure "strip, 12 close together"   real s "$BIN" --cut "$DIR/cut-1080.json" --sheet "$DIR/strip.jpg" --at 2,2.1,2.2,2.3,2.4,2.5,2.6,2.7,2.8,2.9,3,3.1 --cols 12
measure "brightness, 20 times"       real s "$BIN" --cut "$DIR/cut-1080.json" --luma 0.25,0.75,1.25,1.75,2.25,2.75,3.25,3.75,4.25,4.75,5.25,5.75,6.25,6.75,7.25,7.75,8.25,8.75,9.25,9.75

# A plain movie: its cuts and fingerprints with a still per shot, and a proxy.
measure "cuts, prints, shot stills"  real s "$BIN" "$M1080" --frames "$DIR/shots" --prints "$DIR/prints.bin"
measure "proxy of 1080p"             real s "$BIN" --proxy "$M1080" "$DIR/proxy-1080.mp4"
if [ "$QUICK" = 0 ]; then
  measure "cuts and prints of 4K"    real s "$BIN" "$M4K" --prints "$DIR/prints-4k.bin"
  measure "proxy of 4K"              real s "$BIN" --proxy "$M4K" "$DIR/proxy-4k.mp4"
fi

echo "# kept in $OUT; files in $DIR"
