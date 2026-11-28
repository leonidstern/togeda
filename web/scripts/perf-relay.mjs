// The relay with its Postgres a little away, as on Railway: a relay of its
// own talks to the database through a TCP proxy that delays every packet by
// half of DELAY_MS each way (10 ms round trip by default). Anna changes a
// track's volume RATE times a second for SECS seconds (one commit each) and
// sends presence 30 times a second; Ben's page notes when each edit and each
// presence state arrives. Reports edit and presence latency (p50, p95, max),
// the most edits waiting for the relay's ack, and how long after the last
// edit everything was stored. PERF_JSON=<file> adds the numbers to that file.
// Usage: RELAY_BIN=... DATABASE_URL=postgres://... [DELAY_MS=10] [RATE=20] [SECS=10] \
//        [RELAY_PORT=8108] [PROXY_PORT=8110] node web/scripts/perf-relay.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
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
  const { chromium } = await import("playwright");
  const { metric, q, record } = await import("./perf-lib.mjs");
  const APP = process.argv[2];
  const { RELAY_BIN, DATABASE_URL } = process.env;
  if (!APP || !RELAY_BIN || !DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... perf-relay.mjs <app url>");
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

  const browser = await chromium.launch();
  const project = randomUUID();
  const open = async (user) => {
    const page = await (await browser.newContext({ viewport: { width: 1200, height: 800 } })).newPage();
    page.on("pageerror", (e) => console.log(`${user} pageerror`, e.message));
    await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=ws://localhost:${PORT}/v1`);
    await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 60000 });
    return page;
  };
  const A = await open("anna"), B = await open("ben");
  const track = await A.evaluate(() => __arrange.model.tracks().find((t) => t.kind === "audio").id);
  await B.waitForFunction((id) => __arrange.model.tracks().some((t) => t.id === id), track, { timeout: 20000 });
  const meA = await A.evaluate(() => __arrange.sync.me);
  await B.evaluate(([track, meA]) => {
    window.__edits = []; window.__pres = [];
    __arrange.model.doc.subscribe((e) => {
      if (e.by !== "import") return;
      window.__edits.push([Date.now(), __arrange.model.tracks().find((x) => x.id === track)?.volumeDb ?? null]);
    });
    let last = null;
    __arrange.sync.presence.subscribe(() => {
      const s = __arrange.sync.presence.get(meA);
      if (s?.perfT !== undefined && s.perfT !== last) { last = s.perfT; window.__pres.push([Date.now(), s.perfT]); }
    });
  }, [track, meA]);
  await sleep(1000);

  const sent = await A.evaluate(async ([track, RATE, SECS]) => {
    const m = __arrange.model, out = [], unacked = [];
    const t0 = Date.now();
    const pres = setInterval(() => __arrange.sync.setPresence({ perfT: Date.now() }), 33);
    const un = setInterval(() => unacked.push(__arrange.status().unacked), 100);
    for (let i = 0; Date.now() - t0 < SECS * 1000; i++) {
      const v = Math.round((-40 + (i % 400) * 0.1 + 0.0001 * i) * 10000) / 10000; // a new value each time
      m.setTrack(track, { volumeDb: v });
      out.push([Date.now(), v]);
      await new Promise((r) => setTimeout(r, Math.max(0, t0 + ((i + 1) * 1000) / RATE - Date.now())));
    }
    clearInterval(pres);
    const tEnd = Date.now();
    while (__arrange.status().unacked > 0 && Date.now() - tEnd < 120000) await new Promise((r) => setTimeout(r, 20));
    clearInterval(un);
    return { out, maxUnacked: Math.max(0, ...unacked), drainMs: Date.now() - tEnd };
  }, [track, RATE, SECS]);
  // The drain gave up after 120 s: edits still unacknowledged mean the relay stalled, not a good run.
  const left = await A.evaluate(() => __arrange.status().unacked);
  if (left > 0) {
    console.error(`relay stalled: ${left} edits still not acknowledged ${Math.round(sent.drainMs / 1000)} s after the last one`);
    await browser.close();
    process.exit(1);
  }
  await sleep(2000);
  const got = await B.evaluate(() => ({ edits: window.__edits, pres: window.__pres }));
  const seen = new Map();
  for (const [t, v] of got.edits) if (v !== null && !seen.has(v)) seen.set(v, t);
  const edit = sent.out.filter(([, v]) => seen.has(v)).map(([t, v]) => seen.get(v) - t);
  const pres = got.pres.map(([t, s]) => t - s);
  const st = (a) => ({ p50: q(a, 0.5), p95: q(a, 0.95), max: a.length ? Math.max(...a) : null });
  const res = { delayMs: DELAY, rate: RATE, seconds: SECS, edits: sent.out.length, editsSeen: edit.length, edit: st(edit),
    presenceSeen: pres.length, presence: st(pres), maxUnacked: sent.maxUnacked, drainMs: sent.drainMs };
  console.log(`relay, Postgres ${DELAY} ms away, ${RATE} edits/s for ${SECS} s: Ben saw ${res.editsSeen} of ${res.edits}; ` +
    `edit p50 ${res.edit.p50} ms, p95 ${res.edit.p95}, max ${res.edit.max}; presence p50 ${res.presence.p50} ms, max ${res.presence.max} (${res.presenceSeen} updates); ` +
    `waiting for the relay at most ${res.maxUnacked} edits, all stored ${res.drainMs} ms after the last`);
  record("relay", {
    "relay: edit p50": metric(res.edit.p50, "ms", "lower", 10),
    "relay: edit max": metric(res.edit.max, "ms", "lower", 25),
    "relay: presence p50": metric(res.presence.p50, "ms", "lower", 10),
    "relay: presence max": metric(res.presence.max, "ms", "lower", 25),
    "relay: edits seen by the other page": metric(res.editsSeen, "", "higher", 0),
  }, res);
  await browser.close();
  process.exit(0);
}
