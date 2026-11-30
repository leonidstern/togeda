// Sound options (Leo 2026-11-30, "do recs" 1-6 on the sound options page), on project folders made here, silent:
//
// 1. `offer` on a clip: files become sounds to try, the original first, levels matched against the original (also
//    after another sound was kept), --name/--why in order, --cut, --list, --keep by name and number (the clip's
//    gain follows), --replace, at most 8, --clear (what plays stays);
// 2. `offer` on a kit's pad: the pad's own list next to the slot, --keep puts the file on the pad;
// 3. refusals: no such place, files for a plug-in, settings for a clip;
// 4. every offer is its own named step in History (the agent card reads those).
//
//   node web/scripts/sound-offers-test.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-offers-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const env = { ...process.env, TOGEDA_AGENT: "test", TOGEDA_NO_WINDOW: "1", TOGEDA_AUTOSERVE: "0", HOME: tmp };
const togeda = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env, stdio: ["ignore", "pipe", "pipe"] }).trim();
const fails = (...args) => { try { togeda(...args); return ""; } catch (e) { return String(e.stderr || e.message); } };
const clip = (P, name) => JSON.parse(togeda("json", P)).tracks.flatMap((t) => t.clips).find((c) => c.name === name);
const SR = 48000;

/** A 16-bit stereo WAV with a decaying burst at each time in `hits` (seconds), `amp` each. */
function burstWav(path, seconds, hits, amp) {
  const n = Math.round(seconds * SR), b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(SR, 24); b.writeUInt32LE(SR * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  for (const t of hits) {
    const s0 = Math.round(t * SR);
    for (let q = 0; q < 4800 && s0 + q < n; q++) { const v = Math.round(Math.sin(q * 0.2) * Math.exp(-q / 800) * amp * 32767); b.writeInt16LE(v, 44 + (s0 + q) * 4); b.writeInt16LE(v, 46 + (s0 + q) * 4); }
  }
  writeFileSync(path, b);
}

try {
  const beats = [0, 0.5, 1, 1.5], eighths = [0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75];
  burstWav(join(tmp, "loop.wav"), 2, beats, 0.9);
  burstWav(join(tmp, "soft.wav"), 2, beats, 0.3); // the same at a third: about 9.5 dB quieter
  burstWav(join(tmp, "busy.wav"), 2, eighths, 0.9);
  for (let i = 0; i < 8; i++) burstWav(join(tmp, `x${i}.wav`), 2, beats, 0.5);

  // ---------- 1. A clip ----------
  const P = join(tmp, "Offers");
  togeda("new", P, "--name", "Offers");
  togeda("import", P, join(tmp, "loop.wav"));
  const first = togeda("offer", P, "#loop", join(tmp, "soft.wav"), join(tmp, "busy.wav"), "--name", "Soft", "--why", "less busy", "--name", "Busy", "--bars", "1-2");
  const lines = first.split("\n");
  ok(/^loop: 3 sounds/.test(lines[0]), `offer lists three sounds: the original and the two files (${lines[0]})`);
  ok(/1 Original {2}\(plays now\)/.test(first), "the original is first and still plays");
  ok(/2 Soft {2}less busy {2}matched \+9\.[4-6] dB/.test(first), "names and whys go with the files in order; a third as loud is matched up by about 9.5 dB");
  ok(/3 Busy {2}matched -[23](\.\d)? dB/.test(first), "twice the hits in the loudest 400 ms plays about 3 dB down");
  ok(/Nothing heard changed/.test(first) && clip(P, "loop").gainDb === 0 && clip(P, "loop").playing === "Original", "nothing heard changed: the clip plays the original at 0 dB");
  ok(togeda("offer", P, "#loop", "--list") === lines.slice(0, 4).join("\n"), "--list shows the same list and writes nothing");

  ok(togeda("offer", P, "#loop", "--keep", "soft") === "loop: Soft plays now", "--keep by name (any case) puts it in");
  ok(clip(P, "loop").playing === "Soft" && Math.abs(clip(P, "loop").gainDb - 9.5) < 0.2, `the clip plays Soft at its matched level (${clip(P, "loop").gainDb} dB)`);
  ok(clip(P, "loop").at === "1.1.1" && clip(P, "loop").seconds === 2, "the clip keeps its place and length");

  const cut = togeda("offer", P, "#loop", "--cut", `${join(tmp, "busy.wav")}@0.5-1.5`);
  ok(/4 busy 0\.5-1\.5 s {2}matched -[23](\.\d)? dB/.test(cut), "a cut is matched against the original, not against what plays now (Soft, 9.5 dB up)");

  ok(togeda("offer", P, "#loop", "--keep", "1") === "loop: Original plays now" && clip(P, "loop").gainDb === 0, "--keep 1 goes back to the original at 0 dB");

  const many = fails("offer", P, "#loop", ...[0, 1, 2, 3, 4, 5].map((i) => join(tmp, `x${i}.wav`)));
  ok(/at most 8 sounds/.test(many), "more than 8 a place (3 + 6) is refused");
  ok(/^loop: 4 sounds/.test(togeda("offer", P, "#loop", "--list")), "and the list stays as it was");

  togeda("offer", P, "#loop", "--keep", "Busy");
  const rep = togeda("offer", P, "#loop", join(tmp, "x0.wav"), "--replace", "--name", "Plain");
  ok(/^loop: 3 sounds/.test(rep) && /1 Original/.test(rep) && /2 Busy {2}\(plays now\)/.test(rep) && /3 Plain/.test(rep), "--replace keeps the original and what plays now, then the new ones");

  ok(/sounds to try cleared/.test(togeda("offer", P, "#loop", "--clear")), "--clear takes them off");
  ok(togeda("offer", P, "#loop", "--list") === "loop: no sounds to try" && clip(P, "loop").name === "loop", "the list is empty");
  ok(clip(P, "loop").sounds === undefined && clip(P, "loop").gainDb !== 0, "and what plays (Busy, at its level) stays");

  // ---------- 2. A kit's pad ----------
  togeda("import", P, join(tmp, "busy.wav"));
  const kit = fails("kit", P, "busy", "--every", "beat", "--no-check");
  if (kit) console.log(`skip pads: no kit here (${kit.split("\n")[0]})`);
  else {
    const kits = JSON.parse(togeda("json", P)).tracks.filter((t) => t.plugins.some((p) => /AUSampler/.test(p.name)));
    const kt = kits[kits.length - 1], pads = togeda("kit", P, kt.name).split("\n").slice(1).map((l) => l.trim().split(/ {2}/));
    const pad = pads[0][0]; // by key: a pad's name follows its file, so it changes on Keep
    const po = togeda("offer", P, `${kt.name}/${pad}`, join(tmp, "soft.wav"), join(tmp, "busy.wav"), "--name", "Soft", "--name", "Busy");
    ok(new RegExp(`^${kt.name} pad \\d+: 3 sounds`).test(po) && /1 Original {2}\(plays now\)/.test(po), `a pad gets its own list, the original first (${po.split("\n")[0]})`);
    ok(/^.*: no sounds to try$/.test(togeda("offer", P, `${kt.name}/${pads[1][0]}`, "--list")), "the next pad has none");
    ok(/Soft plays now/.test(togeda("offer", P, `${kt.name}/${pad}`, "--keep", "Soft")), "--keep puts a file on the pad");
    ok(/2 Soft {2}\(plays now\)/.test(togeda("offer", P, `${kt.name}/${pad}`, "--list")), "and the pad's list says so");
    ok(/sounds to try cleared/.test(togeda("offer", P, `${kt.name}/${pad}`, "--clear")), "--clear on a pad");
  }

  // ---------- 3. Refusals ----------
  ok(/no place "#nope"/.test(fails("offer", P, "#nope", join(tmp, "soft.wav"))), "an unknown clip is refused, naming the ways to say a place");
  ok(/takes audio/.test(fails("offer", P, "#loop", "--now")), "settings for a clip are refused");
  ok(/which sounds\?/.test(fails("offer", P, "#loop")), "no files is refused");
  ok(/no file/.test(fails("offer", P, "#loop", join(tmp, "missing.wav"))), "a missing file is refused");

  // ---------- 4. History ----------
  const said = togeda("history", P).split("\n").filter((l) => /offer/.test(l));
  ok(said.length >= 5, `every offer is its own named step in History (${said.length})`);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `\n${failures} failed` : "\nall passed");
process.exit(failures ? 1 : 0);
