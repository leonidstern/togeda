// Timecode for the picture track (video design, section A): frame rates,
// HH:MM:SS:FF labels with drop frame, and the picture's frame at a moment of
// the song. Times here are seconds from the start of the arrangement; the
// video's own clock starts at its first frame.

/** A frame rate as the toolbar offers it: frames per second, and drop frame (29.97 and 59.94 only). */
export type Rate = { fps: number; df: boolean };

export const RATES: { id: string; label: string; rate: Rate }[] = [
  { id: "23.976", label: "23.976 fps", rate: { fps: 24000 / 1001, df: false } },
  { id: "24", label: "24 fps", rate: { fps: 24, df: false } },
  { id: "25", label: "25 fps", rate: { fps: 25, df: false } },
  { id: "29.97", label: "29.97 fps", rate: { fps: 30000 / 1001, df: false } },
  { id: "29.97df", label: "29.97 fps Drop", rate: { fps: 30000 / 1001, df: true } },
  { id: "30", label: "30 fps", rate: { fps: 30, df: false } },
  { id: "50", label: "50 fps", rate: { fps: 50, df: false } },
  { id: "59.94", label: "59.94 fps", rate: { fps: 60000 / 1001, df: false } },
  { id: "59.94df", label: "59.94 fps Drop", rate: { fps: 60000 / 1001, df: true } },
  { id: "60", label: "60 fps", rate: { fps: 60, df: false } },
];

/** The listed rate nearest to `fps` (a file's 23.98 is 23.976), keeping drop frame where the rate has it. */
export function nearestRate(fps: number, df = false): Rate {
  let best = RATES[1].rate;
  for (const r of RATES) if (Math.abs(r.rate.fps - fps) < Math.abs(best.fps - fps) - 1e-9) best = r.rate;
  return { fps: best.fps, df: df && dropable(best.fps) };
}
export const rateId = (r: Rate) => RATES.find((x) => Math.abs(x.rate.fps - r.fps) < 1e-6 && x.rate.df === r.df)?.id ?? "24";
/** The label of the listed rate that `r` is; a rate that isn't listed shows its own number (rateId's "24" is only a default for callers that need a valid id). */
export const rateLabel = (r: Rate) => RATES.find((x) => Math.abs(x.rate.fps - r.fps) < 1e-6 && x.rate.df === r.df)?.label
  ?? `${Number(r.fps.toFixed(3))} fps${r.df ? " Drop" : ""}`;
/** Frames per timecode second: 24 for 23.976, 30 for 29.97. */
export const nominal = (fps: number) => Math.round(fps);
const dropable = (fps: number) => nominal(fps) % 30 === 0 && Math.abs(fps - nominal(fps)) > 0.01;

/**
 * A frame count as HH:MM:SS:FF (HH:MM:SS;FF for drop frame). Drop frame skips
 * labels 00 and 01 (00 to 03 at 59.94) at the start of each minute except
 * every tenth, so the label keeps up with the clock. Negative counts wrap
 * from 24 hours, as on a deck.
 */
export function framesToTc(frames: number, r: Rate): string {
  const n = nominal(r.fps), day = n * 86400;
  let f = Math.round(frames);
  if (r.df && dropable(r.fps)) {
    const drop = (n / 30) * 2, per10 = n * 600 - drop * 9, per1 = n * 60 - drop;
    f = ((f % (per10 * 144)) + per10 * 144) % (per10 * 144);
    const d = Math.floor(f / per10), m = f % per10;
    f += drop * 9 * d + (m > drop ? drop * Math.floor((m - drop) / per1) : 0);
  }
  f = ((f % day) + day) % day;
  const ff = f % n, s = Math.floor(f / n) % 60, mi = Math.floor(f / (n * 60)) % 60, h = Math.floor(f / (n * 3600));
  const p = (v: number) => String(v).padStart(2, "0");
  return `${p(h)}:${p(mi)}:${p(s)}${r.df && dropable(r.fps) ? ";" : ":"}${p(ff)}`;
}

/** HH:MM:SS:FF (any of : ; . as separators, missing leading parts are zero) as a frame count, or null. */
export function tcToFrames(text: string, r: Rate): number | null {
  const parts = text.trim().split(/[:;.,]/).map((x) => x.trim());
  if (!parts.length || parts.length > 4 || parts.some((x) => !/^\d{1,3}$/.test(x))) return null;
  while (parts.length < 4) parts.unshift("0");
  const [h, mi, s, ff] = parts.map(Number), n = nominal(r.fps);
  if (mi > 59 || s > 59 || ff >= n || h > 23) return null;
  let f = ((h * 60 + mi) * 60 + s) * n + ff;
  if (r.df && dropable(r.fps)) {
    const drop = (n / 30) * 2, mins = h * 60 + mi;
    // Labels drop frame skips (00:01:00;00) don't exist: reading one as the frame before would land early.
    if (s === 0 && ff < drop && mins % 10 !== 0) return null;
    f -= drop * (mins - Math.floor(mins / 10));
  }
  return f;
}

/**
 * A length into a clip (the Spot sync point) as HH:MM:SS:FF, with optional
 * subframes after a dot (00:00:00:12.43, hundredths of a frame, as Pro Tools
 * shows them) or as milliseconds ("535 ms"): frames, or null.
 */
export function lengthToFrames(text: string, r: Rate): number | null {
  const t = text.trim(), ms = /^(\d+(?:\.\d+)?)\s*ms$/i.exec(t);
  if (ms) return (Number(ms[1]) / 1000) * r.fps;
  const parts = t.split(/[:;.,]/);
  if (parts.length === 5 && /^\d{1,2}$/.test(parts[4].trim())) {
    const f = tcToFrames(parts.slice(0, 4).join(":"), { fps: r.fps, df: false });
    return f === null ? null : f + Number(parts[4].trim().padEnd(2, "0")) / 100;
  }
  return tcToFrames(t, { fps: r.fps, df: false });
}
/** A length in frames as HH:MM:SS:FF, with subframes when it isn't on a whole frame. */
export function framesToLength(frames: number, r: Rate): string {
  let whole = Math.floor(frames + 1e-9), sub = Math.round((frames - whole) * 100);
  if (sub >= 100) { whole++; sub = 0; }
  return framesToTc(whole, { fps: r.fps, df: false }) + (sub ? `.${String(sub).padStart(2, "0")}` : "");
}

/** Where the picture sits and how it plays: `at` is where its first frame is, in seconds of the song. */
export type Picture = { rate: Rate; tc: number; at: number; offset: number };

/**
 * Song positions are whole samples, and a frame at 29.97 or 23.976 starts
 * between two (1601.6 samples at 48 kHz): a position put on a frame can sit
 * up to half a sample before it. A thousandth of a frame (two samples at
 * most) still counts as that frame, so it never reads as the one before.
 */
export const FRAME_SLACK = 1e-3;
/** The picture's frame (from its first) heard at song time `t`; the offset is in frames (positive: the picture shows later). */
export const frameAt = (p: Picture, t: number) => Math.floor((t - p.at) * p.rate.fps - p.offset + FRAME_SLACK);
/** The song time where frame `f` of the picture starts. */
export const timeOfFrame = (p: Picture, f: number) => p.at + (f + p.offset) / p.rate.fps;
/** The timecode at song time `t`. */
export const tcAt = (p: Picture, t: number) => framesToTc(p.tc + frameAt(p, t), p.rate);
/** Frames in 24 hours of timecode at `r`: where labels start again at 00:00:00:00 (a drop frame day has fewer labels' worth of frames). */
export function dayFrames(r: Rate): number {
  const n = nominal(r.fps);
  if (r.df && dropable(r.fps)) return (n * 600 - (n / 30) * 2 * 9) * 144;
  return n * 86400;
}
/**
 * The song time of a timecode (frame count), or null before the start of the song. `length` is how many frames
 * the picture (or the song) runs from its first frame: when that crosses midnight, the labels after it count on
 * from 00:00:00:00, so a small count after a start near 24:00:00:00 is a later frame, not an earlier one.
 */
export function timeOfTc(p: Picture, frames: number, length = 0): number | null {
  const day = dayFrames(p.rate);
  if (frames < p.tc && length > 0 && p.tc + length > day) frames += day;
  const t = timeOfFrame(p, frames - p.tc);
  return t >= 0 ? t : null;
}
/** Where the video file should be when the song is at `t`, in its own seconds (offset applied). */
export const videoTime = (p: Picture, t: number) => t - p.at - p.offset / p.rate.fps;
