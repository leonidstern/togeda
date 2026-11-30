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
import { padWav } from "./sampler";
import type { Clip, GainPt, Model } from "./model";
import type { WarpMarker } from "./warpmap";
import type { Undo } from "./undo";

export type ClipToolDeps = {
  model: Model; media: Media; engine: Engine;
  undo: Pick<Undo, "step">;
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
    const inside = model.clips().filter((c) => c.span.t === t && !c.lane && !c.mute && c.span.s < e && c.span.s + model.lengthTicks(c) > s)
      .sort((a, b) => a.span.s - b.span.s);
    const name = (inside[0]?.name || model.track(t)?.name || "Audio").slice(0, 64);
    const info = await d.media.importFile(wav(chs, `${name.slice(0, 50)} Consolidated.wav`, model.startSeconds() + start / RATE)); // stamped at s (bwf.ts)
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

/**
 * A kit's pads as files (Slice to MIDI Track, New Drum Kit; kitMake.ts): each piece of audio a WAV of its own in
 * Project Audio (24-bit: sampler.ts padWav), named "<clip> Slice 01" and on, with 2 ms fades so no pad clicks. Returns their hashes in order.
 */
export async function padFiles(d: ClipToolDeps, pads: { clip: Clip; a: number; b: number }[], name: string): Promise<string[]> {
  const out: string[] = [];
  for (let i = 0; i < pads.length; i++) {
    const p = pads[i], src = await played(d, p.clip), a = Math.max(0, p.a), b = Math.min(src[0].length, p.b);
    const fade = Math.min(Math.round(RATE * 0.002), Math.floor((b - a) / 4));
    const chs = src.map((ch) => {
      const r = ch.slice(a, b);
      // No fade-in on a slice that starts the file: a hit right at its start (the others start 2 ms before theirs).
      for (let k = 0; k < fade; k++) { if (a > 0) r[k] *= k / fade; r[r.length - 1 - k] *= k / fade; }
      return r;
    });
    const file = `${name.slice(0, 40)} Slice ${String(i + 1).padStart(2, "0")}.wav`;
    const info = await d.media.importFile(new File([padWav(chs, RATE)], file, { type: "audio/wav" }));
    out.push(info.hash);
  }
  return out;
}
