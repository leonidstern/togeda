#!/bin/sh
# A stand-in togeda-render for the CLI's tests (ear.rs, tui_pty.rs): `music` answers a recorded read (the file is only looked at for its
# name); anything else fails like a missing tool.
if [ "$1" = features ]; then
  # a made-up fingerprint from the file's name (the same name, the same numbers); a name with "bad" isn't audio
  case "$(basename "$2")" in *bad*) echo '{"error":"not audio"}'; exit 0;; esac
  basename "$2" | cksum | awk 'function rnd() { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648 }
    { seed = $1 % 2147483648;
    for (i = 0; i < 13; i++) { m = m (i ? "," : "") sprintf("%.4f", rnd() * 20 - 10); sd = sd (i ? "," : "") sprintf("%.4f", rnd() * 5) }
    for (i = 0; i < 12; i++) ch = ch (i ? "," : "") sprintf("%.4f", rnd() / 6);
    for (i = 0; i < 6; i++) bd = bd (i ? "," : "") sprintf("%.4f", rnd());
    printf "{\"mfccMean\":[%s],\"mfccStd\":[%s],\"chroma\":[%s],\"bands\":[%s],\"tonic\":%d,\"minor\":%s,\"bpm\":%.2f,\"beatStrength\":%.3f,\"onsetsPerSecond\":%.3f,\"onsetLow\":%.3f,\"onsetMid\":%.3f,\"onsetHigh\":%.3f,\"rmsDb\":-14.5,\"crestDb\":9.1,\"flatness\":%.4f,\"lowSidePercent\":3,\"duckDb\":0,\"seconds\":%.2f}\n", m, sd, ch, bd, int(rnd() * 12), (rnd() > 0.5 ? "true" : "false"), 70 + rnd() * 90, rnd() * 30, rnd() * 8, rnd(), rnd(), rnd(), rnd() * 0.6, 1 + rnd() * 5 }'
  exit 0
fi
if [ "$1" = probe ]; then
  # a made-up header from the file's size; a name with "bad" isn't audio (it says so on stdout and exits 1, as the tool does)
  case "$(basename "$2")" in *bad*) echo '{"error":"not audio"}'; exit 1;; esac
  n=$(wc -c < "$2")
  case "$2" in *.wav) echo "{\"frames\":$(( (n - 44) / 2 )),\"channels\":1,\"rate\":48000}";; *) echo "{\"frames\":$(( n * 4 )),\"channels\":1,\"rate\":44100}";; esac
  exit 0
fi
if [ "$1" = analyze-wav ] && [ "$FAKE_DECODE" != measure ] && [ -z "$FAKE_ANALYZE" ]; then
  case "$2" in
    *lowconf*) echo '{"key":{"name":"C major","confidence":0.3}}';;
    *Dm*) echo '{"key":{"name":"D minor","confidence":0.9}}';;
    *) echo '{"key":{"name":"A minor","confidence":0.9}}';;
  esac
  exit 0
fi
if [ "$1" = beats ]; then echo '{"bpm":123.96,"confidence":3.5}'; exit 0; fi
# the taste ear: `ear` on a bounce, and `music` with an ear in it (FAKE_EAR=1; fake-render-ear.mjs)
if [ "$1" = ear ]; then exec node "$(dirname "$0")/fake-render-ear.mjs" "$@"; fi
if [ "$1" = music ] && [ -n "$FAKE_EAR" ]; then
  case "$(basename "$2")" in *bad*) echo '{"error":"not audio"}'; exit 0;; esac
  exec node "$(dirname "$0")/fake-render-ear.mjs" "$@"
fi
case "$1" in
  *.esn1) exec node "$(dirname "$0")/fake-render-bounce.mjs" "$@" ;;
esac
if [ "$1" = decode ]; then
  # the measuring steps (FAKE_DECODE=measure) decode stereo from the bytes; the others a mono sine
  [ "$FAKE_DECODE" = measure ] && exec node "$(dirname "$0")/fake-render-decode-measure.mjs" "$2" "$3"
  exec node "$(dirname "$0")/fake-render-decode.mjs" "$2" "$3"
fi
if [ "$1" = onsets ]; then
  # `onsets <file>`: fixed hit places (frames) inside the file's 16-bit mono WAV, and its frame count.
  size=$(wc -c < "$2" | tr -d ' ')
  awk -v n=$(( (size - 44) / 2 )) 'BEGIN { split("0 5800 12100 24300 30050 47900 61000 72200 96000 130000 150500 190000", h, " "); printf "{\"onsets\":["; k = 0; for (i = 1; i <= 12; i++) if (h[i] + 0 < n) { printf "%s%d", (k++ ? "," : ""), h[i] }; printf "],\"frames\":%d}\n", n }'
  exit 0
fi
if [ "$1" = analyze-wav ]; then
  # `analyze-wav <file>`: a made-up reading that follows the file's size (the same bytes, the same numbers)
  size=$(wc -c < "$2" | tr -d ' ')
  awk -v n="$size" 'BEGIN { k = n % 97; l = -22 + k / 12; printf "{\"from\":0,\"frames\":%d,\"seconds\":%.3f,\"lufs\":%.1f,\"range\":%.1f,\"truePeak\":%.1f,\"samplePeak\":-3.2,\"clippedSamples\":0,\"balance\":{\"lowPercent\":%.1f,\"midPercent\":47.5,\"highPercent\":%.1f},\"mono\":{\"correlation\":0.91,\"lufs\":%.1f,\"dropLu\":0.4},\"silent\":[],\"sections\":[],\"tracks\":[],\"missing\":[],\"bands\":[{\"hz\":62,\"db\":%.1f},{\"hz\":250,\"db\":-20.5},{\"hz\":1000,\"db\":-24.3},{\"hz\":4000,\"db\":%.1f},{\"hz\":16000,\"db\":-38.1}],\"dynamics\":{\"crestDb\":%.1f,\"punchDb\":3.2,\"transientsPerSecond\":2.4},\"tempo\":{\"bpm\":%d,\"confidence\":%.1f},\"key\":{\"name\":\"C major\",\"confidence\":0.7}}\n", n / 4, n / 192000, l, 5 + k / 20, -2 + k / 40, 30 + k / 10, 22 - k / 10, l - 0.5, -26 + k / 15, -33 + k / 20, 9 + k / 30, 100 + k, 2 + k / 40 }'
  exit 0
fi
[ "$1" = music ] || { echo '{"error":"not here"}'; exit 2; }
if [ "$FAKE_MUSIC" = loop ]; then
  # the loop and spectrum steps' read (bar and beat starts for the made-up takes)
  cat <<'JSON'
{"bpm":120,"barsAreBeats":true,"barStarts":[0,96000,192000],"beatStarts":[0,24000,48000,72000,96000,120000,144000,168000,192000,216000,240000,264000],"downbeat":0,"stretches":[{"at":0,"bpm":120,"sure":0.9,"rival":60}],"sections":[{"fromBar":2,"label":"A"}],"key":[{"fromBar":1,"key":"A minor"}],"swingPercent":14,"ear":{"third":{"db":[-38.2,-33.5,-29.1,-25.3,-22.4,-20.1,-18.6,-17.2,-16.5,-16.1,-16.4,-17.0,-17.9,-18.8,-20.0,-21.3,-22.6,-24.1,-25.8,-27.5,-29.2,-31.0,-33.1,-35.4,-37.9,-40.6,-43.9,-47.5,-52.1]}},"groove":[
 {"bar":1,"kick":"x...x...x...x...","snare":"....x.......x...","hats":"x.x.x.x.x.x.x.x."},
 {"bar":2,"kick":"x.......x.x.....","snare":"....x.......x...","hats":"xxxxxxxxxxxxxxxx"},
 {"bar":3,"kick":"x...x...x...x...","snare":"................","hats":"..x...x...x...x."}],
 "bass":[{"pitch":36,"at":0,"length":2},{"pitch":43,"at":2,"length":1},{"pitch":38,"at":4,"length":4},{"pitch":40,"at":9,"length":2}],
 "grooveTemplate":{"offsets":[0,0.1,0.05,-0.05,0,0.12,0,-0.1,0,0.1,0,-0.05,0,0.2,0,0],"accents":[1,0.2,0.5,0.2,0.9,0.2,0.5,0.3,1,0.2,0.5,0.2,0.9,0.2,0.5,0.7]}}
JSON
  exit 0
fi
base=$(cat <<'JSON'
{"seconds":16,"bpm":120.04,"beatConfidence":5,"bars":8,"barsAreBeats":false,"firstBarAt":0.12,
 "key":[{"fromBar":1,"key":"Am"},{"fromBar":5,"key":"Am"},{"fromBar":7,"key":"C"}],
 "tempo":[{"fromBar":1,"bpm":120.04},{"fromBar":5,"bpm":120.4},{"fromBar":7,"bpm":126}],
 "barStarts":[5760,101760,197760,293760,389760,485760,581760,677760],
 "stretches":[{"at":0,"bpm":120.04,"sure":0.6,"rival":60},{"at":12,"bpm":126,"sure":0.1,"rival":63}],
 "sections":[{"label":"A","fromBar":1,"toBar":4,"start":0.1,"end":8.12,"levelDb":-14.3},{"label":"B","fromBar":5,"toBar":8,"start":8.12,"end":16.1,"levelDb":-11.9}],
 "chords":["Am","Am","F","G","Am","C","N","G"],
 "swingPercent":14,
 "groove":[
 {"bar":1,"kick":"x...x...x...x...","snare":"....x.......x...","hats":"x.x.x.x.x.x.x.x.","kickVel":"7...8...7...6...","snareVel":"....9.......9..."},
 {"bar":2,"kick":"x.......x.x.....","snare":"....x.......x...","hats":"xxxxxxxxxxxxxxxx"},
 {"bar":3,"kick":"x...x...x...x...","snare":"................","hats":"..x...x...x...x."},
 {"bar":4,"kick":"x...x...x...x...","snare":"....x.......x...","hats":"x.x.x.x.x.x.x.x."},
 {"bar":5,"kick":"x...x...x...x...","snare":"....x.......x...","hats":"x.x.x.x.x.x.x.x."},
 {"bar":6,"kick":"x...x...x...x...","snare":"....x.x.x.x.xxxx","hats":"x.x.x.x.x.x.x.x."},
 {"bar":7,"kick":"................","snare":"................","hats":"................"},
 {"bar":8,"kick":"x...x...x...x...","snare":"....x.......x...","hats":"x.x.x.x.x.x.x.x."}],
 "energy":[{"bar":1,"db":-20,"bright":10,"width":30,"low":20},{"bar":2,"db":-18,"bright":14,"width":30,"low":20},{"bar":3,"db":-15,"bright":20,"width":31,"low":22},{"bar":4,"db":-14,"bright":30,"width":32,"low":22},
 {"bar":5,"db":-9,"bright":35,"width":40,"low":40},{"bar":6,"db":-9.5,"bright":33,"width":41,"low":41},{"bar":7,"db":-16,"bright":12,"width":20,"low":10},{"bar":8,"db":-8,"bright":36,"width":42,"low":45}],
 "bass":[{"pitch":36,"at":0,"length":2},{"pitch":43,"at":2,"length":1},{"pitch":38,"at":4,"length":4},{"pitch":40,"at":9,"length":2}],
 "top":[{"pitch":69,"at":0,"length":0.5},{"pitch":72,"at":0.5,"length":0.5},{"pitch":71,"at":1,"length":0.5},{"pitch":69,"at":1.5,"length":0.5},{"pitch":67,"at":2,"length":1},{"pitch":65,"at":3,"length":1},
  {"pitch":71,"at":4,"length":0.5},{"pitch":74,"at":4.5,"length":0.5},{"pitch":73,"at":5,"length":0.5},{"pitch":71,"at":5.5,"length":0.5},{"pitch":69,"at":6,"length":1},{"pitch":67,"at":7,"length":1},
  {"pitch":69,"at":16,"length":0.5},{"pitch":72,"at":16.5,"length":0.5},{"pitch":71,"at":17,"length":0.5},{"pitch":69,"at":17.5,"length":0.5},{"pitch":67,"at":18,"length":1},{"pitch":65,"at":19,"length":1}],
 "grooveTemplate":{"offsets":[0,0.1,0.05,-0.05,0,0.12,0,-0.1,0,0.1,0,-0.05,0,0.2,0,0],"accents":[1,0.2,0.5,0.2,0.9,0.2,0.5,0.3,1,0.2,0.5,0.2,0.9,0.2,0.5,0.7]}}
JSON
)
case "$(basename "${2:-}")" in *nodrums*) FAKE_MUSIC=nodrums;; esac
if [ "$FAKE_MUSIC" = short ]; then
  # too short for beats: no groove rows and no "drums" verdict, as togeda-render gives it
  printf '%s\n' "$base" | perl -0pe 's/"groove":\[.*?\]\s*,\s*"energy"/"groove":[],\n "energy"/s'
  exit 0
fi
if [ "$FAKE_MUSIC" = nodrums ]; then
  # a pad with no drums: every groove row empty, as togeda-render gives it
  printf '%s\n' "$base" | sed -E 's/"(kick|snare|hats)":"[^"]*"/"\1":"................"/g; s/"grooveTemplate":\{.*\}\}$/"grooveTemplate":null,"drums":false}/'
  exit 0
fi
if [ "$FAKE_MUSIC" = deep ]; then
  # with an ear in it too (compare --deep reads the reference's `music` as a heard file)
  ear=$(node "$(dirname "$0")/fake-render-ear.mjs" music "$2")
  printf '%s' "$base" | node -e 'const m = JSON.parse(require("fs").readFileSync(0, "utf8")); m.ear = JSON.parse(process.argv[1]).ear; console.log(JSON.stringify(m))' "$ear"
else
  printf '%s\n' "$base"
fi
