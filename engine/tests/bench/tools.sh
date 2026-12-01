#!/bin/bash
# tools.sh <bridge build dir> <engine build dir> <song.wav> [tag]: wall time and output md5 of each offline tool. Fails if a tool fails.
BB=$1; EB=$2; WAV=$3; TAG=${4:-run}
mkdir -p "out_$TAG"
FAIL=0
t() {
  local name=$1; shift
  local s=$(date +%s.%N)
  "$@" > "out_$TAG/$name.txt" 2> "out_$TAG/$name.err"
  local rc=$?
  [ "$rc" -eq 0 ] || FAIL=1
  printf "%-12s %7.2f s rc=%d md5=%s\n" "$name" $(echo "$(date +%s.%N) - $s" | bc) $rc $(md5sum < "out_$TAG/$name.txt" | cut -c1-12)
}
t probe "$BB/togeda-render" probe "$WAV"
t analyze "$BB/togeda-render" analyze-wav "$WAV"
t features "$BB/togeda-render" features "$WAV"
t music "$BB/togeda-render" music "$WAV"
t ear "$BB/togeda-render" ear "$WAV" --bars 2.0
t onsets "$BB/togeda-render" onsets "$WAV"
t beats "$BB/togeda-render" beats "$WAV"
t decode "$BB/togeda-render" decode "$WAV" "out_$TAG/dec.f32"
t derive "$EB/daw-media" derive "$WAV" "out_$TAG/pk.bin" "out_$TAG/px.bin"
md5sum "out_$TAG/dec.f32" "out_$TAG/pk.bin" "out_$TAG/px.bin" | cut -c1-12,33-
exit "$FAIL"
