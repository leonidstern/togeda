#!/usr/bin/env bash
# The ports and database a job uses, so jobs running side by side don't share them (Leo 2026-12-01: the
# Mac Studio runs 5 runner copies, install-mac.sh). Usage, as a job's first step after checkout:
#
#   - run: bash .github/runner/slot.sh ${{ runner.environment }}
#
# It writes to $GITHUB_ENV: DATABASE_URL, the smoke test's ports (API_PORT,
# MEDIA_PORT, MEDIA_JOBS_PORT, PREVIEW_PORT) and BRIDGE_TEST_PORT_SHIFT for native/tests. On GitHub's machines
# everything stays at its usual place (Postgres from the job's service container). On the Mac Studio each
# copy has its TOGEDA_CI_SLOT (0-4, from the runner's .env): ports move up 10000 (Togeda and Leo's own local
# servers keep theirs) plus 1000 a slot; bridge tests' 479xx move down 10000 plus 100 a slot (37911-38526): up
# 10000 they sat past 49152, where macOS picks ports for outgoing connections, and one taken that way stopped a
# release run ("Port 58311 is in use", 2026-12-18). The job gets its own empty database
# togeda_ci_<slot> in the runner user's Postgres (postgres.sh), its own app data folder (DAW_BRIDGE_DATA), and its own RUSTUP_HOME (~/.rustup-<slot>):
# with one shared ~/.rustup, a job installing a toolchain or component pulled rustc away from a job compiling
# on another copy ("could not execute process rustc", 2026-12-01). Its own CARGO_HOME (~/.cargo-<slot>) too:
# rustup's proxies (cargo, rustc) went missing mid-job while another copy reinstalled them ("cargo: command
# not found"), and a git dependency fetched half by one copy failed another's build ("no matching package").
# A new slot's bin starts as a copy of ~/.cargo/bin (rustup and its proxies) and goes first on PATH.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" = self-hosted ]; then
  slot="${TOGEDA_CI_SLOT:-0}"
  shift=$((10000 + slot * 1000))
  bridge_shift=$((slot * 100 - 10000))
  db="togeda_ci_$slot"
  bash "$here/postgres.sh" "$db"
  url="postgres://postgres:postgres@localhost:5433/$db"
  rustup_home="$HOME/.rustup-$slot"
  cargo_home="$HOME/.cargo-$slot"
  if [ ! -x "$cargo_home/bin/rustup" ] && [ -x "$HOME/.cargo/bin/rustup" ]; then
    tmp="$(mktemp -d "$HOME/.cargo-$slot.new.XXXXXX")"
    mkdir -p "$tmp/bin"
    cp -p "$HOME/.cargo/bin/"* "$tmp/bin/"
    rm -rf "$cargo_home/bin"
    mkdir -p "$cargo_home"
    mv "$tmp/bin" "$cargo_home/bin"
    rmdir "$tmp"
  fi
  mkdir -p "$cargo_home/bin"
  echo "$cargo_home/bin" >> "${GITHUB_PATH:-/dev/stdout}"
  # The app's data folder (editor-prefs.json and the rest) of this job alone: the copies share one user, and a test
  # on one copy wrote the whole prefs file over another copy's view it had just kept ("the scroll and zoom come back"
  # failed on main, 2026-12-04).
  data_dir="$(mktemp -d "${RUNNER_TEMP:-/tmp}/togeda-data.XXXXXX")"
else
  slot=0 shift=0 bridge_shift=0 rustup_home= cargo_home= data_dir=
  url="postgres://postgres:postgres@localhost:5432/postgres"
fi
{
  echo "DATABASE_URL=$url"
  echo "API_PORT=$((8081 + shift))"
  echo "MEDIA_PORT=$((8787 + shift))"
  echo "MEDIA_JOBS_PORT=$((8092 + shift))"
  echo "PREVIEW_PORT=$((4173 + shift))"
  echo "BRIDGE_TEST_PORT_SHIFT=$bridge_shift"
  [ -z "$rustup_home" ] || echo "RUSTUP_HOME=$rustup_home"
  [ -z "$cargo_home" ] || echo "CARGO_HOME=$cargo_home"
  [ -z "$data_dir" ] || echo "DAW_BRIDGE_DATA=$data_dir"
} >> "${GITHUB_ENV:-/dev/stdout}"
echo "Slot $slot: ports +$shift, bridge tests +$bridge_shift, $url"
