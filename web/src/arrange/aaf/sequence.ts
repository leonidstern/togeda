// The project as an AAF sequence for ./write.ts (Export > AAF): each audio
// track's clips as they play (takes as their comp), a warped clip as its
// render at the project tempo (so the other app hears what plays here),
// fades and crossfades, clip gain and gain lines, muted clips, volume and pan
// with their automation, markers, and the picture's timecode at the start.
// Plug-ins, sends, routing and Main stay here: AAF has no place for them.

import { wavFile } from "../dawproject/write";
import type { Media } from "../media";
import { autoValueAt, gainLineDb, isWarped, type Clip, type Model, type Track } from "../model";
import { frameAt, timeOfFrame, type Picture } from "../timecode";
import type { Warps } from "../warp";
import type { AafOut, AafOutClip, AafOutSource, AafOutTrack } from "./write";

const VOL_STEPS = 8; // points per volume ramp, so the fader-law curve survives (as the DAWproject export)

export type AafSequence = { out: AafOut; report: string[]; missing: string[]; bytes: number };

export function aafSequence(model: Model, media: Media, o: { warps: Warps; picture: Picture | null; title: string }): AafSequence {
  const rate = model.rate();
  const report: string[] = [], missing: string[] = [];
  const frames = (tick: number) => model.ticksToFrames(tick);

  // Where the sequence starts: on a whole frame of the picture's timecode at or before the song's start.
  let tc = { start: 0, fps: 25, df: false }, start = 0;
  const p = o.picture;
  if (p) {
    const f0 = Math.max(frameAt(p, 0), -p.tc);
    tc = { start: p.tc + f0, fps: p.rate.fps, df: p.rate.df };
    start = Math.round(timeOfFrame(p, f0) * rate);
  }

  // ---------- Sources: one per file, with a mono WAV per channel ----------
  const sources = new Map<string, AafOutSource>();
  let bytes = 0;
  const source = (key: string, name: string): AafOutSource | null => {
    const known = sources.get(key);
    if (known) return known;
    const pcm = media.get(key);
    if (!pcm?.channels?.length) return null; // a file on disk the caller didn't read in (Media.inMemory)
    const chans = pcm.channels.slice(0, 2);
    const s: AafOutSource = { key, name, frames: pcm.frames, channels: chans.map((c) => wavFile([c], rate, "int24")) };
    bytes += s.channels.reduce((n, w) => n + (w instanceof Blob ? w.size : w.length), 0);
    sources.set(key, s);
    return s;
  };

  // ---------- Clips ----------
  const clips = model.clips();
  const after = (c: Clip) => { const f = c.blob ? media.get(c.blob)?.frames : undefined; return f === undefined ? Infinity : f - (c.span.o + c.span.n); };
  const xIn = new Map(model.crossfades(clips, after).map((x) => [x.b.id, x]));
  let warpedCount = 0;

  /** What clip `c` plays from tick s to e on its track. `whole`: the clip itself (its fades and crossfade apply), not a piece of a take. */
  const piece = (t: Track, c: Clip, s: number, e: number, whole: boolean): AafOutClip | null => {
    if (!c.blob) return null;
    const skip = model.ticksToSrc(c, s - c.span.s), from = c.span.o + skip;
    const length = frames(e) - frames(s);
    if (length <= 0) return null;
    const name = c.name || media.name(c.blob) || "Clip";
    // A warped clip plays its render at the project tempo; the render's frames are timeline frames.
    let key = c.blob, at = (f: number) => f, srcName = (media.name(c.blob) || name).replace(/\.(wav|wave|aif|aiff|flac|mp3|m4a|ogg|caf)$/i, "");
    if (isWarped(c)) {
      const l = o.warps.live(c, model.warpTempo(c, media.get(c.blob)?.frames || c.span.o + c.span.n));
      if (l && !l.ready) { missing.push(`${name} on ${t.name} (its warp is still being made)`); return null; }
      if (l) { key = l.key; at = l.at; srcName = `${srcName} warped`; warpedCount++; }
    }
    const src = source(key, srcName);
    if (!src) { missing.push(`${name} on ${t.name}`); return null; }
    const offset = Math.round(at(from));
    const toClip = (f: number) => Math.round(at(f)) - offset; // a source frame as samples from the clip's start
    const parts = c.ch !== null && c.ch >= 0
      ? [{ source: key, ch: Math.min(c.ch, src.channels.length - 1), offset }]
      : src.channels.map((_, ch) => ({ source: key, ch, offset }));
    const fades = whole ? c.fades : null;
    const fin = fades ? Math.min(length, toClip(c.span.o + fades[0])) : 0;
    const fout = fades ? Math.min(length, Math.round(at(c.span.o + c.span.n)) - Math.round(at(c.span.o + c.span.n - fades[1]))) : 0;
    const x = whole ? xIn.get(c.id) : undefined;
    // The gain line from the clip's first sample to its last, with the points between.
    const rel = (f: number) => gainLineDb(c, f) - c.gainDb, end = from + model.ticksToSrc(c, e - s, from);
    const line: [number, number][] = c.gp.length ? [[0, rel(from)],
      ...c.gp.map(([f]) => [toClip(f), rel(f)] as [number, number]).filter(([f]) => f > 0 && f < length), [length, rel(end)]] : [];
    const clip: AafOutClip = {
      name, start: frames(s) - start, length, parts, gainDb: c.gainDb,
      gain: line,
      fadeIn: fin, fadeOut: fout, fadeInLin: !fades || fades[2] !== "eqp", fadeOutLin: !fades || fades[3] !== "eqp",
      xf: null, mute: !!c.mute || t.mute,
    };
    if (x) {
      clip.xf = frames(c.span.s) - frames(x.s);
      clip.fadeIn = frames(x.e) - frames(c.span.s);
      clip.xfLin = x.lin;
    }
    return clip;
  };

  // ---------- Tracks ----------
  const tracks: AafOutTrack[] = [];
  const lanePoints = (node: string, target: "vol" | "pan"): [number, number][] | undefined => {
    const lane = model.autoLane(node, target);
    if (!lane || !lane.read || !lane.pts.length) return undefined;
    const pts = lane.pts;
    const out: [number, number][] = [];
    pts.forEach((pt, i) => {
      out.push([frames(pt.tick) - start, pt.v]);
      const q = pts[i + 1];
      if (target !== "vol" || !q || q.v === pt.v || q.tick === pt.tick) return;
      for (let k = 1; k < VOL_STEPS; k++) {
        const tick = pt.tick + ((q.tick - pt.tick) * k) / VOL_STEPS;
        out.push([frames(tick) - start, autoValueAt(pts, "vol", tick)]);
      }
    });
    // Points before the sequence's start go: the lane's value at the start is the first point.
    if (out.some(([f]) => f < 0)) return [[0, autoValueAt(pts, target, model.framesToTicks(start))], ...out.filter(([f]) => f > 0)];
    return out;
  };
  let mutedTracks = 0;
  for (const t of model.tracks()) {
    const out: AafOutClip[] = [];
    for (const c of clips) if (!c.lane && c.span.t === t.id) { const x = piece(t, c, c.span.s, c.span.s + model.lengthTicks(c), true); if (x) out.push(x); }
    for (const pc of model.compPieces(t, clips)) { const x = piece(t, pc.clip, pc.s, pc.e, false); if (x) out.push(x); }
    if (!out.length) continue;
    if (t.mute) mutedTracks++;
    // Clips before the sequence's start are trimmed there.
    const clipsIn = out.flatMap((c) => {
      if (c.start >= 0) return [c];
      const cut = -c.start;
      if (cut >= c.length) return [];
      return [{ ...c, start: 0, length: c.length - cut, parts: c.parts.map((x) => ({ ...x, offset: x.offset + cut })),
        gain: c.gain.map(([f, d]) => [f - cut, d] as [number, number]), fadeIn: 0, xf: null }];
    });
    tracks.push({ name: t.name, volumeDb: t.volumeDb, pan: t.pan, clips: clipsIn, volume: lanePoints(t.id, "vol"), panAuto: lanePoints(t.id, "pan") });
  }

  // ---------- What stays here ----------
  const fx = model.tracks().some((t) => t.fx.length) || !!model.masterTrack()?.fx.length;
  const sends = model.returns().length > 0;
  const routed = model.tracks().some((t) => t.out && t.out !== "master");
  const left = [fx && "plug-ins", sends && "sends and returns", routed && "Output routing"].filter(Boolean) as string[];
  if (left.length) report.push(`AAF has no place for ${left.length > 1 ? `${left.slice(0, -1).join(", ")} and ${left[left.length - 1]}` : left[0]}: each track comes in dry, at its volume and pan.`);
  if (mutedTracks) report.push(`AAF has no track mute, so the clips of ${mutedTracks === 1 ? "the muted track come" : `${mutedTracks} muted tracks come`} in muted.`);
  if (warpedCount) report.push(`${warpedCount === 1 ? "A warped clip comes" : `${warpedCount} warped clips come`} in as rendered at the project's tempo.`);
  if (p && start > 0) report.push("Audio before the picture's 00:00:00:00 was left out.");

  const out: AafOut = {
    name: o.title, rate, tc, tracks, sources: [...sources.values()],
    markers: model.markers().map((m) => ({ at: frames(m.tick) - start, name: m.name })).filter((m) => m.at >= 0),
  };
  return { out, report, missing, bytes };
}
