// Commit Track (Pro Tools' Commit, Leo 2026-10-27): prints a track through
// its plug-ins (./prints.ts) to a new audio track right under it, so it
// sounds the same for everyone, Togeda Bridge or not. The new track takes
// over the volume, pan, sends, Audio To and automation; the original stays,
// muted and with its plug-ins off, to go back to. One undo step.

import type { BridgeClient } from "./bridge/client";
import type { Engine } from "./engine";
import { RATE, type Media, type MediaInfo } from "./media";
import { fxOff, type Model, type Track } from "./model";
import { chains, printChains, SILENT, withExportEngine } from "./prints";
import { bextChunk, withChunk } from "./bwf";
import type { Undo } from "./undo";
import { CONNECT_BRIDGE } from "./bridge/name";
import { appMakesAudio, tracksInApp, type MadeFile } from "./nativeExport";

/** Frames after the last clip so reverbs and delays ring out; trailing silence is trimmed. */
const TAIL = 6 * RATE;

/** Why a track can't be committed, or null. */
export function commitProblem(model: Model, t: Track, bridge: BridgeClient): string | null {
  if (t.kind !== "audio") return "Only audio tracks can be committed.";
  if (!chains(model).some((x) => x.id === t.id)) return `${t.name} has no plug-ins on, so there is nothing to commit.`;
  if (model.sourcesOf(t.id).length) return `Other tracks play into ${t.name}. Commit those first, or change their Output.`;
  if (!model.clips().some((c) => c.span.t === t.id)) {
    // A Hardware Instrument plays without clips: its print runs the project's length.
    if (!playsHardwareInstrument(t)) return `${t.name} has no clips to commit.`;
    if (model.songEndTick() <= 0) return `Add a clip to any track first: ${t.name}'s print runs as long as the project.`;
  }
  if (bridge.state !== "ready") return `${CONNECT_BRIDGE} to commit: it runs the plug-ins.`;
  return null;
}

/** A track with a Hardware Instrument on (bridge core/Hardware.h): a synth that plays in the song's tempo, with or without clips. */
export const playsHardwareInstrument = (t: Track) => t.fx.some((s) => s.plugin === "Hardware:Instrument" && !fxOff(t, s));

/** The track's audio from its first clip to its last clip's end, in ticks; a Hardware Instrument's without clips, the whole project. */
function extent(model: Model, t: Track): [number, number] {
  if (playsHardwareInstrument(t) && !model.clips().some((c) => c.span.t === t.id && !c.lane)) return [0, model.songEndTick()];
  let s = Infinity, e = 0;
  for (const c of model.clips()) {
    if (c.span.t !== t.id || c.lane) continue;
    s = Math.min(s, c.span.s);
    e = Math.max(e, c.span.s + model.lengthTicks(c));
  }
  for (const p of model.compPieces(t, model.clips())) { s = Math.min(s, p.s); e = Math.max(e, p.e); }
  return [Number.isFinite(s) ? s : 0, e];
}

/** A 32-bit float WAV of one or two channels; `at` (seconds since midnight at its first sample) adds a BWF time stamp (bwf.ts). */
export function wav(chs: Float32Array[], name: string, at?: number): File {
  const k = chs.length, n = chs[0].length, data = n * 4 * k, b = new ArrayBuffer(58 + data), v = new DataView(b);
  const tag = (o: number, s: string) => { for (let i = 0; i < 4; i++) v.setUint8(o + i, s.charCodeAt(i)); };
  tag(0, "RIFF"); v.setUint32(4, 50 + data, true); tag(8, "WAVE");
  tag(12, "fmt "); v.setUint32(16, 18, true); v.setUint16(20, 3, true); v.setUint16(22, k, true);
  v.setUint32(24, RATE, true); v.setUint32(28, RATE * 4 * k, true); v.setUint16(32, 4 * k, true); v.setUint16(34, 32, true); v.setUint16(36, 0, true);
  tag(38, "fact"); v.setUint32(42, 4, true); v.setUint32(46, n, true);
  tag(50, "data"); v.setUint32(54, data, true);
  for (let i = 0, o = 58; i < n; i++) for (let c = 0; c < k; c++, o += 4) v.setFloat32(o, chs[c][i], true);
  if (at === undefined) return new File([b], name, { type: "audio/wav" });
  const head = withChunk(new Uint8Array(b, 0, 58), bextChunk({ at, rate: RATE, description: name.replace(/\.wav$/i, ""), channels: k, bits: 32, float: true }));
  return new File([head, new Uint8Array(b, 58)], name, { type: "audio/wav" });
}

export type CommitDeps = {
  model: Model; media: Media; engine: Engine; bridge: BridgeClient;
  undo: Pick<Undo, "step">;
  progress?(done: number): void;
  signal?: AbortSignal;
};

/** The track's clips, plug-ins and routing, to notice edits made while it prints. */
function signature(model: Model, trackId: string): string {
  const t = model.track(trackId);
  // A plug-in's settings saved meanwhile (a moment after a change, or as the print starts) aren't an edit.
  const fx = t?.fx.map(({ state: _s, stateHash: _h, info: _i, ...rest }) => rest);
  return JSON.stringify([fx, t?.comp, t?.lanes, model.clips().filter((c) => c.span.t === trackId)]);
}

/** Commits a track; returns the new track's id. Throws with a message for the person. */
export async function commitTrack(d: CommitDeps, trackId: string): Promise<string> {
  return (await commitTracks(d, [trackId]))[0];
}

/**
 * Commits several tracks at once (Leo 2026-11-30, rec 3): in the Togeda window the app prints them side by side,
 * 4 at a time, as an export's chains; one Undo step. Returns the new tracks' ids, in the order given. Throws with
 * a message for the person (the first track that can't be committed, or the first that fails).
 */
export function commitTracks(d: CommitDeps, trackIds: string[]): Promise<string[]> {
  return withExportEngine("Commit Track", () => commit(d, trackIds));
}

/** Prints running side by side in the app: an export's PRINT_AT_ONCE (prints.ts, bridge NativeExport kPrintAtOnce). */
const AT_ONCE = 4;

async function commit(d: CommitDeps, trackIds: string[]): Promise<string[]> {
  const { model, engine } = d;
  const ids = [...new Set(trackIds)];
  for (const id of ids) {
    const t = model.track(id);
    if (!t) throw new Error("That track is gone.");
    const problem = commitProblem(model, t, d.bridge);
    if (problem) throw new Error(problem);
  }
  await engine.warps.idle();
  const jobs = ids.map((id) => {
    const t = model.track(id)!;
    const [s, e] = extent(model, t);
    const start = model.ticksToFrames(s), end = model.ticksToFrames(e);
    return {
      id, s, start, end, before: signature(model, id), name: `${t.name} Committed`.slice(0, 64),
      // Stamped at the first clip's time, so Spot to Original Time Stamp (here or in Pro Tools) finds its place.
      stamp: model.startSeconds() + start / RATE, index: engine.exportIndexOf(id),
      // Outboard gear plays in real time, in the page.
      gear: t.fx.some((x) => x.plugin.startsWith("Hardware:") && !fxOff(t, x)),
    };
  });
  const m = engine.prepareExport(model, d.media);
  if (!m) throw new Error("Audio isn't ready yet. Try again in a moment.");
  // Read after prepareExport: it makes the export's track index (before it, the first commit of a page's life found none and printed in the page).
  for (const j of jobs) j.index = engine.exportIndexOf(j.id);
  const done = new Map<string, MadeFile | { l: Float32Array; r: Float32Array }>();
  const shares = new Map<string, number>();
  const tell = (id: string, p: number) => { shares.set(id, p); let sum = 0; for (const v of shares.values()) sum += v; d.progress?.(sum / jobs.length); };
  try {
    // In the Togeda window the app prints them, straight into Audio Files (./nativeExport.ts).
    const inApp = appMakesAudio(d.bridge) ? jobs.filter((j) => j.index !== undefined && !j.gear) : [];
    let next = 0, failed = false;
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, inApp.length) }, async () => {
      for (let j; !failed && (j = inApp[next++]);) {
        const made = (await tracksInApp({ bridge: d.bridge, engine, model }, { start: j.start, end: j.end, tail: TAIL, prints: [j.id],
          stampAt: j.stamp, passes: [{ key: j.id, name: `${j.name}.wav`, track: j.index!, channels: 2 }] }, (p) => tell(j.id, p), d.signal)
          .catch((e) => { failed = true; throw e; }))?.[0];
        if (made) done.set(j.id, made);
      }
    }));
    // The rest in the page, one after another (they share its export engine).
    for (const j of jobs) {
      if (done.has(j.id)) continue;
      const { set, feed } = await printChains({ model, bridge: d.bridge, engine, m, start: j.start, end: j.end, tail: TAIL, only: [j.id], main: false,
        signal: d.signal, progress: (p) => tell(j.id, p) });
      feed.free();
      const p = set.prints.get(engine.exportIndexOf(j.id)!)!, k = j.start - set.at;
      // From the first clip to where the tail falls silent (ringout.ts: nothing past the end when it's silent there).
      let last = set.frames - 1;
      while (last >= j.end - set.at && Math.abs(p[last]) < SILENT && Math.abs(p[set.frames + last]) < SILENT) last--;
      done.set(j.id, { l: p.slice(k, last + 1), r: p.slice(set.frames + k, set.frames + last + 1) });
    }
  } finally {
    m._daw_export_end();
  }

  const infos = new Map<string, MediaInfo>();
  for (const j of jobs) {
    const r = done.get(j.id)!;
    infos.set(j.id, "l" in r ? await d.media.importFile(wav([r.l, r.r], `${j.name}.wav`, j.stamp)) : await d.media.takeMade(r));
  }
  for (const j of jobs) {
    const now = model.track(j.id);
    if (!now) throw new Error("That track was deleted while it committed.");
    if (signature(model, j.id) !== j.before) throw new Error(`${now.name} changed while it committed. Commit it again.`);
  }

  return d.undo.step(jobs.length > 1 ? `Commit ${jobs.length} Tracks` : "Commit Track", () => jobs.map((j) => {
    const now = model.track(j.id)!, info = infos.get(j.id)!;
    const id = model.addTrack(j.name, now.color);
    const after = model.tracks()[model.tracks().findIndex((x) => x.id === j.id) + 1]?.id ?? null;
    model.moveTrack(id, after === id ? null : after);
    model.setTrack(id, { volumeDb: now.volumeDb, pan: now.pan });
    for (const [ret, [db, pre]] of Object.entries(now.sends)) model.setSend(id, ret, db, pre);
    if (now.out) model.setAudioTo(id, now.out);
    for (const target of ["vol", "pan"]) {
      const lane = model.autoLane(j.id, target);
      if (!lane) continue;
      if (lane.pts.length) model.editAuto(id, target, { put: lane.pts.map((p) => ({ tick: p.tick, v: p.v, sub: p.sub })) });
      if (!lane.read) model.setAutoRead(id, target, false);
    }
    model.addClip({ track: id, tick: j.s, blob: info.hash, frames: info.frames, name: j.name });
    model.setFileStamp(info.hash, j.stamp, false);
    model.setTrack(j.id, { mute: true });
    for (const slot of now.fx) if (!fxOff(now, slot)) model.setFxBypass(j.id, slot.key, true);
    return id;
  }));
}
