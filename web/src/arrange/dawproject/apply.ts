// Imports a .dawproject into the open project: reads the plan (read.ts),
// brings the audio in through the media pipeline (stretched clips are
// rendered first), then writes everything with Model.importProject as one
// undo step. Returns the report the import sheet shows.

import { TRACK } from "../../palette";
import type { Media, MediaInfo } from "../media";
import { PPQ, type Fades, type ImportFx, type ImportLane, type ImportSpec, type ImportTrack, type Model } from "../model";
import { readDawproject, type PlanAuto } from "./read";

export type ImportReport = { file: string; app: string; imported: string[]; changed: string[]; skipped: string[] };

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** The palette entry nearest a "#rrggbb" colour, by hue first. */
export function nearestTrackColor(hex: string | null, fallback: number): number {
  const rgb = (h: string) => {
    const m = /^#?([0-9a-f]{6})$/i.exec(h.trim());
    if (!m) return null;
    const n = parseInt(m[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const want = hex ? rgb(hex) : null;
  if (!want) return fallback;
  let best = fallback, bestD = Infinity;
  TRACK.forEach((c, i) => {
    const have = rgb(c);
    if (!have) return;
    const d = have.reduce((s, v, k) => s + (v - want[k]) ** 2, 0);
    if (d < bestD) { bestD = d; best = i; }
  });
  return best;
}

export async function importDawproject(file: File, h: {
  model: Model; media: Media; user: string;
  /** Wraps the model writes so they are one undo step. */
  group(write: () => void): void;
  progress(text: string): void;
}): Promise<ImportReport> {
  const { model, media } = h;
  h.progress(`Reading ${file.name}…`);
  const { plan, zip } = await readDawproject(file);
  const report: ImportReport = { file: file.name, app: plan.app, imported: [], changed: [...plan.report.changed], skipped: [...plan.report.skipped] };

  // Tempo: an empty project takes the file's (and its empty starter tracks
  // make way); otherwise ours stays and the audio lands at the same seconds.
  const empty = model.clips().length === 0;
  const bpm = empty ? plan.bpm : model.bpm();
  if (!empty && Math.abs(plan.bpm - bpm) > 1e-6) {
    report.changed.push(`The project keeps its tempo of ${+bpm.toFixed(2)} BPM (the file is at ${+plan.bpm.toFixed(2)}); the audio still plays at the times it was heard.`);
  }
  const rate = model.rate();
  const ticks = (sec: number) => sec * (bpm / 60) * PPQ;

  // Audio: every file once, then each stretched clip rendered on its own.
  const clips = plan.tracks.flatMap((t) => t.clips);
  const files = [...new Set(clips.filter((c) => !c.warp).map((c) => c.file))];
  const warped = clips.filter((c) => c.warp);
  const total = files.length + warped.length;
  let done = 0;
  const imported = new Map<string, MediaInfo>();
  const failed = new Map<string, string>();
  const blobOf = async (path: string) => {
    const e = zip.find(path);
    if (!e) throw new Error("not in the file");
    return zip.read(e);
  };
  for (const path of files) {
    h.progress(`Importing audio ${++done} of ${total}: ${path.split("/").pop()}`);
    try {
      imported.set(path, await media.importFile(new File([await blobOf(path)], path.split("/").pop() ?? "audio.wav")));
    } catch (e) {
      failed.set(path, e instanceof Error ? e.message : String(e));
    }
  }
  const rendered = new Map<object, MediaInfo>();
  for (const c of warped) {
    const label = `Stretching audio ${++done} of ${total}: ${c.name}`;
    h.progress(label);
    try {
      const map = c.warp!.flatMap(([o, s]) => [o * rate, s * rate]);
      rendered.set(c, await media.importWarped(await blobOf(c.file), map, `${c.name} (stretched).flac`,
        (p) => h.progress(`${label} ${Math.round(p * 100)}%`)));
    } catch (e) {
      failed.set(c.file, e instanceof Error ? e.message : String(e));
    }
  }
  for (const [path, why] of failed) report.skipped.push(`Audio ${path.split("/").pop()}: ${why}`);

  // The model's version of the plan.
  const lane = (a: PlanAuto, meta: Record<string, unknown> = {}): ImportLane => {
    const pts: [number, number, number][] = [];
    a.points.forEach((p, i) => {
      const t = Math.max(0, Math.round(ticks(p.sec)));
      pts.push([t, p.value, 0]);
      // A hold segment is a step: the value stays until the next point's tick.
      const next = a.points[i + 1];
      if (p.hold && next && next.value !== p.value) {
        const nt = Math.max(0, Math.round(ticks(next.sec)));
        if (nt > t) pts.push([nt, p.value, 0]);
      }
    });
    // Points that share a tick are numbered in order (AUT-11).
    for (let i = 1; i < pts.length; i++) if (pts[i][0] === pts[i - 1][0]) pts[i][2] = Math.min(3, pts[i - 1][2] + 1);
    return { target: a.target, meta, points: pts };
  };

  let clipCount = 0, fxCount = 0, laneCount = 0;
  const index = new Map(plan.tracks.map((t, i) => [t.key, i]));
  const tracks: ImportTrack[] = plan.tracks.map((t, i) => {
    const fx: ImportFx[] = t.fx.map((f) => ({ key: f.key, plugin: f.plugin, name: f.name, vendor: f.vendor, format: f.format, bypass: f.bypass, state: f.state, by: h.user }));
    fxCount += fx.length;
    const out: ImportTrack["clips"] = [];
    for (const c of t.clips) {
      const info = c.warp ? rendered.get(c) : imported.get(c.file);
      if (!info) continue;
      let start = c.start, offset = c.warp ? 0 : c.offset, length = c.length;
      if (start < 0) { offset -= start; length += start; start = 0; } // before the song's start
      if (offset < 0) { start -= offset; length += offset; offset = 0; } // before the file's start
      const off = Math.round(offset * rate);
      const frames = Math.min(Math.round(length * rate), info.frames - off);
      if (frames <= 0) continue;
      const fi = Math.round(c.fadeIn * rate), fo = Math.round(c.fadeOut * rate);
      const fades: Fades | null = fi || fo ? [Math.min(fi, frames), Math.min(fo, frames), "lin", "lin"] : null;
      out.push({ tick: ticks(start), blob: info.hash, frames, offset: off, name: c.name, fades });
      clipCount++;
    }
    const auto = t.auto.map((a) => {
      if (!a.target.startsWith("fx:")) return lane(a);
      const slot = t.fx.find((f) => a.target.startsWith(`fx:${f.key}:`));
      return lane(a, { name: a.name, plugin: slot?.plugin ?? "", unit: "", steps: 0, lo: 0, hi: 1, base: a.points[0]?.value ?? 0 });
    });
    laneCount += auto.length;
    return {
      kind: t.kind, name: t.name, color: nearestTrackColor(t.color, (i * 3) % 12), volumeDb: t.volumeDb, pan: t.pan, mute: t.mute,
      fx, auto, clips: out,
      sends: t.sends.flatMap((s) => (index.has(s.to) ? [{ to: index.get(s.to)!, db: s.db, pre: s.pre }] : [])),
      out: t.out !== undefined && index.has(t.out) ? index.get(t.out)! : null,
    };
  });
  const master = plan.master.auto.length || plan.master.volumeDb ? { volumeDb: plan.master.volumeDb, auto: plan.master.auto.map((a) => lane(a)) } : null;
  laneCount += master?.auto.length ?? 0;
  const spec: ImportSpec = {
    bpm: empty ? plan.bpm : null, sig: empty ? plan.sig : null, clearEmpty: empty, tracks, master,
    markers: plan.markers.map((m) => ({ tick: ticks(m.sec), name: m.name })),
  };
  h.progress(`Adding ${plural(tracks.length, "track")}…`);
  h.group(() => model.importProject(spec));

  const audio = tracks.filter((t) => t.kind === "audio").length, returns = tracks.length - audio;
  report.imported.push(
    [plural(audio, "audio track"), returns ? plural(returns, "return track") : "", plural(clipCount, "clip"),
      fxCount ? plural(fxCount, "plug-in") : "", laneCount ? plural(laneCount, "automation lane") : "",
      spec.markers.length ? plural(spec.markers.length, "marker") : ""].filter(Boolean).join(", "),
  );
  if (empty) report.imported.push(`Tempo ${+plan.bpm.toFixed(2)} BPM, ${plan.sig[0]}/${plan.sig[1]}`);
  return report;
}
