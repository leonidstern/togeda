// The relay with its Postgres a little away, as on Railway: a relay of its
// own talks to the database through a TCP proxy that delays every packet by
// half of DELAY_MS each way (10 ms round trip by default). One window writes a
// new value RATE times a second for SECS seconds (one commit each) and sends
// presence 30 times a second; another notes when each edit and each presence
// state arrives. Both are the Togeda app's sync client (crates/sync
// examples/relay_perf.rs). Reports edit and presence latency (p50, p95, max),
// the most edits waiting for the relay's ack, and how long after the last
// edit everything was stored. PERF_JSON=<file> adds the numbers to that file.
// Usage: RELAY_BIN=... DATABASE_URL=postgres://... [DELAY_MS=10] [RATE=20] [SECS=10] \
//        [RELAY_PORT=8108] [PROXY_PORT=8110] node web/scripts/perf-relay.mjs

import { execFileSync, spawn } from "node:child_process";
import net from "node:net";
import { fileURLToPath } from "node:url";

// ---- the proxy, run as a child process of this script so the browser's work can't delay it ----
if (process.argv[2] === "--proxy") {
  const [listen, upHost, upPort, oneWay] = [Number(process.argv[3]), process.argv[4], Number(process.argv[5]), Number(process.argv[6])];
  net.createServer((c) => {
    const u = net.connect(upPort, upHost);
    c.setNoDelay(true); u.setNoDelay(true);
    const pipe = (from, to) => from.on("data", (d) => setTimeout(() => { if (!to.destroyed) to.write(d); }, oneWay));
    pipe(c, u); pipe(u, c);
    const end = () => { c.destroy(); u.destroy(); };
    for (const s of [c, u]) { s.on("error", end); s.on("close", end); }
  }).listen(listen, "127.0.0.1", () => console.log("proxy up"));
} else {
  await main();
}

async function main() {
  const { metric, q, record } = await import("./perf-lib.mjs");
    const { RELAY_BIN, DATABASE_URL } = process.env;
  if (!RELAY_BIN || !DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... perf-relay.mjs");
  const DELAY = Number(process.env.DELAY_MS ?? 10), RATE = Number(process.env.RATE ?? 20), SECS = Number(process.env.SECS ?? 10);
  const PORT = process.env.RELAY_PORT ?? "8108", PROXY = process.env.PROXY_PORT ?? "8110";
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const procs = [];
  process.on("exit", () => procs.forEach((p) => p.kill()));

  const db = new URL(DATABASE_URL);
  const proxy = spawn(process.execPath, [fileURLToPath(import.meta.url), "--proxy", PROXY, db.hostname === "localhost" ? "127.0.0.1" : db.hostname, db.port || "5432", String(DELAY / 2)], { stdio: ["ignore", "pipe", "inherit"] });
  procs.push(proxy);
  await new Promise((res, rej) => { proxy.stdout.once("data", res); proxy.once("exit", () => rej(new Error(`the delay proxy didn't start (port ${PROXY} in use?)`))); });
  db.hostname = "127.0.0.1"; db.port = PROXY;
  procs.push(spawn(RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "", DATABASE_URL: db.toString() }, stdio: "ignore" }));
  for (let i = 0; ; i++) {
    try { if ((await fetch(`http://localhost:${PORT}/healthz`)).ok) break; } catch { /* not up yet */ }
    if (i > 60) throw new Error(`the relay didn't answer on :${PORT}`);
    await sleep(250);
  }

  // The two windows are the Togeda app's own sync client (crates/sync examples/relay_perf.rs).
  const run = JSON.parse(execFileSync("cargo", ["run", "-q", "-p", "togeda-sync", "--example", "relay_perf"], {
    cwd: fileURLToPath(new URL("../../", import.meta.url)), encoding: "utf8", maxBuffer: 64 << 20,
    env: { ...process.env, TOGEDA_RELAY: `ws://localhost:${PORT}/v1`, RATE: String(RATE), SECS: String(SECS) },
  }).trim().split("\n").pop());
  const sent = { out: run.out, maxUnacked: run.maxUnacked, drainMs: run.drainMs };
  if (run.left > 0) {
    console.error(`relay stalled: ${run.left} edits still not acknowledged ${Math.round(sent.drainMs / 1000)} s after the last one`);
    process.exit(1);
  }
  const got = { edits: run.edits, pres: run.pres };
  const seen = new Map();
  for (const [t, v] of got.edits) if (v !== null && !seen.has(v)) seen.set(v, t);
  const edit = sent.out.filter(([, v]) => seen.has(v)).map(([t, v]) => seen.get(v) - t);
  const pres = got.pres.map(([t, s]) => t - s);
  const st = (a) => ({ p50: q(a, 0.5), p95: q(a, 0.95), max: a.length ? Math.max(...a) : null });
  const res = { delayMs: DELAY, rate: RATE, seconds: SECS, edits: sent.out.length, editsSeen: edit.length, edit: st(edit),
    presenceSeen: pres.length, presence: st(pres), maxUnacked: sent.maxUnacked, drainMs: sent.drainMs };
  console.log(`relay, Postgres ${DELAY} ms away, ${RATE} edits/s for ${SECS} s: the other window saw ${res.editsSeen} of ${res.edits}; ` +
    `edit p50 ${res.edit.p50} ms, p95 ${res.edit.p95}, max ${res.edit.max}; presence p50 ${res.presence.p50} ms, max ${res.presence.max} (${res.presenceSeen} updates); ` +
    `waiting for the relay at most ${res.maxUnacked} edits, all stored ${res.drainMs} ms after the last`);
  record("relay", {
    "relay: edit p50": metric(res.edit.p50, "ms", "lower", 10),
    "relay: edit max": metric(res.edit.max, "ms", "lower", 25),
    "relay: presence p50": metric(res.presence.p50, "ms", "lower", 10),
    "relay: presence max": metric(res.presence.max, "ms", "lower", 25),
    "relay: edits seen by the other page": metric(res.editsSeen, "", "higher", 0),
  }, res);
  process.exit(0);
}
