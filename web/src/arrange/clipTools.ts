// Clip edits that make new audio (clip editing compared with Pro Tools, Logic
// and Live, https://claude.ai/artifact/PmPRnEmgo1sVtq5R8JjwEX, Leo's picks
// 2026-10-28): Reverse and Consolidate. Both write a new file to Project
// Audio and move the clips onto it in one undo step; the old file stays, so
// Undo plays it again.

import { wav } from "./commit";
import type { Engine } from "./engine";
import { HANDLE } from "./process";
import { RATE, type Media } from "./media";
import { gainLineDb, type Clip, type GainPt, type Model } from "./model";
import type { WarpMarker } from "./warpmap";

export type ClipToolDeps = {
  model: Model; media: Media; engine: Engine;
  undo: { groupStart(): void; groupEnd(): void };
};

/** The channels a clip plays from its file: one when it picks a channel. */
async function played(d: ClipToolDeps, c: Clip): Promise<Float32Array[]> {
  await d.media.ensure(c.blob!);
  const a = d.media.get(c.blob!);
  if (!a?.channels.length) throw new Error(`The audio of “${c.name}” isn't loaded yet. Try again in a moment.`);
  return c.ch != null ? [a.channels[c.ch] ?? a.channels[0]] : a.channels.slice(0, 2);
}

/**
 * Each clip's peak in dB with its gain line but without its Gain (the field
 * Normalize sets), over the part of the file it plays. -Infinity when silent.
 */
export async function clipPeaks(d: ClipToolDeps, clips: Clip[]): Promise<number[]> {
  const out: number[] = [];
  for (const c of clips) {
    const chans = await played(d, c);
    const line = { gainDb: 0, gp: c.gp };
    let peak = 0;
    const end = Math.min(c.span.o + c.span.n, chans[0]?.length ?? 0);
    for (let f0 = Math.max(0, c.span.o); f0 < end; f0 += 256) { // the line in dB per 256 frames, the louder end
      const f1 = Math.min(end, f0 + 256);
      let m = 0;
      for (const ch of chans) for (let f = f0; f < f1; f++) { const v = Math.abs(ch[f]); if (v > m) m = v; }
      if (!m) continue;
      const g = c.gp.length ? 10 ** (Math.max(gainLineDb(line, f0), gainLineDb(line, f1)) / 20) : 1;
      if (m * g > peak) peak = m * g;
    }
    out.push(peak > 0 ? 20 * Math.log10(peak) : -Infinity);
  }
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
    const at = (f: number) => hi - f;
    for (const c of list) {
      const gp = c.gp.filter(([f]) => f >= lo && f <= hi).map(([f, db]): GainPt => [at(f), db]).sort((a, b) => a[0] - b[0]);
      const inside = c.wm.filter((w) => w.f >= lo && w.f <= hi);
      const k = inside.length ? inside[0].b + inside[inside.length - 1].b : 0;
      const wm = inside.map((w) => ({ f: at(w.f), b: k - w.b })).sort((a, b) => a.f - b.f);
      edits.push({ c, blob: info.hash, o: at(c.span.o + c.span.n), gp, wm });
    }
  }
  d.undo.groupStart();
  try { for (const e of edits) d.model.reverseClip(e.c.id, e.blob, e.o, e.gp, e.wm); }
  finally { d.undo.groupEnd(); }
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
  const rendered = new Map<string, Float32Array[]>();
  const CHUNK = 1 << 15;
  const out = m._malloc(CHUNK * 2 * 4);
  try {
    m._daw_export_range(start, end);
    for (const t of todo) {
      const i = engine.trackIndexOf(t);
      if (i === undefined) continue;
      const ch = m._daw_export_begin(i, 0, 1, m._daw_export_channels(i), 0, RATE, RATE);
      const n = end - start, chs = Array.from({ length: ch }, () => new Float32Array(n));
      for (let pos = 0; ;) {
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
    const inside = model.clips().filter((c) => c.span.t === t && !c.lane && !c.mute && c.span.s < e && c.span.s + model.lengthTicks(c) > s)
      .sort((a, b) => a.span.s - b.span.s);
    const name = (inside[0]?.name || model.track(t)?.name || "Audio").slice(0, 64);
    const info = await d.media.importFile(wav(chs, `${name.slice(0, 50)} Consolidated.wav`, model.startSeconds() + start / RATE)); // stamped at s (bwf.ts)
    const colors = new Set(inside.map((c) => c.color));
    placed.push({ t, hash: info.hash, frames: info.frames, name, ...(colors.size === 1 && inside[0]?.color !== undefined ? { color: inside[0].color } : {}) });
  }
  const ids: string[] = [];
  d.undo.groupStart();
  try {
    model.clearRange(placed.map((p) => p.t), s, e, false);
    for (const p of placed) {
      const id = model.addClip({ track: p.t, tick: s, blob: p.hash, frames: p.frames, name: p.name }, false);
      if (p.color !== undefined) model.setClipLook([id], { color: p.color });
      model.setFileStamp(p.hash, model.startSeconds() + start / RATE, false);
      ids.push(id);
    }
    model.doc.commit();
  } finally { d.undo.groupEnd(); }
  return ids;
}
