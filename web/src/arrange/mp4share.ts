// Export Video, To Share (video design, step 4; Leo 2026-10-28): a smaller
// .mp4 that plays anywhere, for a director or client. The picture is decoded
// and encoded again as H.264 at 1080 or 720 lines, with the timecode burnt in
// if asked, and the mix goes in as AAC at 256 kbps; all of it in the picture
// worker (./video-worker.ts), written straight to the export folder on disk.
// It works from the linked original or from the shared 720p copy.

import { exportFile, outName, type ExportContext, type ExportOptions, type RenderResult } from "./export";
import type { FromWorker, Probe, ShareJob } from "./video-worker";

/** 8 Mbps at 1920×1080 and 4 Mbps at 1280×720, by the pixels for other sizes. */
export function shareBitrate(w: number, h: number): number {
  return Math.max(1_000_000, Math.round(h > 720 ? (8e6 * w * h) / (1920 * 1080) : (4e6 * w * h) / (1280 * 720)));
}
export const SHARE_AUDIO = 256_000;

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
    file, wav: r.files[0].data, ...frames, fps: p.r.fps, w, h, bitrate: shareBitrate(w, h),
    tc: opts.burnIn === false ? null : { start: p.tcFrames + frames.first, rate: p.r, ...p.burn }, out,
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

