#!/usr/bin/env node
// togeda loop's test (local-tests, about 10 s, silent): a made-up jam (kick, hats, a pad that changes chord
// every 4 bars, a tempo that wanders a little, a crash ringing over bar 9's line) in a project; the loops found
// must start on its bar lines, rank 4 bar phrases over a run across the chord change, see the crash's cut tail,
// and --pick must make a warped clip exactly 4 bars long with crossfaded repeats. Also: copy keeps warp, and
// sounds --import hears a loop's tempo when its name says another.
//   node web/scripts/loop-test.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const TOGEDA = join(HERE, "headless", "togeda.mjs");
const R = 48000;
const dir = mkdtempSync(join(tmpdir(), "togeda-loop-test-"));
const env = { ...process.env, TOGEDA_NO_WINDOW: "1", HOME: dir };
const t = (...args) => execFileSync(process.execPath, [TOGEDA, ...args], { encoding: "utf8", env, maxBuffer: 64 << 20 }).trim();
const tj = (...args) => JSON.parse(t(...args, "--json")).result;
let failed = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failed++; };

/** A WAV's channels (16, 24-bit or float). */
function readWav(path) {
  const b = readFileSync(path);
  let at = 12, fmt = 0, ch = 0, bits = 0;
  while (at + 8 <= b.length) {
    const id = b.toString("ascii", at, at + 4), size = b.readUInt32LE(at + 4);
    if (id === "fmt ") { fmt = b.readUInt16LE(at + 8); if (fmt === 0xfffe) fmt = b.readUInt16LE(at + 32); ch = b.readUInt16LE(at + 10); bits = b.readUInt16LE(at + 22); }
    if (id === "data") {
      const by = bits / 8, n = Math.floor(Math.min(size, b.length - at - 8) / (by * ch)), out = Array.from({ length: ch }, () => new Float32Array(n));
      for (let i = 0, q = at + 8; i < n; i++) for (let c = 0; c < ch; c++, q += by)
        out[c][i] = fmt === 3 ? b.readFloatLE(q) : bits === 16 ? b.readInt16LE(q) / 32768 : b.readIntLE(q, 3) / 8388608;
      return out;
    }
    at += 8 + size + (size & 1);
  }
  throw new Error(`${path}: no data`);
}
function wav(path, ch) {
  const n = ch[0].length, b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVE", 8); b.write("fmt ", 12); b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(R, 24); b.writeUInt32LE(R * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34);
  b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  for (let i = 0; i < n; i++) for (let c = 0; c < 2; c++) b.writeInt16LE(Math.max(-32767, Math.min(32767, Math.round(ch[c][i] * 32767))), 44 + i * 4 + c * 2);
  writeFileSync(path, b);
}
/** A jam: `bars` bars around `bpm` (each bar a little off), chords changing every 4 bars, a crash at `crashAt` bars. */
function jam(bpm, bars, { lead = 0.5, wobble = 0.004, crashAt = [], seed = 1, tail = 1 } = {}) {
  let s = seed;
  const rnd = () => ((s = (s * 16807) % 2147483647) / 2147483647);
  const lines = [];
  let at = Math.round(lead * R);
  for (let k = 0; k <= bars; k++) { lines.push(at); at += Math.round(((4 * 60) / bpm) * R * (1 + (rnd() - 0.5) * 2 * wobble)); }
  const n = lines[bars] + Math.round(tail * R), L = new Float32Array(n), Rr = new Float32Array(n);
  const add = (i, v, pan = 0) => { if (i >= 0 && i < n) { L[i] += v * (1 - pan); Rr[i] += v * (1 + pan); } };
  const chords = [[220, 277.2, 329.6], [196, 246.9, 293.7], [174.6, 220, 261.6], [164.8, 207.7, 246.9]];
  for (let k = 0; k < bars; k++) {
    const b0 = lines[k], len = lines[k + 1] - b0, beat = len / 4;
    for (let q = 0; q < 4; q++) {
      const h = Math.round(b0 + q * beat);
      for (let i = 0; i < R * 0.25; i++) add(h + i, 0.6 * Math.sin(2 * Math.PI * (50 + 80 * Math.exp(-i / 800)) * (i / R)) * Math.exp(-i / 4000));
      for (const e of [0.5, 0.25, 0.75]) { const hh = Math.round(h + e * beat); for (let i = 0; i < 1500; i++) add(hh + i, 0.08 * (rnd() * 2 - 1) * Math.exp(-i / 300), 0.3); }
    }
    const ch = chords[Math.floor(k / 4) % 4];
    for (let i = 0; i < len; i++) { let v = 0; for (const f of ch) v += Math.sin(2 * Math.PI * f * ((b0 + i) / R)); add(b0 + i, 0.05 * v, -0.2); }
  }
  for (const c of crashAt) { const h = lines[c]; for (let i = 0; i < R * 3; i++) add(h + i, 0.25 * (rnd() * 2 - 1) * Math.exp(-i / (R * 0.8)), 0.1); }
  return { ch: [L, Rr], lines };
}

try {
  // 1. A 24-bar jam at about 121.3 BPM, a crash on bar 8's last beat ringing over bar 9's line.
  const j = jam(121.3, 24, { crashAt: [], seed: 7 });
  // the crash: at bar 8 beat 4, so it rings on past bar 9's line
  { let s = 3; const rnd = () => ((s = (s * 16807) % 2147483647) / 2147483647); const h = Math.round(j.lines[7] + (j.lines[8] - j.lines[7]) * 0.75);
    for (let i = 0; i < R * 3; i++) { const v = 0.3 * (rnd() * 2 - 1) * Math.exp(-i / (R * 0.9)); j.ch[0][h + i] += v; j.ch[1][h + i] += v; } }
  const rec = join(dir, "Jam take 3.wav");
  wav(rec, j.ch);
  const list = tj("loop", rec, "--max", "200");
  ok(Math.abs(list.bpm - 121.3) < 1, `tempo heard ${list.bpm} (about 121.3)`);
  const first = list.loops[0];
  ok(!!first, `loops found: ${list.loops.length}`);
  // The same loop played again later is one row with where else it plays (Leo 2026-11-30, "wont be spammy?").
  const playedAgain = list.loops.filter((x) => x.also?.length);
  ok(playedAgain.length > 0 && playedAgain.every((x) => x.also.every((b) => !list.loops.some((y) => y.bars === x.bars && y.bar === b))), `repeats folded into one row (${playedAgain.length} loops played again, e.g. bar ${playedAgain[0]?.bar ?? "-"} also at ${playedAgain[0]?.also.join(", ") ?? "-"})`);
  // Bar lines on the jam's own (within 3 ms of a made bar line).
  const near = (f) => Math.min(...j.lines.map((x) => Math.abs(x - f))) < R * 0.003;
  const off = (f) => Math.round(Math.min(...j.lines.map((x) => Math.abs(x - f))) / R * 10000) / 10;
  if (process.env.DEBUG) for (const x of list.loops) console.log(x.bar, x.bars, off(x.s), off(x.e), x.score, x.notes.join("; "));
  // (the bar after the jam's last is silence: no hit to snap to, so it's left out here)
  const inside = list.loops.filter((x) => x.e < j.lines[24] - R * 0.1);
  ok(inside.every((x) => near(x.s) && near(x.e)), `every loop starts and ends on a bar line of the jam (3 ms; worst ${Math.max(...inside.flatMap((x) => [off(x.s), off(x.e)]))} ms)`);
  // A loop ending on bar 9's line cuts the crash's tail.
  const crash = list.loops.find((x) => near(x.e) && Math.abs(x.e - j.lines[8]) < R * 0.003);
  ok(!!crash && crash.seam.cutTailDb > 1.5 || crash.notes.some((n) => n.includes("tail")), `a loop ending on bar 9 is marked for the crash's tail (${crash ? crash.seam.cutTailDb + " dB" : "not listed"})`);
  const best4 = list.loops.find((x) => x.bars === 4);
  ok(!!best4 && !best4.notes.includes("crosses a section change"), `the best 4 bar loop doesn't cross a chord change (${best4 ? `bars ${best4.bar}-${best4.bar + 3}` : "none"})`);
  // The 4-bar phrases line up with the chords (they start on a multiple of 4 from the first bar the beat finder found).
  const four = list.loops.filter((x) => x.bars === 4);
  const phase = (x) => Math.round((x.s - j.lines[0]) / ((j.lines[4] - j.lines[0]) / 4)) % 4;
  ok(four.length && phase(four[0]) === 0, `the best 4 bar loop starts on a chord change (phase ${four.length ? phase(four[0]) : "?"})`);

  // 1b. A take whose tempo changes (136, then 110) read as one tempo: its loops are marked, the list warns.
  {
    const parts = [jam(136, 32, { lead: 0, wobble: 0, tail: 0, seed: 11 }).ch, jam(110, 24, { lead: 0, wobble: 0, tail: 0.5, seed: 12 }).ch];
    const both = [0, 1].map((c) => { const out = new Float32Array(parts[0][c].length + parts[1][c].length); out.set(parts[0][c]); out.set(parts[1][c], parts[0][c].length); return out; });
    const tc = join(dir, "Tempo change.wav");
    wav(tc, both);
    const txt = t("loop", tc, "--max", "4");
    const marked = tj("loop", tc, "--max", "200").loops.filter((x) => x.notes.some((n) => n.startsWith("its kicks drift"))).length;
    ok(/WARNING/.test(txt) || marked > 0, `a take that changes tempo gets its off-beat loops marked (${marked} marked${/WARNING/.test(txt) ? ", warned" : ""})`);
    ok(tj("loop", rec, "--max", "200").loops.every((x) => !x.notes.some((n) => n.startsWith("its kicks drift"))), "the steady jam's loops aren't marked");
    // House: a bass note on the last sixteenth of every beat, as loud in the low end as the kick (real takes were
    // marked on every loop by it, Mac test 2026-11-29).
    const h = jam(138, 16, { lead: 0.2, wobble: 0, tail: 0.5, seed: 21 });
    for (let k = 0; k < 16; k++) { const beat = (h.lines[k + 1] - h.lines[k]) / 4; for (let q = 0; q < 4; q++) {
      const at = Math.round(h.lines[k] + (q + 0.75) * beat);
      for (let i = 0; i < beat * 0.2; i++) { const v = 0.5 * Math.sin(2 * Math.PI * 55 * (i / R)) * Math.min(1, i / 48) * Math.exp(-i / 3000); h.ch[0][at + i] += v; h.ch[1][at + i] += v; } } }
    const hf = join(dir, "House.wav");
    wav(hf, h.ch);
    const hl = tj("loop", hf, "--max", "200");
    ok(hl.loops.length && hl.loops.every((x) => !x.notes.some((n) => n.startsWith("its kicks drift"))), `a house take with off-sixteenth bass isn't marked (${hl.bpm} BPM, ${hl.loops.filter((x) => x.notes.some((n) => n.startsWith("its kicks drift"))).length} of ${hl.loops.length} marked)`);
  }

  // 2. --import --pick: a project with the jam, the best 4 bar loop made at 120 BPM.
  const p = join(dir, "P");
  t("new", p);
  const n4 = list.loops.findIndex((x) => x.bars === 4) + 1;
  // --pick counts in the same list whatever --max is.
  ok(tj("loop", rec, "--max", "6").loops.findIndex((x) => x.bars === 4) + 1 === n4, "--pick numbers don't depend on --max");
  const made = t("loop", rec, "--import", p, "--pick", String(n4), "--times", "4");
  console.log(made.split("\n").map((l) => "     " + l).join("\n"));
  const info = tj("info", p);
  const tracks = info.tracks ?? [];
  const loopTrack = tracks.find((x) => x.name.endsWith("Loop"));
  ok(!!loopTrack, "a Loop track");
  const clips = (loopTrack?.clips ?? []).sort((a, b) => a.at.localeCompare(b.at, undefined, { numeric: true }));
  ok(clips.length === 4, `4 clips on it (${clips.length})`);
  ok(clips.length && clips[0].warp, "warped");
  ok(clips.every((c) => /\.1\.1$/.test(c.at) && /\.1\.1$/.test(c.to) && parseInt(c.to) - parseInt(c.at) === 4), `each exactly 4 bars on whole bars (${clips.map((c) => `${c.at}-${c.to}`).join(", ")})`);
  ok(clips.slice(1).every((c) => c.crossfade > 0.01), "each repeat crossfades in");
  ok(clips[clips.length - 1]?.fades?.[1] > 0, "the last ends on a fade-out");

  // 3. The loop as heard (bounced, never played): no click and no level step at its seams (bars 21, 25, 29 at 120 BPM).
  const out = join(dir, "loop.wav");
  t("bounce", p, out, "--track", loopTrack.name, "--from", "17", "--to", "33");
  const heard = readWav(out), bar = 2 * R, at17 = 0;
  const steps = (a, b) => { let mx = 0; for (const c of heard) for (let i = Math.max(1, a); i < Math.min(c.length, b); i++) mx = Math.max(mx, Math.abs(c[i] - c[i - 1])); return mx; };
  const rms = (a, b) => { let e = 0, n = 0; for (const c of heard) for (let i = a; i < b; i++) { e += c[i] * c[i]; n++; } return 10 * Math.log10(e / n + 1e-12); };
  // The largest sample step in the loop away from its seams, and right at them.
  const inner = steps(at17 + bar + R * 0.05, at17 + 4 * bar - R * 0.05);
  const seams = [4, 8, 12].map((k) => steps(at17 + k * bar - R * 0.005, at17 + k * bar + R * 0.005));
  if (process.env.DEBUG) for (const k of [4, 8, 12]) { const f = at17 + k * bar; console.log("seam", k, [...heard[0].slice(f - 8, f + 8)].map((x) => x.toFixed(3)).join(" ")); }
  ok(seams.every((x) => x <= inner * 1.05), `no click at the seams (largest step ${seams.map((x) => x.toFixed(3)).join(", ")} against ${inner.toFixed(3)} inside)`);
  // Right at each seam, sample to sample: the crossfade joins the two (a repeat that faded in from silence jumped 0.14 here).
  const at = [4, 8, 12].map((k) => Math.max(...heard.map((c) => Math.abs(c[at17 + k * bar] - c[at17 + k * bar - 1]))));
  ok(at.every((x) => x < 0.02), `each seam's samples join (${at.map((x) => x.toFixed(4)).join(", ")})`);
  const lv = [3, 7, 11].map((k) => rms(at17 + k * bar + bar * 0.75, at17 + k * bar + bar)), lv0 = [4, 8, 12].map((k) => rms(at17 + k * bar, at17 + k * bar + bar * 0.25));
  ok(lv.every((x, i) => Math.abs(x - lv[0]) < 0.5 && Math.abs(lv0[i] - lv0[0]) < 0.5), `the same level at every seam (${lv.map((x) => x.toFixed(1)).join(", ")} dB before, ${lv0.map((x) => x.toFixed(1)).join(", ")} after)`);

  // 4. A copy keeps the loop's warp.
  const cp = t("copy", p, `#${clips[0].id}`, "--at", "41");
  const cid = /#([\w-]+)/.exec(cp)?.[1];
  const copied = tj("info", p).tracks.flatMap((x) => x.clips).find((c) => c.id === cid);
  ok(copied?.warp?.bpm === clips[0].warp?.bpm, `a copy keeps its warp (${JSON.stringify(copied?.warp)})`);

  // 5. sounds: a loop named 120 BPM that plays 2 bars at 138 imports at 138; importing doesn't renumber the list.
  const lib = join(dir, "Music");
  (await import("node:fs")).mkdirSync(lib, { recursive: true });
  wav(join(lib, "Lc Loop 120bpm.wav"), jam(138, 2, { lead: 0, wobble: 0, tail: 0, seed: 3 }).ch);
  wav(join(lib, "Lc Loop two 120bpm.wav"), jam(138, 8, { lead: 0, wobble: 0, tail: 0, seed: 5 }).ch);
  const q = join(lib, "Q");
  t("new", q);
  const before = tj("sounds", "lc", "loop", "--in", lib);
  const imp = t("sounds", "lc", "loop", "--in", lib, "--import", q, "--pick", "1");
  console.log(imp.split("\n").map((l) => "     " + l).join("\n"));
  ok(/plays 138/.test(imp), "a 2 bar loop named 120 BPM that plays 138 imports at 138 (its length)");
  const imp2 = t("sounds", "lc", "loop", "two", "--in", lib, "--import", q, "--pick", "1");
  ok(/plays 138/.test(imp2), `an 8 bar one imports at 138 too (heard): ${imp2.split("\n").find((l) => l.includes("plays")) ?? imp2}`);
  const qc = tj("info", q).tracks.flatMap((x) => x.clips)[0];
  ok(Math.abs((qc?.warp?.bpm ?? 0) - 138) < 0.05, `warped from 138 (${qc?.warp?.bpm})`);
  const after = tj("sounds", "lc", "loop", "--in", lib);
  ok(after.length === before.length && after.every((x, i) => x.path === before[i].path), `the list keeps its numbers after an import (${before.length} then ${after.length})`);

  // 6. Other lengths and meters (rec 6): 3 and 6 bar loops are found; --beats 3 makes bars of 3 beats.
  ok([3, 6].every((b) => list.loops.some((x) => x.bars === b)), "3 and 6 bar loops are found");
  const beat = (R * 60) / 121.3, three = tj("loop", rec, "--beats", "3", "--max", "20").loops;
  ok(three.length && three.every((x) => Math.abs((x.e - x.s) / x.bars - 3 * beat) < beat * 0.05), `--beats 3: bars of 3 beats (${three.length} loops)`);
  ok(list.loops.some((x) => typeof x.match === "number" && x.match > 0.5), "the seams are lined up (alignSeam's match)");

  // 7. --wrap (rec 2): the take plays on over each seam into the repeat (a fade-in a beat long, no crossfade before).
  const pw = join(dir, "W");
  t("new", pw);
  t("loop", rec, "--import", pw, "--pick", String(n4), "--times", "3", "--wrap");
  const wt = tj("info", pw).tracks.find((x) => x.name.endsWith("Loop"));
  const wc = (wt?.clips ?? []).sort((a, b) => a.at.localeCompare(b.at, undefined, { numeric: true }));
  ok(wc.length === 3 && wc.slice(1).every((c) => c.fades?.[0] > 0.3), `--wrap: each repeat fades in over about a beat (${wc.map((c) => c.fades?.[0]).join(", ")} s)`);
  const wout = join(dir, "wrap.wav");
  t("bounce", pw, wout, "--track", wt.name, "--from", "17", "--to", "29");
  const wh = readWav(wout), wlv = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map((k) => { let e = 0, n = 0; for (const c of wh) for (let i = k * bar - R * 0.25; i < k * bar + R * 0.25; i++) { e += c[i] * c[i]; n++; } return 10 * Math.log10(e / n + 1e-12); });
  ok(Math.max(...wlv) - Math.min(...wlv) < 1, `--wrap: no dip or bump at the seams (level ${wlv.map((x) => x.toFixed(1)).join(" ")})`);

  // 8. --in/--save (rec 8): a folder's takes become loop files that loop seamlessly, named with bars, tempo and key.
  const takes = join(dir, "takes"), saved = join(dir, "Loops");
  (await import("node:fs")).mkdirSync(takes, { recursive: true });
  wav(join(takes, "Jam take 3.wav"), j.ch);
  const said = t("loop", "--in", takes, "--save", saved, "--per", "2", "--min", "0");
  const files = (await import("node:fs")).readdirSync(saved).filter((f) => f.endsWith(".wav"));
  ok(files.length === 2 && files.every((f) => /^Jam take 3 · bars? [\d-]+ · \d+ bars? · [\d.]+ BPM/.test(f)), `two loops saved, named by bars and tempo (${files.join(" | ")})`);
  const lf = readWav(join(saved, files[0])), nb = Number(/· (\d+) bars? ·/.exec(files[0])[1]), fb = Number(/· ([\d.]+) BPM/.exec(files[0])[1]);
  ok(Math.abs(lf[0].length - (nb * 4 * 60 * R) / fb) < R * 0.002, `exactly its bars long (${lf[0].length} frames, ${nb} bars at ${fb})`);
  const wrapStep = Math.max(...lf.map((c) => Math.abs(c[0] - c[c.length - 1]))), innerStep = Math.max(...lf.map((c) => { let mx = 0; for (let i = 1; i < c.length; i++) mx = Math.max(mx, Math.abs(c[i] - c[i - 1])); return mx; }));
  ok(wrapStep <= innerStep, `its end runs into its start (${wrapStep.toFixed(4)} against ${innerStep.toFixed(4)} inside)`);
  writeFileSync(join(takes, "Jam take 3.mp3"), "not read: the WAV is the same take");
  const t0 = Date.now(), again = t("loop", "--in", takes, "--save", saved, "--per", "2", "--min", "0"), took = Date.now() - t0;
  ok(/already there/.test(again) && /1 take unchanged/.test(again) && /1 other format of the same take skipped/.test(again), `a rerun reads nothing again and skips the MP3 of the same take (${took} ms: ${again.split("\n").pop()})`);
  ok((await import("node:fs")).readdirSync(saved).filter((f) => f.endsWith(".wav")).length === 2, "still two loops");
  ok(t("sounds", "jam", "--in", saved, "--json").includes("BPM"), `sounds finds them (${said.split("\n").pop()})`);
} finally {
  if (!process.env.KEEP) rmSync(dir, { recursive: true, force: true }); else console.log(dir);
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
