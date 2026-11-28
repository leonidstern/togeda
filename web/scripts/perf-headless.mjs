// How fast the agents' headless command line is (Leo 2026-11-28, "do 7 too"):
// local-tests' performance stage (perf-stage.sh) records it in perf.json so
// perf-compare flags a slowdown night to night. On a project made here (12
// tracks of 60 s, 24-bit stereo; one plug-in when the headless plug-in host
// is built): a command, 20 edits as a batch and one by one, an edit over
// serve, a bounce (dry and with plug-ins printed), stems, analyze, compare,
// and music on a 60 s file. Medians of 3.
//
//   PERF_JSON=<file> node web/scripts/perf-headless.mjs
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { metric, record } from "./perf-lib.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-perf-"));
const togeda = (...a) => execFileSync(process.execPath, [CLI, ...a], { encoding: "utf8", env: { ...process.env, TOGEDA_AGENT: "perf" } });
const time = (f) => { const t = performance.now(); f(); return performance.now() - t; };
const median = (f, n = 3) => { const v = Array.from({ length: n }, () => time(f)).sort((a, b) => a - b); return v[Math.floor(n / 2)]; };

// A 48 kHz 24-bit stereo WAV: a chord with a beat on it, `seconds` long.
function wav(path, seconds, root) {
  const frames = Math.round(48000 * seconds), b = Buffer.alloc(44 + frames * 6);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
  for (let i = 0; i < frames; i++) {
    const k = i % 24000, v = (Math.sin((2 * Math.PI * root * i) / 48000) + Math.sin((2 * Math.PI * root * 1.25 * i) / 48000)) * 0.1 + Math.sin((2 * Math.PI * 60 * k) / 48000) * Math.exp(-k / 4000) * 0.3;
    const q = Math.round(Math.max(-1, Math.min(1, v)) * 8388607);
    b.writeIntLE(q, 44 + i * 6, 3); b.writeIntLE(q, 44 + i * 6 + 3, 3);
  }
  writeFileSync(path, b);
}

try {
  const P = join(tmp, "Perf");
  const files = Array.from({ length: 12 }, (_, i) => { const f = join(tmp, `t${i + 1}.wav`); wav(f, 60, 110 * 2 ** (i / 12)); return f; });
  togeda("new", P);
  const importMs = time(() => togeda("import", P, ...files));
  const commandMs = median(() => togeda("info", P));
  writeFileSync(join(tmp, "b.txt"), Array.from({ length: 20 }, (_, i) => `mix t${(i % 12) + 1} --volume -${(i % 6) + 1}`).join("\n"));
  const batchMs = median(() => togeda("batch", P, join(tmp, "b.txt")));
  const oneByOneMs = time(() => { for (let i = 0; i < 20; i++) togeda("mix", P, `t${(i % 12) + 1}`, "--volume", `-${(i % 5) + 2}`); });
  // serve: one edit over HTTP.
  const port = 47960 + Math.floor(Math.random() * 30);
  const srv = spawn(process.execPath, [CLI, "serve", "--port", String(port)], { stdio: "ignore" });
  let up = false;
  for (let i = 0; i < 50 && !up; i++) { await new Promise((r) => setTimeout(r, 100)); up = await fetch(`http://127.0.0.1:${port}`, { method: "POST", body: '["help"]' }).then((x) => x.ok, () => false); }
  const post = (args) => fetch(`http://127.0.0.1:${port}`, { method: "POST", body: JSON.stringify(args) }).then((x) => x.text());
  await post(["info", P]);
  const ts = [];
  for (let i = 0; i < 9; i++) { const t = performance.now(); await post(["mix", P, "t1", "--volume", String(-i - 1)]); ts.push(performance.now() - t); }
  srv.kill();
  const serveEditMs = ts.sort((a, b) => a - b)[4];
  const bounceMs = median(() => togeda("bounce", P, "--dry"));
  const stemsMs = median(() => togeda("bounce", P, "--dry", "--stems"));
  const analyzeMs = median(() => togeda("analyze", P));
  const compareMs = median(() => togeda("compare", P, files[0]));
  const musicMs = median(() => togeda("music", files[0]));
  const host = ["build-bridge", "build"].map((d) => join(HERE, "..", "..", d, "daw-bridge-headless")).find((p) => existsSync(p));
  let printedMs = null;
  if (host) {
    togeda("fx", P, "t1", "add", "Test:Bridge:Gain:1");
    printedMs = median(() => togeda("bounce", P));
  }
  const metrics = {
    import12x60s: metric(importMs, "ms"), command: metric(commandMs, "ms", "lower", 10), batch20: metric(batchMs, "ms", "lower", 10),
    oneByOne20: metric(oneByOneMs, "ms", "lower", 50), serveEdit: metric(serveEditMs, "ms", "lower", 2), bounceDry: metric(bounceMs, "ms", "lower", 30),
    stems12: metric(stemsMs, "ms", "lower", 30), analyze: metric(analyzeMs, "ms", "lower", 30), compare: metric(compareMs, "ms", "lower", 30),
    music60s: metric(musicMs, "ms", "lower", 30), ...(printedMs !== null ? { bouncePrinted: metric(printedMs, "ms", "lower", 50) } : {}),
  };
  record("headless", metrics, { tracks: 12, seconds: 60 });
  for (const [k, v] of Object.entries(metrics)) console.log(`${k.padEnd(14)} ${v.v} ${v.unit}`);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
