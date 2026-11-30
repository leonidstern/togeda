// Imports an editor's AAF into the open project: reads the plan (read.ts),
// brings the embedded audio in through the media pipeline (a stereo clip kept
// as one file per channel is joined into one stereo file first), places each
// clip by timecode under the Picture track, and writes everything with
// Model.importProject as one undo step. Returns the report the import sheet shows.

import type { ImportReport } from "../dawproject/apply";
import type { Media, MediaInfo } from "../media";
import { type Fades, type ImportTrack, type Model } from "../model";
import { Session } from "../session";
import { framesToTc, nearestRate, type Picture } from "../timecode";
import { interleave } from "./pcm";
import { cropGain, readAaf, type AafClip, type AafPart } from "./read";

/** A stereo pair's files are often named Name.L and Name.R (or A1, A2): joined, they're Name. */
const pairName = (name: string) => name.replace(/[._ -](L|R|Left|Right|A1|A2)$/i, "");
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export async function importAaf(file: File, h: {
  model: Model; media: Media; user: string;
  /** Where the project's picture is (no personal offset), to line clips up by timecode; null without a picture track. */
  picture: Picture | null;
  group(write: () => void): void;
  progress(text: string): void;
  /** Linked media read from disk (the Togeda app, rec 15): the file at the AAF's path, a sentence why not, or null (can't look). */
  linked?: (url: string) => Promise<Blob | string | null>;
}): Promise<ImportReport> {
  const { model, media } = h;
  h.progress(`Reading ${file.name}…`);
  const plan = await readAaf(file);
  const report: ImportReport = { file: file.name, app: plan.app, imported: [], changed: [...plan.changed], skipped: [...plan.skipped] };
  const rate = model.rate();
  // Through the tempo map: AAF places everything in time.
  const ticks = (sec: number) => model.framesToTicks(sec * rate);
  const secOf = (tick: number) => model.ticksToFrames(tick) / rate;
  const tcRate = nearestRate(plan.fps, plan.df);
  const tcText = plan.tc !== null ? framesToTc(plan.tc, tcRate) : null;

  // Where the sequence's start plays: at its timecode on the picture, else at the song's start.
  let at = 0;
  if (plan.tc !== null && h.picture) {
    const p = h.picture;
    at = p.at + p.offset / p.rate.fps + plan.tc / plan.fps - p.tc / p.rate.fps;
    report.changed.push(`The sequence starts at ${tcText}, so its clips line up with the picture by timecode.`);
  } else if (tcText) {
    report.changed.push(`The sequence starts at ${tcText}; it plays from the project's start. Add the editor's video with Add Video and it lines up when its first frame is ${tcText} too.`);
  }

  // Each clip's audio: one file, or its channels joined into one.
  type Want = { key: string; parts: AafPart[] };
  const wants = new Map<string, Want>();
  const keyOf = (parts: AafPart[]) => parts.map((p) => `${p.source}:${p.ch ?? "*"}`).join("+");
  /** A clip's channels as the files to bring in: a stereo pair joins; more channels go to tracks of their own. */
  const layouts = (c: AafClip): AafPart[][] => {
    const ps = c.parts;
    if (ps.length === 1) return [ps];
    // Every channel from one multichannel file: play the file.
    if (ps.every((p) => p.source === ps[0].source) && ps.every((p, i) => p.ch === i)) return [[{ ...ps[0], ch: null }]];
    return ps.length === 2 ? [ps] : ps.map((p) => [p]);
  };
  for (const t of plan.tracks) for (const c of t.clips) for (const parts of layouts(c)) {
    const key = keyOf(parts);
    if (!wants.has(key)) wants.set(key, { key, parts });
  }
  // Linked media (rec 15): in the Togeda app, the files the AAF names by path are read from this computer's disk.
  const notFound: string[] = [];
  if (h.linked) {
    const linked = [...plan.sources.values()].filter((src) => !src.blob && src.url);
    let n = 0;
    for (const src of linked) {
      h.progress(`Finding linked audio ${++n} of ${linked.length}: ${src.name}`);
      const got = await h.linked(src.url!).catch(() => null);
      if (got instanceof Blob) src.blob = got;
      else if (typeof got === "string") notFound.push(`${src.name}: ${got.replace(/\.$/, "")}`);
    }
  }
  const imported = new Map<string, MediaInfo>();
  const missing = new Set<string>();
  let done = 0;
  for (const w of wants.values()) {
    const srcs = w.parts.map((p) => plan.sources.get(p.source)!);
    if (srcs.some((s) => !s.blob)) { for (const s of srcs) if (!s.blob) missing.add(s.key); continue; }
    const base = srcs[0].name.replace(/\.(wav|aif|aiff|mxf)$/i, "");
    const name = (w.parts.length > 1 ? pairName(base) : base) || "Audio";
    h.progress(`Importing audio ${++done} of ${wants.size}: ${name}`);
    try {
      let blob: Blob | null = srcs[0].blob!;
      if (w.parts.length > 1) {
        blob = srcs[0] === srcs[1] ? srcs[0].blob : await interleave(srcs.map((s) => s.blob!));
        if (!blob) throw new Error("its channels are in different formats");
      }
      const ext = w.parts.length > 1 ? "wav" : /^FORM/.test(String.fromCharCode(...new Uint8Array(await blob.slice(0, 4).arrayBuffer()))) ? "aif" : "wav";
      imported.set(w.key, await media.importFile(new File([blob], `${name}.${ext}`)));
    } catch (e) {
      report.skipped.push(`Audio ${name}: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  if (missing.size && h.linked) {
    report.skipped.push(`${plural(missing.size, "linked audio file")} ${missing.size === 1 ? "isn't" : "aren't"} on this Mac where the AAF says, so ${missing.size === 1 ? "its clips were" : "their clips were"} left out: put the editor's media there (or in the project's Audio Files) and import the AAF again, or ask for an AAF with the audio embedded.${notFound.length ? ` (${notFound.slice(0, 5).join("; ")}${notFound.length > 5 ? "; …" : ""})` : ""}`);
  } else if (missing.size) {
    report.skipped.push(`${plural(missing.size, "audio file")} ${missing.size === 1 ? "is" : "are"} linked, not inside the AAF, so ${missing.size === 1 ? "its clips were" : "their clips were"} left out. Ask the editor to export the AAF again with the audio embedded (Premiere: Embed Audio; Media Composer: Embed Media; Resolve: Embed audio in AAF).`);
  }

  // Clips as the model's, in project frames.
  let clipCount = 0, cut = 0;
  const modelClip = (c: AafClip, parts: AafPart[]): ImportTrack["clips"][number] | null => {
    const info = imported.get(keyOf(parts));
    if (!info) return null;
    let start = at + c.start, offset = parts[0].offset, length = c.length;
    const off0 = offset, len0 = length; // gain keyframes are fractions of the clip as read, before any trimming below
    if (start < 0) { offset -= start; length += start; start = 0; cut++; } // before the song's start
    if (offset < 0) { start -= offset; length += offset; offset = 0; }
    // On whole ticks, as the song places clips: a clip that ends at an edit
    // then ends exactly where the next starts, so their crossfade finds both.
    const t0 = Math.round(ticks(start)), t1 = Math.round(ticks(start + length));
    offset += secOf(t0) - start; length = secOf(t1) - secOf(t0); start = secOf(t0);
    const off = Math.round(offset * rate);
    const frames = Math.min(Math.round(length * rate), info.frames - off);
    if (frames <= 0) return null;
    const fi = Math.min(frames, Math.round(c.fadeIn * rate)), fo = Math.min(frames, Math.round(c.fadeOut * rate));
    const xf = c.xf !== null ? Math.min(off, Math.round(c.xf * rate)) : null;
    const fades: Fades | null = fi || fo || xf ? [fi, fo, c.fadeInLin ? "lin" : "eqp", c.fadeOutLin ? "lin" : "eqp"] : null;
    const gp = cropGain(c.gain.map(([t, d]) => [(off0 + Math.max(0, Math.min(1, t)) * len0) * rate, d] as [number, number]), off, off + frames).map(([x, d]) => [Math.round(x), d] as [number, number]);
    const ch = parts.length === 1 ? parts[0].ch : null;
    const name = c.name.replace(/\.(wav|aif|aiff|mxf)$/i, "");
    return { tick: t0, blob: info.hash, frames, offset: off, name: parts.length > 1 ? pairName(name) : name, fades,
      gainDb: c.gainDb, gp, xf: fades ? xf : null, mute: c.mute, ch, spot: true };
  };

  const tracks: ImportTrack[] = [];
  for (const t of plan.tracks) {
    // A clip with more channels than two puts each on a track of its own.
    const width = Math.max(1, ...t.clips.map((c) => layouts(c).length));
    for (let k = 0; k < width; k++) {
      const clips: ImportTrack["clips"] = [];
      for (const c of t.clips) {
        const parts = layouts(c)[k];
        if (!parts) continue;
        const m = modelClip(c, parts);
        if (m) { clips.push(m); clipCount++; }
      }
      if (!clips.length && t.clips.length) continue;
      tracks.push({ kind: "audio", name: width > 1 ? `${t.name} ${k + 1}` : t.name, color: tracks.length % 12, volumeDb: t.volumeDb,
        pan: 0, mute: false, fx: [], sends: [], out: null, auto: [], clips });
    }
  }
  if (cut) report.changed.push(`${plural(cut, "clip")} started before the project's start and ${cut === 1 ? "was" : "were"} trimmed there.`);
  if (!tracks.length) throw new Error(plan.tracks.length ? "none of its clips have audio inside the file. Ask the editor to export it again with the audio embedded." : "its sequence has no audio tracks");

  const empty = model.clips().length === 0 && new Session(model, h.user).clips().length === 0;
  h.progress(`Adding ${plural(tracks.length, "track")}…`);
  h.group(() => {
    model.importProject({ bpm: null, sig: null, clearEmpty: empty, tracks, master: null,
      markers: plan.markers.filter((m) => at + m.sec >= 0).map((m) => ({ tick: ticks(at + m.sec), name: m.name.slice(0, 80) })) });
  });
  report.imported.push([plural(tracks.length, "audio track"), plural(clipCount, "clip"),
    plan.markers.length ? plural(plan.markers.length, "marker") : ""].filter(Boolean).join(", ") + (plan.name ? ` from the sequence ${plan.name}` : ""));
  return report;
}
