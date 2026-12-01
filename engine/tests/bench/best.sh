#!/bin/bash
# best.sh <bench> args... : 7 runs, the lowest median and total per line. Fails if a run fails or no rows come out.
runs=$(for i in 1 2 3 4 5 6 7; do "$@" || exit 1; done) || exit 1
rows=$(printf '%s\n' "$runs" | awk '/median/{ if (!($1 in m) || $3 < m[$1]) m[$1]=$3; if (!($1 in t) || $(NF-3) < t[$1]) t[$1]=$(NF-3); h[$1]=$NF } END { for (k in m) printf "%-7s best median %7.1f us  best total %8.1f ms  hash %s\n", k, m[k], t[k], h[k] }' | sort -r)
[ -n "$rows" ] || exit 1
printf '%s\n' "$rows"
