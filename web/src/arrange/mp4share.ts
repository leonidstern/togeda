// Export Video, To Share (video design, step 4; Leo 2026-10-28): a smaller
// .mp4 that plays anywhere, for a director or client. The picture is decoded
// and encoded again as H.264 at 1080 or 720 lines, with the timecode burnt in
// if asked, and the mix goes in as AAC at 256 kbps; all of it in the picture
// worker (./video-worker.ts), written straight to the export folder on disk.
// It works from the linked original or from the shared 720p copy.

import { exportFile, exportFilePath, outName, type ExportContext, type ExportOptions, type RenderResult } from "./export";
import type { FromWorker, Probe, ShareJob } from "./video-worker";

export const SHARE_AUDIO = 256_000;
/**
 * 8 Mbps at 1920×1080 and 4 Mbps at 1280×720, by the pixels for other sizes,
 * but never more than the file itself spends on that many pixels (its size
 * over its length, sound included) less the AAC that goes with it and ~2% for
 * the container, so the .mp4 is no bigger than the file; at least 500 kbps.
 * A 20 MB, 2-minute picture had made a 122 MB .mp4 at 8 Mbps.
 */
export function shareBitrate(w: number, h: number, src?: { size: number; dur: number; w: number; h: number }): number {
  const usual = Math.max(1_000_000, Math.round(h > 720 ? (8e6 * w * h) / (1920 * 1080) : (4e6 * w * h) / (1280 * 720)));
  if (!src || !(src.size > 0) || !(src.dur > 0) || !(src.w > 0) || !(src.h > 0)) return usual;
  const its = ((src.size * 8) / src.dur) * 0.98 * Math.min(1, (w * h) / (src.w * src.h)) - SHARE_AUDIO;
  return Math.round(Math.min(usual, Math.max(500_000, its)));
}

/** The size To Share makes: `lines` or fewer (never more than the file has), the width by the picture's shape, both even. */
export function shareSize(p: Pick<Probe, "w" | "h">, lines: number): { w: number; h: number } {
  const h = Math.min(lines, p.h) & ~1;
  return { w: Math.round((p.w * h) / p.h / 2) * 2, h };
}

const worker = () => new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });

/** The file's picture as To Share reads it: size, rate and whether WebCodecs can decode it here. Null when it can't be read. */
export function probeShare(file: File): Promise<Probe | null> {
  return new Promise((ok) => {
    const w = worker();
    const t = setTimeout(() => { w.terminate(); ok(null); }, 60_000);
    w.onmessage = (e: MessageEvent<FromWorker>) => { if (e.data.kind !== "probe") return; clearTimeout(t); w.terminate(); ok(e.data.probe); };
    w.onerror = () => { clearTimeout(t); w.terminate(); ok(null); };
    w.postMessage({ kind: "probe", file });
  });
}

/** Whether this browser can encode AAC for To Share (Firefox can't). */
export async function shareAac(): Promise<boolean> {
  const enc = (globalThis as unknown as { AudioEncoder?: { isConfigSupported(c: object): Promise<{ supported?: boolean }> } }).AudioEncoder;
  if (!enc) return false;
  try { return !!(await enc.isConfigSupported({ codec: "mp4a.40.2", sampleRate: 48000, numberOfChannels: 2, bitrate: SHARE_AUDIO })).supported; } catch { return false; }
}

/**
 * Makes the .mp4 from the rendered mix (32-bit float, exactly the stretch's
 * length) and frames [first, first + count) of the picture.
 */
export async function packShare(ctx: ExportContext, opts: ExportOptions, r: RenderResult, probe: Probe, frames: { first: number; count: number },
  progress: (done: number) => void, signal: AbortSignal): Promise<{ name: string; blob: Blob }> {
  const p = ctx.picture!, file = p.shareFile!;
  const name = outName(ctx, opts);
  const { w, h } = shareSize(probe, opts.lines ?? 1080);
  const out = await exportFile("share.mp4");
  if (signal.aborted) throw new Error("cancelled"); // cancelled while the file was being opened: the listener below comes too late
  const job: ShareJob = {
    file, wav: r.files[0].data, ...frames, fps: p.r.fps, w, h, bitrate: shareBitrate(w, h, { size: file.size, ...probe }),
    tc: opts.burnIn === false ? null : { start: p.tcFrames + frames.first, rate: p.r, ...p.burn },
    out: out && exportFilePath("share.mp4"), // a path, not the handle: WebKit can't clone a file handle into a worker
    opus: !!(window as unknown as { __shareOpus?: boolean }).__shareOpus,
  };
  const blob = await new Promise<Blob>((ok, err) => {
    const wk = worker();
    const stop = () => { wk.terminate(); err(new Error("cancelled")); };
    signal.addEventListener("abort", stop, { once: true });
    const end = () => { wk.terminate(); signal.removeEventListener("abort", stop); };
    wk.onmessage = (e: MessageEvent<FromWorker>) => {
      const m = e.data;
      if (m.kind === "progress") { progress(m.done); return; }
      end();
      if (m.kind !== "share") { err(new Error(m.kind === "error" ? m.error : "unexpected answer")); return; }
      if (m.blob) ok(m.blob);
      else void out!.getFile().then((f) => ok(f.slice(0, f.size, "video/mp4")), err);
    };
    wk.onerror = (e) => { end(); err(new Error(e.message || "the video stopped")); };
    wk.postMessage({ kind: "share", job });
  });
  return { name, blob };
}

