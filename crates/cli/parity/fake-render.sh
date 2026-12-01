#!/bin/sh
# A stand-in togeda-render for the parity run: `music` answers a recorded groove and bassline (the file is only
# looked at for its name); anything else fails like a missing tool.
case "$1" in
  *.esn1) exec node "$(dirname "$0")/fake-render-bounce.mjs" "$@" ;;
esac
[ "$1" = music ] || { echo '{"error":"not here"}'; exit 2; }
cat <<'JSON'
{"bpm":120,"swingPercent":14,"groove":[
 {"bar":1,"kick":"x...x...x...x...","snare":"....x.......x...","hats":"x.x.x.x.x.x.x.x."},
 {"bar":2,"kick":"x.......x.x.....","snare":"....x.......x...","hats":"xxxxxxxxxxxxxxxx"},
 {"bar":3,"kick":"x...x...x...x...","snare":"................","hats":"..x...x...x...x."}],
 "bass":[{"pitch":36,"at":0,"length":2},{"pitch":43,"at":2,"length":1},{"pitch":38,"at":4,"length":4},{"pitch":40,"at":9,"length":2}],
 "grooveTemplate":{"offsets":[0,0.1,0.05,-0.05,0,0.12,0,-0.1,0,0.1,0,-0.05,0,0.2,0,0],"accents":[1,0.2,0.5,0.2,0.9,0.2,0.5,0.3,1,0.2,0.5,0.2,0.9,0.2,0.5,0.7]}}
JSON
