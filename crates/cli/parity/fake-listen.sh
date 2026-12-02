#!/bin/sh
# A stand-in togeda-listen for the parity run: `<url> --list` answers a made-up track list, `<url> --out <wav> ...` "plays"
# the link (writes a file, prints the page's title as JSON, may say an early line on stderr). What the link's address
# contains picks what happens: "album" lists two tracks, "slow" waits a second first, "fail" and "closed" are errors,
# "stop" exits 4 (stopped), "empty" writes no file, "yt" has a Bandcamp/YouTube-looking title.
url="$1"; shift
if [ "$1" = "--list" ]; then
  echo "noise before the answer"
  case "$url" in
    *album*) echo "{\"tracks\":[{\"url\":\"${url}/one\",\"title\":\"Track One\"},{\"url\":\"${url}/two\",\"title\":\"Track Two\"},{\"url\":\"${url}/one\",\"title\":\"Again\"}]}";;
    *) echo '{"tracks":[]}';;
  esac
  exit 0
fi
out=""
while [ $# -gt 0 ]; do case "$1" in --out) out="$2"; shift 2;; *) shift;; esac; done
case "$url" in *slow*) sleep 1;; esac
case "$url" in
  *closed*) echo '{"error":"closed"}'; exit 0;;
  *fail*) echo '{"error":"boom: the page never played"}'; exit 1;;
  *stop*) exit 4;;
  *empty*) echo '{"title":"Nothing"}'; exit 0;;
  *noerrtext*) exit 3;;
esac
echo "togeda-listen: early" >&2
echo "some other line" >&2
printf 'RIFFfake' > "$out"
case "$url" in
  *yt2*) echo '{"title":"A Video - YouTube"}';;
  *yt*) echo '{"title":"▶︎ Song Name | Some Album | The Artist","seconds":120,"speed":1}';;
  *) echo "{\"title\":\"Title of $(basename "$url")\",\"seconds\":120,\"speed\":1}";;
esac
exit 0
