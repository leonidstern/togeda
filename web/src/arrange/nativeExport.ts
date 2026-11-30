// Exports made in the app (Leo 2026-11-30, "do 1 and 3 do more native"): in the Togeda window, a mix or stems
// render in the app's own process (bridge core/NativeExport.h) and go straight into the project's Bounced
// Files. The page decides everything as for its own export (./export.ts renderFiles: what plays, file names,
// Turn Down, the BWF stamp) and loads each plug-in chain's print copy as for its own prints (./prints.ts); the
// app decodes the files from the project's folder, prints the chains a routing level at a time in its own
// process (no block crosses the connection) and renders the passes side by side with the engine's export code.
// Outboard gear prints in real time with a retry, so a job with gear in it stays on the page's path, and so
// does one whose audio isn't all in the folder yet (the app says which).

import { inApp } from "../app";
import type { ExportContext, ExportOptions, RenderResult, Rendered } from "./export";
import { RATE } from "./media";
import { fxOff } from "./model";
import { chains } from "./prints";
import { BRIDGE_START } from "./bridge/name";

/** Audio fed before a range starts so reverbs and compressors are going (./prints.ts PREROLL). */
const PREROLL = 2 * RATE;
const FORMAT_CODE = { int24: 0, float32: 1, int16: 2 } as const;

function base64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

/** This export can be made in the app: the window, an app that makes them, a mix, stems or To Share, no outboard gear. */
export function inAppExport(ctx: ExportContext, opts: ExportOptions, printing: boolean): boolean {
  const b = ctx.bridge;
  if (!inApp || (globalThis as { __pageExport?: boolean }).__pageExport) return false;
  if (!b || b.state !== "ready" || !b.can.has("exportRun") || !ctx.projectId || !ctx.engine.exportSnap) return false;
  if (opts.kind === "video" ? opts.videoFor !== "share" || !opts.appVideo || !b.can.has("exportVideo") : opts.kind !== "mix" && opts.kind !== "stems") return false;
  if (opts.m4a && !b.can.has("exportM4a")) return false; // the page's own AAC encoder needs the WAV in the page
  return !printing || !chains(ctx.model).some((t) => t.fx.some((x) => x.plugin.startsWith("Hardware:") && !fxOff(t, x)));
}

export type AppPass = { key: string; name: string; track: number; channels: number; measure: boolean };

/**
 * The export in the app. Null when the app can't take it after all (audio not in the folder yet): the page
 * then makes it itself. Throws "cancelled" when the signal aborts, else the app's sentence.
 */
export async function renderInApp(ctx: ExportContext, opts: ExportOptions, o: {
  start: number; end: number; printing: boolean; tail: number; passes: AppPass[]; master: number; stemsFolder: string;
}, progress: (done: number) => void, signal: AbortSignal): Promise<RenderResult | null> {
  const bridge = ctx.bridge!, snap = ctx.engine.exportSnap!, model = ctx.model;
  const mainId = model.masterTrack()?.id ?? null;
  const prints: [number, string][] = [];
  const loaded: string[] = [];
  const at = o.printing ? Math.max(0, o.start - PREROLL) : o.start;
  const tick = model.framesToTicks(at);
  const [num, den] = model.sigAt(tick);
  try {
    if (o.printing) {
      // One chain after another, as the page's prints load them: two copies of a plug-in starting at once can
      // clash (Omnisphere's STEAM check file, 2026-11-28).
      const want = chains(model).flatMap((t) => {
        const index = t.id === mainId ? -1 : ctx.engine.exportIndexOf(t.id);
        return index === undefined ? [] : [[index, t.id] as [number, string]];
      });
      for (const [index, track] of want) {
        if (signal.aborted) throw new Error("cancelled");
        const id = await bridge.loadPrint(track, signal);
        loaded.push(id);
        prints.push([index, id]);
        progress((0.1 * prints.length) / want.length);
      }
    }
    const base = o.printing ? 0.1 : 0;
    const rate = opts.rate ?? RATE;
    const done = await bridge.exportRun({
      project: ctx.projectId, snap: base64(snap.snap), sources: snap.sources, renders: snap.renders,
      start: o.start, end: o.end, tail: o.tail, untilSilent: o.printing && opts.tail === "silent", prints,
      bpm: model.bpmAt(tick), num, den,
      // To Share: the mix only goes into the video (the app names it).
      passes: (opts.kind === "video" ? o.passes.slice(0, 1).map((p) => ({ ...p, name: "mix.wav" })) : o.passes).map((p) => ({ ...p, gain: 10 ** ((opts.gainDb.get(p.key) ?? 0) / 20), description: p.name.replace(/\.wav$/i, "") })),
      heard: opts.mode === "heard", master: o.master, format: FORMAT_CODE[opts.format], rate,
      bext: true, stampAt: model.startSeconds() + o.start / RATE, folder: o.stemsFolder, m4a: !!opts.m4a,
      ...(opts.kind === "video" ? { video: opts.appVideo } : {}),
    }, (p) => progress(base + (1 - base) * p), signal);
    if (done.error === "cancelled" || signal.aborted) throw new Error("cancelled");
    if (done.error === "missing") return null;
    if (done.error) throw new Error(`${BRIDGE_START} couldn't export: ${done.error}.`);
    const db = (v: number | null | undefined) => (typeof v === "number" ? v : -Infinity);
    const files: Rendered[] = done.files.map((f) => ({
      key: f.key, name: f.name, channels: f.channels, frames: done.frames ?? 0, peakDb: db(f.peakDb), overs: f.overs,
      gainDb: opts.gainDb.get(f.key) ?? 0, data: new Blob(), crc: 0, token: f.token, size: f.size,
    }));
    const l = done.loudness;
    return {
      files, frames: done.frames ?? 0, rate, tail: done.tail ?? 0,
      loudness: { lufs: db(l?.lufs), truePeak: db(l?.truePeak), lra: l?.lra ?? 0, samplePeak: db(l?.samplePeak) },
      // Stems go in a folder of their own, renamed by the app when the name was taken: its name, not ours.
      inApp: { dir: done.dir ?? "", folder: o.stemsFolder ? (done.dir ?? "").split(/[\\/]/).filter(Boolean).pop() ?? o.stemsFolder : null, m4a: done.m4a ?? null, m4aError: done.m4aError ?? null,
        video: done.video ?? null },
    };
  } finally {
    for (const id of loaded) bridge.unloadPrint(id);
  }
}
