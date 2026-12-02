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
/** The timecode at song time `t`. */
export const tcAt = (p: Picture, t: number) => framesToTc(p.tc + frameAt(p, t), p.rate);
