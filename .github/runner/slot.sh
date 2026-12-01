#!/usr/bin/env bash
# The ports and database a job uses, so jobs running side by side don't share them (Leo 2026-12-01: the
# Mac Studio runs 5 runner copies, install-mac.sh). Usage, as a job's first step after checkout:
#
#   - run: bash .github/runner/slot.sh ${{ runner.environment }}
#
# It writes to $GITHUB_ENV: DATABASE_URL, the smoke test's ports (API_PORT, MAIN_RELAY_PORT, RELAY_PORT,
# MEDIA_PORT, MEDIA_JOBS_PORT, PREVIEW_PORT) and BRIDGE_TEST_PORT_SHIFT for bridge/tests. On GitHub's machines
# everything stays at its usual place (Postgres from the job's service container). On the Mac Studio each
# copy has its TOGEDA_CI_SLOT (0-4, from the runner's .env): ports move up 10000 (Togeda and Leo's own local
# servers keep theirs) plus 1000 a slot (bridge tests: 100 a slot), and the job gets its own empty database
# togeda_ci_<slot> in the runner user's Postgres (postgres.sh), and its own RUSTUP_HOME (~/.rustup-<slot>):
# with one shared ~/.rustup, a job installing a toolchain or component pulled rustc away from a job compiling
# on another copy ("could not execute process rustc", 2026-12-01). Cargo's registry stays shared (it locks).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" = self-hosted ]; then
  slot="${TOGEDA_CI_SLOT:-0}"
  shift=$((10000 + slot * 1000))
  bridge_shift=$((10000 + slot * 100))
  db="togeda_ci_$slot"
  bash "$here/postgres.sh" "$db"
  url="postgres://postgres:postgres@localhost:5433/$db"
  rustup_home="$HOME/.rustup-$slot"
else
  slot=0 shift=0 bridge_shift=0 rustup_home=
  url="postgres://postgres:postgres@localhost:5432/postgres"
fi
{
  echo "DATABASE_URL=$url"
  echo "API_PORT=$((8081 + shift))"
  echo "MAIN_RELAY_PORT=$((8080 + shift))"
  echo "RELAY_PORT=$((8090 + shift))"
  echo "MEDIA_PORT=$((8787 + shift))"
  echo "MEDIA_JOBS_PORT=$((8092 + shift))"
  echo "PREVIEW_PORT=$((4173 + shift))"
  echo "BRIDGE_TEST_PORT_SHIFT=$bridge_shift"
  [ -z "$rustup_home" ] || echo "RUSTUP_HOME=$rustup_home"
} >> "${GITHUB_ENV:-/dev/stdout}"
echo "Slot $slot: ports +$shift, bridge tests +$bridge_shift, $url"
