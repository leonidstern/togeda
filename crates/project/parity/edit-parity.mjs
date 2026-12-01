// Edit parity: the same scripted edits run with the TypeScript model (apply-ts.mjs) and with the Rust Editor (bin `apply`)
// on the same starting file; both outputs are read by both readers and the four dumps must be equal (empty diff). That also
// shows each side loads the other's file. Usage: node edit-parity.mjs [fixture.togeda ...]   (cargo build --release first)
import { execFileSync } from "node:child_process";
import { readFileSync, mkdirSync, mkdtempSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "./lib.mjs";
import { dumpTs } from "./dump-ts.mjs";
import { diff, dumpRust } from "./compare.mjs";
import { applyFile } from "./apply-ts.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
export const APPLY = join(HERE, "../../../target/release/apply");
export const FIX = join(HERE, "../../fixtures/parity");
export const short = (v) => { const s = JSON.stringify(v); return s === undefined ? String(v) : s.length > 140 ? `${s.slice(0, 140)}…` : s; };
const plain = (x) => JSON.parse(JSON.stringify(x));

/** A script that touches most ops, built from what the start file holds (its track and clip ids). */
export function script(d) {
  const t0 = d.tracks[0]?.id, t1 = d.tracks[1]?.id;
  const c0 = d.clips[0], c1 = d.clips[1];
  const s = [];
  s.push({ op: "tx", name: "Add Tracks", ops: [
    { op: "addTrack", name: "Edit A", color: 3, as: "a" },
    { op: "addMidiTrack", name: "Edit M", as: "m", after: t0 ?? null },
    { op: "addReturn", name: "Edit Return", as: "r" },
    { op: "addTrack", name: "Edit B", as: "b" },
  ] });
  s.push({ op: "setTrack", id: "$a", name: "Renamed A", volumeDb: -6.5, pan: 0.25, color: 5 });
  s.push({ op: "setTrack", id: "$b", mute: true });
  s.push({ op: "setSend", track: "$a", ret: "$r", db: -12, pre: true });
  s.push({ op: "setAudioTo", id: "$b", to: "$a" });
  s.push({ op: "setInactive", ids: ["$b"], off: true });
  s.push({ op: "setSoloSafe", ids: ["$a"], on: true });
  s.push({ op: "setMasterVolume", db: -1.5 });
  s.push({ op: "setTrackRole", id: "$a", role: "drums" });
  s.push({ op: "setTimebase", ids: ["$a"], tb: "time" });
  s.push({ op: "addFile", hash: "a".repeat(64), name: "edit.wav", frames: 96000 * 4 });
  s.push({ op: "addClip", track: "$a", tick: 3840, blob: "a".repeat(64), frames: 96000 * 4, name: "Edit clip", as: "c" });
  s.push({ op: "addClip", track: "$a", tick: 3840 * 5, blob: "a".repeat(64), frames: 96000, name: "Edit clip 2", as: "c2" });
  s.push({ op: "addMidiClip", track: "$m", tick: 0, ticks: 3840 * 2, name: "Phrase", notes: [[60, 0, 480, 100], [64, 480, 480, 90], [67, 960, 960, 80]], as: "mc" });
  s.push({ op: "tx", name: "Move Clip", ops: [{ op: "placeClips", moves: [{ id: "$c2", span: { t: "$a", s: 3840 * 2, o: 0, n: 96000 } }], as: "moved" }] });
  s.push({ op: "split", ids: ["$c"], tick: 5760, as: "sp" });
  s.push({ op: "setClip", id: "$c", gainDb: -3, name: "Gained" });
  s.push({ op: "setFades", edits: [{ id: "$c", fades: [480, 960, "lin", 0.5], xf: 240 }] });
  s.push({ op: "setClipLook", ids: ["$c"], mute: true, color: 4 });
  s.push({ op: "duplicate", ids: ["$sp.0"], as: "dup" });
  s.push({ op: "copyClip", id: "$c2", span: { t: "$a", s: 3840 * 12, o: 0, n: 96000 }, as: "cc" });
  s.push({ op: "setSpan", id: "$c2", span: { t: "$a", s: 3840 * 8, o: 480, n: 48000 } });
  s.push({ op: "softDelete", ids: ["$dup.0"] });
  if (c0) {
    s.push({ op: "tx", name: "Move Fixture Clip", ops: [{ op: "placeClips", moves: [{ id: c0.id, span: { ...c0.span, s: c0.span.s + 960 } }] }] });
    s.push({ op: "split", ids: [c0.id], tick: Math.floor((c0.span.s + c0.endTick) / 2) + 960, as: "fsp" });
    s.push({ op: "setClip", id: c0.id, gainDb: -2 });
  }
  if (c1) s.push({ op: "softDelete", ids: [c1.id] });
  s.push({ op: "addLane", track: "$a", name: "Take 2", by: "u1", src: "rec", as: "ln" });
  s.push({ op: "copyToMain", track: "$a", s: 3840, e: 3840 * 2, lane: "$ln" });
  s.push({ op: "groupTracks", ids: ["$a", "$b"], name: "Edit Group", as: "g" });
  if (t0) s.push({ op: "moveTrack", id: "$m", before: t1 ?? null });
  s.push({ op: "addVca", ids: ["$m"], name: "Edit VCA", as: "vca" });
  s.push({ op: "ungroup", id: "$g" });
  s.push({ op: "addMixGroup", ids: ["$a", "$b"], name: "Edit Mix", as: "mg" });
  s.push({ op: "setMixGroup", id: "$mg", on: false, name: "Edit Mix Off" });
  s.push({ op: "setMix", id: "$b", group: null });
  s.push({ op: "addMixGroup", ids: ["$m"], name: "Gone Mix", as: "mg2" });
  s.push({ op: "setMix", id: "$a", group: "$mg2" });
  s.push({ op: "deleteMixGroup", id: "$mg2" });
  s.push({ op: "addMarker", tick: 3840 * 4 + 7, name: "Edit section", as: "mk" });
  s.push({ op: "setMarker", id: "$mk", tick: 3840 * 6, name: "Moved section", color: 2 });
  s.push({ op: "addMarker", tick: 3840 * 9, name: "Other", as: "mk2" });
  s.push({ op: "setMarkerLock", ids: ["$mk2"], lock: true });
  s.push({ op: "deleteMarker", id: "$mk" });
  s.push({ op: "setTempo", bpm: 96.5, at: 0 });
  s.push({ op: "editTempo", put: [{ tick: 3840 * 4, bpm: 140, ramp: true }], as: "tp" });
  s.push({ op: "editSigs", put: [{ bar: 6, n: 3, d: 4 }] });
  s.push({ op: "setSig", n: 6, d: 8 });
  // Session View: scenes from the sections (over the tempo ramp), then the last one back onto the timeline.
  s.push({ op: "tx", name: "Make Scenes from Sections", ops: [{ op: "fromSections", as: "made" }] });
  s.push({ op: "sceneIds", as: "scenes" });
  s.push({ op: "tx", name: "Scene to Arrangement", ops: [{ op: "sceneToArrangement", scene: "$scenes.0", tick: 3840 * 20, as: "arr" }] });
  s.push({ op: "addComment", anchor: { k: "song" }, body: "  Edit comment @anna ", mentions: ["anna"], as: "cm" });
  s.push({ op: "reply", id: "$cm", body: "Reply", mentions: [] });
  s.push({ op: "resolve", id: "$cm" });
  s.push({ op: "editComment", thread: "$cm", body: "Edited body", mentions: [] });
  s.push({ op: "undo" });
  s.push({ op: "undo" });
  s.push({ op: "redo" });
  s.push({ op: "deleteTrack", id: "$b" });
  s.push({ op: "setProtected", ids: ["$a"], on: true, name: "Edit lock" });
  s.push({ op: "setTrack", id: "$a", volumeDb: -20 });
  return s;
}

export async function both(lib, file, steps, dir, tag, peer = 1000) {
  mkdirSync(join(dir, "ts"), { recursive: true }); mkdirSync(join(dir, "rs"), { recursive: true });
  const sc = join(dir, `${tag}.script.json`), ts = join(dir, "ts", `${tag}.togeda`), rs = join(dir, "rs", `${tag}.togeda`);
  writeFileSync(sc, JSON.stringify(steps));
  const t = await applyFile(lib, file, steps, ts, peer);
  execFileSync(APPLY, [file, sc, rs, String(peer)], { stdio: ["ignore", "inherit", "inherit"] });
  return { ts, rs, tsVars: t.vars, rsVars: JSON.parse(readFileSync(`${rs}.vars.json`, "utf8")) };
}

if (import.meta.url === `file://${process.argv[1]}`) {
  if (!existsSync(APPLY)) { console.error(`no ${APPLY}: cargo build --release first`); process.exit(2); }
  const files = process.argv.slice(2).length ? process.argv.slice(2) : ["demo", "midi", "mix", "tempo", "takes-session", "bare", "comments"].map((n) => join(FIX, `${n}.togeda`));
  const lib = await load();
  const dir = mkdtempSync(join(tmpdir(), "edit-parity-"));
  let bad = 0;
  try {
    for (const f of files) {
      const name = f.split("/").pop().replace(".togeda", "");
      const steps = script(dumpRust(f));
      let out;
      try { out = await both(lib, f, steps, dir, name); } catch (e) { bad++; console.log(`FAIL ${name}: ${e.message.split("\n")[0]}`); continue; }
      const tsTs = plain(await dumpTs(out.ts, lib)), tsRs = plain(await dumpTs(out.rs, lib));
      const rsTs = dumpRust(out.ts), rsRs = dumpRust(out.rs);
      const pairs = [["ts-written vs rust-written (TS reader)", tsTs, tsRs], ["ts-written vs rust-written (Rust reader)", rsTs, rsRs], ["TS reader vs Rust reader on rust-written", tsRs, rsRs], ["TS reader vs Rust reader on ts-written", tsTs, rsTs]];
      let ok = true;
      for (const [what, a, b] of pairs) {
        const d = diff(a, b);
        if (d.length) { ok = false; console.log(`FAIL ${name}: ${what}: ${d.length} differences`); for (const [p, x, y] of d.slice(0, 40)) console.log(`  ${p}\n    ts:   ${short(x)}\n    rust: ${short(y)}`); }
      }
      if (ok) console.log(`PASS ${name}  (${steps.length} steps; ${tsTs.tracks.length} tracks, ${tsTs.clips.length} clips, ${tsTs.comments.length} comments)`); else bad++;
    }
  } finally { await lib.close(); }
  process.exit(bad ? 1 : 0);
}
