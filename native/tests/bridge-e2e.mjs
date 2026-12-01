// End-to-end test of the bridge core against daw-bridge-headless and its
// built-in test plug-ins: origin and host checks, pairing and authentication,
// chains, and sample-exact latency alignment.
//
//   node native/tests/bridge-e2e.mjs <path to daw-bridge-headless> [formats]
//
// With formats "au" (macOS CI) it also loads Apple's AUDelay and AUPeakLimiter.
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { block, connect as wsConnect, parseOut } from "./ws.mjs";

const bin = process.argv[2];
const formats = process.argv[3] ?? "test";
const PORT = 47911 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);
const ORIGIN = "http://localhost:5173";
const CODE = "424242";
const data = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-e2e-"));
// Places: a folder "Add Folder…" picks, with a sample, a subfolder, things
// that must not show, and a secret next to it that must stay out of reach.
const samples = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "bridge-places-")), "Samples");
fs.mkdirSync(samples);
const wav = crypto.randomBytes(9 << 20);  // bigger than one chunk
fs.writeFileSync(path.join(samples, "kick.wav"), wav);
fs.mkdirSync(path.join(samples, "Loops"));
fs.writeFileSync(path.join(samples, "Loops", "bass 92.aif"), Buffer.alloc(100));
fs.writeFileSync(path.join(samples, "notes.txt"), "not audio");
fs.writeFileSync(path.join(samples, ".hidden.wav"), "hidden");
fs.writeFileSync(path.join(path.dirname(samples), "secret.wav"), "outside");
fs.symlinkSync(path.dirname(samples), path.join(samples, "up"), "junction");  // "junction": Windows without admin rights

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const connect = (o = {}) => wsConnect({ port: PORT, origin: ORIGIN, ...o });

const signal = (seed, n) => {
  const l = new Float32Array(n), r = new Float32Array(n);
  let x = seed;
  for (let i = 0; i < n; i++) { x = (x * 1103515245 + 12345) >>> 0; l[i] = ((x >>> 8) / 2 ** 24 - 0.5) * 0.5; r[i] = -l[i] * 0.5; }
  return { l, r };
};

/** Streams `n` frames from `pos` in 1024-frame blocks; returns output by stream position. */
async function stream(ws, s, epoch, pos, sig, expectFrames) {
  const got = new Map();
  const N = sig.l.length;
  for (let o = 0; o < N; o += 1024) {
    ws.send(block({ stream: s, epoch, pos: pos + o, left: sig.l.subarray(o, o + 1024), right: sig.r.subarray(o, o + 1024) }), true);
  }
  let total = 0;
  while (total < expectFrames) {
    const out = parseOut(await ws.next((b) => b.readInt32LE(4) === epoch, true));
    for (let i = 0; i < out.frames; i++) got.set(out.pos + i, [out.left[i], out.right[i]]);
    total += out.frames;
  }
  return got;
}
function checkAligned(got, pos, sig, gain, upTo, what) {
  let bad = 0, first = -1, max = 0;
  for (let k = 0; k < upTo; k++) {
    const v = got.get(pos + k);
    if (!v) { bad++; if (first < 0) first = k; continue; }
    const el = sig.l[k] * gain, er = sig.r[k] * gain;
    const d = Math.max(Math.abs(v[0] - el), Math.abs(v[1] - er));
    max = Math.max(max, d);
    if (d > 1e-6) { bad++; if (first < 0) first = k; }
  }
  ok(bad === 0, `${what}: ${upTo} frames line up with the input (first bad ${first}, max error ${max.toExponential(1)})`);
}

// ---------- Run ----------

// Scan checks: a copy of ADelay without moduleinfo.json, in another folder, (so a helper loads it)
// must list the same as the original, which is read without loading; copies
// of the test CLAP named "Hangs" and "Crashes" are skipped (Scan.h).
const scanDir = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-scan-"));
// Not the scans other Togedas on this computer shared (Scan.cpp): a CI runner keeps them between runs.
const scanEnv = { DAW_BRIDGE_SCAN_TIMEOUT_MS: "3000", DAW_BRIDGE_SCAN_SHARED: "off" };
if (formats.includes("vst3") && process.env.DAW_BRIDGE_VST3_PATH) {
  const old = path.join(scanDir, "vst3", "adelay.vst3");  // the binary inside must keep its name
  fs.cpSync(path.join(process.env.DAW_BRIDGE_VST3_PATH, "adelay.vst3"), old, { recursive: true });
  fs.rmSync(path.join(old, "Contents", "Resources", "moduleinfo.json"), { force: true });
  scanEnv.DAW_BRIDGE_VST3_PATH = [process.env.DAW_BRIDGE_VST3_PATH, path.join(scanDir, "vst3")].join(path.delimiter);
}
if (formats.includes("clap") && process.env.DAW_BRIDGE_CLAP_PATH) {
  const dir = process.env.DAW_BRIDGE_CLAP_PATH;
  const name = fs.readdirSync(dir).find((f) => f.startsWith("Test CLAP Delay"));
  for (const what of ["Hangs", "Crashes"])
    fs.cpSync(path.join(dir, name), path.join(scanDir, "clap", name.replace("Delay", what)), { recursive: true });
  scanEnv.DAW_BRIDGE_CLAP_PATH = [dir, path.join(scanDir, "clap")].join(path.delimiter);
}

const proc = spawn(bin, [], {
  // ORIGIN is a dev address, which builds with a CI run number (macOS, Windows) don't let in by themselves.
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: ORIGIN,
    DAW_BRIDGE_FORMATS: formats, DAW_BRIDGE_PICK: samples,
    // CLAP left out of the DAW's list (the window's checkboxes): a project that uses one still loads it.
    DAW_BRIDGE_HIDE: formats.includes("clap") ? "CLAP" : "", ...scanEnv },
  stdio: ["ignore", "pipe", "inherit"],
});
let out = "";
proc.stdout.on("data", (d) => { out += d; process.stdout.write(`  [bridge] ${d}`); });
const deadline = Date.now() + 15000;
while (!out.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

try {
  // Origin and host checks (security critique 2a, 5).
  ok((await connect({ origin: "https://evil.example" })).status?.includes("403"), "refuses a foreign Origin");
  ok((await connect({ host: `evil.example:${PORT}` })).status?.includes("421"), "refuses a foreign Host (DNS rebinding)");
  ok((await connect({ origin: "" })).status?.includes("403"), "refuses a missing Origin");
  ok((await connect({ origin: "https://studio.togeda.app" })).status?.includes("403"),
    "refuses the DAW's site (browsers don't use the app's plug-ins, B3)");

  // Pairing.
  const a = await connect();
  ok(!!a.send, "WebSocket handshake");
  const hello = await a.msg("hello");
  ok(hello.nonce?.length === 32, "hello with a nonce");
  a.send({ t: "plugins" });
  ok((await a.msg("error")).code === "unauthenticated", "nothing works before pairing");
  a.send({ t: "ping", at: "x" });  // used to end the process (nlohmann's value() throws on a wrong type)
  ok((await a.next((m) => m.t === "pong")).at === 0, "a field of the wrong type is read as its default, before pairing");
  a.send({ t: "pair", code: "000000", name: "test" });
  ok((await a.msg("paired")).code === "bad-code", "wrong code refused");
  a.send({ t: "pair", code: CODE, name: "Chrome on test" });
  const paired = await a.msg("paired");
  ok(paired.t === "paired" && paired.token?.length === 64, "pairs with the code");
  await a.msg("ready");
  a.close();

  // Reconnect with the token: mutual HMAC check.
  const b = await connect();
  const h2 = await b.msg("hello");
  const nonce = crypto.randomBytes(16).toString("hex");
  const hmac = (s) => crypto.createHmac("sha256", Buffer.from(paired.token, "hex")).update(s).digest("hex");
  b.send({ t: "auth", id: paired.id, nonce, mac: hmac(`client|${h2.nonce}|${nonce}`) });
  const ready = await b.msg("ready");
  ok(ready.mac === hmac(`bridge|${nonce}|${h2.nonce}`), "token auth, and the bridge proves it knows the token");

  // Plug-in files are read in helper processes after start-up; the list grows
  // as each format is done and says so until the last one is.
  b.send({ t: "plugins" });
  let plugins = await b.msg("plugins");
  while (plugins.scanning) plugins = await b.msg("plugins");
  const list = plugins.list;
  const ids = list.map((p) => p.id);
  console.log(`  ${list.length} plug-ins`);
  // Kept for the next launch (plugin-list.json), with how to make each without its scan (Host::recipe;
  // AU and Test plug-ins need none: they're made from their id).
  const known = JSON.parse(fs.readFileSync(path.join(data, "plugin-list.json"), "utf8")).plugins;
  ok(ids.every((id) => known.some((p) => p.id === id)) && known.filter((p) => p.format !== "Test" && p.format !== "AU").every((p) => p.recipe),
    "the list is kept for the next launch, each with its recipe");

  if (formats.includes("test")) {
    ok(ids.includes("Test:Bridge:Delay:1") && !ids.some((i) => i.includes("/")), "lists plug-ins by id, no paths");
    // Delay (latency 1000, gain 1x) then Gain (state: 0.25 -> 0.5x).
    const gainState = Buffer.alloc(5); gainState.writeFloatLE(0.25, 0);
    const spec = (bypass = false, bypassGain = false) => ({ t: "chain", track: "t1", project: "p1", projectName: "Test", rate: 48000,
      slots: [{ key: "a", plugin: "Test:Bridge:Delay:1", bypass }, { key: "b", plugin: "Test:Bridge:Gain:1", bypass: bypassGain, state: gainState.toString("base64"), by: "anna" }] });
    b.send(spec());
    let chain = await b.msg("chain");
    while (chain.slots?.some((s) => s.status !== "ok")) chain = await b.msg("chain");
    ok(chain.latency === 1000 && chain.slots.length === 2, `chain loads, latency ${chain.latency}`);

    const sig = signal(1, 1024 * 24);
    let got = await stream(b, chain.stream, 1, 0, sig, sig.l.length - 1000);
    checkAligned(got, 0, sig, 0.5, sig.l.length - 1000, "epoch 1");

    // Bypass keeps the latency, so alignment holds.
    b.send(spec(true));
    chain = await b.msg("chain");
    ok(chain.latency === 1000, "bypass keeps the chain latency");
    const sig2 = signal(2, 1024 * 8);
    got = await stream(b, chain.stream, 2, 10_000, sig2, sig2.l.length - 1000);
    checkAligned(got, 10_000, sig2, 0.5, sig2.l.length - 1000, "epoch 2, bypassed, at position 10000");

    // Parameters, state, change notifications.
    b.send(spec(false));
    await b.msg("chain");
    b.send({ t: "params", track: "t1", key: "b" });
    const params = await b.msg("params");
    ok(params.list?.[0]?.name === "Gain" && Math.abs(params.list[0].v - 0.25) < 1e-6, "parameter list with the saved value");
    b.send({ t: "set", track: "t1", key: "b", i: 0, v: 0.5 });
    const p = await b.msg("param");
    ok(p.v === 0.5 && p.text === "1.00x", "parameter change comes back with its text");
    await b.msg("dirty");
    b.send({ t: "state", track: "t1", key: "b" });
    const st = await b.msg("state");
    ok(Buffer.from(st.data, "base64").readFloatLE(0) === 0.5, "state blob round trip");
    ok(p.id === "gain", "parameter changes carry the parameter's id");
    ok(st.params?.some((x) => x.id === "gain" && x.name === "Gain" && x.text === "1.00x"),
      `state comes with parameter names and shown values: ${JSON.stringify(st.params)}`);
    // Preset surfing (Leo 2026-11-30): the plug-in's own presets, one loaded into the playing copy (its settings come
    // back), the settings from before put back with setState (one handler: it answers ok and the latency), and a
    // library ask that names no patch fails with a message, by its request.
    b.send({ t: "presets", track: "t1", key: "b", req: 71 });
    const pl = await b.next((m) => (m.t === "presets" && m.req === 71) || m.t === "error");
    ok(pl.list?.map((x) => x.name).join(",") === "Unity,Half", `its own presets listed: ${JSON.stringify(pl.list ?? pl)}`);
    b.send({ t: "loadPreset", track: "t1", key: "b", i: 1, req: 72 });
    const ld = await b.next((m) => (m.t === "presetLoaded" && m.req === 72) || m.t === "error");
    ok(ld.t === "presetLoaded" && ld.data && ld.data !== st.data, `a preset loads into the playing copy: ${ld.t}`);
    b.send({ t: "setState", track: "t1", key: "b", data: st.data, params: { gain: 0.5 } });
    const ss = await b.next((m) => (m.t === "stateSet" && m.key === "b") || m.t === "error");
    ok(ss.t === "stateSet" && ss.ok === true && typeof ss.latency === "number", `back to the settings before: ${JSON.stringify(ss)}`);
    b.send({ t: "state", track: "t1", key: "b" });
    ok((await b.msg("state")).data === st.data, "the settings before are back");
    b.send({ t: "library", product: "Omnisphere", req: 73 });
    const lib = await b.next((m) => (m.t === "library" && m.req === 73) || m.t === "error");
    ok(Array.isArray(lib.list), `a library lists (empty without one): ${lib.list?.length ?? lib.message}`);
    b.send({ t: "libraryPatch", track: "t1", key: "b", product: "Omnisphere", folder: "None", name: "Nothing", req: 74 });
    const lp = await b.next((m) => (m.t === "error" && m.req === 74) || (m.t === "presetLoaded" && m.req === 74));
    ok(lp.t === "error" && /isn't in Omnisphere's library/.test(lp.message ?? ""), `a patch not there fails: ${lp.message}`);
    // Values from the project, by id: live, and on top of the state blob at load.
    b.send({ t: "set", track: "t1", key: "b", id: "gain", v: 0.75 });
    const byId = await b.next((m) => (m.t === "param" && m.v === 0.75) || m.t === "error");
    ok(byId.id === "gain" && byId.v === 0.75, "a parameter set by id");
    b.send({ t: "set", track: "t1", key: "b", id: "gain", v: 0.5 });  // back to 1.0x for the epochs below
    await b.next((m) => (m.t === "param" && m.v === 0.5) || m.t === "error");
    b.send({ t: "chain", track: "t2", project: "p1", projectName: "Test", rate: 48000,
      slots: [{ key: "g", plugin: "Test:Bridge:Gain:1", state: gainState.toString("base64"), params: { gain: 0.125, nope: 1 } }] });
    const t2 = (t) => b.next((m) => (m.t === t && m.track === "t2") || m.t === "error");
    let c2 = await t2("chain");
    while (c2.slots?.some((s) => s.status !== "ok")) c2 = await t2("chain");
    b.send({ t: "params", track: "t2", key: "g" });
    const p2 = await t2("params");
    ok(Math.abs((p2.list?.[0]?.v ?? 0) - 0.125) < 1e-6, `saved values go on top of the state blob at load: ${p2.list?.[0]?.v}`);
    b.send({ t: "unchain", track: "t2" });

    // Plug-in automation (Leo 2026-11-28): a lane on Test Gain's gain, 0 at frame 0 to 0.5 at 4096 then held,
    // played from the blocks' timeline (set before every Chain::kAutoStep frames); an empty set lets go of it.
    b.send({ t: "chain", track: "t3", project: "p1", projectName: "Test", rate: 48000, slots: [{ key: "g", plugin: "Test:Bridge:Gain:1", params: { gain: 0.5 } }] });
    const t3 = (t) => b.next((m) => (m.t === t && m.track === "t3") || m.t === "error");
    let c3 = await t3("chain");
    while (c3.slots?.some((s) => s.status !== "ok")) c3 = await t3("chain");
    b.send({ t: "auto", track: "t3", key: "g", lanes: { gain: [[0, 0], [4096, 0.5]], nope: [[0, 1]] } });
    // "auto" is taken on the bridge's main thread and the audio on its I/O thread, so a busy runner could play the
    // first blocks before the lane is in (CI, twice: "gain 1.000" at frame 1). A request answered on the main thread
    // after it (messages are taken in order) says it's in; the page sends lanes long before it plays.
    b.send({ t: "params", track: "t3", key: "g" });
    await t3("params");
    const flat = { l: new Float32Array(8192).fill(0.25), r: new Float32Array(8192).fill(0.25) };
    const ga = await stream(b, c3.stream, 1, 0, flat, 8192);
    const gainAt = (k) => ga.get(k)?.[0] / 0.25;
    ok(gainAt(1) < 0.01 && Math.abs(gainAt(2048) - 0.5) < 0.04 && Math.abs(gainAt(6000) - 1) < 1e-6, `a plug-in lane plays live: gain ${[1, 2048, 6000].map((k) => gainAt(k)?.toFixed(3)).join(", ")} at frames 1, 2048, 6000`);
    b.send({ t: "unchain", track: "t3" });

    // Latency change: reported, applied from the next epoch.
    b.send({ t: "set", track: "t1", key: "a", i: 1, v: 1 });
    ok((await b.msg("latency")).samples === 2000, "latency change reported");
    const sig3 = signal(3, 1024 * 8);
    got = await stream(b, chain.stream, 3, 0, sig3, sig3.l.length - 2000);
    checkAligned(got, 0, sig3, 1.0, sig3.l.length - 2000, "epoch 3, latency 2000");

    // A latency change mid-stream lines the output up again without a new
    // epoch (Ardour comparison pick 15): shorter leaves a gap that fades out
    // and in, longer goes out again over the last frames sent, crossfaded.
    {
      const N = 1024 * 8;
      const sine = (p) => 0.2 * Math.sin(p / 300);
      const part = (from) => {
        const l = new Float32Array(N), r = new Float32Array(N);
        for (let i = 0; i < N; i++) { l[i] = sine(from + i); r[i] = -l[i]; }
        return { l, r };
      };
      const all = new Map();
      const more = async (pos, expect) => { for (const [p, v] of await stream(b, chain.stream, 3, pos, part(pos), expect)) all.set(p, v); };
      await more(N, N);                                         // out to 14384 at latency 2000
      b.send({ t: "set", track: "t1", key: "a", i: 1, v: 0 });
      const shorter = await b.msg("latency");
      ok(shorter.samples === 1000 && shorter.realign === true, "latency change reported, realigned by the bridge");
      await more(2 * N, 256 + 1000 + N);                        // fade out, silence at 14384..15384, then out to 23576
      b.send({ t: "set", track: "t1", key: "a", i: 1, v: 1 });
      ok((await b.msg("latency")).samples === 2000, "latency back to 2000");
      await more(3 * N, 256 + N - 1000);                        // 23320..23576 again, then out to 30768
      const end = 4 * N - 2000, gapFrom = 2 * N - 2000, gapTo = gapFrom + 1000;
      let missing = 0, wrong = 0, notSilent = 0, step = 0, prev = all.get(N)?.[0] ?? 0;
      for (let p = N; p < end; p++) {
        const v = all.get(p);
        if (!v) { missing++; continue; }
        if (p >= gapFrom && p < gapTo) { if (v[0] !== 0 || v[1] !== 0) notSilent++; }
        else if ((p < gapFrom - 256 || p >= gapTo + 256) && Math.abs(v[0] - sine(p)) > 1e-6) wrong++;
        step = Math.max(step, Math.abs(v[0] - prev));
        prev = v[0];
      }
      ok(missing === 0 && wrong === 0 && notSilent === 0 && step < 0.01,
        `a latency change mid-stream realigns: no frame missing (${missing}), aligned before and after (${wrong} off), silent gap (${notSilent}), largest step ${step.toFixed(4)}`);
    }

    // Round trip of one block on loopback.
    const t0 = performance.now();
    const one = signal(4, 1024);
    b.send(block({ stream: chain.stream, epoch: 4, pos: 0, left: one.l, right: one.r }), true);
    b.send(block({ stream: chain.stream, epoch: 4, pos: 1024, left: one.l, right: one.r }), true);
    b.send(block({ stream: chain.stream, epoch: 4, pos: 2048, left: one.l, right: one.r }), true);
    await b.next((x) => x.readInt32LE(4) === 4, true);
    console.log(`  first output of a new epoch after ${(performance.now() - t0).toFixed(1)} ms`);

    // Turning a plug-in off mid-stream crossfades instead of jumping (a click).
    b.send({ t: "set", track: "t1", key: "b", i: 0, v: 0.25 });  // 0.5x
    // Wait for this change (not the latency one's event still queued): audio blocks can overtake text messages.
    await b.next((m) => (m.t === "param" && m.key === "b" && m.v === 0.25) || m.t === "error");
    const dc = { l: new Float32Array(1024 * 8).fill(0.2), r: new Float32Array(1024 * 8).fill(0.2) };
    const before = await stream(b, chain.stream, 5, 0, dc, dc.l.length - 2000);
    b.send(spec(false, true));
    await b.msg("chain");
    const after = await stream(b, chain.stream, 5, dc.l.length, dc, dc.l.length);
    const seq = [...before, ...after].sort((x, y) => x[0] - y[0]).map(([, v]) => v[0]);
    let jump = 0;
    for (let i = 1; i < seq.length; i++) jump = Math.max(jump, Math.abs(seq[i] - seq[i - 1]));
    ok(Math.abs(seq[0] - 0.1) < 1e-6 && Math.abs(seq.at(-1) - 0.2) < 1e-6 && jump < 0.001,
      `bypass crossfades (from ${seq[0].toFixed(3)} to ${seq.at(-1).toFixed(3)}, largest step ${jump.toFixed(4)})`);

    // Meters: levels before and after each device on screen, at the stream
    // position the page plays them, with the gain reduction a plug-in reports
    // (Test Gain meters its cut).
    b.send(spec(false));
    await b.msg("chain");
    b.send({ t: "set", track: "t1", key: "b", i: 0, v: 0.25 });  // 0.5x: -6 dB
    await b.next((m) => (m.t === "param" && m.key === "b" && m.v === 0.25) || m.t === "error");
    b.send({ t: "meter", track: "t1", key: "a", on: true });
    b.send({ t: "meter", track: "t1", key: "b", on: true });
    // Audio can overtake text: the pong says the meters are on before the first block.
    b.send({ t: "ping", at: 2 });
    await b.next((m) => m.t === "pong" && m.at === 2);
    await stream(b, chain.stream, 6, 0, dc, dc.l.length - 2000);
    const win = { a: [], b: [] };
    while (win.b.filter((w) => w[0] === 6).length < 8) {
      const m = await b.next((x) => (x.t === "levels" && x.track === "t1") || x.t === "error", false, 3000);
      for (const sl of m.slots ?? []) win[sl.key]?.push(...sl.w);
    }
    const last = win.b.filter((w) => w[0] === 6).at(-1);
    ok(last && Math.abs(last[3] + 14) < 0.2 && Math.abs(last[4] + 20) < 0.2 && Math.abs(last[5] + 6) < 0.2,
      `levels in -14 dB, out -20 dB, reported gain reduction -6 dB: ${JSON.stringify(last)}`);
    ok(win.b.filter((w) => w[0] === 6).every((w, i, all) => w[1] === all[0][1] + i * 1024) && win.b.find((w) => w[0] === 6)?.[1] === -2000,
      `levels at the stream position heard (after the 2000-frame delay): ${win.b.filter((w) => w[0] === 6).map((w) => w[1]).slice(0, 3)}`);
    const a6 = win.a.filter((w) => w[0] === 6).at(-1);
    ok(a6 && a6[5] === null && Math.abs(a6[3] - a6[4]) < 0.1, `a plug-in without a meter: in = out, no gain reduction: ${JSON.stringify(a6)}`);

    // The spectrum before and after, for EQ pictures: a 1 kHz sine at half
    // scale (-6 dB) through Test Gain at 0.5x (-6 dB more).
    b.send({ t: "meter", track: "t1", key: "b", on: true, spectrum: true });
    b.send({ t: "ping", at: 3 });
    await b.next((m) => m.t === "pong" && m.at === 3);
    const sine = { l: new Float32Array(1024 * 8), r: new Float32Array(1024 * 8) };
    for (let i = 0; i < sine.l.length; i++) sine.l[i] = sine.r[i] = 0.5 * Math.sin(2 * Math.PI * 1000 * i / 48000);
    await stream(b, chain.stream, 8, 0, sine, sine.l.length - 2000);
    let bands = null;
    while (!bands) {
      const m = await b.next((x) => (x.t === "levels" && x.track === "t1") || x.t === "error", false, 3000);
      const sl = m.slots?.find((x) => x.key === "b");
      const i = sl?.w.findLastIndex((w) => w[0] === 8 && w[1] >= 4096);
      if (i >= 0 && sl.s?.[i]) bands = sl.s[i];
    }
    const at = (f) => Math.round(Math.log(f / 20) / Math.log(1000) * 48);
    const k = at(1000);
    ok(bands[0].length === 48 && Math.abs(bands[0][k] + 6) <= 2 && Math.abs(bands[1][k] + 12) <= 2 && bands[0][at(100)] < -50 && bands[0][at(10000)] < -50,
      `spectrum: 1 kHz in ${bands[0][k]} dB, out ${bands[1][k]} dB; 100 Hz ${bands[0][at(100)]}, 10 kHz ${bands[0][at(10000)]}`);

    // The output's correlation, for width pictures: R is L upside down, so -1.
    b.send({ t: "meter", track: "t1", key: "b", on: true, stereo: true });
    b.send({ t: "ping", at: 4 });
    await b.next((m) => m.t === "pong" && m.at === 4);
    const flip = { l: sine.l, r: sine.l.map((v) => -v) };
    await stream(b, chain.stream, 9, 0, flip, flip.l.length - 2000);
    let corr;
    while (corr === undefined) {
      const m = await b.next((x) => (x.t === "levels" && x.track === "t1") || x.t === "error", false, 3000);
      const sl = m.slots?.find((x) => x.key === "b");
      const i = sl?.w.findLastIndex((w) => w[0] === 9 && w[1] >= 4096);
      if (i >= 0 && sl.c) corr = sl.c[i];
    }
    ok(corr !== null && corr < -0.99, `correlation of L against R upside down: ${corr}`);

    b.send({ t: "meter", track: "t1", key: "a", on: false });
    b.send({ t: "meter", track: "t1", key: "b", on: false });
    b.send({ t: "ping", at: 1 });
    await b.next((m) => m.t === "pong" && m.at === 1);
    await stream(b, chain.stream, 7, 0, dc, dc.l.length - 2000);
    const quiet = await b.next((x) => x.t === "levels" && x.slots.some((sl) => sl.w.some((w) => w[0] === 7)), false, 600).catch(() => null);
    ok(!quiet, "no levels once the page turns the meters off");

    // Silent plug-ins sleep (Pro Tools' Dynamic Plug-in Processing): after a
    // second of silence in and out they skip processing and say so in the
    // stats; the first sound wakes them with the alignment intact.
    const nS = 1024 * 72;  // 1.5 s
    const silence = { l: new Float32Array(nS), r: new Float32Array(nS) };
    // Stats that arrive after the older ones are drained reflect every block already back.
    // They come about once a second, later on a busy runner (macOS CI waited 2 s
    // and more): up to 10 s for stats that show it.
    const isT1 = (x) => x.t === "stats" && x.tracks.some((t) => t.track === "t1" && t.slots?.length);
    const t1Stats = async (pred) => {
      while (await b.next(isT1, false, 5).then(() => true, () => false));
      const end = Date.now() + 10000;
      while (Date.now() < end) {
        const m = await b.next(isT1, false, end - Date.now()).catch(() => null);
        if (!m) return false;
        if (pred(m.tracks.find((t) => t.track === "t1").slots)) return true;
      }
      return false;
    };
    await stream(b, chain.stream, 10, 0, silence, nS - 2000);
    ok(await t1Stats((sl) => sl.every((s) => s.asleep)), "silent plug-ins sleep after a second of silence");
    const wake = signal(10, 1024 * 8);
    got = await stream(b, chain.stream, 10, nS, wake, wake.l.length);
    checkAligned(got, nS, wake, 0.5, wake.l.length - 2000, "sound wakes them, still aligned");
    ok(await t1Stats((sl) => sl.every((s) => !s.asleep)), "awake again in the stats");
    b.send({ t: "sleep", on: false });
    await stream(b, chain.stream, 11, 0, silence, nS - 2000);
    ok(await t1Stats((sl) => sl.every((s) => !s.asleep)), "with sleep off they keep processing silence");
    b.send({ t: "sleep", on: true });
  }

  if (formats.includes("au")) {
    const want = ["AU:aufx:dely:appl", "AU:aufx:lmtr:appl"];
    ok(want.every((w) => ids.includes(w)), "lists Apple's AUDelay and AUPeakLimiter");
    // Only this track's chain events: the test track may still report (latency change above).
    const auChain = async (track, slots) => {
      b.send({ t: "chain", track, project: "p1", projectName: "Test", rate: 48000, slots });
      const next = () => b.next((m) => (m.t === "chain" && m.track === track) || m.t === "error", false, 30000);
      let chain = await next();
      while (chain.slots?.some((s) => s.status === "loading")) chain = await next();
      return chain;
    };
    // AUPeakLimiter alone, on quiet noise it leaves alone: checks the latency alignment.
    let chain = await auChain("lim", [{ key: "l", plugin: want[1] }]);
    ok(chain.slots?.every((s) => s.status === "ok"), `AUPeakLimiter loads out of process (latency ${chain.latency})`);
    const quiet = signal(9, 1024 * 16);
    for (let i = 0; i < quiet.l.length; i++) { quiet.l[i] *= 0.1; quiet.r[i] *= 0.1; }
    let got = await stream(b, chain.stream, 1, 0, quiet, quiet.l.length - chain.latency);
    let err = 0;
    for (const [k, v] of got) err = Math.max(err, Math.abs(v[0] - quiet.l[k]));
    ok(err < 0.005, `AUPeakLimiter output lines up with its input (max error ${err.toFixed(4)})`);

    // AUDelay alone: one second of noise, then silence. Its default is a 1 s echo at 50% mix,
    // so the output must differ from the input and the silence must carry the echo.
    chain = await auChain("au", [{ key: "d", plugin: want[0] }]);
    ok(chain.slots?.every((s) => s.status === "ok"), `AUDelay loads out of process (latency ${chain.latency})`);
    b.send({ t: "params", track: "au", key: "d" });
    const p0 = await b.msg("params");
    console.log(`  AUDelay defaults: ${p0.list?.map((x) => `${x.name} ${x.text}`).join(", ")}`);
    const sig = signal(5, 1024 * 72);
    sig.l.fill(0, 48000); sig.r.fill(0, 48000);
    got = await stream(b, chain.stream, 1, 0, sig, sig.l.length - chain.latency);
    let diff = 0, echo = 0;
    for (const [k, v] of got) {
      if (k < 48000) diff = Math.max(diff, Math.abs(v[0] - sig.l[k]));
      else if (k >= 49000) echo = Math.max(echo, Math.abs(v[0]));
    }
    ok(got.size >= sig.l.length - chain.latency, `AU chain returns audio (${got.size} frames)`);
    ok(diff > 0.01, `AUDelay changes the audio (largest change ${diff.toFixed(3)})`);
    ok(echo > 0.01, `AUDelay echoes after 1 s (peak ${echo.toFixed(3)})`);
    b.send({ t: "params", track: "au", key: "d" });
    const params = await b.msg("params");
    ok(params.list?.length > 0, `AUDelay parameters: ${params.list?.slice(0, 4).map((x) => x.name).join(", ") ?? JSON.stringify(params)}`);
    b.send({ t: "state", track: "au", key: "d" });
    const st = await b.msg("state");
    ok(st.data?.length > 10, `AU state blob ${st.data ? `${st.data.length} chars` : JSON.stringify(st)}`);
  }

  if (formats.includes("vst3")) {
    // The VST3 SDK's sample "ADelay": output = input exactly `Delay` seconds later (default 1 s).
    const adelay = list.find((p) => p.format === "VST3" && p.name === "ADelay");
    ok(adelay && /^VST3:[0-9A-F]{32}$/.test(adelay.id), `lists the VST3 ADelay by class id (${adelay?.id})`);
    const bundles = Object.entries(JSON.parse(fs.readFileSync(path.join(data, "vst3-cache.json"), "utf8")).bundles ?? {});
    const quick = bundles.find(([p]) => path.basename(p) === "adelay.vst3" && !p.includes(path.basename(scanDir)))?.[1];
    const loaded = bundles.find(([p]) => p.includes(path.basename(scanDir)))?.[1];
    ok(quick?.from === "moduleinfo" && loaded && !loaded.from,
      `a bundle with moduleinfo.json is read without loading it, one without in a helper (${quick?.from}, ${loaded?.from ?? "helper"})`);
    const strip = (c) => JSON.stringify({ ...c, version: undefined });
    ok(quick && loaded && JSON.stringify(quick.classes.map(strip)) === JSON.stringify(loaded.classes.map(strip)),
      `both list the same id and details (${quick?.classes?.[0]?.uid} / ${loaded?.classes?.[0]?.uid})`);
    b.send({ t: "chain", track: "v3", project: "p1", projectName: "Test", rate: 48000, slots: [{ key: "v", plugin: adelay?.id }] });
    const next = () => b.next((m) => (m.t === "chain" && m.track === "v3") || m.t === "error", false, 30000);
    let chain = await next();
    while (chain.slots?.some((s) => s.status === "loading")) chain = await next();
    ok(chain.slots?.[0]?.status === "ok", `VST3 loads (${chain.slots?.[0]?.status} ${chain.slots?.[0]?.error ?? ""})`);
    const sig = signal(11, 1024 * 72);
    const got = await stream(b, chain.stream, 1, 0, sig, sig.l.length - chain.latency);
    let bad = 0;
    for (const [k, v] of got) {
      const want = k >= 48000 ? sig.l[k - 48000] : 0;
      if (Math.abs(v[0] - want) > 1e-6) bad++;
    }
    ok(got.size === sig.l.length && bad === 0, `VST3 processes: the output is the input 1 s later (${bad} frames off)`);
    b.send({ t: "params", track: "v3", key: "v" });
    const params = await b.msg("params");
    const delay = params.list?.find((x) => x.name === "Delay");
    ok(delay && !params.list.some((x) => x.name === "Bypass"), `VST3 parameters, without its own bypass: ${params.list?.map((x) => `${x.name} ${x.text}`).join(", ")}`);
    b.send({ t: "set", track: "v3", key: "v", i: delay?.i ?? 0, v: 0.25 });
    const p = await b.next((m) => (m.t === "param" && m.track === "v3") || m.t === "error");
    ok(Math.abs(p.v - 0.25) < 1e-6, `VST3 parameter change comes back (${p.text})`);
    const sig2 = signal(12, 1024 * 24);
    const got2 = await stream(b, chain.stream, 2, 0, sig2, sig2.l.length);
    let bad2 = 0;
    for (const [k, v] of got2) if (Math.abs(v[0] - (k >= 12000 ? sig2.l[k - 12000] : 0)) > 1e-6) bad2++;
    ok(bad2 === 0, `and the plug-in processes with it: 0.25 s delay (${bad2} frames off)`);
    b.send({ t: "state", track: "v3", key: "v" });
    const st = await b.msg("state");
    const blob = Buffer.from(st.data ?? "", "base64");
    ok(blob.subarray(0, 4).toString() === "DBV3" && blob.length > 12, `VST3 state blob (${blob.length} bytes)`);
  }

  if (formats.includes("clap")) {
    // The bridge's own "Test CLAP Delay": output = input exactly `Delay` seconds later (default 1 s).
    const id = "CLAP:com.dawbridge.test-delay";
    ok(!list.some((p) => p.format === "CLAP"), "a hidden format is left out of the DAW's list");
    ok(plugins.hidden?.includes(id), "but still named as installed, so a project's slot isn't called missing");
    b.send({ t: "chain", track: "c3", project: "p1", projectName: "Test", rate: 48000, slots: [{ key: "c", plugin: id }] });
    const next = () => b.next((m) => (m.t === "chain" && m.track === "c3") || m.t === "error", false, 30000);
    let chain = await next();
    while (chain.slots?.some((s) => s.status === "loading")) chain = await next();
    ok(chain.slots?.[0]?.status === "ok", `but a project that uses it still loads it: CLAP (${chain.slots?.[0]?.status} ${chain.slots?.[0]?.error ?? ""})`);
    const sig = signal(21, 1024 * 72);
    const got = await stream(b, chain.stream, 1, 0, sig, sig.l.length - chain.latency);
    let bad = 0;
    for (const [k, v] of got) if (Math.abs(v[0] - (k >= 48000 ? sig.l[k - 48000] : 0)) > 1e-6) bad++;
    ok(got.size === sig.l.length && bad === 0, `CLAP processes: the output is the input 1 s later (${bad} frames off)`);
    b.send({ t: "params", track: "c3", key: "c" });
    const params = await b.next((m) => (m.t === "params" && m.track === "c3") || m.t === "error");
    const delay = params.list?.find((x) => x.name === "Delay");
    ok(delay?.text === "1.000 s" && !params.list.some((x) => x.name === "Bypass"),
      `CLAP parameters, without its own bypass: ${params.list?.map((x) => `${x.name} ${x.text}`).join(", ")}`);
    ok(typeof delay?.def === "number" && delay.def >= 0 && delay.def <= 1, `parameters come with their default (${delay?.def})`);
    // The plug-in's type (its CLAP features) is kept from the scan for the DAW's list.
    const scanned = JSON.parse(fs.readFileSync(path.join(data, "clap-cache.json"), "utf8"));
    const desc = Object.values(scanned.files ?? {}).flatMap((f) => f.plugins ?? []).find((p) => `CLAP:${p.id}` === id);
    ok(desc?.features?.split("|").includes("delay"), `a plug-in's own type comes from its scan (${desc?.features})`);
    ok(scanned.hung?.some((f) => f.includes("CLAP Hangs")) && !scanned.files?.[scanned.hung?.[0]],
      `a plug-in that doesn't finish loading is skipped (${JSON.stringify(scanned.hung)})`);
    ok(scanned.blocked?.some((f) => f.includes("CLAP Crashes")), `a plug-in that crashes its scan is skipped (${JSON.stringify(scanned.blocked)})`);
    b.send({ t: "set", track: "c3", key: "c", id: delay?.id ?? "", v: 0.25 });
    const p = await b.next((m) => (m.t === "param" && m.track === "c3") || m.t === "error");
    ok(Math.abs(p.v - 0.25) < 1e-6 && p.text === "0.250 s", `CLAP parameter change comes back (${p.text})`);
    const sig2 = signal(22, 1024 * 24);
    const got2 = await stream(b, chain.stream, 2, 0, sig2, sig2.l.length);
    let bad2 = 0;
    for (const [k, v] of got2) if (Math.abs(v[0] - (k >= 12000 ? sig2.l[k - 12000] : 0)) > 1e-6) bad2++;
    ok(bad2 === 0, `and the plug-in processes with it: 0.25 s delay (${bad2} frames off)`);
    b.send({ t: "state", track: "c3", key: "c" });
    const st = await b.next((m) => (m.t === "state" && m.track === "c3") || m.t === "error");
    const blob = Buffer.from(st.data ?? "", "base64");
    ok(blob.length === 8 && blob.readDoubleLE(0) === 0.25, `CLAP state blob (${blob.length} bytes)`);
    // Saved settings load into a new instance.
    b.send({ t: "chain", track: "c4", project: "p1", projectName: "Test", rate: 48000, slots: [{ key: "c", plugin: id, state: st.data }] });
    let c4 = await b.next((m) => (m.t === "chain" && m.track === "c4") || m.t === "error", false, 30000);
    while (c4.slots?.some((s) => s.status === "loading"))
      c4 = await b.next((m) => (m.t === "chain" && m.track === "c4") || m.t === "error", false, 30000);
    b.send({ t: "params", track: "c4", key: "c" });
    const p4 = await b.next((m) => (m.t === "params" && m.track === "c4") || m.t === "error");
    ok(p4.list?.[0]?.text === "0.250 s", `CLAP state loads into a new instance (${p4.list?.[0]?.text})`);

    // A CLAP instrument (Leo 2026-11-28): "Test CLAP Synth" plays a square wave at 0.25 from a note on, sent with
    // the block it falls in (Protocol.h MidiEvent after the audio), until its note off.
    b.send({ t: "chain", track: "c5", project: "p1", projectName: "Test", rate: 48000, slots: [{ key: "s", plugin: "CLAP:com.dawbridge.test-synth" }] });
    let c5 = await b.next((m) => (m.t === "chain" && m.track === "c5") || m.t === "error", false, 30000);
    while (c5.slots?.some((x) => x.status === "loading")) c5 = await b.next((m) => (m.t === "chain" && m.track === "c5") || m.t === "error", false, 30000);
    ok(c5.slots?.[0]?.status === "ok", `a CLAP instrument loads (${c5.slots?.[0]?.status} ${c5.slots?.[0]?.error ?? ""})`);
    const quiet = new Float32Array(1024), evs = (list) => { const e = Buffer.alloc(8 * list.length); list.forEach(([f, st, k, v], i) => { e.writeInt32LE(f, i * 8); e[i * 8 + 4] = st; e[i * 8 + 5] = k; e[i * 8 + 6] = v; }); return e; };
    const notes = { 1: [[100, 0x90, 69, 100]], 3: [[0, 0x80, 69, 0]] };  // on at frame 1124, off at 3072
    for (let k = 0; k < 6; k++) {
      let blk = block({ stream: c5.stream, epoch: 5, pos: k * 1024, left: quiet, right: quiet });
      if (notes[k]) { blk.writeInt32LE(notes[k].length, 28); blk = Buffer.concat([blk, evs(notes[k])]); }
      b.send(blk, true);
    }
    const heard = new Map();
    for (let total = 0; total < 6 * 1024;) {
      const out = parseOut(await b.next((m) => m.readInt32LE(4) === 5, true));
      for (let i = 0; i < out.frames; i++) heard.set(out.pos + i, out.left[i]);
      total += out.frames;
    }
    const at = (a, z) => { let m = 0; for (let k = a; k < z; k++) m = Math.max(m, Math.abs(heard.get(k) ?? 0)); return m; };
    ok(at(0, 1124) === 0 && Math.abs(at(1124, 3072) - 0.25) < 1e-6 && at(3072, 6144) === 0,
      `and plays its notes on their frames: silent, the square from frame 1124 to 3072, silent (${at(0, 1124)}, ${at(1124, 3072)}, ${at(3072, 6144)})`);
  }

  // Places: a folder picked in the bridge; only its folders and audio files.
  b.send({ t: "addPlace" });
  const places = await b.next((m) => (m.t === "places" && m.added) || m.t === "error");
  const place = places.added;
  ok(places.list?.length === 1 && places.list[0].id === place && places.canAdd === true && !JSON.stringify(places).includes(samples),
    "Add Folder adds the picked folder, by name only");
  b.send({ t: "list", req: 1, place, path: "" });
  const listing = await b.next((m) => m.req === 1);
  const names = (listing.entries ?? []).map((e) => e.name).join(",");
  ok(names === "Loops,kick.wav" && listing.entries[1].size === wav.length, `lists subfolders and audio files only, no links out (${names})`);
  b.send({ t: "list", req: 2, place, path: "Loops" });
  ok((await b.next((m) => m.req === 2)).entries?.[0]?.name === "bass 92.aif", "lists a subfolder");
  const chunks = [];
  for (let offset = 0; offset < wav.length;) {
    b.send({ t: "read", req: 3, place, path: "kick.wav", offset });
    const f = await b.next((m) => m.req === 3 && m.offset === offset);
    if (f.t !== "file") break;
    chunks.push(Buffer.from(f.data, "base64"));
    offset += chunks.at(-1).length;
  }
  ok(Buffer.concat(chunks).equals(wav) && chunks.length === 3, `reads a file in chunks (${chunks.length})`);
  const refused = [];
  let req = 10;
  for (const p of ["../secret.wav", "up/secret.wav", "/etc/passwd", ".hidden.wav", "notes.txt", "Loops/../../secret.wav"]) {
    b.send({ t: "read", req: ++req, place, path: p, offset: 0 });
    if ((await b.next((m) => m.req === req)).t === "error") refused.push(p);
  }
  ok(refused.length === 6, `nothing outside the folder or not audio is read (refused ${refused.length} of 6)`);
  b.send({ t: "read", req: 20, place: "nope", path: "kick.wav" });
  ok((await b.next((m) => m.req === 20)).code === "no-place", "an unknown place is refused");
  b.send({ t: "removePlace", place });
  ok((await b.next((m) => m.t === "places" && !m.list.length)).list.length === 0, "Remove from Places forgets it");

  // Wrong types in a paired session's chain: defaults, not a crash.
  b.send({ t: "chain", track: "typed", rate: "fast", slots: [{ key: "k", plugin: 5, bypass: "yes" }] });
  ok((await b.next((m) => m.t === "chain" && m.track === "typed")).slots?.length === 1,
    "a chain with fields of the wrong type gets an answer");
  b.send({ t: "unchain", track: "typed" });

  // A stranger with a made-up pairing.
  const c = await connect();
  const h3 = await c.msg("hello");
  c.send({ t: "auth", id: "deadbeef", nonce: "0".repeat(32), mac: "x" });
  ok((await c.msg("error")).code === "unpaired", "unknown pairing refused");
  void h3;

  // Guessing the code: after 3 wrong codes pairing stops, even for the right code, until New Code.
  const d = await connect();
  await d.msg("hello");
  const tries = [];
  for (const code of ["000001", "000002", "000003", CODE]) {
    d.send({ t: "pair", code, name: "guess" });
    tries.push((await d.next((m) => m.t === "error" && m.for === "pair")).code);
  }
  ok(tries.join() === "bad-code,bad-code,pairing-paused,pairing-paused",
    `pairing pauses after 3 wrong codes (${tries.join(", ")})`);
  b.close();
  c.close();
  d.close();
} catch (e) {
  console.error(e);
  failures++;
} finally {
  proc.kill("SIGTERM");
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
