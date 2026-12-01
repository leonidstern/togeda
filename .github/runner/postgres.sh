#!/usr/bin/env bash
# Postgres for CI jobs on the Mac Studio's runner (CI_RUNNER set, Leo
# 2026-11-30, "move ci to mac studio"): GitHub's service containers need
# Docker on Linux, so the runner's user keeps its own Postgres 16 on port
# 5433 (apart from any Postgres of yours on 5432) and each job gets an empty
# database, as a fresh container would give it: togeda_ci, or the name given
# (slot.sh gives each runner copy its own, togeda_ci_<slot>). The copies share
# one server, so two jobs starting it at once is fine: the second waits for it.
set -euo pipefail
PGDATA="${TOGEDA_CI_PGDATA:-$HOME/postgres-ci}"
PORT=5433
DB="${1:-togeda_ci}"
export PGPASSWORD=postgres
if [ ! -s "$PGDATA/PG_VERSION" ]; then
  pw="$(mktemp)"; printf postgres > "$pw"
  initdb -D "$PGDATA" -U postgres --pwfile="$pw" --auth=scram-sha-256 --encoding=UTF8 >/dev/null
  rm -f "$pw"
fi
if ! pg_isready -q -h localhost -p "$PORT"; then
  # Out of the job's process group: the runner ends a job's leftover
  # processes, and Postgres should keep running for the next job.
  env -u RUNNER_TRACKING_ID pg_ctl -D "$PGDATA" -l "$PGDATA/server.log" -w \
    -o "-p $PORT -c listen_addresses=localhost -k /tmp" start >/dev/null \
    || pg_isready -q -h localhost -p "$PORT" -t 30
fi
dropdb -h localhost -p "$PORT" -U postgres --if-exists --force "$DB"
createdb -h localhost -p "$PORT" -U postgres "$DB"
echo "Postgres $(postgres --version | awk '{print $3}') on $PORT, empty $DB"
