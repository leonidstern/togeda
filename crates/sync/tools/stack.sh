#!/usr/bin/env bash
# Runs tests/stack.rs against a real api and relay built from services/.
# Needs a running Postgres 16 and DATABASE_URL pointing at an empty database
# (the api creates schema `daw` itself; MEDIA_TOKEN_SECRET defaults to a test one, for share links), e.g.
#   DATABASE_URL=postgres://postgres:pw@localhost/togeda_sync tools/stack.sh
set -euo pipefail
: "${DATABASE_URL:?set DATABASE_URL}"
here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$here/../.." && pwd)"
target="${CARGO_TARGET_DIR:-$repo/services/target}"
(cd "$repo/services" && CARGO_TARGET_DIR="$target" cargo build -p api -p relay)
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
MEDIA_TOKEN_SECRET="${MEDIA_TOKEN_SECRET:-stack-test-secret}" PORT=8081 "$target/debug/api" >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 50); do curl -sf localhost:8081/healthz >/dev/null && break; sleep 0.2; done
psql "$DATABASE_URL" -q -f "$repo/db/seeds/dev.sql"
PORT=8080 "$target/debug/relay" >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 50); do curl -sf localhost:8080/healthz >/dev/null && break; sleep 0.2; done
cd "$here"
TOGEDA_STACK_API=http://localhost:8081 TOGEDA_STACK_RELAY=ws://localhost:8080/v1 \
  cargo test --test stack -- --nocapture
