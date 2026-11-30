// Clip edits that make new audio (clip editing compared with Pro Tools, Logic
// and Live, https://claude.ai/artifact/PmPRnEmgo1sVtq5R8JjwEX, Leo's picks
// 2026-10-28): Reverse and Consolidate. Both write a new file to Project
// Audio and move the clips onto it in one undo step; the old file stays, so
// Undo plays it again.

import { wav } from "./commit";
import type { Engine } from "./engine";
import { HANDLE } from "./process";
import { RATE, type Media } from "./media";
import { peakDb, reversedPlace } from "./cutting";
import { padSlice, padWav } from "./sampler";
import type { KitPiece } from "./kitMake";
import { beforeOf } from "./drumSort";
import type { Clip, GainPt, Model } from "./model";
import type { WarpMarker } from "./warpmap";
import type { Undo } from "./undo";
import type { BridgeClient } from "./bridge/client";
import { appMakesAudio, tracksInApp, type MadeFile } from "./nativeExport";

export type ClipToolDeps = {
  model: Model; media: Media; engine: Engine;
  undo: Pick<Undo, "step">;
  /** In the Togeda window the app renders Consolidate (./nativeExport.ts). */
  bridge?: BridgeClient | null;
};

/** The channels a clip plays from its file: one when it picks a channel. */
async function played(d: ClipToolDeps, c: Clip): Promise<Float32Array[]> {
  await d.media.ensure(c.blob!);
  const all = await d.media.pcm(c.blob!);
  if (!all?.length) throw new Error(`The audio of “${c.name}” isn't loaded yet. Try again in a moment.`);
  return c.ch != null ? [all[c.ch] ?? all[0]] : all.slice(0, 2);
}

/**
 * Each clip's peak in dB with its gain line but without its Gain (the field
 * Normalize sets), over the part of the file it plays. -Infinity when silent.
 */
export async function clipPeaks(d: ClipToolDeps, clips: Clip[]): Promise<number[]> {
  const out: number[] = [];
  for (const c of clips) out.push(peakDb(await played(d, c), c));
  return out;
}

/**
 * Reverse (Logic's Region Reverse, Live's R): each clip plays its audio
 * backwards from a new file, with two seconds of handles either side so it
 * can still be trimmed. Clips on the same file share one reversed copy.
 * Where it sits and how long it lasts stay the same. Returns how many clips.
 */
export async function reverseClips(d: ClipToolDeps, clips: Clip[]): Promise<number> {
  const todo = clips.filter((c) => !!c.blob && !c.lane);
  if (!todo.length) throw new Error(clips.length ? "That clip has no audio yet." : "Select a clip to reverse.");
  const groups = new Map<string, Clip[]>();
  for (const c of todo) { const k = `${c.blob}:${c.ch ?? ""}`; groups.set(k, [...(groups.get(k) ?? []), c]); }
  const edits: { c: Clip; blob: string; o: number; gp: GainPt[]; wm: WarpMarker[] }[] = [];
  for (const list of groups.values()) {
    const src = await played(d, list[0]);
    const frames = src[0].length;
    let lo = Infinity, hi = 0;
    for (const c of list) { lo = Math.min(lo, c.span.o); hi = Math.max(hi, c.span.o + c.span.n); }
    lo = Math.max(0, lo - HANDLE); hi = Math.min(frames, hi + HANDLE);
    const out = src.map((ch) => { const r = new Float32Array(hi - lo); for (let i = 0; i < r.length; i++) r[i] = ch[hi - 1 - i]; return r; });
    const info = await d.media.importFile(wav(out, `${list[0].name.slice(0, 50)} Reversed.wav`));
    // A place in the old file, f, is at hi - f in the reversed one (counted from lo there).
    for (const c of list) edits.push({ c, blob: info.hash, ...reversedPlace(c, lo, hi) });
  }
  d.undo.step("Reverse", () => { for (const e of edits) d.model.reverseClip(e.c.id, e.blob, e.o, e.gp, e.wm); });
  return edits.length;
}

/**
 * Consolidate (Live's Cmd+J, Pro Tools' Consolidate Clip): everything that
 * plays on each track between ticks s and e, as it sounds there (clip gain,
 * fades, crossfades, warping, the takes in use; not the track's fader or
 * plug-ins), becomes one new clip. Gaps become silence. Returns the new clips.
 */
export async function consolidate(d: ClipToolDeps, tracks: string[], s: number, e: number): Promise<string[]> {
  const { model, engine } = d;
  const has = (t: string) => model.clips().some((c) => c.span.t === t && !c.mute && c.span.s < e && c.span.s + model.lengthTicks(c) > s);
  const todo = tracks.filter(has);
  if (!todo.length || e <= s) throw new Error("There's no audio in the selection to consolidate.");
  await engine.warps.idle();
  const m = engine.prepareExport(model, d.media);
  if (!m) throw new Error("Audio isn't ready yet. Try again in a moment.");
  const start = model.ticksToFrames(s), end = model.ticksToFrames(e);
  const rendered = new Map<string, Float32Array[] | MadeFile>();
  const nameOf = (t: string) => {
    const inside = model.clips().filter((c) => c.span.t === t && !c.lane && !c.mute && c.span.s < e && c.span.s + model.lengthTicks(c) > s)
      .sort((a, b) => a.span.s - b.span.s);
    return { inside, name: (inside[0]?.name || model.track(t)?.name || "Audio").slice(0, 64) };
  };
  // In the Togeda window the app renders them, straight into Audio Files (./nativeExport.ts).
  if (appMakesAudio(d.bridge)) {
    const passes = todo.flatMap((t) => {
      const i = engine.exportIndexOf(t);
      return i === undefined ? [] : [{ key: t, name: `${nameOf(t).name.slice(0, 50)} Consolidated.wav`, track: i, channels: m._daw_export_channels(i) }];
    });
    try {
      const made = await tracksInApp({ bridge: d.bridge, engine, model }, { start, end, tail: 0, prints: [], passes, stampAt: model.startSeconds() + start / RATE }, () => {});
      for (const f of made ?? []) rendered.set(f.key, f);
    } catch (err) {
      m._daw_export_end();
      throw err;
    }
  }
  const CHUNK = 1 << 15;
  const out = m._malloc(CHUNK * 2 * 4);
  if (rendered.size) { m._free(out); m._daw_export_end(); }
  else try {
    m._daw_export_range(start, end);
    for (const t of todo) {
      const i = engine.trackIndexOf(t);
      if (i === undefined) continue;
      const ch = m._daw_export_begin(i, 0, 1, m._daw_export_channels(i), 0, RATE, RATE);
      const n = end - start, chs = Array.from({ length: ch }, () => new Float32Array(n));
      for (let pos = 0; ;) {
        await engine.cueExport(start + pos, CHUNK);
        const got = m._daw_export_render(CHUNK, 1, 1, out); // Float32, interleaved
        if (!got) break;
        const heap = m.HEAPF32, base = out >> 2; // read after the call: memory may have grown
        for (let k = 0; k < got && pos + k < n; k++) for (let c = 0; c < ch; c++) chs[c][pos + k] = heap[base + k * ch + c];
        pos += got;
      }
      rendered.set(t, chs);
    }
  } finally {
    m._free(out);
    m._daw_export_end();
  }
  const placed: { t: string; hash: string; frames: number; name: string; color?: number }[] = [];
  for (const [t, chs] of rendered) {
    const { inside, name } = nameOf(t);
    const info = Array.isArray(chs) ? await d.media.importFile(wav(chs, `${name.slice(0, 50)} Consolidated.wav`, model.startSeconds() + start / RATE)) // stamped at s (bwf.ts)
      : await d.media.takeMade(chs);
    const colors = new Set(inside.map((c) => c.color));
    placed.push({ t, hash: info.hash, frames: info.frames, name, ...(colors.size === 1 && inside[0]?.color !== undefined ? { color: inside[0].color } : {}) });
  }
  const ids: string[] = [];
  d.undo.step("Consolidate", () => {
    model.clearRange(placed.map((p) => p.t), s, e, false);
    for (const p of placed) {
      const id = model.addClip({ track: p.t, tick: s, blob: p.hash, frames: p.frames, name: p.name }, false);
      if (p.color !== undefined) model.setClipLook([id], { color: p.color });
      model.setFileStamp(p.hash, model.startSeconds() + start / RATE, false);
      ids.push(id);
    }
    model.doc.commit();
  });
  return ids;
}

/** A kit piece's audio as its pad plays it (sampler.ts padSlice: fades that cross at the cuts) and what sounded just before it (drumSort.ts beforeOf). */
export async function pieceAudio(d: ClipToolDeps, p: KitPiece, warped?: { key: string; at: (srcFrame: number) => number } | null): Promise<{ chs: Float32Array[]; before: Float32Array[] }> {
  if (warped) {
    // A warped clip's pads are cut from its render at the song's tempo, so each plays as long as its hit lasts on the
    // timeline (the slice check of 2026-11-30: an Apple Loop warped 135 to 120 BPM left gaps between unwarped pads).
    const all = await d.media.pcm(warped.key);
    if (all?.length) {
      const src = p.clip.ch != null ? [all[p.clip.ch] ?? all[0]] : all.slice(0, 2), at = (f: number) => Math.round(warped.at(f));
      const o = at(p.clip.span.o), q = { clip: { span: { o, n: at(p.clip.span.o + p.clip.span.n) - o } }, a: at(p.a), b: at(p.b) };
      return { chs: padSlice(src, q), before: beforeOf(src, q.a) };
    }
  }
  const src = await played(d, p.clip);
  return { chs: padSlice(src, p), before: beforeOf(src, p.a) };
}

/** A kit's pads as files in Project Audio (24-bit: sampler.ts padWav), named "<clip> Kick", "<clip> Slice 01". Returns their hashes in order. */
export async function padFiles(d: ClipToolDeps, pads: { chs: Float32Array[]; name: string }[], base: string): Promise<string[]> {
  const out: string[] = [];
  for (const p of pads) {
    const info = await d.media.importFile(new File([padWav(p.chs, RATE)], `${base.slice(0, 40)} ${p.name}.wav`, { type: "audio/wav" }));
    out.push(info.hash);
  }
  return out;
}
